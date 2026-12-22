//! A driver can hang during setup or silently stop pulling audio. Only count
//! time when there are decoded frames ready. A network wait, a pause or
//! time while the app was suspended must not become an output failure.
use crate::{Engine, Snapshot};
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_millis(500);
const STALL: Duration = Duration::from_secs(5);

// A seek or a new stream briefly primes the output even if the network
// is fast. Keep the artist visible through these short waits. The worker
// already checks the output during playback, so no extra timer is needed.
#[derive(Default)]
pub(super) struct BufferingNotice {
    timeline: u64,
    deadline: Option<Instant>,
}

impl BufferingNotice {
    pub(super) fn due(&self, now: Instant) -> bool {
        self.deadline.is_some_and(|at| now >= at)
    }

    pub(super) fn update(&mut self, view: &mut Snapshot, now: Instant) {
        if !view.playing || !view.buffering {
            self.deadline = None;
            view.show_buffering = false;
        } else if self.timeline != view.timeline_revision
            || (self.deadline.is_none() && !view.show_buffering)
        {
            self.timeline = view.timeline_revision;
            self.deadline = Some(now + Duration::from_millis(500));
            view.show_buffering = false;
        } else if self.due(now) {
            self.deadline = None;
            view.show_buffering = true;
        }
    }
}

#[derive(Default)]
pub(super) struct OutputWatch {
    checked: Option<Instant>,
    blocked: Option<Blocked>,
    opening: bool,
}

struct Blocked {
    timeline: u64,
    rendered: Option<u32>,
    since: Instant,
}

impl OutputWatch {
    pub(super) fn start(&mut self, opening: bool) {
        self.checked = Some(Instant::now());
        self.blocked = None;
        self.opening = opening;
    }

    pub(super) fn failure(&self) -> &'static str {
        if self.opening {
            "output_open_stalled_at_ms"
        } else {
            "output_stalled_at_ms"
        }
    }

    pub(super) fn stalled(
        &mut self,
        now: Instant,
        view: &Snapshot,
        engine: &Engine,
        draining: bool,
    ) -> bool {
        if !view.playing || engine.finished() {
            self.blocked = None;
            return false;
        }
        let Some(last) = self.checked else {
            return false;
        };
        if now.duration_since(last) < POLL {
            return false;
        }
        self.checked = Some(now);
        // A short last block has a queued end marker but need not fill
        // the ring. Never wait here for a busy decoder or a device clock.
        if !draining && !engine.output_full() {
            self.blocked = None;
            return false;
        }
        let rendered = engine.rendered_position_ms();
        if now.duration_since(last) < 4 * POLL
            && let Some(previous) = &self.blocked
            && previous.timeline == view.timeline_revision
            && previous.rendered == rendered
        {
            return now.duration_since(previous.since) >= STALL;
        }
        self.blocked = Some(Blocked {
            timeline: view.timeline_revision,
            rendered,
            since: now,
        });
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffering_notice_only_follows_a_continuous_wait_on_one_timeline() {
        let mut view = Snapshot {
            playing: true,
            buffering: true,
            ..Default::default()
        };
        let mut notice = BufferingNotice::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        notice.update(&mut view, start);
        notice.update(&mut view, at(250));
        assert!(!view.show_buffering);
        view.timeline_revision += 1;
        notice.update(&mut view, at(300));
        assert!(!notice.due(at(799)));
        assert!(notice.due(at(800)));
        notice.update(&mut view, at(800));
        assert!(view.show_buffering && !notice.due(at(1300)));
        notice.update(&mut view, at(1300));
        assert!(view.show_buffering);
        view.timeline_revision += 1;
        notice.update(&mut view, at(1301));
        assert!(!view.show_buffering);
        view.playing = false;
        notice.update(&mut view, at(1350));
        assert!(!notice.due(at(2000)));
        view.playing = true;
        notice.update(&mut view, at(2000));
        notice.update(&mut view, at(2500));
        assert!(view.show_buffering);
        view.buffering = false;
        notice.update(&mut view, at(2501));
        assert!(!view.show_buffering);
    }

    #[test]
    fn only_continuous_backpressure_on_the_same_timeline_counts() {
        let (engine, _out) = Engine::new(48000);
        let mut view = Snapshot {
            playing: true,
            ..Default::default()
        };
        let mut watch = OutputWatch::default();
        let mut now = Instant::now();
        // No device request yet. During setup, a slow network can also
        // leave us without any queued frames.
        for _ in 0..20 {
            now += POLL;
            assert!(!watch.stalled(now, &view, &engine, true));
        }
        watch.start(true);
        now = watch.checked.unwrap();
        assert_eq!(watch.failure(), "output_open_stalled_at_ms");
        for _ in 0..20 {
            now += POLL;
            assert!(!watch.stalled(now, &view, &engine, false));
        }
        for _ in 0..10 {
            now += POLL;
            assert!(!watch.stalled(now, &view, &engine, true));
        }
        // Accepting the stream just before the deadline starts a new wait.
        watch.start(false);
        now = watch.checked.unwrap();
        assert_eq!(watch.failure(), "output_stalled_at_ms");
        // Simulate an outstanding short final block and independently
        // interrupt each wait just before it could trigger an error.
        for change in 0..4 {
            for _ in 0..10 {
                now += POLL;
                assert!(!watch.stalled(now, &view, &engine, true));
            }
            match change {
                0 => view.timeline_revision += 1,
                1 => now += Duration::from_secs(60),
                2 => {
                    view.playing = false;
                    assert!(!watch.stalled(now, &view, &engine, true));
                    view.playing = true;
                }
                _ => {}
            }
        }
        assert!(watch.stalled(now + POLL, &view, &engine, true));
    }
}
