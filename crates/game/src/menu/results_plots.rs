//! Post-song aim, timing and section accuracy plots.

use super::{Act, FrontEnd};
use crate::aim::{self, HandAim};
use crate::icon::Icon;
use crate::practice;
use crate::profile::{Key, HAND_COLOURS};
use crate::progress::{self, RunResult};
use crate::ui::{self, Align, Layout, Rect};

/// Centre of the strip of sections.
pub(super) const STRIP_Y: f32 = -0.188;
/// Small enough for "100%" beside the grade.
const BULLSEYE_PX: f32 = 0.0055;
pub(super) const HIST_EARLY: [f32; 3] = [0.25, 0.75, 1.0];
pub(super) const HIST_LATE: [f32; 3] = [1.0, 0.48, 0.16];

impl FrontEnd {
    /// Return the label for the same section we underline for practice.
    pub(super) fn results_plots(&self, l: &mut Layout<Act>, r: &RunResult) -> Option<String> {
        // Left hand above right, in the hand colours, left of the grade.
        let (_, left, right) = HAND_COLOURS[self.profile.settings.get(Key::HandColours) as usize];
        for (h, (c, y)) in [(left, 0.39), (right, 0.195)].into_iter().enumerate() {
            results_aim(l, &r.aim.hands[h], c, Rect::new(-0.695, y, 0.18, 0.18));
        }
        // Share of the hits that went through the middle, under the plots.
        let (centred, hits) = r.bullseyes;
        if hits > 0 && !r.assist {
            l.icon(Icon::Target, -0.785, 0.079, BULLSEYE_PX, ui::GOLD);
            l.label(format!("{}%", (centred * 100 + hits / 2) / hits), -0.724, 0.074, BULLSEYE_PX, Align::Left, ui::TEXT);
        }
        results_histogram(l, &r.hist, Rect::new(-0.49, -0.11, 0.42, 0.09));
        if let Some((mean, sd)) = r.timing_ms {
            // Mean and spread; the histogram's E / L ends show the direction.
            l.label(format!("{mean:+.0} MS \u{b1}{sd:.0}"), 0.76, -0.0965, ui::SMALL_PX, Align::Right, ui::DIM);
        }
        let sections = self.sections(r.song);
        let weak = r.weakest_section();
        results_sections(l, &sections, r, weak, Rect::new(0.0, STRIP_Y, 1.24, 0.028));
        weak.and_then(|i| sections.into_iter().nth(i).map(|s| s.label))
    }
}

/// The song as a strip of sections, wide as they are long, coloured by
/// accuracy; the weakest is underlined, the ones not reached are dark.
fn results_sections(l: &mut Layout<Act>, secs: &[practice::PracticeSection], r: &RunResult, weak: Option<usize>, area: Rect) {
    let bars: u32 = secs.iter().map(|s| s.bars).sum();
    if bars == 0 || secs.len() != r.sections.len() {
        return;
    }
    for (i, (s, a)) in secs.iter().zip(&r.sections).enumerate() {
        let w = 2.0 * area.hw * s.bars as f32 / bars as f32;
        let x = area.x - area.hw + 2.0 * area.hw * (s.start_bar as f32 + s.bars as f32 / 2.0) / bars as f32;
        let (c, alpha) = match a.acc_bp {
            _ if a.judged == 0 => ([0.18, 0.18, 0.22], 1.0),
            9_500.. => (ui::GOLD, 0.9),
            8_000.. => (ui::ACCENT, 0.8),
            _ => (ui::WARN, 0.9),
        };
        l.fill(Rect::new(x, area.y, w - 0.008, 2.0 * area.hh), c, alpha);
        if weak == Some(i) {
            l.fill(Rect::new(x, area.y - area.hh - 0.007, w - 0.008, 0.005), ui::TEXT, 1.0);
        }
    }
}

/// One hand's shots as lit cells over a dim disc the size of the targets'
/// hit volume; the white dot is their mean.
fn results_aim(l: &mut Layout<Act>, aim: &HandAim, colour: [f32; 3], area: Rect) {
    let Some(mean) = aim.mean().filter(|_| aim.shots >= aim::MIN_SHOTS) else { return };
    let max = f32::from(aim.cells.iter().flatten().copied().max().unwrap_or(1));
    let pitch = 2.0 * area.hw / aim::CELLS as f32;
    let at = |off: [f32; 2]| (area.x + off[0] / aim::REACH * area.hw, area.y + off[1] / aim::REACH * area.hh);
    for (row, cells) in aim.cells.iter().enumerate() {
        for (col, &n) in cells.iter().enumerate() {
            let off = [aim::cell_centre(col), aim::cell_centre(row)];
            let disc = off[0].hypot(off[1]) <= 1.1;
            let (c, lit) = match n {
                0 if disc => ([0.16, 0.17, 0.22], 1.0),
                0 => continue,
                // Square root: single shots stay visible beside a full cell.
                _ => {
                    let k = 0.3 + 0.7 * (f32::from(n) / max).sqrt();
                    (colour.map(|v| v * k), k)
                }
            };
            let (x, y) = at(off);
            l.fill(Rect::new(x, y, pitch * 0.86, pitch * 0.86), c, lit);
        }
    }
    let (x, y) = at(mean);
    l.fill(Rect::new(x, y, 0.012, 0.012), [1.0, 1.0, 1.0], 1.0);
}

/// Early/late histogram in `area`: one bar per 10 ms bin, early (cyan) on
/// the left, late (orange) on the right, the centre bin white, a tick at zero
/// and `E` / `L` beside the ends. Bars scale to the fullest bin; empty bins
/// leave a faint stub so the axis reads.
fn results_histogram(l: &mut Layout<Act>, hist: &[u16; progress::HIST_BINS], area: Rect) {
    let max = hist.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return;
    }
    let n = hist.len();
    let mid = n / 2;
    let pitch = 2.0 * area.hw / n as f32;
    let base = area.y - area.hh;
    for (i, &c) in hist.iter().enumerate() {
        let x = area.x - area.hw + pitch * (i as f32 + 0.5);
        let h = (2.0 * area.hh * f32::from(c) / f32::from(max)).max(0.004);
        let colour = match i.cmp(&mid) {
            std::cmp::Ordering::Less => HIST_EARLY,
            std::cmp::Ordering::Equal => ui::TEXT,
            std::cmp::Ordering::Greater => HIST_LATE,
        };
        let lit = if c == 0 { 0.25 } else { 1.0 };
        l.fill(Rect::new(x, base + h * 0.5, pitch * 0.72, h), colour.map(|v| v * lit), lit);
    }
    l.fill(Rect::new(area.x, base - 0.009, 0.005, 0.014), ui::TEXT, 1.0);
    l.fill(Rect::new(area.x, base - 0.002, 2.0 * area.hw, 0.002), ui::DIM, 0.4);
    // Letters beside the axis ends, sitting on the baseline.
    let label_y = base + 7.0 * ui::SMALL_PX;
    l.label("E", area.x - area.hw - 0.01, label_y, ui::SMALL_PX, Align::Right, ui::DIM);
    l.label("L", area.x + area.hw + 0.01, label_y, ui::SMALL_PX, Align::Left, ui::DIM);
}
