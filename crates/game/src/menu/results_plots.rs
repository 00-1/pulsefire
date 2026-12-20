//! Post-song aim, timing and section accuracy plots.

use super::{results_front::JUDGED_COLOURS, Act, FrontEnd};
use crate::aim::{self, HandAim};
use crate::icon::Icon;
use crate::practice;
use crate::profile::{Key, HAND_COLOURS};
use crate::progress::{self, RunResult};
use crate::ui::{self, Align, Layout, Rect};

/// Centre of the strip of sections.
pub(super) const STRIP_Y: f32 = -0.335;
pub(super) const HIST_EARLY: [f32; 3] = [0.25, 0.75, 1.0];
pub(super) const HIST_LATE: [f32; 3] = [1.0, 0.48, 0.16];
/// Centres of the two aim plots, and their side.
const AIM_X: [f32; 2] = [-0.40, 0.0];
const AIM_Y: f32 = 0.27;
const AIM_M: f32 = 0.34;
/// Column of icons and counts beside the plots.
const COUNTS_X: f32 = 0.32;
const COUNTS_TOP: f32 = 0.43;
/// Between rows, and with all five of them.
const COUNTS_PITCH: [f32; 2] = [0.11, 0.095];
/// What the colours of the first page's bar mean: left edge and columns.
const JUDGED_X: f32 = -0.66;
const JUDGED_DX: [f32; 4] = [0.0, 0.32, 0.56, 0.76];

impl FrontEnd {
    /// The section that went worst, as its practice button names it.
    pub(super) fn weakest_label(&self, r: &RunResult) -> Option<String> {
        r.weakest_section().and_then(|i| self.sections(r.song).into_iter().nth(i).map(|s| s.label))
    }

    /// Second page: where the shots went, when, and what else was counted.
    pub(super) fn results_details(&self, l: &mut Layout<Act>, r: &RunResult) {
        // Left hand left, in the hand colours.
        let (_, left, right) = HAND_COLOURS[self.profile.settings.get(Key::HandColours) as usize];
        for (h, (c, x)) in [left, right].into_iter().zip(AIM_X).enumerate() {
            results_aim(l, &r.aim.hands[h], c, Rect::new(x, AIM_Y, AIM_M, AIM_M));
        }
        let mut rows = Vec::new();
        // Share of the hits that went through the middle.
        let (centred, hits) = r.bullseyes;
        if hits > 0 && !r.assist {
            rows.push((Icon::Target, ui::GOLD, format!("{}%", (centred * 100 + hits / 2) / hits)));
        }
        if r.overdrives > 0 {
            rows.push((Icon::Bolt, ui::GOLD, r.overdrives.to_string()));
        }
        // Mines shot and stray shots, only when there were any.
        let [.., mines, strays] = r.counts;
        for (icon, n, col) in [(Icon::Mine, mines, ui::WARN), (Icon::Stray, strays, ui::DIM)] {
            if n > 0 {
                rows.push((icon, col, n.to_string()));
            }
        }
        // Walls and beams: how many were hit, or a gold tick for none.
        let (passed, all) = r.obstacles;
        if all > 0 {
            let clean = passed == all;
            rows.push((Icon::Wall, if clean { ui::GOLD } else { ui::WARN }, if clean { String::new() } else { (all - passed).to_string() }));
        }
        let pitch = COUNTS_PITCH[usize::from(rows.len() > 4)];
        let mut y = COUNTS_TOP;
        for (icon, colour, text) in rows {
            l.icon(icon, COUNTS_X, y, ui::BODY_PX, colour);
            if text.is_empty() {
                l.icon(Icon::Check, COUNTS_X + 0.12, y, ui::BODY_PX, ui::GOLD);
            } else {
                l.label(text, COUNTS_X + 0.12, y - ui::BODY_PX, ui::BODY_PX, Align::Left, ui::TEXT);
            }
            y -= pitch;
        }
        for (i, name) in ["PERFECT", "GREAT", "GOOD", "MISS"].into_iter().enumerate() {
            let (x, colour) = (JUDGED_X + JUDGED_DX[i], if r.counts[i] > 0 { JUDGED_COLOURS[i] } else { ui::DIM });
            l.label(name, x, 0.072, ui::SMALL_PX, Align::Left, colour);
            l.label(r.counts[i].to_string(), x, 0.012, ui::SMALL_PX, Align::Left, if r.counts[i] > 0 { ui::TEXT } else { ui::DIM });
        }
        results_histogram(l, &r.hist, Rect::new(-0.15, -0.16, 0.94, 0.16));
        if let Some((mean, sd)) = r.timing_ms {
            // Mean and spread; the histogram's E / L ends show the direction.
            l.label(format!("{mean:+.0} MS"), 0.76, -0.10, ui::SMALL_PX, Align::Right, ui::TEXT);
            l.label(format!("\u{b1}{sd:.0}"), 0.76, -0.17, ui::SMALL_PX, Align::Right, ui::DIM);
        }
        self.results_strip(l, r, STRIP_Y);
    }

    /// The song's sections, also how far a failed run came.
    pub(super) fn results_strip(&self, l: &mut Layout<Act>, r: &RunResult, y: f32) {
        results_sections(l, &self.sections(r.song), r, r.weakest_section(), Rect::new(0.0, y, 1.24, 0.04));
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
