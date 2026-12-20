//! First page of the results: the grade, the numbers and what was won.

use super::{diff_label, grade::Shown, modifier_look, records, speed_label, Act, FrontEnd, Pct, GRADE_X, RESULTS_COL_X};
use crate::icon::Icon;
use crate::progress::{Progress, RunResult};
use crate::ui::{self, Align, Label, Layout, Quad, Rect, ShortText};
use pulsefire_core::modifier::Modifier;

const STAR_OFF: [f32; 3] = [0.18, 0.18, 0.22];
/// Top of the stars' row.
const STARS_Y: f32 = 0.04;
/// Centre of the strip that shows how far a failed run came.
pub(super) const FAIL_STRIP_Y: f32 = -0.30;
/// Columns of Perfect, Great, Good and Miss, from the numbers' left edge.
const JUDGED_DX: [f32; 4] = [0.0, 0.29, 0.54, 0.77];
/// Their colours, here and on the second page.
pub(super) const JUDGED_COLOURS: [[f32; 3]; 4] = [ui::GOLD, ui::ACCENT, ui::TEXT, ui::WARN];
/// The bar of those four: centre, width, height, and the least width of a
/// part that is not empty, so that a single miss shows.
const BAR_Y: f32 = 0.03;
const BAR_W: f32 = 0.96;
const BAR_H: f32 = 0.035;
const BAR_LEAST: f32 = 0.014;

/// The run as one bar, best judgement first, filled as far as `count`
/// (0..=1); what is not counted yet is dark.
fn judged_bar(r: &RunResult, count: f32) -> [Option<(Rect, [f32; 3], f32)>; 5] {
    let judged: [u32; 4] = std::array::from_fn(|i| r.counts[i].into());
    let total: u32 = judged.iter().sum();
    if total == 0 {
        return [None; 5];
    }
    let least = judged.map(|n| if n > 0 { BAR_LEAST } else { 0.0 });
    let spare = BAR_W - least.iter().sum::<f32>();
    let end = BAR_W * count.clamp(0.0, 1.0);
    let part = |from: f32, to: f32, colour, lit| (to - from > 1e-4).then(|| (Rect::new(RESULTS_COL_X + (from + to) / 2.0, BAR_Y, to - from, BAR_H), colour, lit));
    let mut from = 0.0;
    let mut out = [None; 5];
    for i in 0..4 {
        let to = from + least[i] + spare * judged[i] as f32 / total as f32;
        out[i] = part(from, to.min(end), JUDGED_COLOURS[i], 0.9);
        from = to;
    }
    out[4] = part(end, BAR_W, STAR_OFF, 1.0);
    out
}

/// The numbers when `count` (0..=1) of them has been counted.
pub(super) fn numbers(r: &RunResult, count: f32) -> [Label<ShortText>; 7] {
    use std::fmt::Write as _;
    let x = RESULTS_COL_X;
    let part = |n: u64| (n as f64 * f64::from(count)) as u64;
    let label = |text: std::fmt::Arguments, x, y, px, colour| {
        let mut short = ShortText::default();
        let _ = short.write_fmt(text);
        Label { text: short, x, y, px, align: Align::Left, colour, scale: 1.0 }
    };
    // Dim for none at all, also while it counts.
    let judged = |i: usize, dx: f32| label(format_args!("{}", part(r.counts[i].into())), x + dx, -0.01, ui::BODY_PX, if r.counts[i] > 0 { JUDGED_COLOURS[i] } else { ui::DIM });
    [
        label(format_args!("{}", part(r.score)), x, 0.43, ui::HEAD_PX * 1.3, [1.0, 1.0, 1.0]),
        label(format_args!("{}", Pct(part(r.acc_bp.into()) as u32)), x, 0.27, ui::HEAD_PX, ui::TEXT),
        label(format_args!("{}", part(r.max_combo.into())), 0.50, 0.254, ui::BODY_PX, ui::TEXT),
        judged(0, JUDGED_DX[0]),
        judged(1, JUDGED_DX[1]),
        judged(2, JUDGED_DX[2]),
        judged(3, JUDGED_DX[3]),
    ]
}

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

    /// The grade letter itself is drawn animated in `build`. With `counting`
    /// (has the grade landed?) the numbers, the stars and the news are left
    /// out too.
    pub(super) fn results_front(&self, l: &mut Layout<Act>, r: &RunResult, prog: &Progress, counting: Option<bool>) {
        let landed = counting.unwrap_or(true);
        if landed {
            self.results_stars(l, r);
        }
        // Longest combo: chain links and the number.
        l.icon(Icon::Chain, 0.40, 0.2625, ui::BODY_PX, ui::ACCENT);
        if landed {
            self.results_badges(l, r, prog);
            if !r.cleared() {
                self.results_strip(l, r, FAIL_STRIP_Y);
            }
        }
        if counting.is_none() {
            for (rect, colour, lit) in judged_bar(r, 1.0).into_iter().flatten() {
                l.fill(rect, colour, lit);
            }
            for n in numbers(r, 1.0) {
                l.label(n.text.as_ref(), n.x, n.y, n.px, n.align, n.colour);
            }
            for s in self.star_row(r, Shown::ALL).into_iter().flatten() {
                l.label(s.text, s.x, s.y, s.px, s.align, s.colour);
            }
            self.results_news(l, prog);
            self.results_missions(l, r, prog);
        }
    }

    /// What moves on the panel while it counts, without allocating.
    pub(super) fn build_tally(&self, out: &mut Vec<Quad>) {
        let Some((r, _)) = &self.result else { return };
        let shown = self.shown();
        for (rect, colour, lit) in judged_bar(r, shown.count).into_iter().flatten() {
            out.push(ui::fill_quad(&self.pose, rect, colour, lit));
        }
        for n in &numbers(r, shown.count) {
            ui::label_quads(&self.pose, n, out);
        }
        if shown.landed {
            for s in self.star_row(r, shown).iter().flatten() {
                ui::label_quads(&self.pose, s, out);
            }
        }
    }

    /// The three stars, if this run could earn them.
    pub(super) fn star_row(&self, r: &RunResult, shown: Shown) -> [Option<Label<&'static str>>; 3] {
        if self.estimated_run || r.speed_pct != 100 || self.songs[r.song].tutorial || !r.cleared() {
            return [None, None, None];
        }
        let stars = r.stars();
        [0u8, 1, 2].map(|i| {
            // Pops about its middle.
            let size = shown.stars[usize::from(i)].filter(|_| i < stars);
            let px = ui::HEAD_PX * size.unwrap_or(1.0);
            let colour = if size.is_some() { ui::GOLD } else { STAR_OFF };
            let (x, y) = (GRADE_X + 0.12 * (f32::from(i) - 1.0), STARS_Y + 3.5 * (px - ui::HEAD_PX));
            Some(Label { text: "*", x, y, px, align: Align::Centre, colour, scale: 1.0 })
        })
    }

    /// What stands in the stars' place when there are none.
    fn results_stars(&self, l: &mut Layout<Act>, r: &RunResult) {
        if self.estimated_run {
            l.label("PRACTICE", GRADE_X, STARS_Y, ui::SMALL_PX, Align::Centre, ui::WARN);
        } else if r.speed_pct != 100 {
            // Practice earns no stars: show the tempo where they would be.
            l.label(speed_label(r.speed_pct), GRADE_X, STARS_Y, ui::HEAD_PX, Align::Centre, ui::GOLD);
        } else if self.songs[r.song].tutorial {
            // The tutorial earns no stars (GAME_DESIGN §7): none drawn.
        } else if !r.cleared() {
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
        // Further than before is still a fail, and no moment to cheer. Nor is
        // a song that No-Fail played alone.
        if prog.new_best && r.won() {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::tests::run;
    use pulsefire_core::chart::Difficulty;

    #[test]
    fn a_failed_run_is_never_cheered_as_a_best() {
        use crate::menu::{tests::Driver, MenuInput};
        use pulsefire_core::score::Grade;
        for (grade, cheered) in [(Grade::F, false), (Grade::D, true)] {
            let mut d = Driver::new();
            d.fe.song_finished(run(1, Difficulty::Easy, grade, 100, false), &mut Vec::new());
            d.frame(MenuInput::default());
            assert!(d.fe.result().unwrap().1.new_best, "{grade:?}: a first try is kept as the best");
            assert_eq!(d.fe.results_layout().labels.iter().any(|l| l.text.contains("NEW BEST")), cheered, "{grade:?}");
        }
    }

    /// A headset on the table clears any song on No-Fail: nothing to cheer,
    /// nothing to unlock, and the same advice as after a fail.
    #[test]
    fn a_run_that_no_fail_carried_earns_and_cheers_nothing() {
        use crate::menu::{tests::Driver, MenuInput};
        use pulsefire_core::score::Grade;
        // Hits, misses, No-Fail, and whether it counts as the player's.
        for (hits, misses, no_fail, won) in [(0, 139, true, false), (24, 76, true, false), (25, 75, true, true), (0, 0, true, true), (24, 76, false, true)] {
            let mut d = Driver::new();
            let mut r = run(1, Difficulty::Easy, Grade::D, 400, no_fail);
            r.counts = [0, 0, hits, misses, 0, 0];
            d.fe.song_finished(r.clone(), &mut Vec::new());
            // Until the count knows when the stars pop.
            for _ in 0..90 {
                d.frame(MenuInput::default());
            }
            let tag = format!("{hits} of {} hit, No-Fail {no_fail}", hits + misses);
            let stars = u32::from(won);
            assert_eq!((r.won(), u32::from(r.stars()), d.fe.profile.total_stars()), (won, stars, stars), "{tag}");
            assert_eq!(d.fe.star_ages()[0].is_some(), won, "{tag}: fireworks");
            let front = d.fe.results_layout();
            assert_eq!(front.labels.iter().any(|l| l.text.contains("NEW BEST")), won, "{tag}");
            assert_eq!(d.fe.spares(Difficulty::Easy), d.fe.guided && !won, "{tag}: the first song is still to come");
            assert_eq!(d.fe.profile.record("glasswork", Difficulty::Easy).map(|b| b.plays), Some(1), "{tag}: kept as played");
        }
    }

    #[test]
    fn the_bar_shows_every_judgement_and_fills_with_the_count() {
        let mut r = run(1, Difficulty::Normal, pulsefire_core::score::Grade::A, 9_000, false);
        r.counts = [900, 90, 0, 1, 3, 4];
        let width = |p: &Option<(Rect, [f32; 3], f32)>| p.map_or(0.0, |p| 2.0 * p.0.hw);
        for count in [0.0, 0.3, 0.97, 1.0] {
            let bar = judged_bar(&r, count);
            assert!((bar.iter().map(width).sum::<f32>() - BAR_W).abs() < 1e-3, "{count}: no gap, no overlap");
            assert!((bar[..4].iter().map(width).sum::<f32>() - BAR_W * count).abs() < 1e-3, "{count}");
        }
        let full = judged_bar(&r, 1.0);
        assert!(width(&full[0]) > 8.0 * width(&full[1]) && width(&full[3]) >= BAR_LEAST - 1e-4, "one miss is seen");
        assert!(full[2].is_none() && full[4].is_none());
        r.counts = [0; 6];
        assert!(judged_bar(&r, 1.0).iter().all(Option::is_none));
    }
}
