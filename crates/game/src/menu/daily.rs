//! DAILY (GAME_DESIGN §7): one song and modifier a day. A plain clear on any
//! difficulty completes the day; days completed in a row make a streak.

use super::*;
use crate::profile::Daily;

/// The run counts for `daily`: its song and modifier, cleared at full tempo
/// without No-Fail or aim assist.
fn completes(daily: &Daily, song_id: &str, r: &RunResult) -> bool {
    r.cleared() && !r.flagged() && r.speed_pct == 100 && song_id == daily.song && r.modifier == daily.modifier
}

/// SplitMix64 finaliser: neighbouring days give unrelated picks.
fn mix(day: u32) -> u64 {
    let mut z = u64::from(day).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Start within reach on this song. A B shows some margin for a
/// modifier, but a single miss ends 1 LIFE, so look for an FC there.
fn daily_level(p: &Profile, song: &SongInfo, m: Modifier) -> Difficulty {
    let ready = |r: &crate::profile::Record| !r.flagged() && r.grade >= Grade::B && (m != Modifier::OneLife || r.full_combo);
    if p.records.iter().any(|(id, _)| id == song.id) {
        return Difficulty::ALL.into_iter().rev()
            .find(|&d| progress::difficulty_unlocked(p, song, d) && p.record(song.id, d).is_some_and(ready))
            .unwrap_or(Difficulty::Easy);
    }
    // On an unfamiliar song leave one level of headroom.
    for pair in Difficulty::ALL.windows(2).rev() {
        if p.records.iter().any(|(_, r)| r.difficulty == pair[1] && ready(r)) {
            return pair[0];
        }
    }
    Difficulty::Easy
}

/// Keep plain days. On modifier days draw evenly from medals still
/// missing at the suggested levels, reverting to all once complete.
fn daily_modifier(p: &Profile, song: &SongInfo, draw: usize) -> Modifier {
    let original = Modifier::ALL[draw % Modifier::ALL.len()];
    if original == Modifier::None {
        return original;
    }
    let mut missing = Modifier::MEDALS.into_iter().filter(|&m| p.medals(song.id, daily_level(p, song, m)) & m.medal_bit() == 0);
    let count = missing.clone().count();
    if count == Modifier::MEDALS.len() || count == 0 {
        return original;
    }
    missing.nth((draw / Modifier::ALL.len()) % count).unwrap_or(original)
}

impl FrontEnd {
    /// Host: today as local days since 1970 (0 = unknown clock, no DAILY).
    /// The pick is made once per day from the songs unlocked then, so an
    /// unlock later in the day does not change it.
    pub fn set_day(&mut self, day: u32) {
        self.dirty |= (self.host_day == Some(0)) != (day == 0);
        self.host_day = Some(day);
        // A pick whose song this build does not have is made again.
        let old = self.profile.daily.as_ref().filter(|d| self.songs.iter().any(|s| s.id == d.song));
        // One day back (a flight west) keeps the newer day: no day counts twice.
        if day == 0 || old.is_some_and(|d| d.day == day || d.day == day + 1) {
            return;
        }
        let open: Vec<&SongInfo> = self.songs.iter().filter(|s| !s.tutorial && progress::song_unlocked(&self.profile, s)).collect();
        if open.is_empty() {
            return;
        }
        let h = mix(day);
        let mut i = (h % open.len() as u64) as usize;
        // Never the same song two days running.
        if open.len() > 1 && old.is_some_and(|d| d.song == open[i].id) {
            i = (i + 1) % open.len();
        }
        let modifier = daily_modifier(&self.profile, open[i], (h >> 32) as usize);
        let streak = old.filter(|d| d.done && d.day + 1 == day).map_or(0, |d| d.streak);
        let best = self.profile.daily.as_ref().map_or(0, |d| d.best);
        self.profile.daily = Some(Daily { day, song: open[i].id.to_string(), modifier, done: false, streak, best });
        self.dirty = true;
    }

    // Keep the saved streak intact while the host cannot date a clear.
    fn active_daily(&self) -> Option<&Daily> {
        self.profile.daily.as_ref().filter(|_| self.host_day != Some(0))
    }

    /// Open song select on the day's song with its modifier chosen.
    pub(super) fn open_daily(&mut self, cmds: &mut Vec<Command>) {
        let Some((song, modifier)) = self.active_daily().and_then(|d| Some((self.songs.iter().position(|s| s.id == d.song)?, d.modifier))) else { return };
        self.song = song;
        self.modifier = modifier;
        self.no_fail = false;
        self.speed_pct = 100;
        self.section = 0;
        self.difficulty = daily_level(&self.profile, &self.songs[song], modifier);
        self.go(Screen::SongSelect, cmds);
    }

    /// The streak after a run that completed the day, else None.
    pub(super) fn daily_song_finished(&mut self, r: &RunResult) -> Option<u32> {
        let id = self.songs[r.song].id;
        self.active_daily().filter(|d| !d.done && completes(d, id, r))?;
        let d = self.profile.daily.as_mut()?;
        d.done = true;
        d.streak = d.streak.saturating_add(1);
        d.best = d.best.max(d.streak);
        Some(d.streak)
    }

    /// Title: DAILY beside TOUR, with the streak (gold with a tick once done).
    pub(super) fn daily_title(&self, l: &mut Layout<Act>, row: Rect) {
        let Some(d) = self.active_daily() else {
            l.chip(Act::Tour, row, Icon::Tour, "TOUR", true, ButtonLook::Normal);
            return;
        };
        let [left, right] = title_cells(row);
        l.chip(Act::Tour, left, Icon::Tour, "TOUR", true, ButtonLook::Normal);
        let text = match (d.done, d.streak) {
            (true, n) => format!("DAILY \u{2713}{n}"),
            (false, 0) => "DAILY".into(),
            (false, n) => format!("DAILY X{n}"),
        };
        l.chip(Act::Daily, right, Icon::Daily, text, true, ButtonLook::Normal);
        if d.done {
            l.buttons.last_mut().expect("just pushed").accent = ui::GOLD;
        }
    }

    /// Song select: a mark by the song counter on the day's song. Lit while
    /// the chosen settings would complete the day, gold once it is done.
    pub(super) fn daily_mark(&self, l: &mut Layout<Act>) {
        let Some(d) = self.active_daily().filter(|d| d.song == self.songs[self.song].id) else { return };
        let counts = self.modifier == d.modifier && !self.no_fail && self.speed_pct == 100 && self.section == 0 && !self.profile.settings.flag(Key::Assist);
        let c = match (d.done, counts) {
            (true, _) => ui::GOLD,
            (false, true) => ui::ACCENT,
            (false, false) => ui::DIM,
        };
        l.icon(Icon::Daily, 0.17, 0.475, ui::SMALL_PX, c);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Driver;
    use super::*;

    #[test]
    fn daily_leaves_headroom_on_an_unplayed_song() {
        let mut d = Driver::new();
        let p = &mut d.fe.profile;
        let songs = &d.fe.songs;
        progress::record_result(p, songs, &crate::progress::tests::run(1, Difficulty::Hard, Grade::A, 900, false));
        assert_eq!(daily_level(p, &songs[2], Modifier::Mirror), Difficulty::Normal);
        assert_eq!(daily_level(p, &songs[2], Modifier::OneLife), Difficulty::Easy);
        progress::record_result(p, songs, &crate::progress::tests::run(2, Difficulty::Normal, Grade::F, 100, false));
        assert_eq!(daily_level(p, &songs[2], Modifier::Mirror), Difficulty::Easy);
    }

    #[test]
    fn daily_opens_at_a_proven_level_from_an_old_save() {
        let mut d = Driver::new();
        let id = d.fe.songs[1].id;
        d.fe.profile = Profile::parse(&format!(
            "pulsefire-profile 1\nbest {id} normal 0 900 8000 B 0 0 1 1\nbest {id} hard 0 990 9000 A 0 1 1 1\ndaily 20000 {id} 0 0 3 5\n"
        )).unwrap();
        d.fe.difficulty = Difficulty::Expert;
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        d.click(Act::Daily);
        assert_eq!((d.fe.song, d.fe.difficulty), (1, Difficulty::Normal));
        let p = &mut d.fe.profile;
        let song = &d.fe.songs[1];
        assert_eq!(daily_level(p, song, Modifier::OneLife), Difficulty::Easy);
        p.record_mut(id, Difficulty::Normal).unwrap().full_combo = true;
        assert_eq!(daily_level(p, song, Modifier::OneLife), Difficulty::Normal);
        p.record_mut(id, Difficulty::Normal).unwrap().assist = true;
        assert_eq!(daily_level(p, song, Modifier::Mirror), Difficulty::Easy);
    }

    #[test]
    fn daily_targets_the_last_medal_then_restores_the_full_pool() {
        let mut d = Driver::new();
        let song = &d.fe.songs[1];
        let p = &mut d.fe.profile;
        for m in Modifier::MEDALS {
            if m != Modifier::Fade {
                p.add_medals(song.id, Difficulty::Easy, m.medal_bit());
            }
        }
        p.add_medals(song.id, Difficulty::Hard, Modifier::Fade.medal_bit());
        for (i, m) in Modifier::ALL.into_iter().enumerate() {
            assert_eq!(daily_modifier(p, song, i), if m == Modifier::None { m } else { Modifier::Fade });
        }
        p.add_medals(song.id, Difficulty::Easy, Modifier::Fade.medal_bit());
        for (i, m) in Modifier::ALL.into_iter().enumerate() {
            assert_eq!(daily_modifier(p, song, i), m);
        }
    }

    #[test]
    fn unknown_clock_suspends_a_saved_pick_without_erasing_it() {
        let mut d = Driver::new();
        d.fe.set_day(20000);
        d.frame(MenuInput::default());
        let pick = d.fe.profile.daily.clone().unwrap();
        let song = d.fe.songs.iter().position(|s| s.id == pick.song).unwrap();
        let r = RunResult { modifier: pick.modifier, ..crate::progress::tests::run(song, Difficulty::Easy, Grade::B, 900, false) };
        d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe.set_day(0);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Daily).is_none());
        d.fe.open_daily(&mut Vec::new());
        assert_eq!(d.fe.screen(), Screen::Title);
        assert_eq!(d.fe.daily_song_finished(&r), None);
        d.fe.set_day(20000);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.profile.daily, Some(pick));
        d.click(Act::Daily);
        assert_eq!(d.fe.daily_song_finished(&r), Some(1));
    }
}
