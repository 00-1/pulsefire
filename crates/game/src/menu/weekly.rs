//! WEEKLY (GAME_DESIGN §7): a tour that changes every Monday, with a
//! modifier. It follows from the date alone, so every player slot and every
//! headset has the same one. A page of the TOUR screen, before ENDLESS.

use super::*;
use super::daily::mix;
use crate::profile::{Profile, TOUR_ONE_HAND_PREFIX, WEEKLY_PREFIX};

/// Songs in a week's tour.
const WEEKLY_SONGS: usize = 4;
/// They take turns. Not 1 LIFE, where one miss in four songs would end it;
/// 1 HAND is the page's own switch.
const MODIFIERS: [Modifier; 2] = [Modifier::Mirror, Modifier::Fade];

/// Weeks since 1970 that start on a Monday (day 0 was a Thursday).
pub fn week_of(day: u32) -> u32 {
    day / 7 + (day % 7 + 3) / 7
}

/// The week's songs in unlock order, and its modifier. The setlist is
/// shuffled and dealt out, so every song comes up before one does again.
pub fn weekly(songs: &[SongInfo], week: u32) -> (Vec<usize>, Modifier) {
    let mut deck: Vec<usize> = (0..songs.len()).filter(|&i| !songs[i].tutorial).collect();
    // A setlist that does not divide by four leaves a few out each lap.
    let weeks = (deck.len() / WEEKLY_SONGS).max(1);
    let (lap, turn) = (week / weeks as u32, week as usize % weeks);
    deck.sort_by_key(|&i| (mix(lap ^ (i as u32) << 16), i));
    let mut list: Vec<usize> = deck.into_iter().skip(turn * WEEKLY_SONGS).take(WEEKLY_SONGS).collect();
    list.sort_by_key(|&i| (songs[i].unlock_stars, i));
    (list, MODIFIERS[week as usize % MODIFIERS.len()])
}

/// Weeks whose tour was cleared to its last song without aim assist, on any
/// difficulty, with one hand or two.
fn weeks_cleared(p: &Profile) -> usize {
    let mut weeks: Vec<&str> = p.tours.iter().filter(|t| t.whole()).filter_map(|t| week_in(&t.songs)).collect();
    weeks.sort_unstable();
    weeks.dedup();
    weeks.len()
}

/// The week in the key of a weekly tour's best.
fn week_in(key: &str) -> Option<&str> {
    let key = key.strip_prefix(TOUR_ONE_HAND_PREFIX).unwrap_or(key);
    Some(key.strip_prefix(WEEKLY_PREFIX)?.split_once(':')?.0)
}

impl FrontEnd {
    /// This week, once the date is known.
    pub(super) fn week(&self) -> Option<u32> {
        self.host_day.filter(|&d| d > 0).map(week_of)
    }

    pub(super) fn weekly_page(&self) -> bool {
        self.week().is_some() && self.tour == tour::count(&self.songs)
    }

    /// Pages of the TOUR screen: the tours, WEEKLY and ENDLESS.
    pub(super) fn tour_pages(&self) -> usize {
        tour::count(&self.songs) + usize::from(self.week().is_some()) + 1
    }

    /// A page comes or goes with the date: stay on the one that was open.
    pub(super) fn weekly_dated(&mut self, had: Option<u32>) {
        let at = tour::count(&self.songs);
        match (had.is_some(), self.week().is_some()) {
            (false, true) if self.tour >= at => self.tour = at + 1,
            (true, false) if self.tour > at => self.tour = at,
            _ => {}
        }
        self.dirty |= had != self.week();
    }

    /// What a run of the weekly tour plays with.
    pub(super) fn weekly_modifier(&self) -> Modifier {
        match self.week() {
            Some(w) if !self.one_hand_runs => weekly(&self.songs, w).1,
            _ => Modifier::OneHand,
        }
    }

    /// Title: WEEKLY with the weeks cleared so far, lit until this one is,
    /// then gold with a tick. Nothing until all of its songs are open.
    pub(super) fn weekly_title(&self) -> Option<(String, bool)> {
        let week = self.week()?;
        let (list, _) = weekly(&self.songs, week);
        if !self.tour_open(&list, Difficulty::Easy) {
            return None;
        }
        let now = week.to_string();
        let done = self.profile.tours.iter().any(|t| t.whole() && week_in(&t.songs) == Some(now.as_str()));
        let text = match (done, weeks_cleared(&self.profile)) {
            (true, n) => format!("WEEKLY \u{2713}{n}"),
            (false, 0) => "WEEKLY".into(),
            (false, n) => format!("WEEKLY {n}"),
        };
        Some((text, done))
    }

    /// Open the page from the title.
    pub(super) fn open_weekly(&mut self, cmds: &mut Vec<Command>) {
        if self.week().is_some() {
            self.tour = tour::count(&self.songs);
            self.activate_quiet(Act::Tour, cmds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_no_collisions, Driver};
    use super::*;
    use crate::progress::tests::run;
    use std::collections::BTreeSet;

    /// Monday 14 December 2026.
    const MONDAY: u32 = 20_801;

    fn open(day: u32) -> Driver {
        let mut d = Driver::new();
        d.fe.songs = crate::catalogue::songs();
        for (i, s) in crate::catalogue::songs().iter().enumerate().filter(|(_, s)| !s.tutorial) {
            for diff in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
                progress::record_result(&mut d.fe.profile, &crate::catalogue::songs(), &run(i, diff, Grade::S, 10, false));
            }
            assert!(d.fe.profile.song_stars(s.id) > 0);
        }
        (d.fe.profile.tutorial_done, d.fe.profile.calibrated) = (true, true);
        d.fe.set_guided(true);
        d.fe.set_day(day);
        d.frame(MenuInput::default());
        d
    }

    fn title(d: &Driver) -> Option<(String, ButtonLook)> {
        let l = d.fe.layout();
        l.find(Act::Weekly).map(|i| (l.buttons[i].text.clone(), l.buttons[i].look))
    }

    /// Plays the tour on show to its end, or fails song `fail`.
    fn play(d: &mut Driver, want: Modifier, assist: bool, fail: Option<usize>) {
        d.click(Act::StartTour);
        let list = d.fe.tour_run().expect("started").songs.clone();
        for (k, &song) in list.iter().enumerate() {
            assert_eq!(d.fe.run_modifier(), want, "song {k}");
            let grade = if fail == Some(k) { Grade::F } else { Grade::A };
            let r = RunResult { modifier: want, assist, ..run(song, Difficulty::Normal, grade, 100, false) };
            d.fe.song_finished(r, &mut d.cmds);
            d.frame(MenuInput::default());
            if k + 1 == list.len() || fail == Some(k) {
                break;
            }
            d.click(Act::NextTourSong);
        }
        d.click(Act::EndTour);
        assert!(d.fe.weekly_page());
    }

    #[test]
    fn weeks_start_on_monday_and_deal_every_song_once_a_lap() {
        assert_eq!(week_of(u32::MAX), u32::MAX / 7, "a nonsense date is no crash");
        assert_eq!((week_of(MONDAY - 1) + 1, week_of(MONDAY + 6)), (week_of(MONDAY), week_of(MONDAY)));
        let songs = crate::catalogue::songs();
        let all: BTreeSet<usize> = (0..songs.len()).filter(|&i| !songs[i].tutorial).collect();
        let weeks = (all.len() / WEEKLY_SONGS) as u32;
        let mut seen = BTreeSet::new();
        for lap in 900..930 {
            let mut dealt = BTreeSet::new();
            for w in lap * weeks..(lap + 1) * weeks {
                let (list, m) = weekly(&songs, w);
                assert_eq!(list.len(), WEEKLY_SONGS);
                assert!(list.iter().all(|&i| dealt.insert(i)), "a song twice in a lap");
                assert!(list.is_sorted_by_key(|&i| songs[i].unlock_stars));
                assert_ne!(m, weekly(&songs, w + 1).1, "another modifier each week");
                seen.insert(list);
            }
            assert_eq!(dealt.len(), weeks as usize * WEEKLY_SONGS);
        }
        assert!(seen.len() > 60, "{} different tours in 90 weeks", seen.len());
        // A short setlist gives what there is.
        assert_eq!(weekly(&songs[..3], 7).0.len(), songs[..3].iter().filter(|s| !s.tutorial).count());
    }

    #[test]
    fn a_weekly_tour_is_played_with_its_modifier_and_counts_once() {
        let mut d = open(MONDAY);
        assert_eq!(title(&d), Some(("WEEKLY".into(), ButtonLook::Selected)));
        assert_no_collisions(d.fe.layout(), "title with WEEKLY");
        d.click(Act::Weekly);
        assert!(d.fe.weekly_page());
        assert_no_collisions(d.fe.layout(), "weekly");
        let (list, m) = weekly(&d.fe.songs, week_of(MONDAY));
        assert!(d.fe.layout().labels.iter().any(|l| l.text == modifier_look(m).1));
        d.click(Act::Diff(Difficulty::Normal));
        let after = |d: &mut Driver| {
            d.click(Act::Back);
            let t = title(d).unwrap();
            d.click(Act::Weekly);
            t
        };
        // A fail or aim assist leaves the week open.
        play(&mut d, m, false, Some(2));
        assert_eq!(after(&mut d), ("WEEKLY".into(), ButtonLook::Selected));
        play(&mut d, m, true, None);
        assert_eq!(after(&mut d), ("WEEKLY".into(), ButtonLook::Selected));
        assert!(!d.fe.profile.tour_cleared());
        play(&mut d, m, false, None);
        assert_eq!(d.fe.tour_run().unwrap().songs, list);
        assert_no_collisions(d.fe.layout(), "weekly totals");
        assert!(d.fe.layout().labels.iter().any(|l| l.text.starts_with("4/4  400")));
        assert_eq!(after(&mut d), ("WEEKLY \u{2713}1".into(), ButtonLook::Normal));
        assert!(d.fe.profile.tour_cleared(), "a whole tour like any other");
        // With one hand it has a best of its own, but it is the same week.
        d.click(Act::OneHandRuns);
        assert_no_collisions(d.fe.layout(), "weekly for one hand");
        play(&mut d, Modifier::OneHand, false, None);
        assert_eq!(after(&mut d).0, "WEEKLY \u{2713}1");
        assert_eq!(d.fe.profile.tours.len(), 2);
        // Saved, and next week is another one.
        d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.click(Act::Back);
        d.fe.set_day(MONDAY + 7);
        d.frame(MenuInput::default());
        assert_eq!(title(&d), Some(("WEEKLY 1".into(), ButtonLook::Selected)));
    }

    #[test]
    fn the_page_comes_and_goes_with_the_date() {
        let mut d = open(0);
        assert_eq!(title(&d), None);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        assert!(d.fe.endless_page());
        d.fe.set_day(MONDAY);
        assert!(d.fe.endless_page(), "the page on show stays");
        d.click(Act::PrevTour);
        assert!(d.fe.weekly_page());
        d.click(Act::NextTour);
        assert!(d.fe.endless_page());
        d.fe.set_day(0);
        assert!(d.fe.endless_page());
        d.click(Act::NextTour);
        assert_eq!(d.fe.tour, 0);
    }

    #[test]
    fn locked_songs_keep_the_week_off_the_title_and_out_of_reach() {
        let mut d = Driver::new();
        d.fe.songs = crate::catalogue::songs();
        // A week with a song that a new player has not opened.
        let shut = |d: &Driver, w| weekly(&d.fe.songs, w).0.iter().any(|&s| d.fe.songs[s].unlock_stars > 0);
        let day = (0..20).map(|w| MONDAY + 7 * w).find(|&day| shut(&d, week_of(day))).unwrap();
        d.fe.set_day(day);
        d.frame(MenuInput::default());
        assert_eq!(title(&d), None);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        d.click(Act::PrevTour);
        assert!(d.fe.weekly_page());
        assert_no_collisions(d.fe.layout(), "weekly, locked");
        d.click(Act::StartTour);
        assert!(d.fe.tour_run().is_none() && d.fe.screen() == Screen::Tour);
    }
}
