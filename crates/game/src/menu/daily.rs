//! DAILY (GAME_DESIGN §7): one song and modifier a day. A plain clear on any
//! difficulty completes the day; days completed in a row make a streak.

use super::*;
use crate::profile::{Daily, Record};

/// 2026-12-13, before any build with DAILY was released.
const FIRST_DAY: u32 = 20_800;

/// A headset whose clock was reset reports a date from years ago. Call it
/// unknown (0): DAILY waits for the real date and the streak stays.
pub fn plausible_day(day: u32) -> u32 {
    if day < FIRST_DAY { 0 } else { day }
}

/// SplitMix64 finaliser: neighbouring days give unrelated picks.
pub(super) fn mix(day: u32) -> u64 {
    let mut z = u64::from(day).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Start within reach on this song. A B shows some margin for a
/// modifier, but a single miss ends 1 LIFE, so look for an FC there.
/// An S (with the same conditions) shows the level is mastered: the
/// next one up is offered once it has nothing left to give, so a player
/// who only plays DAILY still climbs. A fail it has not beaten since
/// steps the offer back down one level, so the streak is not lost twice.
fn daily_level(p: &Profile, song: &SongInfo, m: Modifier) -> Difficulty {
    let ready = |r: &Record| proven(r, m);
    let mastered = |r: &Record| ready(r) && r.grade >= Grade::S;
    if p.records.iter().any(|(id, _)| id == song.id) {
        // Highest missing medal first. With no medal to chase, give
        // a proven chart with stars left another turn before a maxed one.
        let mut highest = None;
        let mut stars = None;
        for d in Difficulty::ALL.into_iter().rev() {
            let Some(r) = p.record(song.id, d).filter(|r| ready(r)) else { continue };
            if !progress::difficulty_unlocked(p, song, d) {
                continue;
            }
            if m != Modifier::None && p.medals(song.id, d) & m.medal_bit() == 0 {
                return d;
            }
            highest.get_or_insert((d, mastered(r)));
            if r.stars < 3 {
                stars.get_or_insert(d);
            }
        }
        if let Some(d) = stars {
            return d;
        }
        // Every proven chart is maxed: step up from a mastered top onto
        // the next level of this song unless it was failed there.
        return match highest {
            Some((d, true)) => step_up(p, song, d).unwrap_or(d),
            Some((d, false)) => d,
            // Only fails here: one level below the lowest, no higher than
            // a fresh song would start.
            None => {
                let failed = Difficulty::ALL.into_iter().position(|d| p.record(song.id, d).is_some_and(open_fail)).unwrap_or(0);
                fresh_level(p, song, m).min(Difficulty::ALL[failed.saturating_sub(1)])
            }
        };
    }
    fresh_level(p, song, m)
}

/// Shown at the level on these terms: no aim assist or No-Fail, a B or
/// better, and an FC for 1 LIFE.
fn proven(r: &Record, m: Modifier) -> bool {
    !r.flagged() && r.grade >= Grade::B && (m != Modifier::OneLife || r.full_combo)
}

/// A plain fail that is still the chart's best: never cleared since.
fn open_fail(r: &Record) -> bool {
    !r.flagged() && r.grade == Grade::F
}

/// On an unfamiliar song leave one level of headroom below a level only
/// cleared, none below a level mastered. A level is mastered while its
/// S charts outnumber its open fails, so one stuck chart does not hold
/// every new song back, but a fail beside a lone S does.
fn fresh_level(p: &Profile, song: &SongInfo, m: Modifier) -> Difficulty {
    for (i, d) in Difficulty::ALL.into_iter().enumerate().rev() {
        let mut at_d = p.records.iter().map(|(_, r)| r).filter(|r| r.difficulty == d);
        let masteries = at_d.clone().filter(|r| proven(r, m) && r.grade >= Grade::S).count();
        let fails = at_d.clone().filter(|r| open_fail(r)).count();
        if masteries > fails && progress::difficulty_unlocked(p, song, d) {
            return d;
        }
        if i > 0 && at_d.any(|r| proven(r, m)) {
            return Difficulty::ALL[i - 1];
        }
    }
    Difficulty::Easy
}

/// The level above `d` on this song, if it is open and not failed there.
/// A clear below B (or an assisted one) is still a clear: offer it again
/// rather than parking DAILY on the maxed level for good. Any F, even
/// under No-Fail, keeps the offer down until that chart is cleared.
fn step_up(p: &Profile, song: &SongInfo, d: Difficulty) -> Option<Difficulty> {
    let i = Difficulty::ALL.iter().position(|&x| x == d)?;
    let up = *Difficulty::ALL.get(i + 1)?;
    (progress::difficulty_unlocked(p, song, up) && p.record(song.id, up).is_none_or(|r| r.grade != Grade::F)).then_some(up)
}

fn missing_medals<'a>(p: &'a Profile, song: &'a SongInfo) -> impl Iterator<Item = Modifier> + Clone + 'a {
    Modifier::MEDALS.into_iter().filter(move |&m| p.medals(song.id, daily_level(p, song, m)) & m.medal_bit() == 0)
}

/// Keep plain days. On modifier days draw evenly from medals still
/// missing at the suggested levels, reverting to all once complete.
fn daily_modifier(p: &Profile, song: &SongInfo, draw: usize) -> Modifier {
    let original = Modifier::ALL[draw % Modifier::ALL.len()];
    if original == Modifier::None {
        return original;
    }
    let mut missing = missing_medals(p, song);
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
        // The title reports every frame. The catalogue is fixed for this
        // FrontEnd and switching slots creates a fresh one.
        if self.host_day == Some(day) && self.profile.daily.is_some() {
            return;
        }
        self.dirty |= (self.host_day == Some(0)) != (day == 0);
        self.host_day = Some(day);
        if day == 0 {
            return;
        }
        self.set_week(day);
        let old = self.profile.daily.as_ref();
        let eligible = |s: &SongInfo| !s.tutorial && progress::song_unlocked(&self.profile, s);
        // A flight west keeps the newer day. Replace an unavailable song
        // without letting the same date count twice or losing yesterday's clear.
        let same = old.filter(|d| matches!(d.day.checked_sub(day), Some(0 | 1)));
        if same.is_some_and(|d| d.unknown_modifier.is_some() || self.songs.iter().any(|s| s.id == d.song && eligible(s))) {
            return;
        }
        let day = same.map_or(day, |d| d.day);
        let mut open: Vec<_> = self.songs.iter().filter(|s| eligible(s)).collect();
        if open.is_empty() {
            return;
        }
        let h = mix(day);
        // Count offers, even across skipped dates. A legacy save starts
        // with its current song. New unlocks join the pool immediately.
        let drawn = &mut self.profile.drawn;
        drawn.retain(|id| open.iter().any(|s| s.id == id));
        if let Some(last) = old.filter(|d| open.iter().any(|s| s.id == d.song)) {
            drawn.insert(last.song.clone());
        }
        if open.iter().all(|s| drawn.contains(s.id)) {
            drawn.clear();
            // Even across rotations, avoid back-to-back repeats.
            if let Some(last) = old.filter(|d| open.iter().any(|s| s.id != d.song)) {
                open.retain(|s| last.song != s.id);
            }
        } else {
            open.retain(|s| !drawn.contains(s.id));
        }
        // A retired offer must not regain its extension fields when the
        // same song joins a later rotation in this session.
        self.profile.tails.retain(|key, _| key.strip_prefix("drawn ").is_none_or(|id| drawn.contains(id)));
        // Save unfinished songs for modifier days when the rotation allows.
        let draw = (h >> 32) as usize;
        let medal_day = Modifier::ALL[draw % Modifier::ALL.len()] != Modifier::None;
        // In 1 HAND even plain dates offer a medal. Keep the underlying
        // draw for players who switch back before completing the day.
        let one_hand = self.profile.settings.flag(Key::OneHand);
        let fits = |s: &&SongInfo| {
            if one_hand {
                let level = daily_level(&self.profile, s, Modifier::OneHand);
                self.profile.medals(s.id, level) & Modifier::OneHand.medal_bit() == 0
            } else {
                missing_medals(&self.profile, s).next().is_some() == medal_day
            }
        };
        if open.iter().any(fits) {
            open.retain(fits);
        }
        let i = (h % open.len() as u64) as usize;
        let modifier = daily_modifier(&self.profile, open[i], draw);
        let done = same.is_some_and(|d| d.done);
        let yesterday = old.filter(|d| d.done && d.day != 0 && d.day == day - 1);
        let streak = same.or(yesterday).map_or(0, |d| d.streak);
        let best = old.map_or(0, |d| d.best);
        // A fresh pick retires the previous row even if a later clock
        // rollback happens to draw the same song and modifier again.
        self.profile.tails.retain(|key, _| !key.starts_with("daily "));
        // Opening an editor resets settings_dirty. Keep the offer pending
        // independently until a profile save (at latest on suspend).
        self.daily_dirty = true;
        self.profile.daily = Some(Daily { day, song: open[i].id.to_string(), modifier, unknown_modifier: None, done, streak, best });
        self.dirty = true;
    }

    // Keep the saved streak intact while the host cannot date a clear.
    fn active_daily(&self) -> Option<&Daily> {
        self.profile.daily.as_ref().filter(|d| self.host_day != Some(0) && d.unknown_modifier.is_none())
    }

    // Adapt the challenge without rerolling the saved pick or its streak.
    fn challenge(&self, d: &Daily) -> Modifier {
        if self.profile.settings.flag(Key::OneHand) { Modifier::OneHand } else { d.modifier }
    }

    /// Open song select on the day's song with its modifier chosen.
    pub(super) fn open_daily(&mut self, cmds: &mut Vec<Command>) {
        let Some((song, modifier)) = self.active_daily().and_then(|d| Some((self.songs.iter().position(|s| s.id == d.song)?, self.challenge(d)))) else { return };
        self.modifier = modifier;
        self.no_fail = false;
        self.speed_pct = 100;
        self.open_chart(song, daily_level(&self.profile, &self.songs[song], modifier), cmds);
    }

    /// The streak after a run that completed the day, else None.
    pub(super) fn daily_song_finished(&mut self, r: &RunResult) -> Option<u32> {
        let id = self.songs[r.song].id;
        let d = self.active_daily()?;
        if d.done || id != d.song || r.modifier != self.challenge(d) || !r.cleared() || r.flagged() || r.speed_pct != 100 {
            return None;
        }
        let d = self.profile.daily.as_mut()?;
        d.done = true;
        d.streak = d.streak.saturating_add(1);
        d.best = d.best.max(d.streak);
        Some(d.streak)
    }

    /// Title: DAILY beside TOUR, with the streak: lit until the day is done,
    /// then gold with a tick.
    pub(super) fn daily_title(&self, l: &mut Layout<Act>, row: Rect) {
        // TOUR is lit while the WEEKLY tour is still to do.
        let tour = if self.weekly_open() { ButtonLook::Selected } else { ButtonLook::Normal };
        let Some(d) = self.active_daily() else {
            l.chip(Act::Tour, row, Icon::Tour, "TOUR", true, tour);
            return;
        };
        let [left, right] = title_cells(row);
        l.chip(Act::Tour, left, Icon::Tour, "TOUR", true, tour);
        let text = match (d.done, d.streak) {
            (true, n) => format!("DAILY \u{2713}{n}"),
            (false, 0) => "DAILY".into(),
            (false, n) => format!("DAILY X{n}"),
        };
        l.chip(Act::Daily, right, Icon::Daily, text, true, if d.done { ButtonLook::Normal } else { ButtonLook::Selected });
        if d.done {
            l.buttons.last_mut().expect("just pushed").accent = ui::GOLD;
        }
    }

    /// Song select: a mark by the song counter on the day's song. Lit while
    /// the chosen settings would complete the day, gold once it is done.
    pub(super) fn daily_mark(&self, l: &mut Layout<Act>) {
        let Some(d) = self.active_daily().filter(|d| d.song == self.songs[self.song].id) else { return };
        let counts = self.modifier == self.challenge(d) && !self.no_fail && self.speed_pct == 100 && self.section == 0 && !self.profile.settings.flag(Key::Assist);
        let c = match (d.done, counts) {
            (true, _) => ui::GOLD,
            (false, true) => ui::ACCENT,
            (false, false) => ui::DIM,
        };
        l.icon(Icon::Daily, 0.21, 0.475, ui::SMALL_PX, c);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Driver;
    use super::*;

    #[test]
    fn daily_chases_stars_after_medals_without_changing_the_offer() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse(concat!(
            "pulsefire-profile 1\ndaily 100 glasswork 2 0 3 5\n",
            "best glasswork normal 0 900 8000 B 0 0 1 1\n",
            "best glasswork hard 0 990 9800 S 0 0 1 3\n",
            "medal glasswork normal 2\n",
        )).unwrap();
        let song = &d.fe.songs[1];
        let p = &mut d.fe.profile;
        assert_eq!(daily_level(p, song, Modifier::Fade), Difficulty::Hard);
        assert_eq!(daily_level(p, song, Modifier::None), Difficulty::Normal);
        p.add_medals(song.id, Difficulty::Hard, 2);
        d.fe.dirty = true;
        d.fe.set_day(100);
        d.frame(MenuInput::default());
        d.click(Act::Daily);
        assert_eq!((d.fe.modifier, d.fe.difficulty), (Modifier::Fade, Difficulty::Normal));
    }

    #[test]
    fn the_title_lights_daily_until_the_day_is_done() {
        let mut d = Driver::new();
        d.fe.set_day(20_000);
        let look = |d: &mut Driver| {
            d.fe.dirty = true;
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            let b = l.buttons.iter().find(|b| b.act == Act::Daily).expect("DAILY on the title");
            (b.look, b.accent)
        };
        assert_eq!(look(&mut d), (ButtonLook::Selected, ui::ACCENT));
        d.fe.profile.daily.as_mut().unwrap().done = true;
        assert_eq!(look(&mut d), (ButtonLook::Normal, ui::GOLD));
    }

    #[test]
    fn one_hand_draw_targets_a_playable_medal_even_on_plain_dates() {
        for day in 100..130 {
            let mut d = Driver::new();
            d.fe.profile = Profile::parse("pulsefire-profile 1\nmedal glasswork easy 8\nmedal ember-relay easy 7\n").unwrap();
            d.fe.profile.settings.set(Key::OneHand, 1);
            d.fe.set_day(day);
            d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
            let pick = d.fe.active_daily().unwrap();
            assert_eq!(pick.song, "ember-relay");
            assert_eq!(d.fe.challenge(pick), Modifier::OneHand);
            let plain = Modifier::ALL[(mix(day) >> 32) as usize % Modifier::ALL.len()] == Modifier::None;
            assert_eq!(pick.modifier == Modifier::None, plain);
            d.fe.set_day(day + 1);
            assert_eq!(d.fe.active_daily().unwrap().song, "glasswork");
        }
    }

    #[test]
    fn one_hand_daily_keeps_the_draw_and_credits_only_one_clear() {
        let mut d = Driver::new();
        d.fe.set_day(20000);
        d.fe.profile.daily.as_mut().unwrap().modifier = Modifier::OneLife;
        d.click(Act::Settings);
        d.click(Act::Toggle(Key::OneHand));
        d.click(Act::Back);
        d.click(Act::Daily);
        d.click(Act::Start);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        let r = RunResult { modifier: Modifier::OneHand, ..crate::progress::tests::run(d.fe.song, Difficulty::Easy, Grade::B, 900, false) };
        let original = RunResult { modifier: Modifier::OneLife, ..r.clone() };
        assert_eq!(d.fe.daily_song_finished(&original), None);
        assert_eq!(d.fe.daily_song_finished(&RunResult { assist: true, ..r.clone() }), None);
        assert_eq!(d.fe.daily_song_finished(&r), Some(1));
        d.fe.profile.settings.set(Key::OneHand, 0);
        assert_eq!(d.fe.active_daily().unwrap().modifier, Modifier::OneLife);
        assert_eq!(d.fe.daily_song_finished(&original), None);
    }

    #[test]
    fn daily_drops_an_expert_waiting_from_the_first_card() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\ntutorial 1\nbest ember-relay hard 0 900 7000 C 0 0 1 1\nbest ember-relay expert 0 900 7000 C 0 0 5 1\n").unwrap();
        d.fe.set_guided(true);
        assert!(d.fe.resume_expert && d.fe.difficulty == Difficulty::Hard, "Glasswork's Expert is locked");
        // A day on a song without a proven level.
        let day = (100..200).find(|&n| {
            d.fe.set_day(n);
            d.fe.active_daily().is_some_and(|o| o.song == "glasswork")
        });
        assert!(day.is_some());
        d.frame(MenuInput::default());
        d.click(Act::Daily);
        assert_eq!(d.fe.difficulty, Difficulty::Easy);
        for act in [Act::NextSong, Act::PrevSong, Act::PrevSong, Act::NextSong] {
            d.click(act);
            assert_eq!(d.fe.difficulty, Difficulty::Easy, "{act:?}");
        }
    }

    #[test]
    fn daily_finds_a_lower_medal_on_a_proven_chart() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse(concat!(
            "pulsefire-profile 1\n",
            "best glasswork normal 0 900 8000 B 0 0 1 1\n",
            "best glasswork hard 0 990 9000 A 0 0 2 1\n",
            "medal glasswork hard 15\nmedal glasswork normal 13\n",
            "medal ember-relay normal 15\n",
            "medal glasswork easy 15\nmedal ember-relay easy 15\n",
        )).unwrap();
        let day = (100..130).find(|&n| Modifier::ALL[(mix(n) >> 32) as usize % Modifier::ALL.len()] != Modifier::None).unwrap();
        d.fe.set_day(day);
        d.frame(MenuInput::default());
        d.click(Act::Daily);
        let song = &d.fe.songs[d.fe.song];
        assert_eq!((song.id, d.fe.modifier, d.fe.difficulty), ("glasswork", Modifier::Fade, Difficulty::Normal));
        let p = &mut d.fe.profile;
        assert_eq!(daily_level(p, song, Modifier::None), Difficulty::Hard);
        assert_eq!(daily_level(p, song, Modifier::OneLife), Difficulty::Easy);
        p.add_medals(song.id, Difficulty::Normal, Modifier::Fade.medal_bit());
        assert_eq!(daily_level(p, song, Modifier::Fade), Difficulty::Hard);
        assert_eq!(missing_medals(p, song).count(), 0);
    }

    #[test]
    fn reserve_the_last_medal_for_a_modifier_day_when_possible() {
        for day in 100..130 {
            let mut d = Driver::new();
            let p = &mut d.fe.profile;
            p.add_medals("glasswork", Difficulty::Easy, 15);
            p.add_medals("ember-relay", Difficulty::Easy, 13); // missing FADE
            d.fe.set_day(day);
            let pick = d.fe.profile.daily.as_ref().unwrap();
            let plain = Modifier::ALL[(mix(day) >> 32) as usize % Modifier::ALL.len()] == Modifier::None;
            let expected = if plain { ("glasswork", Modifier::None) } else { ("ember-relay", Modifier::Fade) };
            assert_eq!((pick.song.as_str(), pick.modifier), expected);
            d.fe.set_day(day + 1);
            assert_ne!(d.fe.profile.daily.as_ref().unwrap().song, expected.0);
        }
    }

    #[test]
    fn a_new_unlock_joins_the_rotation_without_changing_today() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\ndaily 100 glasswork 0 1 4\ndrawn ember-relay\ndrawn retired\n").unwrap();
        d.fe.set_day(100);
        for level in [Difficulty::Easy, Difficulty::Normal] {
            progress::record_result(&mut d.fe.profile, &d.fe.songs, &crate::progress::tests::run(1, level, Grade::A, 900, false));
        }
        d.fe.set_day(100);
        assert_eq!(d.fe.profile.daily.as_ref().unwrap().song, "glasswork");
        d.fe.set_day(101);
        assert_eq!(d.fe.profile.daily.as_ref().unwrap().song, "lantern-drift");
        assert!(!d.fe.profile.drawn.contains("retired"));
    }

    #[test]
    fn daily_deals_every_open_song_before_repeating_across_reloads() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\ndaily 100 glasswork 0 1 4\n").unwrap();
        d.fe.set_day(100);
        for song in &mut d.fe.songs {
            song.unlock_stars = 0;
        }
        let mut last = String::new();
        for round in 0..10 {
            let mut seen = std::collections::BTreeSet::new();
            for i in 0..4 {
                let day = 100 + 3 * (4 * round + i);
                d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
                d.fe.set_day(day);
                let pick = d.fe.profile.daily.as_ref().unwrap();
                assert_ne!(pick.song, last);
                assert!(seen.insert(pick.song.clone()), "repeat on day {day}");
                last.clone_from(&pick.song);
            }
        }
    }

    #[test]
    fn drawn_fields_belong_only_to_their_rotation() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\ndaily 100 glasswork 0 1 4\ndrawn ember-relay old_offer\n").unwrap();
        d.fe.set_day(101);
        assert!(d.fe.profile.drawn.is_empty());
        d.fe.set_day(102);
        assert!(d.fe.profile.drawn.contains("ember-relay"));
        assert!(!d.fe.profile.to_text().contains("old_offer"));
    }

    #[test]
    fn retired_daily_fields_do_not_return_after_clock_rollback() {
        let mut d = Driver::new();
        d.fe.set_day(100);
        let text = d.fe.profile.to_text().lines().find(|l| l.starts_with("daily ")).unwrap().to_owned();
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\n{text} old_goal")).unwrap();
        d.fe.set_day(102);
        assert_eq!(Profile::parse(&d.fe.profile.to_text()).unwrap(), d.fe.profile);
        d.fe.set_day(100);
        assert!(d.fe.profile.to_text().lines().any(|l| l == text));
        assert!(!d.fe.profile.to_text().contains("old_goal"));
    }

    #[test]
    fn future_daily_cannot_be_completed_by_a_plain_clear() {
        let mut d = Driver::new();
        let row = format!("daily 20000 {} 16 0 6 6 future", d.fe.songs[1].id);
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\n{row}")).unwrap();
        d.fe.set_day(20000);
        d.frame(MenuInput::default());
        let plain = crate::progress::tests::run(1, Difficulty::Easy, Grade::B, 900, false);
        assert_eq!(d.fe.daily_song_finished(&plain), None);
        assert!(d.fe.layout().find(Act::Daily).is_none());
        d.fe.open_daily(&mut Vec::new());
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(d.fe.profile.to_text().lines().any(|l| l == row));
    }

    #[test]
    fn future_daily_survives_a_missing_song_and_carries_yesterdays_streak() {
        let mut d = Driver::new();
        let row = "daily 20000 missing 16 1 6 9 future";
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\n{row}")).unwrap();
        for day in [0, 19999, 20000] {
            d.fe.set_day(day);
            assert!(d.fe.profile.to_text().lines().any(|l| l == row));
        }
        d.fe.set_day(20001);
        let pick = d.fe.active_daily().unwrap();
        assert_eq!((pick.day, pick.done, pick.streak, pick.best), (20001, false, 6, 9));
        assert!(!d.fe.profile.to_text().contains("future"));
    }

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
    fn a_mastered_and_maxed_chart_steps_daily_up_one_level() {
        let d = Driver::new();
        let song = &d.fe.songs[1];
        let id = song.id;
        let at = |rows: &str| Profile::parse(&format!("pulsefire-profile 1\n{}", rows.replace("ID", id))).unwrap();
        let s_easy = "best ID easy 0 990 9800 S 0 0 1 3\n";
        assert_eq!(daily_level(&at(s_easy), song, Modifier::None), Difficulty::Normal);
        // Mastery needs an S: an A with every star stays put.
        assert_eq!(daily_level(&at("best ID easy 0 990 9000 A 0 0 1 3\n"), song, Modifier::None), Difficulty::Easy);
        // A chart with stars left still gets its turn first.
        assert_eq!(daily_level(&at(&format!("{s_easy}best ID normal 0 900 8000 B 0 0 1 2\n")), song, Modifier::None), Difficulty::Normal);
        // Never onto a level already tried and failed.
        assert_eq!(daily_level(&at(&format!("{s_easy}best ID normal 0 100 3000 F 0 0 1 0\n")), song, Modifier::None), Difficulty::Easy);
        // Assisted or No-Fail mastery proves nothing.
        assert_eq!(daily_level(&at("best ID easy 0 990 9800 S 0 1 1 3\n"), song, Modifier::None), Difficulty::Easy);
        // A Hard S opens Expert, so DAILY can offer it.
        assert_eq!(daily_level(&at("best ID hard 0 990 9800 S 0 0 1 3\n"), song, Modifier::None), Difficulty::Expert);
        // 1 LIFE needs the FC too, and its medal is chased first.
        let mut p = at(s_easy);
        assert_eq!(daily_level(&p, song, Modifier::OneLife), Difficulty::Easy);
        p.record_mut(id, Difficulty::Easy).unwrap().full_combo = true;
        assert_eq!(daily_level(&p, song, Modifier::OneLife), Difficulty::Easy);
        p.add_medals(id, Difficulty::Easy, Modifier::OneLife.medal_bit());
        assert_eq!(daily_level(&p, song, Modifier::OneLife), Difficulty::Normal);
    }

    #[test]
    fn an_unplayed_song_starts_at_a_level_mastered_elsewhere() {
        let d = Driver::new();
        let (other, song) = (d.fe.songs[1].id, &d.fe.songs[2]);
        let at = |row: &str| Profile::parse(&format!("pulsefire-profile 1\nbest {other} {row}\n")).unwrap();
        for (row, want) in [
            ("easy 0 990 9800 S 0 0 1 3", Difficulty::Easy),
            ("normal 0 990 9000 A 0 0 1 3", Difficulty::Easy),
            ("normal 0 990 9800 S 0 0 1 3", Difficulty::Normal),
            ("normal 0 990 9800 S 0 1 1 3", Difficulty::Easy),
            ("hard 0 990 9800 S+ 1 0 1 3", Difficulty::Hard),
            // Expert stays locked on a song with no Hard clear.
            ("expert 0 990 9800 S 0 0 1 3", Difficulty::Hard),
        ] {
            assert_eq!(daily_level(&at(row), song, Modifier::None), want, "{row}");
        }
        assert_eq!(daily_level(&at("normal 0 990 9800 S 0 0 1 3"), song, Modifier::OneLife), Difficulty::Easy);
        assert_eq!(daily_level(&at("normal 0 990 9800 S 1 0 1 3"), song, Modifier::OneLife), Difficulty::Normal);
    }

    #[test]
    fn a_failed_offer_steps_daily_back_down_one_level() {
        let d = Driver::new();
        let (other, song, third) = (d.fe.songs[1].id, &d.fe.songs[2], &d.fe.songs[3]);
        let at = |rows: &str| Profile::parse(&format!("pulsefire-profile 1\nbest {other} hard 0 990 9800 S 0 0 1 3\n{}", rows.replace("ID", song.id))).unwrap();
        assert_eq!(daily_level(&at(""), song, Modifier::None), Difficulty::Hard);
        // Hard failed on the offered song: one level down, not back to Easy.
        let failed = at("best ID hard 0 100 3000 F 0 0 1 0\n");
        assert_eq!(daily_level(&failed, song, Modifier::None), Difficulty::Normal);
        // The open fail also holds the next fresh song back a level.
        assert_eq!(daily_level(&failed, third, Modifier::None), Difficulty::Normal);
        // A Normal fail as well: Easy on this song.
        assert_eq!(daily_level(&at("best ID normal 0 100 3000 F 0 0 1 0\nbest ID hard 0 100 3000 F 0 0 1 0\n"), song, Modifier::None), Difficulty::Easy);
        // Once that chart is cleared, mastery elsewhere counts again.
        assert_eq!(daily_level(&at("best ID hard 0 500 7000 B 0 0 2 1\n"), third, Modifier::None), Difficulty::Hard);
        // An assisted or No-Fail fail is not held against the player.
        assert_eq!(daily_level(&at("best ID hard 0 100 3000 F 0 1 1 0\n"), third, Modifier::None), Difficulty::Hard);
    }

    #[test]
    fn one_stuck_chart_does_not_hold_back_every_fresh_song() {
        let d = Driver::new();
        let ids: Vec<_> = d.fe.songs.iter().filter(|s| !s.tutorial).map(|s| s.id).collect();
        let fresh = d.fe.songs.iter().find(|s| s.id == ids[3]).unwrap();
        let at = |rows: &[(&str, &str)]| {
            let rows: String = rows.iter().map(|(id, row)| format!("best {id} hard {row}\n")).collect();
            Profile::parse(&format!("pulsefire-profile 1\n{rows}")).unwrap()
        };
        let (s, f) = ("0 990 9800 S 0 0 1 3", "0 100 3000 F 0 0 1 0");
        // Two Hard masteries outweigh one Hard fail on another song.
        assert_eq!(daily_level(&at(&[(ids[0], s), (ids[1], s), (ids[2], f)]), fresh, Modifier::None), Difficulty::Hard);
        // As many fails as masteries: the level is only cleared.
        assert_eq!(daily_level(&at(&[(ids[0], s), (ids[1], f)]), fresh, Modifier::None), Difficulty::Normal);
    }

    #[test]
    fn a_weak_clear_above_a_maxed_chart_is_offered_again() {
        let d = Driver::new();
        let song = &d.fe.songs[1];
        let at = |rows: &str| Profile::parse(&format!("pulsefire-profile 1\nbest ID easy 0 990 9800 S 0 0 1 3\n{rows}").replace("ID", song.id)).unwrap();
        // A C on Normal is no proof, but it is a clear: Normal again, not Easy for good.
        assert_eq!(daily_level(&at("best ID normal 0 600 5000 C 0 0 1 0\n"), song, Modifier::None), Difficulty::Normal);
        // So is an assisted B.
        assert_eq!(daily_level(&at("best ID normal 0 900 8000 B 0 1 1 1\n"), song, Modifier::None), Difficulty::Normal);
        // An assisted F there still keeps DAILY on Easy.
        assert_eq!(daily_level(&at("best ID normal 0 100 3000 F 0 1 1 0\n"), song, Modifier::None), Difficulty::Easy);
    }

    #[test]
    fn a_failed_daily_is_offered_a_level_lower_the_next_time() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\ntutorial 1\nbest {} hard 0 990 9800 S 0 0 1 3\n", d.fe.songs[1].id)).unwrap();
        d.fe.set_day(20_900);
        d.frame(MenuInput::default());
        let day = d.fe.profile.daily.clone().unwrap();
        let song = d.fe.songs.iter().position(|s| s.id == day.song).unwrap();
        d.click(Act::Daily);
        let offered = d.fe.difficulty;
        assert!(offered >= Difficulty::Hard, "{offered:?}");
        let r = RunResult { modifier: d.fe.modifier, ..crate::progress::tests::run(song, offered, Grade::F, 100, false) };
        assert_eq!(d.fe.daily_song_finished(&r), None);
        progress::record_result(&mut d.fe.profile, &d.fe.songs, &r);
        let again = daily_level(&d.fe.profile, &d.fe.songs[song], day.modifier);
        assert_eq!(Some(again), Difficulty::ALL.into_iter().rev().find(|&x| x < offered), "{offered:?} then {again:?}");
    }

    #[test]
    fn a_player_who_only_plays_daily_is_offered_more_than_easy() {
        let mut d = Driver::new();
        let mut rows = String::from("pulsefire-profile 1\ntutorial 1\n");
        for s in d.fe.songs.iter().filter(|s| !s.tutorial) {
            rows += &format!("best {} easy 0 990 10000 S+ 1 0 1 3\n", s.id);
        }
        d.fe.profile = Profile::parse(&rows).unwrap();
        d.fe.set_day(20_900);
        d.frame(MenuInput::default());
        d.click(Act::Daily);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!(d.fe.difficulty, Difficulty::Normal);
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
    fn a_reset_clock_is_no_date() {
        for (day, want) in [(0, 0), (19_000, 0), (20_799, 0), (20_800, 20_800), (30_000, 30_000)] {
            assert_eq!(plausible_day(day), want);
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
        let mut slots = std::array::from_fn(|_| Profile::default());
        slots[1] = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe.set_players(0, slots);
        d.fe.set_day(0);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Daily).is_none());
        d.fe.switch_player(1, &mut Vec::new());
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

    #[test]
    fn replacing_an_unplayable_pick_keeps_the_calendar_history() {
        for id in ["retired", "first-light", "lantern-drift"] {
            for (day, expected_day, done, streak) in [
                (99, 100, true, 6), (100, 100, true, 6), (101, 101, false, 6), (102, 102, false, 0),
            ] {
                let mut d = Driver::new();
                // Before longest streak was stored separately.
                d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\ndaily 100 {id} 0 1 6\n")).unwrap();
                d.fe.set_day(day);
                let x = d.fe.profile.daily.as_ref().unwrap();
                assert!(matches!(x.song.as_str(), "glasswork" | "ember-relay"));
                assert_eq!((x.day, x.done, x.streak, x.best), (expected_day, done, streak, 6));
            }
        }
    }

    #[test]
    fn daily_clock_walk_survives_reloads_and_extreme_dates() {
        let mut d = Driver::new();
        let mut day = u32::MAX;
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\ndaily {day} glasswork 0 1 4 8\n")).unwrap();
        let (mut done, mut streak, mut best) = (true, 4, 8);
        let mut seed = 71_u32;
        for step in 0..512 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let now = match step {
                0 => 20000,
                1 => u32::MAX,
                2 => 20000,
                _ => match seed >> 29 {
                    0 => 0,
                    1 => day - 2,
                    2 => day - 1,
                    3 => day,
                    4 => day + 2,
                    _ => day + 1,
                },
            };
            let before = d.fe.profile.daily.clone();
            d.fe.set_day(now);
            assert_eq!(d.fe.daily_unsaved(), before != d.fe.profile.daily, "step {step}");
            if now == 0 || now == day || now.checked_add(1) == Some(day) {
                assert_eq!(before, d.fe.profile.daily);
            } else {
                if !done || now - 1 != day {
                    streak = 0;
                }
                day = now;
                done = false;
            }
            if seed & 8 != 0 {
                let x = d.fe.profile.daily.as_ref().unwrap();
                let song = d.fe.songs.iter().position(|s| s.id == x.song).unwrap();
                let r = RunResult { modifier: x.modifier, ..crate::progress::tests::run(song, Difficulty::Easy, Grade::B, 900, false) };
                let credit = now != 0 && !done;
                if credit {
                    done = true;
                    streak += 1;
                    best = best.max(streak);
                }
                assert_eq!(d.fe.daily_song_finished(&r), credit.then_some(streak));
            }
            let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
            assert_eq!(p.daily, d.fe.profile.daily);
            assert_eq!(p.drawn, d.fe.profile.drawn);
            d.fe.profile_saved();
            let x = p.daily.as_ref().unwrap();
            assert_eq!((x.day, x.done, x.streak, x.best), (day, done, streak, best), "step {step}");
            d.fe.profile = p;
        }
    }
}
