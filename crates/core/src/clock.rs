//! Maps monotonic nanosecond timestamps (e.g. a converted OpenXR
//! `lastChangeTime`) to song frames using an audio presentation anchor:
//! stream frame `anchor_frame` was presented at monotonic `anchor_ns`.
//! See docs/ARCHITECTURE.md "Two times for one shot".

/// A coherent presentation anchor published by the audio control thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// Clock epoch; bumps whenever the audio stream is recreated.
    pub epoch: u32,
    /// Stream frame position that was presented at `ns`.
    pub frame: i64,
    /// CLOCK_MONOTONIC nanoseconds.
    pub ns: i64,
    /// Stream frame that corresponds to song frame zero.
    pub origin: i64,
    pub rate: u32,
}

impl Anchor {
    /// Song frame presented at monotonic time `event_ns` (rounded down).
    pub fn song_frame(&self, event_ns: i64) -> i64 {
        song_frame(self.frame, self.ns, event_ns, self.rate, self.origin) as i64
    }

    /// First integer monotonic ns in frame `f`. Ceiling inverts the forward floor.
    pub fn ns_for_song_frame(&self, f: i64) -> i64 {
        let stream = i128::from(f) + i128::from(self.origin) - i128::from(self.frame);
        (i128::from(self.ns) - (-stream * 1_000_000_000).div_euclid(i128::from(self.rate))) as i64
    }
}

pub fn song_frame(anchor_frame: i64, anchor_ns: i64, event_ns: i64, rate: u32, origin: i64) -> i128 {
    assert!(rate > 0);
    let elapsed = i128::from(event_ns) - i128::from(anchor_ns);
    i128::from(anchor_frame) - i128::from(origin) + (elapsed * i128::from(rate)).div_euclid(1_000_000_000)
}

/// Tracks anchor residuals so the game can detect drift or discontinuities
/// (route change, stream restart) and suspend scoring.
#[derive(Clone, Debug, Default)]
pub struct AnchorMonitor {
    current: Option<Anchor>,
    /// Largest |residual| seen in the current epoch, in frames.
    pub max_residual: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorUpdate {
    First,
    Ok { residual: i64 },
    /// Residual exceeded tolerance or the epoch changed: resync required.
    Discontinuity { residual: i64 },
}

impl AnchorMonitor {
    pub fn current(&self) -> Option<Anchor> {
        self.current
    }

    /// Feed a fresh anchor; `tolerance` in frames.
    pub fn update(&mut self, a: Anchor, tolerance: i64) -> AnchorUpdate {
        let r = match self.current {
            None => AnchorUpdate::First,
            Some(prev) if prev.epoch != a.epoch || prev.rate != a.rate || prev.origin != a.origin => {
                self.max_residual = 0;
                AnchorUpdate::Discontinuity { residual: 0 }
            }
            Some(prev) => {
                let predicted = song_frame(prev.frame, prev.ns, a.ns, prev.rate, 0) as i64;
                let residual = a.frame - predicted;
                self.max_residual = self.max_residual.max(residual.abs());
                if residual.abs() > tolerance {
                    AnchorUpdate::Discontinuity { residual }
                } else {
                    AnchorUpdate::Ok { residual }
                }
            }
        };
        self.current = Some(a);
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_roll_and_boundary_round_down() {
        let at = |ns| song_frame(960, 20_000_000, ns, 48_000, 960);
        assert_eq!(at(19_999_999), -1);
        assert_eq!(at(20_000_000), 0);
        assert_eq!(at(30_000_000), 480);
    }

    #[test]
    fn later_poll_with_new_anchor_preserves_input_time() {
        let event = 1_010_000_000;
        for (frame, ns) in [(0, 1_000_000_000), (882, 1_020_000_000)] {
            assert_eq!(song_frame(frame, ns, event, 44_100, 0), 441);
        }
    }

    #[test]
    fn ns_round_trip() {
        let a = Anchor { epoch: 0, frame: 4800, ns: 5_000_000_000, origin: 960, rate: 48_000 };
        for f in [-500i64, 0, 1, 47_999, 1_000_000] {
            assert_eq!(a.song_frame(a.ns_for_song_frame(f)), f);
            assert_eq!(a.song_frame(a.ns_for_song_frame(f) - 1), f - 1);
        }
    }

    #[test]
    fn monitor_flags_jumps_and_epochs() {
        let mut m = AnchorMonitor::default();
        let a = Anchor { epoch: 0, frame: 0, ns: 0, origin: 0, rate: 48_000 };
        assert_eq!(m.update(a, 48), AnchorUpdate::First);
        let b = Anchor { frame: 48_000 + 10, ns: 1_000_000_000, ..a };
        assert_eq!(m.update(b, 48), AnchorUpdate::Ok { residual: 10 });
        let c = Anchor { frame: 96_000 + 10 + 480, ns: 2_000_000_000, ..a };
        assert_eq!(m.update(c, 48), AnchorUpdate::Discontinuity { residual: 480 });
        let d = Anchor { epoch: 1, ..c };
        assert!(matches!(m.update(d, 48), AnchorUpdate::Discontinuity { .. }));
    }
}
