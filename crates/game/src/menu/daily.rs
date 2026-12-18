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

impl FrontEnd {
    /// Host: today as local days since 1970 (0 = unknown clock, no DAILY).
    /// The pick is made once per day from the songs unlocked then, so an
    /// unlock later in the day does not change it.
    pub fn set_day(&mut self, day: u32) {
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
        let modifier = Modifier::ALL[(h >> 32) as usize % Modifier::ALL.len()];
        let streak = old.filter(|d| d.done && d.day + 1 == day).map_or(0, |d| d.streak);
        let best = self.profile.daily.as_ref().map_or(0, |d| d.best);
        self.profile.daily = Some(Daily { day, song: open[i].id.to_string(), modifier, done: false, streak, best });
        self.dirty = true;
    }

    /// Open song select on the day's song with its modifier chosen.
    pub(super) fn open_daily(&mut self, cmds: &mut Vec<Command>) {
        let Some((song, modifier)) = self.profile.daily.as_ref().and_then(|d| Some((self.songs.iter().position(|s| s.id == d.song)?, d.modifier))) else { return };
        self.song = song;
        self.modifier = modifier;
        self.no_fail = false;
        self.speed_pct = 100;
        self.section = 0;
        if !progress::difficulty_unlocked(&self.profile, &self.songs[song], self.difficulty) {
            self.difficulty = Difficulty::Hard;
        }
        self.go(Screen::SongSelect, cmds);
    }

    /// The streak after a run that completed the day, else None.
    pub(super) fn daily_song_finished(&mut self, r: &RunResult) -> Option<u32> {
        let id = self.songs[r.song].id;
        let d = self.profile.daily.as_mut().filter(|d| !d.done && completes(d, id, r))?;
        d.done = true;
        d.streak = d.streak.saturating_add(1);
        d.best = d.best.max(d.streak);
        Some(d.streak)
    }

    /// Title: DAILY beside TOUR, with the streak (and a tick once done).
    pub(super) fn daily_title(&self, l: &mut Layout<Act>, row: Rect) {
        let Some(d) = &self.profile.daily else {
            l.row_button(Act::Tour, row, Icon::Tour, "TOUR", true, ButtonLook::Normal);
            return;
        };
        let w = row.hw - 0.005;
        let off = row.hw - w / 2.0;
        l.icon_button(Act::Tour, Rect::new(row.x - off, row.y, w, 2.0 * row.hh), Icon::Tour, "TOUR", true, ButtonLook::Normal);
        l.icon_button(Act::Daily, Rect::new(row.x + off, row.y, w, 2.0 * row.hh), Icon::Daily, "DAILY", true, ButtonLook::Normal);
        let text = match (d.done, d.streak) {
            (true, n) => format!("\u{2713} X{n}"),
            (false, 0) => return,
            (false, n) => format!("X{n}"),
        };
        l.label(text, row.x + row.hw + 0.025, row.y + 0.023, ui::SMALL_PX, Align::Left, if d.done { ui::GOLD } else { ui::DIM });
    }

    /// Song select: a mark by the song counter on the day's song. Lit while
    /// the chosen settings would complete the day, gold once it is done.
    pub(super) fn daily_mark(&self, l: &mut Layout<Act>) {
        let Some(d) = self.profile.daily.as_ref().filter(|d| d.song == self.songs[self.song].id) else { return };
        let counts = self.modifier == d.modifier && !self.no_fail && self.speed_pct == 100 && self.section == 0 && !self.profile.settings.flag(Key::Assist);
        let c = match (d.done, counts) {
            (true, _) => ui::GOLD,
            (false, true) => ui::ACCENT,
            (false, false) => ui::DIM,
        };
        l.icon(Icon::Daily, 0.17, 0.475, ui::SMALL_PX, c);
    }
}
