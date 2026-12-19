//! First page of the results: the grade, the numbers and what was won.

use super::{diff_label, grade::Shown, modifier_look, pct, records, speed_label, Act, FrontEnd, GRADE_X, RESULTS_COL_X};
use crate::icon::Icon;
use crate::progress::{self, Progress, RunResult};
use crate::ui::{self, Align, Layout};
use pulsefire_core::modifier::Modifier;

const STAR_OFF: [f32; 3] = [0.18, 0.18, 0.22];
/// Top of the stars' row.
const STARS_Y: f32 = 0.04;
/// Centre of the strip that shows how far a failed run came.
pub(super) const FAIL_STRIP_Y: f32 = -0.30;

impl FrontEnd {
    /// Song, difficulty, flags and tempo, over both pages.
    pub(super) fn results_title(&self, l: &mut Layout<Act>, r: &RunResult) {
        let s = &self.songs[r.song];
        let sp = if r.speed_pct != 100 { format!(" - {}", speed_label(r.speed_pct)) } else { String::new() };
        let flags = match (r.no_fail, r.assist) {
            (true, true) => " - NF AA",
            (true, false) => " - NO-FAIL",
            (false, true) => " - ASSIST",
            (false, false) => "",
        };
        // With a modifier the flags shorten and the tempo is left to the
        // stars' place, so the longest title still fits the panel.
        let (flags, sp) = match modifier_look(r.modifier).1 {
            _ if r.modifier == Modifier::None => (flags.to_string(), sp),
            m => (format!(" - {}{}{m}", if r.no_fail { "NF " } else { "" }, if r.assist { "AA " } else { "" }), String::new()),
        };
        let head = if s.tutorial { s.title.to_uppercase() } else { format!("{}{} - {}{flags}{sp}", self.tour_tag(r.song), s.title.to_uppercase(), diff_label(r.difficulty)) };
        l.label(head, 0.0, 0.57, ui::SMALL_PX, Align::Centre, ui::DIM);
    }

    /// The grade letter itself is drawn animated in `build`.
    pub(super) fn results_front(&self, l: &mut Layout<Act>, r: &RunResult, prog: &Progress, shown: Shown) {
        if shown.landed {
            self.results_stars(l, r, shown);
        }
        let x = RESULTS_COL_X;
        let part = |n: u64| (n as f64 * f64::from(shown.count)) as u64;
        l.label(format!("{}", part(r.score)), x, 0.43, ui::HEAD_PX * 1.3, Align::Left, [1.0, 1.0, 1.0]);
        l.label(pct(part(r.acc_bp.into()) as u32), x, 0.27, ui::HEAD_PX, Align::Left, ui::TEXT);
        // Longest combo: chain links and the number.
        l.icon(Icon::Chain, 0.40, 0.2625, ui::BODY_PX, ui::ACCENT);
        l.label(format!("{}", part(r.max_combo.into())), 0.50, 0.254, ui::BODY_PX, Align::Left, ui::TEXT);
        if shown.landed {
            self.results_badges(l, r, prog);
            if !r.cleared() {
                self.results_strip(l, r, FAIL_STRIP_Y);
            }
        }
        let [pf, gr, gd, ms, ..] = r.counts;
        // One column per judgement: short heading, count under it.
        for (dx, name, n, col) in [(0.0, "PERFECT", pf, ui::GOLD), (0.33, "GREAT", gr, ui::ACCENT), (0.58, "GOOD", gd, ui::TEXT), (0.79, "MISS", ms, ui::WARN)] {
            let live = n > 0;
            l.label(name, x + dx, 0.05, ui::SMALL_PX, Align::Left, if live { col } else { ui::DIM });
            l.label(format!("{}", part(n.into())), x + dx, -0.015, ui::BODY_PX, Align::Left, if live { ui::TEXT } else { ui::DIM });
        }
        if shown.news {
            self.results_news(l, prog);
            self.results_missions(l, r, prog);
        }
    }

    fn results_stars(&self, l: &mut Layout<Act>, r: &RunResult, shown: Shown) {
        if self.estimated_run {
            l.label("PRACTICE", GRADE_X, STARS_Y, ui::SMALL_PX, Align::Centre, ui::WARN);
        } else if r.speed_pct != 100 {
            // Practice earns no stars: show the tempo where they would be.
            l.label(speed_label(r.speed_pct), GRADE_X, STARS_Y, ui::HEAD_PX, Align::Centre, ui::GOLD);
        } else if self.songs[r.song].tutorial {
            // The tutorial earns no stars (GAME_DESIGN §7): none drawn.
        } else if r.cleared() {
            let stars = progress::stars_for(r.grade, r.flagged());
            for i in 0..3u8 {
                // Pops about its middle.
                let size = shown.stars[usize::from(i)].filter(|_| i < stars);
                let px = ui::HEAD_PX * size.unwrap_or(1.0);
                let c = if size.is_some() { ui::GOLD } else { STAR_OFF };
                l.label("*", GRADE_X + 0.12 * (f32::from(i) - 1.0), STARS_Y + 3.5 * (px - ui::HEAD_PX), px, Align::Centre, c);
            }
        } else {
            // Body size: any larger and it runs into the PERFECT column beside
            // it, reading as one line (CI results-failed screenshot).
            l.label("FAILED", GRADE_X, STARS_Y, ui::BODY_PX, Align::Centre, ui::WARN);
        }
    }

    fn results_badges(&self, l: &mut Layout<Act>, r: &RunResult, prog: &Progress) {
        let x = RESULTS_COL_X;
        let mut badges = Vec::new();
        if r.perfect_run {
            badges.push("PERFECT RUN");
        } else if r.full_combo {
            badges.push("FULL COMBO");
        }
        if prog.new_best {
            badges.push("NEW BEST!");
        }
        let badges = badges.join("  ");
        // The boss after the badges: a gold head if it burst, a dim one if
        // it got away, none if the run never decided it.
        if let Some(burst) = r.boss {
            let bx = if badges.is_empty() { x } else { x + crate::font::text_width(&badges) as f32 * ui::SMALL_PX + 0.04 };
            l.icon(Icon::Boss, bx, 0.1415, ui::SMALL_PX, if burst { ui::GOLD } else { ui::DIM });
        }
        l.label(badges, x, 0.135, ui::SMALL_PX, Align::Left, ui::GOLD);
        // Points against the earlier best, at the score's right.
        if let Some(d) = prog.score_diff.filter(|&d| d != 0) {
            // Smaller beside a seven-digit score.
            let px = if r.score < 1_000_000 { ui::SMALL_PX } else { 0.0055 };
            l.label(records::difference(d), 0.76, 0.40, px, Align::Right, if d > 0 { ui::GOLD } else { ui::DIM });
        }
    }
}
