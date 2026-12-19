//! The chart's three missions on song select and on results.

use super::{ui, Act, Align, FrontEnd, Icon, Layout, Progress, MEDAL_OFF, MISSIONS_ROW_Y, RESULTS_MISSIONS_Y};
use crate::missions::{counts, goals};
use crate::profile::Key;
use crate::progress::RunResult;

/// Distance between the missions, and from an icon to its number.
const PITCH: f32 = 0.46;
const GAP: f32 = 0.02;

/// One mission of a row, for the widest text of the three.
struct Cell {
    icon: Icon,
    text: String,
    colours: [[f32; 3]; 2],
    tick: bool,
}

fn row(l: &mut Layout<Act>, y: f32, cells: [Cell; 3]) {
    let side = crate::icon::SIZE as f32 * ui::SMALL_PX;
    for (i, c) in cells.into_iter().enumerate() {
        let text = crate::font::text_width(&c.text) as f32 * ui::SMALL_PX;
        let width = side + GAP + text + if c.tick { GAP + side } else { 0.0 };
        let x = PITCH * (i as f32 - 1.0) - width / 2.0;
        l.icon(c.icon, x, y + side / 2.0, ui::SMALL_PX, c.colours[0]);
        l.label(c.text, x + side + GAP, y + 3.5 * ui::SMALL_PX, ui::SMALL_PX, Align::Left, c.colours[1]);
        if c.tick {
            l.icon(Icon::Check, x + side + GAP + text + GAP, y + side / 2.0, ui::SMALL_PX, ui::GOLD);
        }
    }
}

impl FrontEnd {
    /// Under the practice chips: gold once done. Left out where a run cannot
    /// earn them.
    pub(super) fn select_missions(&self, l: &mut Layout<Act>, unlocked: bool) {
        let s = &self.songs[self.song];
        if !unlocked || s.tutorial || self.section != 0 || self.speed_pct != 100 || self.no_fail || self.profile.settings.flag(Key::Assist) {
            return;
        }
        let Some(st) = self.chart_stats(self.song).map(|a| a[self.difficulty as usize]) else { return };
        let done = self.profile.missions(s.id, self.difficulty);
        let mut i = 0;
        row(l, MISSIONS_ROW_Y, goals(s.id, &st).map(|g| {
            let on = done >> i & 1 == 1;
            i += 1;
            Cell { icon: g.icon(), text: g.number().to_string(), colours: if on { [ui::GOLD; 2] } else { [MEDAL_OFF, ui::DIM] }, tick: false }
        }));
    }

    /// The run's number over the one to reach, and a tick on a mission done
    /// for the first time.
    pub(super) fn results_missions(&self, l: &mut Layout<Act>, r: &RunResult, prog: &Progress) {
        let s = &self.songs[r.song];
        if s.tutorial || self.estimated_run || !counts(r) {
            return;
        }
        let Some(st) = self.stats_for(r.song, r.modifier).map(|a| a[r.difficulty as usize]) else { return };
        let done = self.profile.missions(s.id, r.difficulty);
        let mut i = 0;
        row(l, RESULTS_MISSIONS_Y, goals(s.id, &st).map(|g| {
            let (on, new) = (done >> i & 1 == 1, prog.missions >> i & 1 == 1);
            i += 1;
            let text = if on { g.number().to_string() } else { format!("{}/{}", g.reached(r), g.number()) };
            Cell { icon: g.icon(), text, colours: if on { [ui::GOLD; 2] } else { [MEDAL_OFF, ui::DIM] }, tick: new }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::{assert_no_collisions, Driver};
    use crate::menu::MenuInput;
    use crate::profile::{ARENA_MISSIONS, SHELL_MISSIONS};
    use crate::progress::{tests::run, ChartStats};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::score::Grade;

    fn has(l: &Layout<Act>, icon: Icon, text: &str, colour: [f32; 3]) -> bool {
        l.icons.iter().any(|m| m.icon == icon && m.colour == colour) && l.labels.iter().any(|x| x.text == text && x.colour == colour)
    }

    #[test]
    fn missions_show_on_the_card_tick_on_results_and_open_an_arena() {
        let mut d = Driver::new();
        let stats = [ChartStats { notes: 200, hits: 200, mines: 0, nps: 2.0, level: 3 }; 4];
        d.fe.set_chart_stats(1, stats, stats);
        (d.fe.song, d.fe.difficulty) = (1, Difficulty::Normal);
        assert!(d.fe.select_layout().labels.iter().any(|x| x.text == "150" && x.colour == ui::DIM));
        // One short of the next arena.
        for i in 0..ARENA_MISSIONS[0].1 - 1 {
            d.fe.profile.add_missions(&format!("x{i}"), Difficulty::Easy, 1);
        }
        let r = RunResult { max_combo: 120, counts: [149, 20, 0, 1, 0, 2], ..run(1, Difficulty::Normal, Grade::B, 1_000, false) };
        d.fe.song_finished(r.clone(), &mut Vec::new());
        d.frame(MenuInput::default());
        let prog = &d.fe.result().unwrap().1;
        assert_eq!((prog.missions, prog.arenas_unlocked.as_slice()), (0b001, &[ARENA_MISSIONS[0].0][..]));
        let l = d.fe.layout();
        assert_no_collisions(l, "missions on results");
        assert!(has(l, Icon::Chain, "100", ui::GOLD) && has(l, Icon::Check, "100", ui::GOLD));
        for text in ["149/150", "2/0"] {
            assert!(l.labels.iter().any(|x| x.text == text && x.colour == ui::DIM));
        }
        // Again: still gold, no tick and no second arena.
        d.fe.song_finished(r, &mut Vec::new());
        let prog = &d.fe.result().unwrap().1;
        assert_eq!((prog.missions, prog.arenas_unlocked.len()), (0, 0));
        let l = d.fe.select_layout();
        assert!(has(&l, Icon::Chain, "100", ui::GOLD));
        assert_no_collisions(&l, "missions on the card");
        // A run that could not earn them does not show them.
        for set in [(|fe: &mut FrontEnd| fe.no_fail = true) as fn(&mut FrontEnd), |fe: &mut FrontEnd| fe.speed_pct = 90, |fe: &mut FrontEnd| fe.section = 1] {
            let before = (d.fe.no_fail, d.fe.speed_pct, d.fe.section);
            set(&mut d.fe);
            assert!(!d.fe.select_layout().labels.iter().any(|x| x.text == "150"));
            (d.fe.no_fail, d.fe.speed_pct, d.fe.section) = before;
        }
        assert!(crate::progress::arena_unlocked(&d.fe.profile, ARENA_MISSIONS[0].0));
        assert!(!crate::progress::arena_unlocked(&d.fe.profile, ARENA_MISSIONS[1].0));
    }

    #[test]
    fn missions_open_something_every_24_and_the_last_one_takes_them_all() {
        let mut steps: Vec<u32> = ARENA_MISSIONS.iter().chain(&SHELL_MISSIONS).map(|m| m.1).collect();
        steps.sort_unstable();
        assert_eq!(steps, [24, 48, 72, 96, 120, 144]);
        let charts = pulsefire_audio::song::CATALOGUE.iter().filter(|s| !s.tutorial).count() * 4;
        assert_eq!(steps[5] as usize, charts * crate::missions::PER_CHART, "every mission of every chart");

        let mut d = Driver::new();
        let stats = [ChartStats { notes: 200, hits: 200, mines: 0, nps: 2.0, level: 3 }; 4];
        d.fe.set_chart_stats(1, stats, stats);
        for i in 0..SHELL_MISSIONS[0].1 - 1 {
            d.fe.profile.add_missions(&format!("x{i}"), Difficulty::Easy, 1);
        }
        let shell = SHELL_MISSIONS[0].0;
        assert!(!crate::progress::shell_unlocked(&d.fe.profile, shell));
        d.fe.song_finished(RunResult { max_combo: 120, counts: [149, 20, 0, 1, 0, 2], ..run(1, Difficulty::Normal, Grade::B, 1_000, false) }, &mut Vec::new());
        d.frame(MenuInput::default());
        let prog = &d.fe.result().unwrap().1;
        assert_eq!((prog.shells_unlocked.contains(&shell), prog.arenas_unlocked.len()), (true, 0));
        assert!(crate::progress::shell_unlocked(&d.fe.profile, shell));
        assert!(d.fe.layout().labels.iter().any(|l| l.text.contains("+ SHELL ORBIT")));
        assert_no_collisions(d.fe.layout(), "a shell on results");
    }
}
