//! Notices a controller that drops out mid-song (flat battery, asleep, out of
//! reach of tracking for good), so that the run pauses instead of missing
//! every note of that hand. A hand that is not being used never pauses: one
//! controller is enough to play with, and the idle one may fall asleep.

/// Active aim tracking missing for this long is a lost controller. Passing behind
/// the back or a knock takes less.
const LOST_SECS: f64 = 1.0;
/// A hand counts as in use for this long after its last shot.
const IN_USE_SECS: f64 = 15.0;
/// No update for this long is a pause, not play: its time does not count.
const PAUSED_SECS: f64 = 0.25;

#[derive(Clone, Copy, Debug)]
pub struct HandLoss {
    /// When each hand last had tracking, and last counted as in use.
    seen: [f64; 2],
    active: [f64; 2],
    last: f64,
    reported: [bool; 2],
    /// The controller a 1 HAND chart needs even after a long rest.
    required: [bool; 2],
}

impl Default for HandLoss {
    fn default() -> Self {
        HandLoss { seen: [f64::NEG_INFINITY; 2], active: [f64::NEG_INFINITY; 2], last: f64::NEG_INFINITY, reported: [false; 2], required: [false; 2] }
    }
}

impl HandLoss {
    /// A 1 HAND run needs hand `h`: count it as in use from the first call,
    /// so one that is not there at all pauses the run too, instead of
    /// every shot of the other hand missing for no visible reason.
    pub fn require(&mut self, h: usize, t: f64) {
        if !self.required[h] {
            self.required = [h == 0, h == 1];
            self.seen[h] = t;
            self.active[h] = t;
        }
    }

    /// The required controller may wake up and go missing again while
    /// the menu is open. Use the frozen play time: update shifts both
    /// timestamps by the pause duration on resume.
    pub fn paused(&mut self, tracked: [bool; 2]) {
        for (h, tracked) in tracked.into_iter().enumerate() {
            if self.required[h] && tracked {
                self.reported[h] = false;
                self.seen[h] = self.last;
                self.active[h] = self.last;
            }
        }
    }

    /// One frame of live play at display time `t`. Report each loss only
    /// once until tracking returns, even if the trigger keeps firing.
    pub fn update(&mut self, t: f64, tracked: [bool; 2], fired: [bool; 2]) -> Option<usize> {
        let gap = t - self.last;
        if gap > PAUSED_SECS && self.last.is_finite() {
            for v in self.seen.iter_mut().chain(&mut self.active) {
                *v += gap;
            }
        }
        self.last = t;
        let mut lost = None;
        for h in 0..2 {
            if tracked[h] {
                self.reported[h] = false;
                self.seen[h] = t;
                if fired[h] || self.required[h] {
                    self.active[h] = t;
                }
                continue;
            }
            if self.reported[h] {
                continue;
            }
            // A trigger can still work without a pose. Start the grace
            // period on first use, never extend it with repeated shots.
            let in_use = self.seen[h] - self.active[h] < IN_USE_SECS;
            if fired[h] && !in_use {
                self.seen[h] = t;
                self.active[h] = t;
            } else if in_use && t - self.seen[h] > LOST_SECS {
                self.reported[h] = true;
                self.active[h] = f64::NEG_INFINITY;
                lost = lost.or(Some(h));
            }
        }
        lost
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames at 90 Hz from `from` to `to` seconds; the first loss reported.
    fn run(l: &mut HandLoss, from: f64, to: f64, tracked: [bool; 2], fired: [bool; 2]) -> Option<(usize, f64)> {
        let frames = ((to - from) * 90.0) as usize;
        (0..frames).map(|i| from + i as f64 / 90.0).find_map(|t| l.update(t, tracked, fired).map(|h| (h, t)))
    }

    #[test]
    fn required_hand_stays_in_use_through_rests_and_recovers_without_a_shot() {
        for h in 0..2 {
            let mut l = HandLoss::default();
            l.require(h, 0.0);
            let mut tracked = [false; 2];
            tracked[h] = true;
            assert_eq!(run(&mut l, 0.0, 30.0, tracked, [false; 2]), None);
            for start in [30.0, 35.0] {
                let (lost, t) = run(&mut l, start, start + 2.0, [false; 2], [false; 2]).unwrap();
                assert_eq!(lost, h);
                assert!((0.98..1.05).contains(&(t - start)));
                assert_eq!(run(&mut l, t + 0.1, start + 4.0, [false; 2], [false; 2]), None);
                assert_eq!(run(&mut l, start + 4.0, start + 5.0, tracked, [false; 2]), None);
            }
        }
    }

    #[test]
    fn firing_without_tracking_starts_one_grace_period() {
        let mut l = HandLoss::default();
        let lost: Vec<_> = (0..450).filter_map(|i| {
            l.update(i as f64 / 90.0, [false, true], [i % 9 == 0, false]).map(|h| (i, h))
        }).collect();
        assert_eq!(lost, [(91, 0)]);
    }

    #[test]
    fn a_hand_in_use_is_lost_once_after_a_second() {
        let mut l = HandLoss::default();
        assert_eq!(run(&mut l, 0.0, 2.0, [true; 2], [true; 2]), None);
        let (h, t) = run(&mut l, 2.0, 9.0, [false, true], [false, true]).expect("left is lost");
        assert!(h == 0 && (2.98..3.05).contains(&t), "{h} {t}");
        assert_eq!(run(&mut l, t + 0.1, 60.0, [false, true], [false, true]), None, "said once");
        assert_eq!(run(&mut l, 60.0, 61.0, [true; 2], [true; 2]), None);
        assert_eq!(run(&mut l, 61.0, 63.0, [false, true], [false; 2]).map(|x| x.0), Some(0), "back in use: lost again");
    }

    #[test]
    fn a_required_hand_that_never_shows_up_is_lost_once() {
        let mut l = HandLoss::default();
        let mut lost = Vec::new();
        for i in 0..900 {
            let t = 5.0 + f64::from(i) / 90.0;
            l.require(1, t);
            lost.extend(l.update(t, [true, false], [false; 2]).map(|h| (h, t)));
        }
        assert!(matches!(lost[..], [(1, t)] if (5.98..6.05).contains(&t)), "{lost:?}");
    }

    #[test]
    fn a_pause_does_not_count_as_time_without_a_pose() {
        let mut l = HandLoss::default();
        assert_eq!(run(&mut l, 0.0, 2.0, [true; 2], [true; 2]), None);
        // Paused for 20 s; the left pose is late by half a second on resume.
        assert_eq!(run(&mut l, 22.0, 22.5, [false, true], [false, true]), None);
        assert_eq!(run(&mut l, 22.5, 24.0, [true; 2], [false, true]), None);
        // Really gone after another pause: lost a second into play.
        let (h, t) = run(&mut l, 50.0, 55.0, [false, true], [false, true]).expect("left is lost");
        assert!(h == 0 && (50.9..51.1).contains(&t), "{h} {t}");
    }

    #[test]
    fn short_gaps_idle_hands_and_absent_hands_are_not_losses() {
        let mut l = HandLoss::default();
        assert_eq!(run(&mut l, 0.0, 5.0, [false, true], [false, true]), None, "never there");
        assert_eq!(run(&mut l, 5.0, 6.0, [true; 2], [true; 2]), None);
        assert_eq!(run(&mut l, 6.0, 6.8, [false; 2], [false; 2]), None, "a short gap");
        // The left hand rests for longer than IN_USE_SECS, then sleeps.
        assert_eq!(run(&mut l, 6.8, 30.0, [true; 2], [false, true]), None);
        assert_eq!(run(&mut l, 30.0, 60.0, [false, true], [false, true]), None);
    }
}
