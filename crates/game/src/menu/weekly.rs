//! WEEKLY (GAME_DESIGN §7): one open tour a week, played with a modifier.
//! Clearing all of its songs that way, on any difficulty and without aim
//! assist, completes the week; weeks completed in a row make a streak.
//! The TOUR screen shows it on that tour's page as one chip: the
//! modifier's icon and name, then a tick and the streak once done.

use super::tour::{tour_key, tours};
use super::*;
use crate::profile::Weekly;

/// Monday-based weeks since 1970 (1970-01-01 was a Thursday), as ISO weeks.
pub fn week_of(day: u32) -> u32 {
    ((u64::from(day) + 3) / 7) as u32
}

/// Modifiers a weekly tour carries. 1 HAND has its own tour bests and
/// button, so it is not drawn.
const WEEKLY_MODIFIERS: [Modifier; 3] = [Modifier::Mirror, Modifier::Fade, Modifier::OneLife];

/// Keeps weekly draws apart from the DAILY draw of the same number.
const WEEKLY_SALT: u32 = 0x5745_454B;

/// The chip on the weekly tour's page, right of the tour's name.
const CHIP: Rect = Rect { x: 0.56, y: 0.375, hw: 0.17, hh: 0.035 };

impl FrontEnd {
    /// Pick this week's tour once a week, from the tours open then. A clock
    /// set back keeps the newer week; a week whose tour left the catalogue
    /// is drawn again without losing its tick or streak.
    pub(super) fn set_week(&mut self, day: u32) {
        let week = week_of(day);
        let old = self.profile.weekly.as_ref();
        if old.is_some_and(|w| w.week > week || (w.week == week && (w.unknown_modifier.is_some() || self.weekly_tour(w).is_some()))) {
            return;
        }
        let all = tours(&self.songs);
        let open: Vec<&Vec<usize>> = all.iter().filter(|l| self.tour_open(l, Difficulty::Easy)).collect();
        if open.is_empty() {
            return;
        }
        let h = daily::mix(week ^ WEEKLY_SALT);
        let list = open[(h % open.len() as u64) as usize];
        let modifier = WEEKLY_MODIFIERS[((h >> 32) % WEEKLY_MODIFIERS.len() as u64) as usize];
        let same = old.filter(|w| w.week == week);
        let last_week = old.filter(|w| w.done && w.week.checked_add(1) == Some(week));
        let streak = same.or(last_week).map_or(0, |w| w.streak);
        let (done, best) = (same.is_some_and(|w| w.done), old.map_or(0, |w| w.best));
        self.profile.tails.retain(|key, _| !key.starts_with("weekly "));
        self.profile.weekly = Some(Weekly { week, songs: tour_key(&self.songs, list, false), modifier, unknown_modifier: None, done, streak, best });
        self.daily_dirty = true;
        self.dirty = true;
    }

    /// The page of the week's tour, if it is in this catalogue.
    fn weekly_tour(&self, w: &Weekly) -> Option<usize> {
        tours(&self.songs).iter().position(|l| tour_key(&self.songs, l, false) == w.songs)
    }

    /// This week's pick and its tour page, while the clock is known.
    pub(super) fn active_weekly(&self) -> Option<(usize, &Weekly)> {
        let w = self.profile.weekly.as_ref().filter(|w| self.host_day.is_some_and(|d| d != 0) && w.unknown_modifier.is_none())?;
        Some((self.weekly_tour(w)?, w))
    }

    /// Title: TOUR is lit while the week is still open.
    pub(super) fn weekly_open(&self) -> bool {
        self.active_weekly().is_some_and(|(_, w)| !w.done)
    }

    /// The page TOUR opens on: the week's tour until it is done.
    pub(super) fn weekly_page(&self) -> Option<usize> {
        self.active_weekly().filter(|(_, w)| !w.done).map(|(i, _)| i)
    }

    /// The modifier the next tour on this page is played with.
    pub(super) fn tour_modifier(&self) -> Modifier {
        if self.one_hand_runs {
            return Modifier::OneHand;
        }
        match self.active_weekly() {
            Some((i, w)) if i == self.tour && self.weekly_armed => w.modifier,
            _ => Modifier::None,
        }
    }

    /// After a tour's last song: a clean clear of the week's tour with its
    /// modifier completes the week. Returns the streak when it did.
    pub(super) fn weekly_tour_finished(&mut self, run: &TourRun) -> Option<u32> {
        let (page, w) = self.active_weekly()?;
        let all_cleared = run.cleared() as usize == run.songs.len();
        if w.done || page != run.tour || run.modifier != w.modifier || !all_cleared || run.flagged || self.estimated_run {
            return None;
        }
        let w = self.profile.weekly.as_mut()?;
        w.done = true;
        w.streak = w.streak.saturating_add(1);
        w.best = w.best.max(w.streak);
        self.daily_dirty = true;
        Some(w.streak)
    }

    /// The chip on the week's tour page: the modifier, lit while armed;
    /// gold with a tick and the streak once the week is done. 1 HAND runs
    /// cannot carry it.
    pub(super) fn weekly_chip(&self, l: &mut Layout<Act>) {
        let Some((_, w)) = self.active_weekly().filter(|(i, _)| *i == self.tour) else { return };
        let (icon, name) = modifier_look(w.modifier);
        let text = if w.done { format!("\u{2713}{}", w.streak) } else { name.to_string() };
        let look = if self.weekly_armed && !self.one_hand_runs { ButtonLook::Selected } else { ButtonLook::Normal };
        l.chip(Act::WeeklyMod, CHIP, icon, text, !self.one_hand_runs, look);
        if w.done {
            l.buttons.last_mut().expect("just pushed").accent = ui::GOLD;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_no_collisions, Driver};
    use super::*;
    use crate::progress::tests::{run, songs};

    /// 9 stars open the one test tour (as `menu::tests::tour_driver`).
    fn driver(day: u32) -> Driver {
        let mut d = Driver::new();
        for diff in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
            progress::record_result(&mut d.fe.profile, &songs(), &run(1, diff, Grade::S, 10, false));
        }
        d.fe.set_day(day);
        d
    }

    /// Play the started tour through results, as the player does, until
    /// it is over.
    fn play_tour(d: &mut Driver, grade: Grade, assist: bool) {
        loop {
            let t = d.fe.tour_run().unwrap();
            let song = t.songs[t.played.len()];
            let r = RunResult { modifier: d.fe.run_modifier(), assist, ..run(song, t.difficulty, grade, 900, false) };
            d.fe.song_finished(r, &mut d.cmds);
            d.frame(MenuInput::default());
            if !d.fe.tour_active() {
                break;
            }
            d.click(Act::NextTourSong);
        }
    }

    #[test]
    fn weeks_start_on_monday() {
        // 2026-12-14 (day 20_801) was a Monday; 2026-12-20 a Sunday.
        assert_eq!(week_of(20_800) + 1, week_of(20_801));
        assert_eq!(week_of(20_801), week_of(20_807));
        assert_eq!(week_of(20_807) + 1, week_of(20_808));
    }

    #[test]
    fn the_week_picks_an_open_tour_with_a_modifier_and_keeps_it_all_week() {
        let mut d = driver(20_801);
        let w = d.fe.profile.weekly.clone().expect("a weekly pick");
        assert!(WEEKLY_MODIFIERS.contains(&w.modifier));
        assert_eq!(d.fe.active_weekly().map(|(i, _)| i), Some(0));
        for day in 20_802..=20_807 {
            d.fe.set_day(day);
            assert_eq!(d.fe.profile.weekly.as_ref(), Some(&w), "day {day}");
        }
        // Over a year the modifier varies.
        let mods: std::collections::BTreeSet<_> = (0..52).map(|k| driver(20_801 + 7 * k).fe.profile.weekly.unwrap().modifier.medal_bit()).collect();
        assert_eq!(mods.len(), WEEKLY_MODIFIERS.len());
        // No open tour, no pick.
        let mut d = Driver::new();
        d.fe.set_day(20_801);
        assert!(d.fe.profile.weekly.is_none());
    }

    #[test]
    fn unlocking_the_first_tour_offers_it_without_a_date_change() {
        for day in [0, 20_801] {
            let mut d = Driver::new();
            d.fe.set_day(day);
            let today = d.fe.profile.daily.as_ref().map(|p| p.song.clone());
            for diff in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
                assert!(!d.fe.weekly_open());
                d.fe.song_finished(run(1, diff, Grade::S, 10, false), &mut d.cmds);
            }
            if day == 0 {
                assert!(d.fe.profile.weekly.is_none(), "wait for a known date");
            } else {
                assert!(today.is_some());
                assert_eq!(d.fe.weekly_page(), Some(0));
            }
            assert_eq!(d.fe.profile.daily.as_ref().map(|p| p.song.clone()), today);
        }
    }

    #[test]
    fn a_clean_modifier_tour_completes_the_week_and_the_streak_carries_on() {
        let mut d = driver(20_801);
        d.click(Act::Tour);
        assert_eq!(d.fe.screen(), Screen::Tour);
        let m = d.fe.profile.weekly.as_ref().unwrap().modifier;
        // The chip is lit on arrival: one press of PLAY starts the weekly.
        let l = d.fe.layout();
        let chip = l.buttons.iter().find(|b| b.act == Act::WeeklyMod).expect("weekly chip");
        assert_eq!(chip.look, ButtonLook::Selected);
        assert_no_collisions(l, "weekly chip");
        d.click(Act::StartTour);
        assert_eq!(d.fe.run_modifier(), m);
        play_tour(&mut d, Grade::B, false);
        let w = d.fe.profile.weekly.as_ref().unwrap();
        assert_eq!((w.done, w.streak, w.best), (true, 1, 1));
        assert!(d.fe.daily_unsaved());
        // Done: the chip turns gold with the streak and TOUR is not lit.
        d.click(Act::EndTour);
        let l = d.fe.layout();
        let chip = l.buttons.iter().find(|b| b.act == Act::WeeklyMod).unwrap();
        assert_eq!((chip.accent, chip.text.as_str()), (ui::GOLD, "\u{2713}1"));
        assert!(!d.fe.weekly_open());
        // Saved and loaded, next week carries the streak; a missed week drops it.
        d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe.set_day(20_808);
        assert_eq!(d.fe.profile.weekly.as_ref().map(|w| (w.done, w.streak)), Some((false, 1)));
        assert!(d.fe.weekly_open());
        d.fe.set_day(20_822);
        assert_eq!(d.fe.profile.weekly.as_ref().map(|w| (w.streak, w.best)), Some((0, 1)));
    }

    #[test]
    fn plain_assisted_failed_or_one_hand_tours_leave_the_week_open() {
        let mut d = driver(20_801);
        d.click(Act::Tour);
        // Turned off: a plain tour.
        d.click(Act::WeeklyMod);
        d.click(Act::StartTour);
        assert_eq!(d.fe.run_modifier(), Modifier::None);
        play_tour(&mut d, Grade::B, false);
        d.click(Act::EndTour);
        d.click(Act::WeeklyMod);
        for (grade, assist) in [(Grade::B, true), (Grade::F, false)] {
            d.click(Act::StartTour);
            play_tour(&mut d, grade, assist);
            d.click(Act::EndTour);
        }
        d.click(Act::OneHandRuns);
        assert!(!d.fe.layout().buttons.iter().find(|b| b.act == Act::WeeklyMod).unwrap().enabled);
        d.click(Act::StartTour);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        play_tour(&mut d, Grade::B, false);
        assert!(!d.fe.profile.weekly.as_ref().unwrap().done);
        assert!(d.fe.weekly_open());
    }

    #[test]
    fn an_unknown_clock_or_a_newer_modifier_hides_the_weekly() {
        let mut d = driver(20_801);
        d.fe.set_day(0);
        assert!(d.fe.active_weekly().is_none());
        let mut d = driver(20_801);
        d.fe.profile = Profile::parse(&d.fe.profile.to_text().replace(&format!(" {} 0 0 0", d.fe.profile.weekly.as_ref().unwrap().modifier.medal_bit()), " 64 0 0 0")).unwrap();
        assert_eq!(d.fe.profile.weekly.as_ref().unwrap().unknown_modifier, Some(64));
        d.fe.set_day(20_802);
        assert!(d.fe.active_weekly().is_none(), "a newer build's week is kept, not replayed");
        d.fe.set_day(20_808);
        assert!(d.fe.active_weekly().is_some(), "the next week is drawn again");
    }
}
