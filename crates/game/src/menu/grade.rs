//! Results grade timing against the menu music clock.

use super::FrontEnd;

/// Results grade: the slam lasts this long and ends on a downbeat of the
/// outro loop (GAME_DESIGN §7 Results).
const GRADE_SLAM_SECS: f64 = 0.25;
/// Results grade: how long to wait for the outro loop's clock before the
/// grade slams in off the beat (preview still building, or no audio).
pub(super) const GRADE_WAIT_SECS: f64 = 0.6;

enum Landing {
    Waiting(f64),
    Locked(f64),
}

pub(super) struct Animation {
    landing: Landing,
    beat: Option<(f64, f64)>,
}

impl Default for Animation {
    fn default() -> Self {
        Self {
            landing: Landing::Waiting(0.0),
            beat: None,
        }
    }
}

impl FrontEnd {
    /// Host, every frame before `update`: the menu music's beat position
    /// (quarter notes from the song start, 4/4, at display time) and the
    /// seconds per beat, or None while no preview or outro loop is audible.
    pub fn set_music_beat(&mut self, beat: Option<(f64, f64)>) {
        self.grade.beat = beat.filter(|(b, spb)| b.is_finite() && spb.is_finite() && *spb > 0.0);
    }

    /// Results grade size factor now: None while it waits for its downbeat,
    /// then 2.2 easing to 1.0 over the slam, with a small kick on each
    /// later beat of the outro loop. Reduce Motion shows the final size immediately.
    pub fn grade_scale(&self) -> Option<f32> {
        if self.profile.settings.flag(super::Key::ReduceMotion) {
            return Some(1.0);
        }
        self.grade.scale(self.t)
    }
}

impl Animation {
    pub(super) fn restart(&mut self, now: f64) {
        self.landing = Landing::Waiting(now);
    }

    fn scale(&self, now: f64) -> Option<f32> {
        let Landing::Locked(land) = self.landing else {
            return None;
        };
        let k = 1.0 - (land - now) / GRADE_SLAM_SECS;
        if k < 0.0 {
            return None;
        }
        let k = k.min(1.0) as f32;
        let ease = 1.0 - (1.0 - k) * (1.0 - k);
        let kick = match self.beat {
            Some((b, _)) if now > land => (1.0 - b.rem_euclid(1.0) / 0.2).max(0.0) as f32 * 0.06,
            _ => 0.0,
        };
        Some(2.2 - 1.2 * ease + kick)
    }

    /// Locks the results grade's landing time to the outro loop's next
    /// downbeat once its clock is known (or lands it off the beat after
    /// `GRADE_WAIT_SECS`). Locked once, so clock jitter cannot move it.
    pub(super) fn schedule(&mut self, now: f64) {
        let Landing::Waiting(start) = self.landing else {
            return;
        };
        self.landing = Landing::Locked(match self.beat {
            // A downbeat closer than the slam still lands on it, with the
            // slam partly done: never wait more than one bar.
            Some((b, spb)) => now + (4.0 - b.rem_euclid(4.0)) * spb,
            None if now - start >= GRADE_WAIT_SECS => now + GRADE_SLAM_SECS,
            None => return,
        });
    }
}
