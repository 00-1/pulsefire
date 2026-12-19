//! Tells a controller lying on a desk from one that is held. Both are tracked,
//! but a hand never keeps still for seconds.

use crate::game::HandPose;

/// Moving less than this from where it was first seen at rest, for this long.
const STILL_M: f32 = 0.01;
const STILL_DEG: f32 = 1.5;
const STILL_SECS: f64 = 4.0;

#[derive(Clone, Copy, Default)]
pub(super) struct Resting {
    /// Where each controller last came to rest, and when.
    at: [Option<(HandPose, f64)>; 2],
    /// The play space moved under them: take new places, keep the times.
    shifted: [bool; 2],
}

impl Resting {
    pub fn track(&mut self, t: f64, hands: &[HandPose; 2], tracked: [bool; 2]) {
        for h in 0..2 {
            if !tracked[h] || !hands[h].valid {
                continue;
            }
            let new = match self.at[h] {
                Some((_, since)) if std::mem::take(&mut self.shifted[h]) => (hands[h], since),
                Some((p, _)) if moved(&p, &hands[h]) => (hands[h], t),
                Some(_) => continue,
                None => (hands[h], t),
            };
            self.at[h] = Some(new);
        }
    }

    pub fn moved_space(&mut self) {
        self.shifted = [true; 2];
    }

    /// How long hand `h` has been put down for; 0 while it is held.
    pub fn secs(&self, h: usize, t: f64) -> f64 {
        self.at[h].map(|(_, since)| t - since).filter(|&s| s > STILL_SECS).unwrap_or(0.0)
    }
}

fn moved(a: &HandPose, b: &HandPose) -> bool {
    let d2: f32 = a.pos.iter().zip(b.pos).map(|(x, y)| (x - y) * (x - y)).sum();
    // |dot| of two unit quaternions is the cosine of half the angle between.
    let dot: f32 = a.rot.iter().zip(b.rot).map(|(x, y)| x * y).sum();
    d2 > STILL_M * STILL_M || dot.abs() < (0.5 * STILL_DEG).to_radians().cos()
}
