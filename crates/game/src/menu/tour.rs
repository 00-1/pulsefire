//! TOUR (GAME_DESIGN §7): a fixed set of about four songs back to back on
//! one difficulty. One failed song ends it. Every song still sets its own
//! record; the tour keeps a best (songs cleared, then total score).

use super::*;
use super::results_news::{goal_line, goal_width};
use crate::profile::{TourBest, BLASTER_TOUR, BLASTER_TOUR_LEAST, TOUR_ONE_HAND_PREFIX, WEEKLY_PREFIX};

/// Where TOUR and ENDLESS name the reward they still open: right-aligned
/// beside the duration, where ENDLESS puts a shell it opened.
pub(super) const GOAL_RIGHT: f32 = 0.76;
pub(super) const GOAL_Y: f32 = -0.083;

/// Songs per tour; a single left-over song joins the tour before it.
const TOUR_SONGS: usize = 4;

/// The tours as song indices: the catalogue without the tutorial, in unlock
/// order, cut into groups of [`TOUR_SONGS`].
pub fn tours(songs: &[SongInfo]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..songs.len()).filter(|&i| !songs[i].tutorial).collect();
    order.sort_by_key(|&i| songs[i].unlock_stars);
    let count = tour_count(order.len());
    (0..count)
        .map(|i| {
            let end = if i + 1 == count { order.len() } else { (i + 1) * TOUR_SONGS };
            order[i * TOUR_SONGS..end].to_vec()
        })
        .collect()
}

// Fold a lone last song into its predecessor. Page navigation needs only
// this count, without sorting or allocating the setlists.
fn tour_count(n: usize) -> usize {
    let merge = n > TOUR_SONGS && n % TOUR_SONGS == 1;
    n.div_ceil(TOUR_SONGS) - usize::from(merge)
}

pub(super) fn count(songs: &[SongInfo]) -> usize {
    tour_count(songs.iter().filter(|s| !s.tutorial).count())
}

/// Use the actual setlist for both display and persistence. A changed
/// line-up starts a fresh best, even at the same page number.
pub(super) fn tour_key(songs: &[SongInfo], list: &[usize], one_hand: bool) -> String {
    let prefix = if one_hand { TOUR_ONE_HAND_PREFIX } else { "" };
    let mut key = String::with_capacity(prefix.len() + list.iter().map(|&i| songs[i].id.len() + 1).sum::<usize>());
    key.push_str(prefix);
    for (pos, &i) in list.iter().enumerate() {
        if pos > 0 {
            key.push(',');
        }
        key.push_str(songs[i].id);
    }
    key
}

/// A tour being played, or just ended (its numbers stay on the tour screen).
#[derive(Clone, Debug, PartialEq)]
pub struct TourRun {
    pub tour: usize,
    pub difficulty: Difficulty,
    /// Every song for the dominant hand alone; its bests are kept apart.
    pub one_hand: bool,
    /// What every song is played with: 1 HAND, or the week's.
    pub modifier: Modifier,
    /// Its bests' key, fixed at the start: a week may end during its tour.
    pub key: String,
    pub songs: Vec<usize>,
    /// Grade and score of each song played so far.
    pub played: Vec<(Grade, u64)>,
    pub new_best: bool,
    /// Finished, failed or quit.
    pub over: bool,
}

impl TourRun {
    pub fn cleared(&self) -> u32 {
        self.played.iter().filter(|p| p.0 != Grade::F).count() as u32
    }
    pub fn score(&self) -> u64 {
        self.played.iter().map(|p| p.1).sum()
    }
}

impl FrontEnd {
    /// The tour in progress or just ended.
    pub fn tour_run(&self) -> Option<&TourRun> {
        self.tour_run.as_ref()
    }

    pub(super) fn tour_active(&self) -> bool {
        self.tour_run.as_ref().is_some_and(|r| !r.over)
    }

    /// `2/4  ` in front of the song title while its tour is played.
    pub(super) fn tour_tag(&self, song: usize) -> String {
        let pos = self.tour_run.as_ref().and_then(|r| Some((r.songs.iter().position(|&s| s == song)?, r.songs.len())));
        pos.map_or(String::new(), |(i, n)| format!("{}/{n}  ", i + 1))
    }

    /// The songs of a page; None for ENDLESS.
    fn page_songs(&self, page: usize) -> Option<Vec<usize>> {
        let all = tours(&self.songs);
        match self.week() {
            Some(w) if page == all.len() => Some(weekly::weekly(&self.songs, w).0),
            _ => all.into_iter().nth(page),
        }
    }

    /// The key of the bests of the page on show.
    fn page_key(&self, list: &[usize]) -> String {
        let hand = if self.one_hand_runs { TOUR_ONE_HAND_PREFIX } else { "" };
        match self.week().filter(|_| self.weekly_page()) {
            Some(w) => format!("{hand}{WEEKLY_PREFIX}{w}:{}", tour_key(&self.songs, list, false)),
            None => tour_key(&self.songs, list, self.one_hand_runs),
        }
    }

    pub(super) fn tour_open(&self, list: &[usize], d: Difficulty) -> bool {
        list.iter().all(|&s| progress::song_unlocked(&self.profile, &self.songs[s]) && progress::difficulty_unlocked(&self.profile, &self.songs[s], d))
    }

    /// Show tour `i`: its first song gives the arena palette and the preview.
    pub(super) fn select_tour(&mut self, i: usize) {
        self.tour = i;
        self.section = 0;
        // The last page is ENDLESS.
        if let Some(list) = self.page_songs(i) {
            self.song = list[0];
            self.browse_expert(|fe| fe.tour_open(&list, Difficulty::Expert));
        } else {
            self.browse_expert(|fe| fe.endless_open_at(Difficulty::Expert));
        }
        self.dirty = true;
    }

    pub(super) fn step_tour(&mut self, dir: usize, cmds: &mut Vec<Command>) {
        self.tour_run = None;
        self.endless = None;
        let n = self.tour_pages();
        self.select_tour((self.tour + dir) % n);
        cmds.push(Command::Preview(self.preview()));
    }

    pub(super) fn start_tour(&mut self, cmds: &mut Vec<Command>) {
        let Some(songs) = self.page_songs(self.tour) else { return };
        if !self.tour_open(&songs, self.difficulty) {
            return;
        }
        let one_hand = self.one_hand_runs;
        let modifier = match (self.weekly_page(), one_hand) {
            (true, _) => self.weekly_modifier(),
            (false, true) => Modifier::OneHand,
            (false, false) => Modifier::None,
        };
        let key = self.page_key(&songs);
        self.tour_run = Some(TourRun { tour: self.tour, difficulty: self.difficulty, one_hand, modifier, key, songs, played: Vec::new(), new_best: false, over: false });
        self.next_tour_song(cmds);
    }

    /// Start the first song not played yet.
    pub(super) fn next_tour_song(&mut self, cmds: &mut Vec<Command>) {
        let Some(run) = self.tour_run.as_ref().filter(|r| !r.over) else { return };
        let Some(&song) = run.songs.get(run.played.len()) else { return };
        let (d, modifier) = (run.difficulty, run.modifier);
        self.song = song;
        self.section = 0;
        self.start(song, d, false, 100, None, cmds);
        self.current_modifier = modifier;
    }

    /// Fold a finished song into the tour. The best is stored after every
    /// song, so leaving the app between songs loses nothing.
    pub(super) fn tour_song_finished(&mut self, r: &RunResult) {
        let Some(run) = self.tour_run.as_mut().filter(|t| !t.over && t.songs.get(t.played.len()) == Some(&r.song)) else { return };
        run.played.push((r.grade, r.score));
        run.over = !r.cleared() || run.played.len() == run.songs.len();
        let best = TourBest { songs: run.key.clone(), difficulty: run.difficulty, cleared: run.cleared(), score: run.score(), assist: r.assist };
        let better = !self.estimated_run && best.cleared > 0 && self.profile.record_tour(best);
        if let Some(run) = &mut self.tour_run {
            run.new_best |= better;
        }
    }

    /// Give up the rest of the tour (or the endless run) and show what it reached.
    pub(super) fn end_tour(&mut self) {
        if let Some(r) = &mut self.tour_run {
            r.over = true;
        }
        if let Some(r) = &mut self.endless {
            r.over = true;
        }
    }

    pub(super) fn tour_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.0);
        let p = &self.profile;
        let Some(list) = &self.page_songs(self.tour) else { return l };
        let key = self.page_key(list);
        let run = self.tour_run.as_ref().filter(|r| r.difficulty == self.difficulty && r.key == key);
        l.label(format!("{} / {}", self.tour + 1, self.tour_pages()), 0.0, 0.47, ui::SMALL_PX, Align::Centre, ui::DIM);
        l.label(format!("* {}", p.total_stars()), 0.76, 0.47, ui::SMALL_PX, Align::Right, ui::GOLD);
        let title = if self.weekly_page() {
            // The week's modifier beside the name.
            let (icon, name) = modifier_look(self.weekly_modifier());
            l.icon(icon, 0.33, 0.375, ui::SMALL_PX, ui::ACCENT);
            l.label(name, 0.41, 0.37, ui::SMALL_PX, Align::Left, ui::ACCENT);
            "WEEKLY".into()
        } else {
            format!("TOUR {}", self.tour + 1)
        };
        l.label(title, 0.0, 0.40, ui::HEAD_PX * 1.1, Align::Centre, [1.0, 1.0, 1.0]);
        for (act, x, arrow) in [(Act::PrevTour, -0.72, "<"), (Act::NextTour, 0.72, ">")] {
            l.button(act, Rect::new(x, 0.13, 0.12, 0.24), arrow, true, ButtonLook::Normal);
        }
        // One row per song: swatch, title, then this run's grade and score,
        // or the song's stars (or the stars it still needs).
        for (i, &s) in list.iter().enumerate() {
            let s = &self.songs[s];
            let y = 0.265 - 0.065 * i as f32;
            let open = progress::song_unlocked(p, s);
            l.fill(Rect::new(-0.58, y - 3.5 * ui::SMALL_PX, 0.04, 0.04), if open { s.accent } else { [0.2, 0.2, 0.25] }, 1.0);
            let played = run.and_then(|r| r.played.get(i));
            let dim = !open || (run.is_some() && played.is_none());
            l.label(s.title.to_uppercase(), -0.53, y, ui::SMALL_PX, Align::Left, if dim { ui::DIM } else { ui::TEXT });
            let (text, col) = match played {
                Some((g, score)) => (format!("{} {score}", g.label()), if *g == Grade::F { ui::WARN } else { ui::GOLD }),
                None if !open => (format!("@{} *", s.unlock_stars.saturating_sub(p.total_stars())), ui::WARN),
                None if run.is_some() => ("-".into(), ui::DIM),
                None => (format!("*{}", p.song_stars(s.id)), ui::GOLD),
            };
            l.label(text, 0.61, y, ui::SMALL_PX, Align::Right, col);
        }
        let sum = match run {
            Some(r) => {
                let best = if r.new_best { "  NEW BEST!" } else { "" };
                format!("{}/{}  {}{best}", r.cleared(), r.songs.len(), r.score())
            }
            None => mmss(list.iter().map(|&s| self.songs[s].secs).sum()),
        };
        l.label(sum, 0.0, -0.07, ui::BODY_PX, Align::Centre, if run.is_some() { ui::GOLD } else { ui::DIM });
        // Until a tour is cleared without aim assist, the tracer it opens;
        // then the blaster a tour on Hard or harder opens, with its bars
        // (its name only: with BLASTER the line reaches the duration).
        let goal = if !p.tour_cleared() {
            Some((Icon::Tour, format!("TRACER {}", TRACER_COLOURS[TRACER_TOUR].0)))
        } else if !progress::blaster_unlocked(p, BLASTER_TOUR) {
            Some((Icon::Bars(BLASTER_TOUR_LEAST as u8 + 1), BLASTERS[BLASTER_TOUR].0.to_string()))
        } else {
            None
        };
        if let Some((icon, what)) = goal.filter(|_| run.is_none()) {
            goal_line(&mut l, "@", icon, &what, GOAL_RIGHT - goal_width("@", &what), GOAL_Y);
        }
        self.tour_header(&mut l, run.is_some(), &key);
        for (i, d) in Difficulty::ALL.into_iter().enumerate() {
            let x = -0.5625 + 0.375 * i as f32;
            let open = self.tour_open(list, d);
            let look = if d == self.difficulty { ButtonLook::Selected } else { ButtonLook::Normal };
            l.chip(Act::Diff(d), Rect::new(x, -0.20, 0.355, 0.09), Icon::Bars(i as u8 + 1), diff_label(d), open, look);
            match p.tour_best(&key, d) {
                Some(b) => {
                    let aa = if b.assist { " AA" } else { "" };
                    let col = if b.cleared as usize == list.len() { ui::GOLD } else { ui::TEXT };
                    l.label(format!("{}/{}{aa}", b.cleared, list.len()), x, -0.257, ui::SMALL_PX, Align::Centre, col);
                    l.label(format!("{}", b.score), x, -0.314, ui::SMALL_PX, Align::Centre, ui::DIM);
                }
                None if d == Difficulty::Expert && !open && self.tour_open(list, Difficulty::Hard) => {
                    l.label("@ HARD", x, -0.257, ui::SMALL_PX, Align::Centre, ui::DIM)
                }
                None => l.label("-", x, -0.257, ui::SMALL_PX, Align::Centre, ui::DIM),
            }
        }
        let can = self.tour_open(list, self.difficulty);
        self.one_hand_button(&mut l);
        l.icon_button(Act::StartTour, Rect::new(0.545, -0.43, 0.47, 0.11), Icon::Play, "PLAY", can, ButtonLook::Primary);
        l.icon_button(Act::Back, Rect::new(-0.62, -0.445, 0.26, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
        l
    }

    /// Results buttons inside a tour: no RETRY (one life), NEXT while songs
    /// are left, else on to the tour's totals.
    pub(super) fn tour_results_buttons(&self, l: &mut Layout<Act>) {
        let last = if self.tour_active() {
            l.icon_button(Act::EndTour, Rect::new(-0.54, RESULTS_BUTTONS_Y, 0.44, 0.1), Icon::Quit, "QUIT", true, ButtonLook::Normal);
            (Act::NextTourSong, Icon::Play, "NEXT")
        } else {
            (Act::EndTour, Icon::Tour, "TOUR")
        };
        if self.replay_ready {
            l.icon_button(Act::WatchReplay, Rect::new(-0.08, RESULTS_BUTTONS_Y, 0.44, 0.1), Icon::Replay, "REPLAY", true, ButtonLook::Normal);
        }
        l.icon_button(last.0, Rect::new(0.46, RESULTS_BUTTONS_Y, 0.60, 0.1), last.1, last.2, true, ButtonLook::Primary);
    }
}
