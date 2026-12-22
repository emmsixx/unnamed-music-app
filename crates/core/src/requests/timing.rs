use crate::Stage;
use std::time::{Duration, Instant};

const ACTIVE: Duration = Duration::from_secs(20);
const MONITORED: Duration = Duration::from_secs(120);

/// Keep separate deadlines so adding a request cannot postpone a check of
/// an older download. Finished and explicitly failed requests need no timer.
#[derive(Default)]
pub(super) struct Polls {
    active: Option<Instant>,
    monitored: Option<Instant>,
}

impl Polls {
    pub(super) fn update(&mut self, stages: impl Iterator<Item = Stage>, now: Instant) {
        let (mut active, mut monitored) = (false, false);
        for stage in stages {
            match stage {
                Stage::Ready | Stage::Attention => {}
                Stage::Monitoring => monitored = true,
                _ => active = true,
            }
            if active && monitored {
                break;
            }
        }
        self.active = active.then(|| self.active.unwrap_or(now + ACTIVE));
        self.monitored = monitored.then(|| self.monitored.unwrap_or(now + MONITORED));
    }

    pub(super) fn delay(&self, now: Instant) -> Duration {
        [self.active, self.monitored]
            .into_iter()
            .flatten()
            .min()
            .map_or(Duration::MAX, |at| at.saturating_duration_since(now))
    }

    /// Every pass checks active work. Include idle records only when due
    /// or on an explicit refresh, including a return to the foreground.
    pub(super) fn start(&mut self, explicit: bool, now: Instant) -> bool {
        self.active = self.active.map(|_| now + ACTIVE);
        let monitor = explicit || self.monitored.is_some_and(|at| now >= at);
        if monitor {
            self.monitored = self.monitored.map(|_| now + MONITORED);
        }
        monitor
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Stage::*;

    #[test]
    fn timers_follow_live_work_without_restarting_on_row_updates() {
        let now = Instant::now();
        let mut timers = Polls::default();
        assert_eq!(timers.delay(now), Duration::MAX);
        timers.update([Ready, Attention].into_iter(), now);
        assert_eq!(timers.delay(now), Duration::MAX);
        timers.update([Monitoring].into_iter(), now);
        assert_eq!(timers.delay(now), MONITORED);

        let later = now + Duration::from_secs(90);
        timers.update([Monitoring, Searching].into_iter(), later);
        assert_eq!(timers.delay(later), ACTIVE);
        timers.update(
            [Downloading, Requesting, Monitoring].into_iter(),
            later + ACTIVE / 2,
        );
        assert_eq!(timers.delay(later + ACTIVE), Duration::ZERO);
        assert!(!timers.start(false, later + ACTIVE));
        assert_eq!(timers.delay(later + ACTIVE), Duration::from_secs(10));
        assert!(timers.start(false, now + MONITORED));
        timers.update([Ready, Monitoring].into_iter(), now + MONITORED);
        assert_eq!(timers.delay(now + MONITORED), MONITORED);
        let resumed = now + MONITORED + ACTIVE;
        assert!(timers.start(true, resumed));
        assert_eq!(timers.delay(resumed), MONITORED);
        timers.update([Attention].into_iter(), resumed);
        assert_eq!(timers.delay(resumed), Duration::MAX);
    }
}
