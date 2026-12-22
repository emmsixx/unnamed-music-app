//! Adjust only the decoder's high water mark. The callback never drops or
//! rewrites queued PCM, and the startup threshold is independent of this.
use super::RING_FRAMES;

const STEADY_MS: usize = 160;
const ADJUSTING_MS: usize = 80;
const SETTLE_MS: usize = 750;

pub(super) struct FillTarget {
    interaction: u32,
    period: usize,
    adjusting: usize,
}

impl FillTarget {
    pub fn new(interaction: u32) -> Self {
        Self {
            interaction,
            period: 0,
            adjusting: 0,
        }
    }

    // Count output frames instead of sampling wall time in a device callback.
    // Do the sizing arithmetic only when the period or interaction state changes.
    pub fn update(&mut self, rate: u32, frames: usize, interaction: u32) -> Option<(u32, u32)> {
        if frames == 0 {
            return None;
        }
        let rate = rate as usize;
        let was_adjusting = self.adjusting > 0;
        if self.interaction != interaction {
            self.interaction = interaction;
            self.adjusting = rate * SETTLE_MS / 1000;
        } else {
            self.adjusting = self.adjusting.saturating_sub(frames);
        }
        let adjusting = self.adjusting > 0;
        if self.period == frames && adjusting == was_adjusting {
            return None;
        }
        self.period = frames;

        // Cover whole callbacks where possible, with a 200 ms ceiling on
        // rounding and room for at least one period plus a decoder block.
        let period = frames.min(RING_FRAMES);
        let limit = |ms: usize| {
            let target = rate * ms / 1000;
            let rounded = target.div_ceil(period) * period;
            rounded.min(rate / 5).max(period + 512).min(RING_FRAMES) as u32
        };
        let opening = limit(ADJUSTING_MS);
        let steady = if adjusting { opening } else { limit(STEADY_MS) };
        Some((opening, steady))
    }
}

#[cfg(test)]
mod tests {
    use crate::{DOUBLE, Engine, NORMAL, Output, Voice};
    use std::sync::atomic::Ordering::Relaxed;

    fn refill(out: &Output, voice: &Voice) {
        let speed = voice.engine.speed();
        let level = if speed == NORMAL { 0.25 } else { 0.5 };
        let limit = voice.engine.frame_budget();
        let slots = limit.saturating_sub(out.consumer.slots());
        if slots > 0 {
            voice.send(&vec![level; slots * 2], speed).unwrap();
        }
    }

    #[test]
    fn a_new_track_does_not_inherit_a_full_steady_buffer_at_the_previous_speed() {
        let (engine, mut out) = Engine::new(48_000);
        engine.set_speed(200);
        // An existing output has settled to its ordinary device period.
        for _ in 0..100 {
            out.render(480, |_, _, _| {});
        }
        let voice = engine.begin(0, true);
        refill(&out, &voice);
        let opening = out.consumer.slots();
        assert!((1_920..=4_800).contains(&opening), "{opening} frames");
        engine.set_speed(NORMAL);
        let mut earlier = 0;
        for _ in 0..12 {
            assert_eq!(
                out.render(480, |_, left, _| {
                    if left == 0.5 {
                        earlier += 1;
                    } else {
                        assert_eq!(left, 0.25);
                    }
                }),
                480
            );
            refill(&out, &voice);
        }
        assert_eq!(earlier, opening, "a speed change must never discard audio");
        assert_eq!(engine.position_ms(), 120 + opening as u32 / 48);
        assert_eq!(engine.underruns(), 0);
    }

    #[test]
    fn steady_playback_absorbs_a_late_decoder_even_with_large_device_blocks() {
        for rate in [44_100, 48_000, 96_000] {
            for period in [128, 256, 480, 512, 1024, 2048, 4096, 8192] {
                let (engine, mut out) = Engine::new(rate);
                let voice = engine.begin(0, true);
                // Learn the actual device period. No additional startup
                // delay is required to fill the steady playback window.
                assert_eq!(out.render(period, |_, _, _| {}), 0);
                let first = period.max(rate as usize / 25);
                voice.send(&vec![0.25; first * 2], NORMAL).unwrap();
                assert_eq!(out.render(period, |_, _, _| {}), period);
                refill(&out, &voice);
                // Skip 150 ms of decoder work plus a 10 ms refill interval.
                let blocks = (rate as usize * 160).div_ceil(period * 1000);
                for _ in 0..blocks {
                    assert_eq!(
                        out.render(period, |_, _, _| {}),
                        period,
                        "{rate} Hz, {period}"
                    );
                }
                assert_eq!(engine.underruns(), 0);
                assert_eq!(
                    engine.position_ms() as usize,
                    (blocks + 1) * period * 1000 / rate as usize
                );
            }
        }
    }

    #[test]
    fn approaching_a_control_shortens_the_first_change_even_if_a_previous_hint_expired() {
        let (engine, mut out) = Engine::new(48_000);
        let voice = engine.begin(0, true);
        let play = |out: &mut Output, blocks: usize, expected: f32| {
            for _ in 0..blocks {
                assert_eq!(
                    out.render(480, |_, l, r| assert_eq!((l, r), (expected, expected))),
                    480
                );
                refill(out, &voice);
            }
        };
        refill(&out, &voice);
        play(&mut out, 1, 0.25);
        let steady = out.consumer.slots();

        engine.prepare_adjustment();
        play(&mut out, 10, 0.25);
        assert_eq!(out.consumer.slots(), 8 * 480);
        play(&mut out, 70, 0.25);
        assert_eq!(out.consumer.slots(), steady);
        assert_eq!(engine.speed(), NORMAL);
        assert_eq!(engine.gain(), 1.);
        assert_eq!(engine.position_ms(), 810);

        engine.prepare_adjustment();
        play(&mut out, 10, 0.25);
        engine.set_speed(DOUBLE);
        play(&mut out, 8, 0.25);
        play(&mut out, 1, 0.5);
        assert_eq!(engine.position_ms(), 1005);
        assert_eq!(engine.underruns(), 0);
    }

    #[test]
    fn repeated_controls_shorten_lookahead_without_dropping_buffered_audio() {
        let (engine, mut out) = Engine::new(48_000);
        let voice = engine.begin(0, true);
        let tick = |out: &mut Output, level: f32| {
            assert_eq!(
                out.render(480, |_, l, r| assert_eq!((l, r), (level, level))),
                480
            );
            refill(out, &voice);
        };
        refill(&out, &voice);
        tick(&mut out, 0.25);
        let queued = out.consumer.slots();
        engine.set_speed(DOUBLE);
        for _ in 0..queued / 480 {
            tick(&mut out, 0.25);
        }
        assert_eq!(engine.position_ms(), 10 + (queued / 48) as u32);
        tick(&mut out, 0.5);
        assert_eq!(out.consumer.slots(), 3840);
        engine.set_speed(NORMAL);
        for _ in 0..8 {
            tick(&mut out, 0.5);
        }
        tick(&mut out, 0.25);
        for _ in 0..80 {
            tick(&mut out, 0.25);
        }
        assert_eq!(out.consumer.slots(), queued);
        engine.set_volume(0);
        tick(&mut out, 0.);
        assert_eq!(out.clock.frame_limit.load(Relaxed), 3840);
        assert_eq!(engine.underruns(), 0);
    }
}
