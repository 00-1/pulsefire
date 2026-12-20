//! ENDLESS (GAME_DESIGN §7): drops of the unlocked songs back to back with
//! the life bar carried over, harder every few drops, until it is empty. It
//! is the last page of the TOUR screen. Sets no song records; the best per
//! starting difficulty (drops cleared, then score) is kept like a tour's.

use super::*;
use super::results_news::{goal_line, goal_width};
use crate::profile::{TourBest, ENDLESS_KEY, ENDLESS_ONE_HAND_KEY, SHELL_ENDLESS_RUNS};
use pulsefire_core::score::ScoreState;

/// Drops on one step of the ramp: each difficulty up to Expert. After a step
/// of plain Expert, FADE on every second drop and a shrinking life bar.
pub const STEP: u32 = 3;
/// Life the bar loses for good with each drop after that, and what it keeps
/// (an Expert miss costs 10).
const CAP_STEP: u32 = 12;
const CAP_MIN: u32 = 10;

/// One drop of an endless run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub song: usize,
    pub difficulty: Difficulty,
    pub modifier: Modifier,
    /// Most life the bar holds.
    pub life: u32,
}

/// Difficulty, modifier and fullest life bar of drop `n` (from 0) of a run started on `start`.
pub fn ramp(start: Difficulty, n: u32) -> (Difficulty, Modifier, u32) {
    let expert = Difficulty::Expert as u32;
    let d = Difficulty::ALL[(start as u32 + n / STEP).min(expert) as usize];
    // Drops past the first step of Expert, from 1.
    let past = (n + 1).saturating_sub((expert - start as u32 + 1) * STEP);
    let m = if past % 2 == 1 { Modifier::Fade } else { Modifier::None };
    (d, m, 100u32.saturating_sub(past.saturating_mul(CAP_STEP)).max(CAP_MIN))
}

/// Song of drop `n`: the pool in a new shuffled order each lap, never the
/// same song twice running (unless it is the only one).
fn song_at(pool: &[usize], seed: u64, n: u32) -> usize {
    let len = pool.len() as u32;
    let lap = |k: u32| -> Vec<usize> {
        let mut order = pool.to_vec();
        for i in (1..order.len()).rev() {
            let r = mix(seed ^ (u64::from(k) << 32) ^ i as u64);
            order.swap(i, (r % (i as u64 + 1)) as usize);
        }
        order
    };
    let mut order = lap(0);
    for k in 1..=n / len {
        let last = order[order.len() - 1];
        order = lap(k);
        if order[0] == last {
            // Rotating keeps the last song of the lap different from it too.
            order.rotate_left(1);
        }
    }
    order[(n % len) as usize]
}

/// splitmix64.
fn mix(x: u64) -> u64 {
    let mut z = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// An endless run being played, or just ended (its numbers stay on the page).
#[derive(Clone, Debug, PartialEq)]
pub struct EndlessRun {
    /// Difficulty of the first drop.
    pub start: Difficulty,
    /// Every drop for the dominant hand alone; its bests are kept apart.
    pub one_hand: bool,
    /// Drops cleared.
    pub cleared: u32,
    pub score: u64,
    pub max_combo: u32,
    pub new_best: bool,
    /// It opened a shell (DIAMOND, CROWN): the deepest one its drops reach
    /// ([`EndlessRun::shell`]).
    pub new_shell: bool,
    /// Failed or quit.
    pub over: bool,
    pool: Vec<usize>,
    seed: u64,
    /// Hits already added to the lifetime totals.
    hits: u32,
}

impl EndlessRun {
    /// The deepest ENDLESS shell this run's drops reach, if any.
    pub fn shell(&self) -> Option<usize> {
        SHELL_ENDLESS_RUNS.iter().rev().find(|s| self.cleared >= s.1).map(|s| s.0)
    }

    /// The drop being played.
    pub fn stage(&self) -> Stage {
        let (difficulty, modifier, life) = ramp(self.start, self.cleared);
        // A run has one modifier at a time: 1 HAND stays instead of FADE.
        let modifier = if self.one_hand { Modifier::OneHand } else { modifier };
        Stage { song: song_at(&self.pool, self.seed, self.cleared), difficulty, modifier, life }
    }
}

pub(super) fn endless_key(one_hand: bool) -> &'static str {
    if one_hand { ENDLESS_ONE_HAND_KEY } else { ENDLESS_KEY }
}

impl FrontEnd {
    /// The endless run in progress or just ended.
    pub fn endless_run(&self) -> Option<&EndlessRun> {
        self.endless.as_ref()
    }

    /// The run in progress is an endless one.
    pub fn endless_active(&self) -> bool {
        self.endless.as_ref().is_some_and(|r| !r.over)
    }

    /// A tour or an endless run: no second tries, and QUIT shows its totals.
    pub(super) fn one_try(&self) -> bool {
        self.tour_active() || self.endless_active()
    }

    pub(super) fn endless_page(&self) -> bool {
        self.tour == tour::count(&self.songs)
    }

    /// Songs a run draws from: every unlocked one with a drop.
    fn endless_pool(&self) -> Vec<usize> {
        let open = |i: &usize| progress::song_unlocked(&self.profile, &self.songs[*i]) && self.drops(*i).next().is_some();
        (0..self.songs.len()).filter(open).collect()
    }

    /// Section numbers of song `i`'s drops.
    fn drops(&self, i: usize) -> impl Iterator<Item = u8> {
        self.sections(i).into_iter().enumerate().filter(|(_, s)| s.label.starts_with("DROP")).map(|(k, _)| k as u8)
    }

    /// Starting on Expert takes one song with Expert open. The ramp itself
    /// reaches Expert on any song.
    fn endless_open(&self, pool: &[usize], d: Difficulty) -> bool {
        pool.iter().any(|&s| progress::difficulty_unlocked(&self.profile, &self.songs[s], d))
    }

    pub(super) fn endless_open_at(&self, d: Difficulty) -> bool {
        self.endless_open(&self.endless_pool(), d)
    }

    pub(super) fn start_endless(&mut self, cmds: &mut Vec<Command>) {
        let pool = self.endless_pool();
        if !self.endless_open(&pool, self.difficulty) {
            return;
        }
        // When the button was pressed is as good as dice.
        let seed = mix(self.t.to_bits());
        self.endless = Some(EndlessRun { start: self.difficulty, one_hand: self.one_hand_runs, cleared: 0, score: 0, max_combo: 0, new_best: false, new_shell: false, over: false, pool, seed, hits: 0 });
        self.endless_stage(cmds);
    }

    fn endless_stage(&mut self, cmds: &mut Vec<Command>) {
        let Some(run) = &self.endless else { return };
        let stage = run.stage();
        let n = run.cleared;
        // Shuffle changes a song's slot each lap. Start each song on a
        // seeded drop and advance once per visit, regardless of its slot.
        let lap = n as usize / run.pool.len();
        let start = mix(run.seed ^ stage.song as u64);
        let drops: Vec<u8> = self.drops(stage.song).collect();
        let first = (start % drops.len() as u64) as usize;
        let section = drops[(first + lap) % drops.len()];
        self.song = stage.song;
        self.section = 0;
        self.start(stage.song, stage.difficulty, false, 100, Some(section), cmds);
        self.current_modifier = stage.modifier;
        // Only the first drop may re-face the arena (AUTO RECENTRE).
        self.start_retry = n > 0;
    }

    /// Fold the score so far into the run, its best and the lifetime totals.
    fn endless_tally(&mut self, score: &ScoreState) {
        let assist = self.profile.settings.flag(Key::Assist);
        let Some(run) = self.endless.as_mut().filter(|r| !r.over) else { return };
        run.score = score.score;
        run.max_combo = score.max_combo;
        let hits = score.perfect + score.great + score.good;
        self.profile.career.add(u64::from(hits.saturating_sub(run.hits)), if assist || self.estimated_run { 0 } else { run.max_combo });
        run.hits = hits;
        let best = TourBest { songs: endless_key(run.one_hand).into(), difficulty: run.start, cleared: run.cleared, score: run.score, assist };
        if run.cleared > 0 && !self.estimated_run {
            let open = |p: &Profile| SHELL_ENDLESS_RUNS.iter().filter(|s| progress::shell_unlocked(p, s.0)).count();
            let had = open(&self.profile);
            run.new_best |= self.profile.record_tour(best);
            run.new_shell |= open(&self.profile) > had;
        }
    }

    /// Host: the drop is over with life left. Keeps the best (leaving the app
    /// later loses nothing) and starts the next drop.
    pub fn endless_cleared(&mut self, score: &ScoreState, cmds: &mut Vec<Command>) {
        if !self.endless_active() {
            return;
        }
        if let Some(r) = &mut self.endless {
            r.cleared += 1;
        }
        self.endless_tally(score);
        cmds.push(Command::SaveProfile);
        self.endless_stage(cmds);
    }

    /// Host: paused in mid-drop. QUIT from here, or never coming back, keeps
    /// the points so far, as an empty life bar does.
    pub fn endless_paused(&mut self, score: &ScoreState, cmds: &mut Vec<Command>) {
        if self.endless_active() {
            self.endless_tally(score);
            cmds.push(Command::SaveProfile);
        }
    }

    /// Host: the life bar is empty. Shows what the run reached.
    pub fn endless_failed(&mut self, score: &ScoreState, cmds: &mut Vec<Command>) {
        if !self.endless_active() {
            return;
        }
        self.endless_tally(score);
        self.end_tour();
        cmds.push(Command::SaveProfile);
        self.go(Screen::Tour, cmds);
    }

    /// `4  ` (the drop) in front of the song title on the pause panel.
    pub(super) fn endless_tag(&self) -> String {
        self.endless.as_ref().filter(|r| !r.over).map_or(String::new(), |r| format!("{}  ", r.cleared + 1))
    }

    /// 1 HAND for the runs of every page of the TOUR screen.
    pub(super) fn one_hand_button(&self, l: &mut Layout<Act>) {
        let (icon, name) = modifier_look(Modifier::OneHand);
        let look = if self.one_hand_runs { ButtonLook::Selected } else { ButtonLook::Normal };
        l.icon_button(Act::OneHandRuns, Rect::new(-0.16, -0.445, 0.36, 0.08), icon, name, true, look);
    }

    pub(super) fn endless_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.0);
        let p = &self.profile;
        let pages = tour::count(&self.songs) + 1;
        let pool = self.endless_pool();
        let run = self.endless.as_ref().filter(|r| (r.start, r.one_hand) == (self.difficulty, self.one_hand_runs));
        l.label(format!("{pages} / {pages}"), 0.0, 0.47, ui::SMALL_PX, Align::Centre, ui::DIM);
        l.label(format!("* {}", p.total_stars()), 0.76, 0.47, ui::SMALL_PX, Align::Right, ui::GOLD);
        l.label("ENDLESS", 0.0, 0.40, ui::HEAD_PX * 1.1, Align::Centre, [1.0, 1.0, 1.0]);
        for (act, x, arrow) in [(Act::PrevTour, -0.72, "<"), (Act::NextTour, 0.72, ">")] {
            l.button(act, Rect::new(x, 0.13, 0.12, 0.24), arrow, pages > 1, ButtonLook::Normal);
        }
        // One swatch per song: lit once it is in the mix.
        let songs: Vec<usize> = (0..self.songs.len()).filter(|&i| !self.songs[i].tutorial).collect();
        let pitch = (1.1 / songs.len().max(1) as f32).min(0.1);
        for (k, i) in songs.iter().enumerate() {
            let x = pitch * (k as f32 - (songs.len() as f32 - 1.0) / 2.0);
            let open = pool.contains(i);
            l.fill(Rect::new(x, 0.235, pitch * 0.7, 0.04), if open { self.songs[*i].accent } else { [0.2, 0.2, 0.25] }, 1.0);
        }
        match run {
            Some(r) => {
                l.label(r.cleared.to_string(), 0.0, 0.19, ui::TITLE_PX, Align::Centre, ui::GOLD);
                let best = if r.new_best { "  NEW BEST!" } else { "" };
                l.label(format!("{}{best}", r.score), 0.0, 0.006, ui::BODY_PX, Align::Centre, ui::GOLD);
                l.icon(Icon::Chain, -0.08, -0.0765, ui::SMALL_PX, ui::DIM);
                l.label(r.max_combo.to_string(), 0.0, -0.083, ui::SMALL_PX, Align::Left, ui::DIM);
                if let Some(shell) = r.shell().filter(|_| r.new_shell) {
                    l.label(format!("+ SHELL {}", SHELLS[shell].0), tour::GOAL_RIGHT, tour::GOAL_Y, ui::SMALL_PX, Align::Right, ui::GOLD);
                }
            }
            None => {
                l.icon(Icon::Endless, -4.5 * 0.022, 0.15, 0.022, ui::ACCENT);
                // The next shell a run deep enough opens, and its drops.
                if let Some(&(i, drops)) = SHELL_ENDLESS_RUNS.iter().find(|s| !progress::shell_unlocked(p, s.0)) {
                    let (head, what) = (format!("@{drops}"), format!("SHELL {}", SHELLS[i].0));
                    goal_line(&mut l, &head, Icon::Endless, &what, tour::GOAL_RIGHT - goal_width(&head, &what), tour::GOAL_Y);
                }
            }
        }
        self.tour_header(&mut l, run.is_some(), endless_key(self.one_hand_runs));
        for (i, d) in Difficulty::ALL.into_iter().enumerate() {
            let x = -0.5625 + 0.375 * i as f32;
            let open = self.endless_open(&pool, d);
            let look = if d == self.difficulty { ButtonLook::Selected } else { ButtonLook::Normal };
            l.chip(Act::Diff(d), Rect::new(x, -0.20, 0.355, 0.09), Icon::Bars(i as u8 + 1), diff_label(d), open, look);
            match p.tour_best(endless_key(self.one_hand_runs), d) {
                Some(b) => {
                    let aa = if b.assist { " AA" } else { "" };
                    l.label(format!("{}{aa}", b.cleared), x, -0.257, ui::SMALL_PX, Align::Centre, ui::GOLD);
                    l.label(b.score.to_string(), x, -0.314, ui::SMALL_PX, Align::Centre, ui::DIM);
                }
                None if d == Difficulty::Expert && !open => l.label("@ HARD", x, -0.257, ui::SMALL_PX, Align::Centre, ui::DIM),
                None => l.label("-", x, -0.257, ui::SMALL_PX, Align::Centre, ui::DIM),
            }
        }
        let can = self.endless_open(&pool, self.difficulty);
        self.one_hand_button(&mut l);
        l.icon_button(Act::StartTour, Rect::new(0.545, -0.43, 0.47, 0.11), Icon::Play, "PLAY", can, ButtonLook::Primary);
        l.icon_button(Act::Back, Rect::new(-0.62, -0.445, 0.26, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ramp_climbs_to_expert_then_fades_and_shrinks_the_life_bar() {
        let easy: Vec<_> = (0..24).map(|n| ramp(Difficulty::Easy, n)).collect();
        assert_eq!(easy[0], (Difficulty::Easy, Modifier::None, 100));
        assert_eq!((easy[2].0, easy[3].0), (Difficulty::Easy, Difficulty::Normal));
        assert!(easy[9..12].iter().all(|s| *s == (Difficulty::Expert, Modifier::None, 100)));
        assert_eq!(easy[12], (Difficulty::Expert, Modifier::Fade, 88));
        assert_eq!(easy[13], (Difficulty::Expert, Modifier::None, 76));
        assert!(easy[11..].windows(2).all(|w| w[1].2 < w[0].2 || w[1].2 == CAP_MIN));
        assert_eq!(easy[23].2, CAP_MIN);
        assert_eq!(ramp(Difficulty::Expert, 3), (Difficulty::Expert, Modifier::Fade, 88));
        assert_eq!(ramp(Difficulty::Easy, u32::MAX - 1).2, CAP_MIN);
    }

    #[test]
    fn songs_come_in_shuffled_laps_without_a_repeat_in_a_row() {
        for seed in 0..40 {
            for len in 2..7usize {
                let pool: Vec<usize> = (10..10 + len).collect();
                let s: Vec<usize> = (0..len as u32 * 6).map(|n| song_at(&pool, seed, n)).collect();
                assert!(s.windows(2).all(|w| w[0] != w[1]), "seed {seed}: {s:?}");
                for lap in s.chunks(len) {
                    let mut lap = lap.to_vec();
                    lap.sort_unstable();
                    assert_eq!(lap, pool, "every song once a lap");
                }
            }
        }
        assert_eq!(song_at(&[7], 1, 5), 7);
        let orders: std::collections::HashSet<Vec<usize>> = (0..20).map(|seed| (0..6).map(|n| song_at(&[1, 2, 3, 4, 5, 6], seed, n)).collect()).collect();
        assert!(orders.len() > 10, "runs differ");
    }
}
