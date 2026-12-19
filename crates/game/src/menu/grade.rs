//! The results as a payoff (GAME_DESIGN §7 Results): the numbers count up,
//! the grade lands on a strong beat of the outro loop, the stars pop after it
//! and the news comes last. Reduce Motion shows everything at once.

use super::{Act, Command, FrontEnd, Key};
use crate::progress;
use crate::ui::Layout;

/// The grade's slam lasts this long and ends on the landing beat.
const GRADE_SLAM_SECS: f64 = 0.25;
/// How long to wait for the outro loop's clock before counting without it
/// (preview still building, or no audio).
pub(super) const GRADE_WAIT_SECS: f64 = 0.6;
/// The shortest count: the grade takes the first strong beat (1 or 3) after it.
pub(super) const COUNT_SECS: f64 = 0.9;
/// Seconds per beat without a clock.
const FREE_BEAT: f64 = 0.5;
/// A star grows from this size to its own in this time.
const STAR_POP: (f32, f64) = (2.0, 0.15);
/// Sounds are sent this much ahead of their picture, for the way to the ear.
/// A guess until it is measured on a headset.
const SOUND_AHEAD_SECS: f64 = 0.03;

/// A last shot at the song must not skip the count.
pub(super) const SKIP_AFTER_SECS: f64 = 0.5;
/// Frames this far apart: the headset was off or the game was stalled.
const GAP_SECS: f64 = 0.25;
/// Seconds per beat of any music we play. Anything else is a broken clock.
const BEAT_SECS: std::ops::RangeInclusive<f64> = 0.2..=2.0;

/// One sound of the results, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tally {
    /// The numbers are still counting; quarter beats left until the grade.
    Tick(u8),
    Grade,
    /// The first, second or third star (0..3).
    Star(u8),
    /// New stars, medals and unlocks appear.
    News,
}

/// How much of the results is on the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shown {
    /// Share of the numbers, 0..=1.
    pub count: f32,
    pub landed: bool,
    /// Sizes of the earned stars, None before they pop.
    pub stars: [Option<f32>; 3],
    pub news: bool,
}

impl Shown {
    pub const ALL: Shown = Shown { count: 1.0, landed: true, stars: [Some(1.0); 3], news: true };
}

#[derive(Clone, Copy, Debug)]
enum Landing {
    Waiting(f64),
    Locked { from: f64, land: f64, spb: f64 },
    /// Skipped, or seen before.
    Done,
}

pub(super) struct Animation {
    landing: Landing,
    /// When the count could first be seen.
    opened: f64,
    beat: Option<(f64, f64)>,
    stars: u8,
    /// A failed run counts and lands in silence: its fail sound has played.
    cues: bool,
    /// Quarter beats left at the last tick.
    quarters: u8,
    /// Landing, stars and news already sounded.
    sounded: u8,
    /// Landing time and seconds per beat for the fireworks: they burn on
    /// when the count is skipped.
    sky: Option<(f64, f64)>,
    /// The panel while it counts, and whether the grade has landed on it.
    /// Everything that changes by the frame is left out (`build_tally`), so
    /// it is made again only when the grade lands.
    panel: Option<(bool, Layout<Act>)>,
}

impl Default for Animation {
    fn default() -> Self {
        Self { landing: Landing::Done, opened: 0.0, beat: None, stars: 0, cues: false, quarters: 0, sounded: 0, sky: None, panel: None }
    }
}

impl FrontEnd {
    /// Host, every frame before `update`: the menu music's beat position
    /// (quarter notes from the song start, 4/4, at display time) and the
    /// seconds per beat, or None while no preview or outro loop is audible.
    pub fn set_music_beat(&mut self, beat: Option<(f64, f64)>) {
        self.grade.beat = beat.filter(|(b, spb)| b.is_finite() && BEAT_SECS.contains(spb));
    }

    /// Results grade size factor now: None while it waits for its beat,
    /// then 2.2 easing to 1.0 over the slam, with a small kick on each
    /// later beat of the outro loop. Reduce Motion shows the final size immediately.
    pub fn grade_scale(&self) -> Option<f32> {
        if self.profile.settings.flag(Key::ReduceMotion) {
            return Some(1.0);
        }
        self.grade.scale(self.t)
    }

    /// Everything on the results has landed.
    pub fn results_settled(&self) -> bool {
        self.profile.settings.flag(Key::ReduceMotion) || self.grade.shown(self.t) == Shown::ALL
    }

    /// Seconds since each earned star popped, negative while it is to come.
    /// None without one, when the count was skipped before its beat was known
    /// and with Reduce Motion.
    pub fn star_ages(&self) -> [Option<f64>; 3] {
        let g = &self.grade;
        match g.sky {
            Some((land, spb)) if self.screen == super::Screen::Results && !self.profile.settings.flag(Key::ReduceMotion) => {
                [0, 1, 2].map(|i| (i < g.stars).then(|| self.t - Animation::step(land, spb, i)))
            }
            _ => [None; 3],
        }
    }

    /// Start over for the result just stored.
    pub(super) fn start_tally(&mut self) {
        let Some((r, _)) = &self.result else { return };
        let tutorial = self.songs[r.song].tutorial;
        let scored = !tutorial && r.speed_pct == 100 && !self.estimated_run;
        let stars = if scored && r.cleared() { progress::stars_for(r.grade, r.flagged()) } else { 0 };
        self.grade = Animation { landing: Landing::Waiting(self.t), opened: self.t, beat: None, stars, cues: r.cleared(), quarters: u8::MAX, sounded: 0, sky: None, panel: None };
        self.set_tally_panel(true);
    }

    /// Host, every frame the player is away (system menu, headset off): an
    /// unfinished count starts over when they are back to see it.
    pub fn hold_results(&mut self) {
        if !self.results_settled() {
            self.grade.restart(self.t);
        }
    }

    /// A pull past the buttons may show the rest.
    pub(super) fn can_skip_tally(&self) -> bool {
        !self.results_settled() && self.t - self.grade.opened >= SKIP_AFTER_SECS
    }

    /// `dt`: seconds since the last frame.
    pub(super) fn run_tally(&mut self, dt: f64, cmds: &mut Vec<Command>) {
        // As of the last frame: nothing that came due in a gap was seen.
        if dt > GAP_SECS && self.grade.shown(self.t - dt) != Shown::ALL {
            self.grade.restart(self.t);
        }
        if self.profile.settings.flag(Key::ReduceMotion) {
            return self.finish_tally(cmds);
        }
        self.grade.schedule(self.t);
        self.grade.sound(self.t, cmds);
    }

    /// Show the rest at once, with the grade's and the news' sounds if they
    /// have not played.
    pub(super) fn finish_tally(&mut self, cmds: &mut Vec<Command>) {
        let g = &mut self.grade;
        if matches!(g.landing, Landing::Done) {
            return;
        }
        g.landing = Landing::Done;
        if g.cues {
            if g.sounded == 0 {
                cmds.push(Command::Tally(Tally::Grade));
            }
            if g.sounded <= g.stars + 1 {
                cmds.push(Command::Tally(Tally::News));
            }
        }
    }

    /// Leaving the panel: nothing sounds later, and it is complete on return.
    pub(super) fn drop_tally(&mut self) {
        (self.grade.landing, self.grade.sky) = (Landing::Done, None);
    }

    /// Keeps the counting panel up to date; `stale`: what it shows changed.
    pub(super) fn set_tally_panel(&mut self, stale: bool) {
        if self.results_settled() {
            return;
        }
        let landed = self.grade.shown(self.t).landed;
        if stale || self.grade.panel.as_ref().is_none_or(|p| p.0 != landed) {
            self.grade.panel = Some((landed, self.results_layout_at(Some(landed))));
        }
    }

    /// The panel to draw in place of the complete one.
    pub(super) fn tally_panel(&self) -> Option<&Layout<Act>> {
        self.grade.panel.as_ref().filter(|_| self.screen == super::Screen::Results && !self.results_settled()).map(|p| &p.1)
    }

    pub(super) fn shown(&self) -> Shown {
        if self.results_settled() { Shown::ALL } else { self.grade.shown(self.t) }
    }
}

impl Animation {
    fn restart(&mut self, now: f64) {
        self.landing = Landing::Waiting(now);
        (self.opened, self.quarters, self.sounded, self.sky) = (now, u8::MAX, 0, None);
    }

    fn scale(&self, now: f64) -> Option<f32> {
        let land = match self.landing {
            Landing::Waiting(_) => return None,
            Landing::Locked { land, .. } => land,
            Landing::Done => f64::NEG_INFINITY,
        };
        let k = 1.0 - (land - now) / GRADE_SLAM_SECS;
        if k < 0.0 {
            return None;
        }
        let k = k.min(1.0) as f32;
        let ease = 1.0 - (1.0 - k) * (1.0 - k);
        let kick = match self.beat {
            Some((b, _)) if now > land => (1.0 - b.rem_euclid(1.0) / 0.2).max(0.0) as f32 * 0.06,
            _ => 0.0,
        };
        Some(2.2 - 1.2 * ease + kick)
    }

    /// When star `i` pops; the news takes the place after the last one.
    fn step(land: f64, spb: f64, i: u8) -> f64 {
        land + f64::from(i + 1) * spb / 2.0
    }

    fn shown(&self, now: f64) -> Shown {
        let (from, land, spb) = match self.landing {
            Landing::Waiting(_) => return Shown { count: 0.0, landed: false, stars: [None; 3], news: false },
            Landing::Done => return Shown::ALL,
            Landing::Locked { from, land, spb } => (from, land, spb),
        };
        let news = Self::step(land, spb, self.stars);
        if now >= news {
            return Shown::ALL;
        }
        let star = |i: u8| {
            let age = now - Self::step(land, spb, i);
            (i < self.stars && age >= 0.0).then(|| STAR_POP.0 - (STAR_POP.0 - 1.0) * (age / STAR_POP.1).min(1.0) as f32)
        };
        Shown {
            count: ((now - from) / (land - GRADE_SLAM_SECS - from)).clamp(0.0, 1.0) as f32,
            landed: now >= land,
            stars: [star(0), star(1), star(2)],
            news: false,
        }
    }

    /// Locks the landing to the outro loop's next strong beat that leaves
    /// time to count, once its clock is known (or off the beat after
    /// `GRADE_WAIT_SECS`). Locked once, so clock jitter cannot move it.
    fn schedule(&mut self, now: f64) {
        let Landing::Waiting(start) = self.landing else {
            return;
        };
        let (land, spb) = match self.beat {
            Some((b, spb)) => {
                let soonest = b + COUNT_SECS / spb;
                (now + ((soonest / 2.0).ceil() * 2.0 - b) * spb, spb)
            }
            None if now - start >= GRADE_WAIT_SECS => (now + COUNT_SECS, FREE_BEAT),
            None => return,
        };
        self.landing = Landing::Locked { from: now, land, spb };
        self.sky = Some((land, spb));
    }

    fn sound(&mut self, now: f64, cmds: &mut Vec<Command>) {
        let Landing::Locked { land, spb, .. } = self.landing else { return };
        if !self.cues {
            return;
        }
        let now = now + SOUND_AHEAD_SECS;
        if now < land {
            // Ticks on the quarter beats, quiet while the grade slams in.
            let left = ((land - now) / (spb / 4.0)) as u8;
            if left < self.quarters {
                if self.quarters != u8::MAX && now < land - GRADE_SLAM_SECS {
                    cmds.push(Command::Tally(Tally::Tick(left)));
                }
                self.quarters = left;
            }
            return;
        }
        while self.sounded <= self.stars + 1 {
            let at = if self.sounded == 0 { land } else { Self::step(land, spb, self.sounded - 1) };
            if now < at {
                return;
            }
            cmds.push(Command::Tally(match self.sounded {
                0 => Tally::Grade,
                n if n <= self.stars => Tally::Star(n - 1),
                _ => Tally::News,
            }));
            self.sounded += 1;
        }
    }
}
