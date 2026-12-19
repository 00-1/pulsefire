//! PLAYERS (GAME_DESIGN §7): four player slots on one headset. Each has its
//! own profile: progress, settings, calibration and replays. The best plain
//! clear of a chart among them wears its crown.
//!
//! The host loads every slot at start-up, so a switch is a swap in memory.

use super::*;

pub const PLAYERS: usize = 4;

/// Slot colours; the number is always shown too.
pub const PLAYER_COLOURS: [[f32; 3]; PLAYERS] = [[0.45, 0.95, 0.60], [0.75, 0.55, 1.0], [1.0, 0.50, 0.50], [0.95, 0.90, 0.45]];

/// Where slot `n` (from 0) keeps `name`, relative to the data directory. The
/// first slot's files are where they were before there were slots.
pub fn player_file(n: usize, name: &str) -> String {
    if n == 0 { name.to_string() } else { format!("p{}/{name}", n + 1) }
}

/// How long a slot's bin is held down before the slot is cleared.
pub const CLEAR_HOLD_SECS: f64 = 1.5;

/// Somebody has played on this profile.
pub(super) fn in_use(p: &Profile) -> bool {
    p.tutorial_done || p.calibrated || !p.records.is_empty() || !p.tours.is_empty() || p.career.secs > 0
}

/// A slot can have personal settings before its first play. Merely opening
/// the audio device (including switching between untouched outputs) does
/// not claim a slot. Ignore stale offsets for the current output.
fn occupied(p: &Profile) -> bool {
    let defaults = crate::profile::Settings::default();
    in_use(p)
        || p.settings != defaults
        || p.route_offsets.iter().any(|&(route, i, v)| {
            Some(route) != p.route && (i != defaults.get(Key::InputOffset) || v != defaults.get(Key::VisualOffset))
        })
        || !p.practice.is_empty()
        || !p.tours.is_empty()
        || !p.medals.is_empty()
        || p.daily.as_ref().is_some_and(|d| d.done || d.streak > 0 || d.best > 0)
        || p.career != Default::default()
        || !p.extra.is_empty()
        || !p.tails.is_empty()
        || !p.beyond.is_empty()
}

/// The holder of a chart's crown, to race (`FrontEnd::rival`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rival {
    pub player: usize,
    pub score: u64,
    pub replay: String,
}

impl FrontEnd {
    /// Host: turns player slots on. The running profile is slot `player`;
    /// `slots` holds every slot's (that one's entry is not used).
    pub fn set_players(&mut self, player: usize, slots: [Profile; PLAYERS]) {
        self.player = player.min(PLAYERS - 1);
        self.slots = slots.into();
        self.dirty = true;
    }

    /// Slots whose progress is not safe: kept on disk but not loaded, or the
    /// last save failed. May be told every frame: only a change costs a layout.
    pub fn set_player_saves(&mut self, can_save: [bool; PLAYERS]) {
        self.dirty |= self.can_save != can_save;
        self.can_save = can_save;
    }

    /// Slot being played (from 0).
    pub fn player(&self) -> usize {
        self.player
    }

    /// This player's best-run replay of a chart, relative to the data directory.
    pub fn replay_file(&self, song_id: &str, d: Difficulty) -> String {
        player_file(self.player, &crate::profile::replay_file(song_id, d))
    }

    /// Host: hand over to slot `n`, as after a fresh start.
    /// The host saves the old player's profile first.
    pub fn switch_player(&mut self, n: usize, cmds: &mut Vec<Command>) {
        if n == self.player || n >= self.slots.len() {
            return;
        }
        let next = std::mem::take(&mut self.slots[n]);
        self.slots[self.player] = std::mem::take(&mut self.profile);
        self.hand_over(n, next, cmds);
    }

    /// Host: empty slot `n`. The running player starts over, as on a
    /// first launch. The host deletes the files.
    pub fn clear_player(&mut self, n: usize, cmds: &mut Vec<Command>) {
        if n >= self.slots.len() {
            return;
        }
        let replays = player_file(n, "replays/");
        self.saved_replays.retain(|f| !f.starts_with(&replays));
        self.slots[n] = Profile::default();
        self.dirty = true;
        if n == self.player {
            self.hand_over(n, Profile::default(), cmds);
        }
    }

    fn hand_over(&mut self, n: usize, next: Profile, cmds: &mut Vec<Command>) {
        let mut fe = FrontEnd::new(next, std::mem::take(&mut self.songs));
        fe.player = n;
        // What belongs to the host and the headset, not to the player.
        fe.slots = std::mem::take(&mut self.slots);
        fe.can_save = self.can_save;
        fe.saved_replays = std::mem::take(&mut self.saved_replays);
        fe.chart_stats = std::mem::take(&mut self.chart_stats);
        fe.visible_keys = std::mem::take(&mut self.visible_keys);
        fe.calibration_enabled = self.calibration_enabled;
        fe.estimated_input = self.estimated_input;
        fe.rate = self.rate;
        fe.guided = self.guided;
        fe.audio_fault = self.audio_fault;
        fe.hand_lost = self.hand_lost;
        fe.host_route = self.host_route;
        // PLAYERS can stay open overnight. Wait for a fresh host date
        // before consuming an offer from the incoming slot's rotation.
        if self.host_day.is_some() {
            fe.set_day(0);
        }
        fe.t = self.t;
        fe.stick_armed = self.stick_armed;
        *self = fe;
        // This player's offsets for the output in use now.
        self.set_audio_route(self.host_route, cmds);
        self.begin_guide();
    }

    fn slot(&self, n: usize) -> &Profile {
        if n == self.player { &self.profile } else { &self.slots[n] }
    }

    pub(super) fn start_hold(&mut self, act: Act, trigger: Option<usize>, cmds: &mut Vec<Command>) {
        self.hold = Some((act, self.t, trigger));
        cmds.push(Command::Feedback { hand: trigger.map(hand_of), kind: Feedback::Select, source: self.button_source(self.focus) });
    }

    /// Goes through once held long enough; letting go or leaving the button
    /// drops it.
    pub(super) fn run_hold(&mut self, input: &MenuInput, cmds: &mut Vec<Command>) {
        let Some((act, since, trigger)) = self.hold else { return };
        let (down, on) = match trigger {
            Some(h) => (input.trigger_held[h], self.hover[h]),
            None => (input.confirm_held, self.focus),
        };
        if !down || on.and_then(|i| self.layout.buttons.get(i)).map(|b| b.act) != Some(act) {
            self.hold = None;
        } else if self.t - since >= CLEAR_HOLD_SECS {
            self.hold = None;
            // The button goes with the slot: no stale hover or focus.
            self.focus = None;
            self.activate(act, trigger.map(hand_of), on, cmds);
        }
    }

    /// The held button fills from the left.
    pub(super) fn build_hold(&self, out: &mut Vec<Quad>) {
        let Some((act, since, _)) = self.hold else { return };
        let Some(b) = self.layout.buttons.iter().find(|b| b.act == act) else { return };
        let k = ((self.t - since) / CLEAR_HOLD_SECS).clamp(0.0, 1.0) as f32;
        let left = b.rect.x - b.rect.hw;
        let p = self.pose.to_world(pulsefire_core::geom::v3(left + b.rect.hw * k, b.rect.y, 0.011 + crate::ui::HOVER_LIFT));
        out.push(Quad { pos: [p.x, p.y, p.z], size: [b.rect.hw * 2.0 * k, b.rect.hh * 2.0, 0.004], rot: self.pose.quat(), colour: [ui::WARN[0], ui::WARN[1], ui::WARN[2], 0.9] });
    }

    /// Another player whose crown this run could take: their score and the
    /// replay it came from, relative to the data directory.
    pub fn rival(&self, song_id: &str, d: Difficulty) -> Option<Rival> {
        let (n, score) = self.crown(song_id, d).filter(|&(n, _)| n != self.player)?;
        Some(Rival { player: n, score, replay: player_file(n, &crate::profile::replay_file(song_id, d)) })
    }

    pub(super) fn shared_headset(&self) -> bool {
        (0..self.slots.len()).filter(|&n| in_use(self.slot(n))).count() >= 2
    }

    pub(super) fn crown_score(&self, n: usize, id: &str, d: Difficulty) -> Option<u64> {
        self.slot(n).record(id, d).filter(|r| r.plays > 0 && r.grade != Grade::F && !r.flagged()).map(|r| r.score)
    }

    /// Who leads a chart: the slot with the highest score cleared without
    /// No-Fail or aim assist (the lower slot on a tie). None until two
    /// players have used the headset.
    pub(super) fn crown(&self, song_id: &str, d: Difficulty) -> Option<(usize, u64)> {
        if !self.shared_headset() {
            return None;
        }
        (0..self.slots.len()).filter_map(|n| self.crown_score(n, song_id, d).map(|score| (n, score))).max_by_key(|&(n, score)| (score, std::cmp::Reverse(n)))
    }

    // Like chart crowns, but distance beats points even on a partial run.
    fn run_crown(&self, key: &str, d: Difficulty) -> Option<(usize, u32, u64)> {
        if !self.shared_headset() {
            return None;
        }
        (0..self.slots.len())
            .filter_map(|n| {
                let b = self.slot(n).tour_best(key, d)?;
                (!b.assist && b.cleared > 0).then_some((n, b.cleared, b.score))
            })
            .max_by_key(|&(n, cleared, score)| (cleared, score, std::cmp::Reverse(n)))
    }

    pub(super) fn run_mark(&self, l: &mut Layout<Act>, key: &str) {
        let Some((n, cleared, score)) = self.run_crown(key, self.difficulty) else { return };
        let text = format!("{}  {cleared}  {score}", n + 1);
        let px = ui::SMALL_PX.min(0.54 / crate::font::text_width(&text) as f32);
        l.icon(Icon::Crown, -0.76, 0.475, ui::SMALL_PX, PLAYER_COLOURS[n]);
        l.label(text, -0.68, 0.47, px, Align::Left, PLAYER_COLOURS[n]);
    }

    fn crowns(&self) -> [u32; PLAYERS] {
        let mut out = [0; PLAYERS];
        if !self.shared_headset() {
            return out;
        }
        for s in self.songs.iter().filter(|s| !s.tutorial) {
            for (n, _) in Difficulty::ALL.into_iter().filter_map(|d| self.crown(s.id, d)) {
                out[n] += 1;
            }
        }
        // Count only playable setlists, never retired keys in old saves.
        let mut count = |key: &str| {
            for (n, _, _) in Difficulty::ALL.into_iter().filter_map(|d| self.run_crown(key, d)) {
                out[n] += 1;
            }
        };
        for list in tour::tours(&self.songs) {
            let key = tour::tour_key(&self.songs, &list, true);
            count(&key);
            count(&key[crate::profile::TOUR_ONE_HAND_PREFIX.len()..]);
        }
        for hand in [false, true] {
            count(endless::endless_key(hand));
        }
        out
    }

    /// Title: the player's cell, once the host has slots.
    pub(super) fn player_title(&self, l: &mut Layout<Act>, cell: Rect) {
        let n = self.player + 1;
        let (text, colour) = if self.can_save[self.player] {
            (format!("PLAYER {n}"), PLAYER_COLOURS[self.player])
        } else {
            (format!("{n} NO SAVE"), ui::WARN)
        };
        l.chip(Act::Players, cell, Icon::Person, text, true, ButtonLook::Normal);
        l.buttons.last_mut().expect("just pushed").accent = colour;
    }

    /// Song select: the score to beat on the chosen chart and whose it is.
    pub(super) fn crown_mark(&self, l: &mut Layout<Act>) {
        let s = &self.songs[self.song];
        let Some((n, score)) = self.crown(s.id, self.difficulty).filter(|_| !s.tutorial) else { return };
        l.icon(Icon::Crown, -0.76, 0.475, ui::SMALL_PX, PLAYER_COLOURS[n]);
        l.label(format!("{}  {score}", n + 1), -0.68, 0.47, ui::SMALL_PX, Align::Left, PLAYER_COLOURS[n]);
    }

    pub(super) fn players_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.08);
        l.label("PLAYERS", 0.0, 0.43, ui::HEAD_PX * 1.1, Align::Centre, [1.0, 1.0, 1.0]);
        let crowns = self.crowns();
        for n in 0..self.slots.len() {
            let p = self.slot(n);
            let x = -0.5625 + 0.375 * n as f32;
            let here = n == self.player;
            let has_data = occupied(p);
            let used = here || !self.can_save[n] || has_data;
            let look = if here { ButtonLook::Selected } else { ButtonLook::Normal };
            l.fill(Rect::new(x, 0.235, 0.355, 0.02), PLAYER_COLOURS[n], 1.0);
            // An unused slot is a `+`.
            let text = if used { (n + 1).to_string() } else { "+".into() };
            l.icon_button(Act::Player(n as u8), Rect::new(x, 0.11, 0.355, 0.18), Icon::Person, text, true, look);
            l.buttons.last_mut().expect("just pushed").accent = PLAYER_COLOURS[n];
            if !used {
                continue;
            }
            if !self.can_save[n] {
                l.label("NO SAVE", x, -0.325, ui::SMALL_PX, Align::Centre, ui::WARN);
            } else if has_data {
                l.icon_button(Act::ClearPlayer(n as u8), Rect::new(x, -0.345, 0.2, 0.08), Icon::Bin, "", true, ButtonLook::Normal);
                l.buttons.last_mut().expect("just pushed").accent = ui::WARN;
            }
            l.label(format!("* {}", p.total_stars()), x, -0.03, ui::BODY_PX, Align::Centre, ui::GOLD);
            for (icon, count, y) in [(Icon::Crown, crowns[n], -0.13), (Icon::Medal, p.total_medals(), -0.22)] {
                let c = if count > 0 { ui::GOLD } else { ui::DIM };
                l.icon(icon, x - 0.085, y + ui::SMALL_PX, ui::SMALL_PX, c);
                l.label(count.to_string(), x + 0.005, y, ui::SMALL_PX, Align::Left, c);
            }
        }
        l.icon_button(Act::Back, Rect::new(-0.62, -0.475, 0.26, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
        l
    }
}

#[test]
fn run_crowns_follow_live_bests_and_current_setlists() {
    let saved = |rows: &str| Profile::parse(&format!("pulsefire-profile 1\n{rows}")).unwrap();
    let mut fe = FrontEnd::new(saved("tour endless hard 5 100 0"), crate::catalogue::songs());
    fe.difficulty = Difficulty::Hard;
    let mut slots = [(); PLAYERS].map(|_| Profile::default());
    fe.set_players(0, slots.clone());
    assert_eq!(fe.crowns(), [0; PLAYERS]);

    let key = tour::tour_key(&fe.songs, &tour::tours(&fe.songs)[0], false);
    slots[1] = saved(&format!("tour {key} hard 3 12345678 0\ntour endless hard 4 900 0\ntour old,list hard 4 300 0"));
    slots[2] = saved("tour endless hard 5 101 0");
    slots[3] = saved("tour endless hard 6 200 1");
    fe.set_players(0, slots);
    assert_eq!(fe.crowns(), [0, 1, 1, 0]);
    for (layout, target) in [(fe.tour_layout(), "2  3  12345678"), (fe.endless_layout(), "3  5  101")] {
        assert!(layout.labels.iter().any(|l| l.text == target));
        super::tests::assert_no_collisions(&layout, target);
    }
    fe.profile = saved("tour endless hard 5 101 0");
    assert_eq!(fe.crowns(), [1, 1, 0, 0], "lower slot on a tie");
    fe.set_xr_clock_available(false);
    super::tests::assert_no_collisions(&fe.endless_layout(), "practice over crown");
    fe.set_xr_clock_available(true);
    fe.one_hand_runs = true;
    assert!(!fe.endless_layout().labels.iter().any(|l| l.text == "1  5  101"));

    // Both hand modes count independently, even away from the selected page.
    let last = tour::tours(&fe.songs).pop().unwrap();
    let ids = last.iter().map(|&i| fe.songs[i].id).collect::<Vec<_>>().join(",");
    fe.profile = saved(&format!("tour {ids} easy 2 10 0\ntour 1hand:{ids} easy 1 5 0\ntour endless-1hand hard 2 10 0"));
    assert_eq!(fe.crowns(), [3, 1, 1, 0]);
}
