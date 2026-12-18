//! Where a run's shots landed against their targets, per hand: the aim
//! counterpart of the early/late histogram (GAME_DESIGN §7 Results).

use pulsefire_core::chart::Hand;

/// Cells per side of a plot.
pub const CELLS: usize = 9;
/// Plot half-width, in target hit radii: near misses show outside the disc.
pub const REACH: f32 = 1.5;
/// Fewer shots than this draw no plot.
pub const MIN_SHOTS: u32 = 8;

/// Shots of one hand, offsets in target hit radii (x right, y up).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandAim {
    /// Rows from the bottom, columns from the left.
    pub cells: [[u16; CELLS]; CELLS],
    pub shots: u32,
    sum: [f32; 2],
}

impl HandAim {
    /// Mean offset from the target centre, in hit radii.
    pub fn mean(&self) -> Option<[f32; 2]> {
        let n = self.shots as f32;
        (self.shots > 0).then(|| [self.sum[0] / n, self.sum[1] / n])
    }
}

/// Offset of a cell's centre from the plot's centre, in hit radii.
pub fn cell_centre(i: usize) -> f32 {
    (i as f32 + 0.5) / CELLS as f32 * 2.0 * REACH - REACH
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimPlot {
    /// Left, right.
    pub hands: [HandAim; 2],
}

impl AimPlot {
    /// Count a shot that passed `off` hit radii from its target's centre.
    /// Shots beyond the plot were not aimed at that target: ignored.
    pub fn add(&mut self, hand: Hand, off: [f32; 2]) {
        let cell = |v: f32| ((v + REACH) / (2.0 * REACH) * CELLS as f32).floor();
        let (x, y) = (cell(off[0]), cell(off[1]));
        let inside = 0.0..CELLS as f32;
        if !inside.contains(&x) || !inside.contains(&y) {
            return;
        }
        let h = &mut self.hands[hand as usize];
        let c = &mut h.cells[y as usize][x as usize];
        *c = c.saturating_add(1);
        h.shots += 1;
        h.sum[0] += off[0];
        h.sum[1] += off[1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shots_are_counted_per_hand_in_their_cell() {
        let mut p = AimPlot::default();
        p.add(Hand::Left, [0.0, 0.0]);
        p.add(Hand::Left, [1.0, -0.5]);
        p.add(Hand::Right, [-1.49, 1.49]);
        for far in [[1.6, 0.0], [0.0, -1.6], [f32::NAN, 0.0]] {
            p.add(Hand::Right, far);
        }
        assert_eq!((p.hands[0].shots, p.hands[1].shots), (2, 1));
        assert_eq!(p.hands[0].mean(), Some([0.5, -0.25]));
        assert_eq!(p.hands[0].cells[4][4], 1);
        assert_eq!(p.hands[0].cells[3][7], 1);
        assert_eq!(p.hands[1].cells[8][0], 1);
        assert!(cell_centre(4).abs() < 1e-6);
        assert_eq!(AimPlot::default().hands[0].mean(), None);
    }
}
