//! Front-end state machine: title, song select, settings, pause and results
//! (GAME_DESIGN §7 "Menus"). The host feeds pointer rays, trigger edges and
//! stick input once per frame and receives `Command`s; gameplay itself is
//! the host's job while the screen is `Playing`.
//!
//! Responsiveness: a trigger edge activates the hovered button in the same
//! `update` call and the select feedback is emitted at once; nothing waits
//! for an animation.

use crate::profile::{Key, Profile, TRACER_COLOURS};
use crate::progress::{self, Progress, RunResult, SongInfo};
use crate::ui::{self, Align, ButtonLook, ButtonState, Label, Layout, PanelPose, Quad, Rect};
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::geom::{Ray, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    SongSelect,
    Settings,
    Playing,
    Paused,
    Results,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Play,
    Tutorial,
    Settings,
    PrevSong,
    NextSong,
    Diff(Difficulty),
    NoFail,
    Start,
    Back,
    Resume,
    Restart,
    QuitSong,
    Retry,
    ToSongSelect,
    ApplyOffset,
    Dec(Key),
    Inc(Key),
    Toggle(Key),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// Pointer or focus moved onto a button: 5 ms tick.
    Hover,
    /// Button pressed: 15 ms pulse.
    Select,
    /// Pressed a disabled button.
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    StartSong { song: usize, difficulty: Difficulty, no_fail: bool },
    Resume,
    QuitSong,
    SaveProfile,
    /// Loop this song's preview (None = stop previews).
    Preview(Option<usize>),
    SettingChanged(Key),
    /// `hand` None for stick/button navigation.
    Feedback { hand: Option<Hand>, kind: Feedback },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuInput {
    /// Aim ray per hand (left, right); None when not tracked.
    pub rays: [Option<Ray>; 2],
    /// Trigger rising edges this frame.
    pub trigger_down: [bool; 2],
    pub trigger_held: [bool; 2],
    /// Thumbstick (either hand), x right, y up.
    pub stick: [f32; 2],
    /// A/X pressed this frame: activate the focused button.
    pub confirm: bool,
    /// B/Y pressed this frame.
    pub back: bool,
}

const PANEL_DIST: f32 = 2.3;
const PANEL_DROP: f32 = 0.25;
/// Re-centre a menu when the player has turned this far away (radians).
const FOLLOW_YAW: f32 = 0.9;
const REPEAT_DELAY: f64 = 0.40;
const REPEAT_EVERY: f64 = 0.06;
const FLASH_SECS: f64 = 0.15;
const LASER_LEN: f32 = 3.0;

pub struct FrontEnd {
    pub profile: Profile,
    pub songs: Vec<SongInfo>,
    screen: Screen,
    song: usize,
    difficulty: Difficulty,
    no_fail: bool,
    /// The run in progress (for Restart / Retry).
    current: Option<(usize, Difficulty, bool)>,
    pose: PanelPose,
    anchor: bool,
    layout: Layout<Act>,
    dirty: bool,
    hover: [Option<usize>; 2],
    pointer: [Option<(Vec3, Vec3, bool)>; 2],
    focus: Option<usize>,
    stick_armed: bool,
    flash: Option<(Act, f64)>,
    repeat: [Option<(Act, f64)>; 2],
    result: Option<(RunResult, Progress)>,
    results_t0: f64,
    offset_applied: bool,
    settings_dirty: bool,
    /// Settings rows shown (the host lists the ones it implements).
    visible_keys: Vec<Key>,
    t: f64,
}

fn hand_of(i: usize) -> Hand {
    if i == 0 {
        Hand::Left
    } else {
        Hand::Right
    }
}

fn diff_label(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Easy => "EASY",
        Difficulty::Normal => "NORMAL",
        Difficulty::Hard => "HARD",
        Difficulty::Expert => "EXPERT",
    }
}

fn mmss(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn pct(bp: u32) -> String {
    format!("{}.{:02}%", bp / 100, bp % 100)
}

impl FrontEnd {
    pub fn new(profile: Profile, songs: Vec<SongInfo>) -> FrontEnd {
        assert!(!songs.is_empty(), "front end needs at least one song");
        // Start on the first non-tutorial song the player can play.
        let song = songs.iter().position(|s| !s.tutorial && progress::song_unlocked(&profile, s)).unwrap_or(0);
        FrontEnd {
            profile,
            songs,
            screen: Screen::Title,
            song,
            difficulty: Difficulty::Normal,
            no_fail: false,
            current: None,
            pose: PanelPose { centre: Vec3::ZERO, yaw: 0.0 },
            anchor: true,
            layout: Layout::new(1.0, 1.0),
            dirty: true,
            hover: [None; 2],
            pointer: [None; 2],
            focus: None,
            stick_armed: true,
            flash: None,
            repeat: [None; 2],
            result: None,
            results_t0: 0.0,
            offset_applied: false,
            settings_dirty: false,
            visible_keys: Key::ALL.to_vec(),
            t: 0.0,
        }
    }

    /// Restrict the settings screen to the keys the host applies.
    pub fn set_visible_settings(&mut self, keys: &[Key]) {
        self.visible_keys = keys.to_vec();
        self.dirty = true;
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }
    pub fn selected_song(&self) -> usize {
        self.song
    }
    pub fn layout(&self) -> &Layout<Act> {
        &self.layout
    }
    pub fn pose(&self) -> PanelPose {
        self.pose
    }
    /// Laser per hand: (start, end, over a button). Empty while playing.
    pub fn pointers(&self) -> [Option<(Vec3, Vec3, bool)>; 2] {
        self.pointer
    }
    pub fn result(&self) -> Option<&(RunResult, Progress)> {
        self.result.as_ref()
    }

    fn go(&mut self, s: Screen, cmds: &mut Vec<Command>) {
        let was = self.screen;
        self.screen = s;
        self.anchor = true;
        self.dirty = true;
        self.hover = [None; 2];
        self.focus = None;
        self.repeat = [None; 2];
        match s {
            Screen::SongSelect => cmds.push(Command::Preview(self.preview())),
            Screen::Playing | Screen::Paused => {}
            _ if was == Screen::SongSelect => cmds.push(Command::Preview(None)),
            _ => {}
        }
    }

    fn preview(&self) -> Option<usize> {
        progress::song_unlocked(&self.profile, &self.songs[self.song]).then_some(self.song)
    }

    /// Host: the menu button was pressed or the session lost focus mid-song.
    pub fn pause(&mut self, cmds: &mut Vec<Command>) {
        if self.screen == Screen::Playing {
            self.go(Screen::Paused, cmds);
        }
    }

    /// Host: the song ended (cleared or failed). Records it and shows results.
    pub fn song_finished(&mut self, r: RunResult, cmds: &mut Vec<Command>) {
        let prog = progress::record_result(&mut self.profile, &self.songs, &r);
        if self.songs[r.song].tutorial && r.cleared() {
            self.profile.tutorial_done = true;
        }
        self.result = Some((r, prog));
        self.results_t0 = self.t;
        self.offset_applied = false;
        cmds.push(Command::SaveProfile);
        self.go(Screen::Results, cmds);
    }

    pub fn update(&mut self, t: f64, head: Vec3, yaw: f32, input: &MenuInput, cmds: &mut Vec<Command>) {
        self.t = t;
        if self.screen == Screen::Playing {
            self.pointer = [None; 2];
            return;
        }
        let dyaw = (yaw - self.pose.yaw + core::f32::consts::PI).rem_euclid(core::f32::consts::TAU) - core::f32::consts::PI;
        if self.anchor || dyaw.abs() > FOLLOW_YAW {
            self.pose = PanelPose::in_front(head, yaw, PANEL_DIST, PANEL_DROP);
            self.anchor = false;
        }
        if self.dirty {
            self.layout = self.build_layout();
            self.dirty = false;
            if let Some(f) = self.focus {
                if f >= self.layout.buttons.len() {
                    self.focus = None;
                }
            }
        }

        // Pointers and hover.
        for h in 0..2 {
            let prev = self.hover[h];
            self.hover[h] = None;
            self.pointer[h] = None;
            let Some(ray) = input.rays[h] else { continue };
            let dir = ray.dir.norm();
            match self.pose.hit(ray) {
                Some((x, y, d)) if x.abs() <= self.layout.w * 0.5 && y.abs() <= self.layout.h * 0.5 => {
                    let b = self.layout.button_at(x, y);
                    self.hover[h] = b;
                    self.pointer[h] = Some((ray.origin, ray.origin + dir * d, b.is_some()));
                    if b.is_some() && b != prev && self.layout.buttons[b.unwrap()].enabled {
                        cmds.push(Command::Feedback { hand: Some(hand_of(h)), kind: Feedback::Hover });
                    }
                }
                _ => self.pointer[h] = Some((ray.origin, ray.origin + dir * LASER_LEN, false)),
            }
        }

        // Trigger presses, with auto-repeat for +/- buttons.
        for h in 0..2 {
            if input.trigger_down[h] {
                self.repeat[h] = None;
                if let Some(i) = self.hover[h] {
                    let b = &self.layout.buttons[i];
                    let act = b.act;
                    if b.enabled {
                        self.focus = Some(i);
                        if matches!(act, Act::Dec(_) | Act::Inc(_)) {
                            self.repeat[h] = Some((act, t + REPEAT_DELAY));
                        }
                        self.activate(act, Some(hand_of(h)), cmds);
                    } else {
                        cmds.push(Command::Feedback { hand: Some(hand_of(h)), kind: Feedback::Denied });
                    }
                }
            } else if let Some((act, next)) = self.repeat[h] {
                let still = self.hover[h].map(|i| self.layout.buttons[i].act) == Some(act);
                if !input.trigger_held[h] || !still {
                    self.repeat[h] = None;
                } else if t >= next {
                    self.repeat[h] = Some((act, next + REPEAT_EVERY));
                    self.activate_quiet(act, cmds);
                }
            }
        }

        // Stick focus navigation and confirm / back buttons.
        let [sx, sy] = input.stick;
        let mag = sx.abs().max(sy.abs());
        if mag < 0.3 {
            self.stick_armed = true;
        } else if mag > 0.6 && self.stick_armed {
            self.stick_armed = false;
            let (dx, dy) = if sx.abs() > sy.abs() { (sx.signum(), 0.0) } else { (0.0, sy.signum()) };
            let next = match self.focus {
                None => self.default_focus(),
                Some(f) => self.layout.neighbour(f, dx, dy).or(Some(f)),
            };
            if next != self.focus {
                self.focus = next;
                cmds.push(Command::Feedback { hand: None, kind: Feedback::Hover });
            }
        }
        if input.confirm {
            match self.focus.or_else(|| self.default_focus()) {
                Some(i) if self.layout.buttons[i].enabled => {
                    self.focus = Some(i);
                    let act = self.layout.buttons[i].act;
                    self.activate(act, None, cmds);
                }
                _ => cmds.push(Command::Feedback { hand: None, kind: Feedback::Denied }),
            }
        }
        if input.back {
            let act = match self.screen {
                Screen::SongSelect | Screen::Settings => Some(Act::Back),
                Screen::Paused => Some(Act::Resume),
                Screen::Results => Some(Act::ToSongSelect),
                Screen::Title | Screen::Playing => None,
            };
            if let Some(a) = act {
                self.activate(a, None, cmds);
            }
        }
    }

    fn default_focus(&self) -> Option<usize> {
        let primary = self.layout.buttons.iter().position(|b| b.enabled && b.look == ButtonLook::Primary);
        primary.or_else(|| self.layout.buttons.iter().position(|b| b.enabled))
    }

    fn activate(&mut self, act: Act, hand: Option<Hand>, cmds: &mut Vec<Command>) {
        self.flash = Some((act, self.t));
        cmds.push(Command::Feedback { hand, kind: Feedback::Select });
        self.activate_quiet(act, cmds);
    }

    fn start(&mut self, song: usize, d: Difficulty, no_fail: bool, cmds: &mut Vec<Command>) {
        self.current = Some((song, d, no_fail));
        cmds.push(Command::Preview(None));
        cmds.push(Command::StartSong { song, difficulty: d, no_fail });
        self.go(Screen::Playing, cmds);
    }

    fn change_setting(&mut self, k: Key, dir: i32, cmds: &mut Vec<Command>) {
        let before = self.profile.settings.get(k);
        if k == Key::TracerColour {
            // Skip colours not yet earned.
            let mut v = before;
            loop {
                let (lo, hi, _, _) = k.range();
                v += dir.signum();
                if v < lo || v > hi {
                    v = before;
                    break;
                }
                if progress::tracer_unlocked(&self.profile, v as usize) {
                    break;
                }
            }
            self.profile.settings.set(k, v);
        } else if dir == 0 {
            self.profile.settings.step(k, 1);
        } else {
            self.profile.settings.step(k, dir);
        }
        if self.profile.settings.get(k) != before {
            self.settings_dirty = true;
            self.dirty = true;
            cmds.push(Command::SettingChanged(k));
        }
    }

    fn activate_quiet(&mut self, act: Act, cmds: &mut Vec<Command>) {
        match act {
            Act::Play => self.go(Screen::SongSelect, cmds),
            Act::Tutorial => {
                if let Some(i) = self.songs.iter().position(|s| s.tutorial) {
                    self.start(i, Difficulty::Easy, true, cmds);
                }
            }
            Act::Settings => {
                self.settings_dirty = false;
                self.go(Screen::Settings, cmds)
            }
            Act::PrevSong | Act::NextSong => {
                let n = self.songs.len();
                self.song = if act == Act::NextSong { (self.song + 1) % n } else { (self.song + n - 1) % n };
                if !progress::difficulty_unlocked(&self.profile, &self.songs[self.song], self.difficulty) {
                    self.difficulty = Difficulty::Hard;
                }
                self.dirty = true;
                cmds.push(Command::Preview(self.preview()));
            }
            Act::Diff(d) => {
                self.difficulty = d;
                self.dirty = true;
            }
            Act::NoFail => {
                self.no_fail = !self.no_fail;
                self.dirty = true;
            }
            Act::Start => {
                let s = &self.songs[self.song];
                if progress::song_unlocked(&self.profile, s) && progress::difficulty_unlocked(&self.profile, s, self.difficulty) {
                    self.start(self.song, self.difficulty, self.no_fail, cmds);
                }
            }
            Act::Back => {
                if self.screen == Screen::Settings && self.settings_dirty {
                    self.settings_dirty = false;
                    cmds.push(Command::SaveProfile);
                }
                self.go(Screen::Title, cmds);
            }
            Act::Resume => {
                cmds.push(Command::Resume);
                self.go(Screen::Playing, cmds);
            }
            Act::Restart | Act::Retry => {
                if let Some((s, d, nf)) = self.current {
                    self.start(s, d, nf, cmds);
                }
            }
            Act::QuitSong => {
                cmds.push(Command::QuitSong);
                self.go(Screen::SongSelect, cmds);
            }
            Act::ToSongSelect => self.go(Screen::SongSelect, cmds),
            Act::ApplyOffset => {
                if let Some(hint) = self.result.as_ref().and_then(|(r, _)| r.offset_hint()) {
                    let v = self.profile.settings.get(Key::InputOffset) + hint;
                    self.profile.settings.set(Key::InputOffset, v);
                    self.offset_applied = true;
                    self.dirty = true;
                    cmds.push(Command::SettingChanged(Key::InputOffset));
                    cmds.push(Command::SaveProfile);
                }
            }
            Act::Dec(k) => self.change_setting(k, -1, cmds),
            Act::Inc(k) => self.change_setting(k, 1, cmds),
            Act::Toggle(k) => self.change_setting(k, 0, cmds),
        }
    }

    // ---- Layouts -------------------------------------------------------

    fn build_layout(&self) -> Layout<Act> {
        match self.screen {
            Screen::Title => self.title_layout(),
            Screen::SongSelect => self.select_layout(),
            Screen::Settings => self.settings_layout(),
            Screen::Paused => self.pause_layout(),
            Screen::Results => self.results_layout(),
            Screen::Playing => Layout::new(0.0, 0.0),
        }
    }

    fn title_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.4, 0.95);
        l.label("PULSEFIRE", 0.0, 0.40, ui::TITLE_PX, Align::Centre, ui::ACCENT);
        l.label("SHOOT TO THE BEAT", 0.0, 0.21, ui::BODY_PX, Align::Centre, ui::DIM);
        l.button(Act::Play, Rect::new(0.0, 0.04, 0.56, 0.12), "PLAY", true, ButtonLook::Primary);
        let has_tut = self.songs.iter().any(|s| s.tutorial);
        let tut = if self.profile.tutorial_done { "TUTORIAL  *" } else { "TUTORIAL" };
        l.button(Act::Tutorial, Rect::new(0.0, -0.11, 0.56, 0.1), tut, has_tut, ButtonLook::Normal);
        l.button(Act::Settings, Rect::new(0.0, -0.24, 0.56, 0.1), "SETTINGS", true, ButtonLook::Normal);
        l.label(format!("* {}", self.profile.total_stars()), -0.66, -0.37, ui::BODY_PX, Align::Left, ui::GOLD);
        l.label("TRIGGER SELECT   B/Y BACK", 0.66, -0.38, ui::SMALL_PX, Align::Right, ui::DIM);
        l
    }

    fn select_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.0);
        let p = &self.profile;
        let s = &self.songs[self.song];
        let unlocked = progress::song_unlocked(p, s);
        l.label("SELECT SONG", -0.76, 0.47, ui::SMALL_PX, Align::Left, ui::DIM);
        l.label(format!("{} / {}", self.song + 1, self.songs.len()), 0.0, 0.47, ui::SMALL_PX, Align::Centre, ui::DIM);
        l.label(format!("* {}", p.total_stars()), 0.76, 0.47, ui::SMALL_PX, Align::Right, ui::GOLD);
        l.button(Act::PrevSong, Rect::new(-0.71, 0.22, 0.1, 0.32), "<", true, ButtonLook::Normal);
        l.button(Act::NextSong, Rect::new(0.71, 0.22, 0.1, 0.32), ">", true, ButtonLook::Normal);
        let accent = if unlocked { s.accent } else { [0.2, 0.2, 0.25] };
        l.fill(Rect::new(0.0, 0.385, 1.1, 0.012), accent, 1.0);
        let title_col = if unlocked { [1.0, 1.0, 1.0] } else { ui::DIM };
        l.label(s.title.to_uppercase(), 0.0, 0.34, ui::HEAD_PX * 1.1, Align::Centre, title_col);
        let tag = if s.tutorial { "   TUTORIAL" } else { "" };
        l.label(format!("{:.0} BPM   {}{}", s.bpm, mmss(s.secs), tag), 0.0, 0.20, ui::BODY_PX, Align::Centre, ui::DIM);
        if unlocked {
            l.label(format!("* {} / 12", p.song_stars(s.id)), 0.0, 0.10, ui::BODY_PX, Align::Centre, ui::GOLD);
        } else {
            let need = s.unlock_stars - p.total_stars();
            l.label(format!("@ LOCKED: {need} MORE * NEEDED"), 0.0, 0.10, ui::BODY_PX, Align::Centre, ui::WARN);
        }
        for (i, d) in Difficulty::ALL.into_iter().enumerate() {
            let x = -0.48 + 0.32 * i as f32;
            let open = unlocked && progress::difficulty_unlocked(p, s, d);
            let look = if d == self.difficulty { ButtonLook::Selected } else { ButtonLook::Normal };
            l.button(Act::Diff(d), Rect::new(x, -0.06, 0.30, 0.09), diff_label(d), open, look);
            match p.record(s.id, d) {
                Some(r) if r.plays > 0 => {
                    let fc = if r.full_combo { " FC" } else { "" };
                    let nf = if r.no_fail { " NF" } else { "" };
                    l.label(format!("{}{}{}", r.grade.label(), fc, nf), x, -0.115, ui::SMALL_PX, Align::Centre, ui::GOLD);
                    l.label(pct(r.acc_bp), x, -0.172, ui::SMALL_PX, Align::Centre, ui::DIM);
                }
                _ if d == Difficulty::Expert && unlocked && !open => {
                    l.label("CLEAR HARD", x, -0.115, ui::SMALL_PX, Align::Centre, ui::DIM)
                }
                _ => l.label("-", x, -0.115, ui::SMALL_PX, Align::Centre, ui::DIM),
            }
        }
        let nf = if self.no_fail { "NO-FAIL ON" } else { "NO-FAIL OFF" };
        let nf_look = if self.no_fail { ButtonLook::Selected } else { ButtonLook::Normal };
        l.button(Act::NoFail, Rect::new(-0.40, -0.305, 0.58, 0.1), nf, unlocked, nf_look);
        let can_play = unlocked && progress::difficulty_unlocked(p, s, self.difficulty);
        l.button(Act::Start, Rect::new(0.34, -0.305, 0.56, 0.13), "PLAY", can_play, ButtonLook::Primary);
        l.button(Act::Back, Rect::new(-0.62, -0.435, 0.26, 0.07), "BACK", true, ButtonLook::Normal);
        l
    }

    fn settings_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.5, 1.2);
        let s = &self.profile.settings;
        l.label("SETTINGS", -0.70, 0.56, ui::HEAD_PX, Align::Left, ui::ACCENT);
        let pitch = 0.062;
        for (i, &k) in self.visible_keys.iter().take(14).enumerate() {
            let y = 0.43 - pitch * i as f32;
            l.label(k.label(), -0.70, y + 0.023, ui::SMALL_PX, Align::Left, ui::TEXT);
            if k.is_toggle() && k != Key::DominantHand {
                let look = if s.flag(k) { ButtonLook::Selected } else { ButtonLook::Normal };
                l.button(Act::Toggle(k), Rect::new(0.32, y, 0.40, 0.05), s.display(k), true, look);
            } else {
                l.button(Act::Dec(k), Rect::new(0.07, y, 0.09, 0.05), "-", true, ButtonLook::Normal);
                l.button(Act::Inc(k), Rect::new(0.57, y, 0.09, 0.05), "+", true, ButtonLook::Normal);
                l.label(s.display(k), 0.32, y + 0.023, ui::SMALL_PX, Align::Centre, ui::GOLD);
            }
        }
        l.button(Act::Back, Rect::new(0.0, -0.53, 0.6, 0.08), "SAVE + BACK", true, ButtonLook::Primary);
        l
    }

    fn pause_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.2, 0.8);
        l.label("PAUSED", 0.0, 0.34, ui::HEAD_PX * 1.4, Align::Centre, ui::ACCENT);
        if let Some((s, d, nf)) = self.current {
            let t = format!("{} - {}{}", self.songs[s].title.to_uppercase(), diff_label(d), if nf { " NF" } else { "" });
            l.label(t, 0.0, 0.20, ui::SMALL_PX, Align::Centre, ui::DIM);
        }
        l.button(Act::Resume, Rect::new(0.0, 0.05, 0.5, 0.12), "RESUME", true, ButtonLook::Primary);
        l.button(Act::Restart, Rect::new(0.0, -0.11, 0.5, 0.1), "RESTART", true, ButtonLook::Normal);
        l.button(Act::QuitSong, Rect::new(0.0, -0.24, 0.5, 0.1), "QUIT SONG", true, ButtonLook::Normal);
        l.label("RESUME REWINDS 2 BEATS", 0.0, -0.32, ui::SMALL_PX, Align::Centre, ui::DIM);
        l
    }

    fn results_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.15);
        let Some((r, prog)) = &self.result else { return l };
        let s = &self.songs[r.song];
        let head = format!("{} - {}{}", s.title.to_uppercase(), diff_label(r.difficulty), if r.no_fail { " - NO-FAIL" } else { "" });
        l.label(head, 0.0, 0.53, ui::SMALL_PX, Align::Centre, ui::DIM);
        // The grade letter itself is drawn animated in `build`.
        if r.cleared() {
            let stars = progress::stars_for(r.grade, r.no_fail);
            for i in 0..3u8 {
                let c = if i < stars { ui::GOLD } else { [0.18, 0.18, 0.22] };
                l.label("*", -0.57 + 0.12 * f32::from(i), -0.04, ui::HEAD_PX, Align::Centre, c);
            }
        } else {
            l.label("FAILED", -0.45, -0.04, ui::HEAD_PX, Align::Centre, ui::WARN);
        }
        let x = -0.20;
        l.label("SCORE", x, 0.43, ui::SMALL_PX, Align::Left, ui::DIM);
        l.label(format!("{}", r.score), x, 0.365, ui::HEAD_PX * 1.3, Align::Left, [1.0, 1.0, 1.0]);
        l.label(format!("ACCURACY  {}", pct(r.acc_bp)), x, 0.22, ui::BODY_PX, Align::Left, ui::TEXT);
        l.label(format!("MAX COMBO {}", r.max_combo), x, 0.15, ui::BODY_PX, Align::Left, ui::TEXT);
        let mut badges = Vec::new();
        if r.perfect_run {
            badges.push("PERFECT RUN");
        } else if r.full_combo {
            badges.push("FULL COMBO");
        }
        if prog.new_best {
            badges.push("NEW BEST!");
        }
        l.label(badges.join("  "), x, 0.08, ui::SMALL_PX, Align::Left, ui::GOLD);
        let [pf, gr, gd, ms, mh, st] = r.counts;
        l.label(format!("PERFECT {pf}  GREAT {gr}"), x, 0.02, ui::SMALL_PX, Align::Left, ui::TEXT);
        l.label(format!("GOOD {gd}  MISS {ms}"), x, -0.03, ui::SMALL_PX, Align::Left, ui::TEXT);
        l.label(format!("MINES HIT {mh}  STRAYS {st}"), x, -0.08, ui::SMALL_PX, Align::Left, ui::DIM);
        if let Some((mean, sd)) = r.timing_ms {
            let side = if mean >= 0.5 { "LATE" } else if mean <= -0.5 { "EARLY" } else { "" };
            l.label(format!("AVG {mean:+.0} MS {side}  SD {sd:.0}"), x, -0.13, ui::SMALL_PX, Align::Left, ui::DIM);
        }
        let mut y = -0.20;
        let mut news = Vec::new();
        if prog.stars_gained > 0 {
            news.push(format!("+{} *  TOTAL {}", prog.stars_gained, self.profile.total_stars()));
        }
        for &i in &prog.songs_unlocked {
            news.push(format!("UNLOCKED: {}", self.songs[i].title.to_uppercase()));
        }
        if prog.expert_unlocked {
            news.push(format!("EXPERT UNLOCKED: {}", s.title.to_uppercase()));
        }
        for &i in &prog.tracers_unlocked {
            news.push(format!("NEW TRACER COLOUR: {}", TRACER_COLOURS[i].0));
        }
        for n in news.iter().take(3) {
            l.label(n.as_str(), 0.0, y, ui::SMALL_PX, Align::Centre, ui::GOLD);
            y -= 0.05;
        }
        if let Some(h) = r.offset_hint() {
            let text = if self.offset_applied {
                format!("INPUT OFFSET NOW {:+} MS", self.profile.settings.get(Key::InputOffset))
            } else {
                format!("SET INPUT OFFSET {h:+} MS")
            };
            l.button(Act::ApplyOffset, Rect::new(0.0, -0.40, 1.24, 0.07), text, !self.offset_applied, ButtonLook::Normal);
        }
        l.button(Act::Retry, Rect::new(-0.33, -0.51, 0.6, 0.1), "RETRY", true, ButtonLook::Normal);
        l.button(Act::ToSongSelect, Rect::new(0.33, -0.51, 0.6, 0.1), "SONG SELECT", true, ButtonLook::Primary);
        l
    }

    // ---- Rendering -----------------------------------------------------

    /// Appends the current menu's boxes (nothing while playing).
    pub fn build(&self, out: &mut Vec<Quad>) {
        if self.screen == Screen::Playing {
            return;
        }
        let flash = self.flash.filter(|(_, t0)| self.t - t0 < FLASH_SECS);
        let state = |i: usize| {
            let b = &self.layout.buttons[i];
            ButtonState {
                hovered: self.hover.contains(&Some(i)),
                focused: self.focus == Some(i),
                flash: flash.filter(|(a, _)| *a == b.act).map_or(0.0, |(_, t0)| (1.0 - (self.t - t0) / FLASH_SECS) as f32),
            }
        };
        ui::render(&self.pose, &self.layout, state, out);
        if self.screen == Screen::Results {
            if let Some((r, _)) = &self.result {
                // Grade slams in over 250 ms from 2.2x.
                let k = ((self.t - self.results_t0) / 0.25).clamp(0.0, 1.0) as f32;
                let ease = 1.0 - (1.0 - k) * (1.0 - k);
                let colour = match r.grade {
                    pulsefire_core::score::Grade::F => ui::WARN,
                    pulsefire_core::score::Grade::S | pulsefire_core::score::Grade::SPlus => ui::GOLD,
                    _ => ui::ACCENT,
                };
                let px = 0.032 * (2.2 - 1.2 * ease);
                let lab = Label {
                    text: r.grade.label().into(),
                    x: -0.45,
                    y: 0.20 + px * 3.5,
                    px,
                    align: Align::Centre,
                    colour,
                    scale: 1.0,
                };
                ui::text_quads(&self.pose, &lab, 0.016, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::tests::{run, songs};
    use pulsefire_core::geom::v3;
    use pulsefire_core::score::Grade;

    const HEAD: Vec3 = v3(0.0, 1.6, 0.0);

    struct Driver {
        fe: FrontEnd,
        t: f64,
        cmds: Vec<Command>,
    }

    impl Driver {
        fn new() -> Driver {
            let mut d = Driver { fe: FrontEnd::new(Profile::default(), songs()), t: 0.0, cmds: Vec::new() };
            d.frame(MenuInput::default());
            d
        }
        fn frame(&mut self, input: MenuInput) {
            self.t += 1.0 / 90.0;
            self.fe.update(self.t, HEAD, 0.0, &input, &mut self.cmds);
        }
        fn ray_at(&self, act: Act) -> Ray {
            let l = self.fe.layout();
            let b = &l.buttons[l.find(act).unwrap_or_else(|| panic!("{act:?} not on {:?}", self.fe.screen()))];
            let target = self.fe.pose().to_world(v3(b.rect.x, b.rect.y, 0.0));
            Ray { origin: HEAD + v3(0.2, -0.3, 0.0), dir: target - (HEAD + v3(0.2, -0.3, 0.0)) }
        }
        /// Point the right hand at a button, then pull the trigger.
        fn click(&mut self, act: Act) {
            self.frame(MenuInput::default());
            let ray = self.ray_at(act);
            self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
            self.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
            self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        }
        fn take(&mut self) -> Vec<Command> {
            std::mem::take(&mut self.cmds).into_iter().filter(|c| !matches!(c, Command::Feedback { .. })).collect()
        }
    }

    #[test]
    fn title_to_song_select_to_play_and_results() {
        let mut d = Driver::new();
        assert_eq!(d.fe.screen(), Screen::Title);
        d.click(Act::Play);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!(d.take(), vec![Command::Preview(Some(1))]);
        d.click(Act::NextSong);
        d.click(Act::Diff(Difficulty::Hard));
        d.click(Act::Start);
        assert_eq!(d.fe.screen(), Screen::Playing);
        let c = d.take();
        assert!(c.contains(&Command::StartSong { song: 2, difficulty: Difficulty::Hard, no_fail: false }), "{c:?}");
        assert!(c.contains(&Command::Preview(None)));
        // Pause, resume, pause, restart.
        d.fe.pause(&mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Paused);
        d.click(Act::Resume);
        assert_eq!(d.take(), vec![Command::Resume]);
        d.fe.pause(&mut d.cmds);
        d.click(Act::Restart);
        assert!(d.take().contains(&Command::StartSong { song: 2, difficulty: Difficulty::Hard, no_fail: false }));
        // Finish with an S: 3 stars, results shown, save requested.
        d.fe.song_finished(run(2, Difficulty::Hard, Grade::S, 9_000, false), &mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Results);
        assert_eq!(d.take(), vec![Command::SaveProfile]);
        assert_eq!(d.fe.profile.total_stars(), 3);
        assert!(d.fe.result().unwrap().1.expert_unlocked);
        // Offset hint: mean +15.4 ms late -> +15.
        d.click(Act::ApplyOffset);
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 15);
        assert!(d.take().contains(&Command::SaveProfile));
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::ApplyOffset).unwrap()].enabled, "applied once");
        d.click(Act::Retry);
        assert!(d.take().contains(&Command::StartSong { song: 2, difficulty: Difficulty::Hard, no_fail: false }));
    }

    #[test]
    fn locked_songs_and_expert_cannot_start() {
        let mut d = Driver::new();
        d.click(Act::Play);
        for _ in 0..2 {
            d.click(Act::NextSong);
        }
        assert_eq!(d.fe.selected_song(), 3);
        let c = d.take();
        assert_eq!(c.last(), Some(&Command::Preview(None)), "no preview for a locked song");
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::Start).unwrap()].enabled);
        // Pressing a disabled button gives denied feedback and does nothing.
        d.click(Act::Start);
        assert!(d.cmds.contains(&Command::Feedback { hand: Some(Hand::Right), kind: Feedback::Denied }));
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        d.click(Act::PrevSong);
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::Diff(Difficulty::Expert)).unwrap()].enabled);
        assert!(l.labels.iter().any(|x| x.text == "CLEAR HARD"));
    }

    #[test]
    fn settings_adjust_with_repeat_and_save_on_back() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        assert_eq!(d.fe.screen(), Screen::Settings);
        let ray = d.ray_at(Act::Inc(Key::InputOffset));
        d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        d.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 1);
        // Hold for one second at 90 Hz: 0.4 s delay then every 60 ms.
        for _ in 0..90 {
            d.frame(MenuInput { rays: [None, Some(ray)], trigger_held: [false, true], ..Default::default() });
        }
        let v = d.fe.profile.settings.get(Key::InputOffset);
        assert!((10..=12).contains(&v), "repeat gave {v}");
        d.click(Act::Toggle(Key::Seated));
        assert!(d.fe.profile.settings.flag(Key::Seated));
        // Tracer colours are locked at 0 stars: + does nothing.
        d.click(Act::Inc(Key::TracerColour));
        assert_eq!(d.fe.profile.settings.get(Key::TracerColour), 0);
        d.take();
        d.click(Act::Back);
        assert_eq!(d.take(), vec![Command::SaveProfile]);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn settings_screen_lists_only_host_keys() {
        let mut d = Driver::new();
        d.fe.set_visible_settings(&[Key::InputOffset, Key::Seated]);
        d.click(Act::Settings);
        let l = d.fe.layout();
        assert!(l.find(Act::Inc(Key::InputOffset)).is_some());
        assert!(l.find(Act::Toggle(Key::Seated)).is_some());
        assert!(l.find(Act::Inc(Key::Haptics)).is_none());
    }

    #[test]
    fn stick_focus_navigation_and_back_button() {
        let mut d = Driver::new();
        // Confirm with nothing focused presses the primary button.
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        d.frame(MenuInput::default());
        // Focus starts on PLAY; down-left reaches BACK via geometry.
        d.frame(MenuInput { stick: [0.0, -1.0], ..Default::default() });
        let f = d.fe.focus.unwrap();
        assert_eq!(d.fe.layout().buttons[f].act, Act::Start);
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        assert_eq!(d.fe.layout().buttons[d.fe.focus.unwrap()].act, Act::Start, "stick must re-arm");
        d.frame(MenuInput::default());
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        assert_eq!(d.fe.layout().buttons[d.fe.focus.unwrap()].act, Act::NoFail);
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn tutorial_runs_no_fail_and_marks_done() {
        let mut d = Driver::new();
        d.click(Act::Tutorial);
        assert!(d.take().contains(&Command::StartSong { song: 0, difficulty: Difficulty::Easy, no_fail: true }));
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::B, 100, true), &mut d.cmds);
        assert!(d.fe.profile.tutorial_done);
    }

    #[test]
    fn every_screen_renders_inside_its_panel_and_pointer_tracks() {
        let mut d = Driver::new();
        let mut out = Vec::new();
        let mut check = |d: &mut Driver| {
            out.clear();
            d.frame(MenuInput::default());
            d.fe.build(&mut out);
            assert!(out.len() > 50, "{:?} drew {}", d.fe.screen(), out.len());
            let pose = d.fe.pose();
            let l = d.fe.layout();
            for lab in &l.labels {
                let w = crate::font::text_width(&lab.text) as f32 * lab.px;
                let x0 = match lab.align {
                    Align::Left => lab.x,
                    Align::Centre => lab.x - w / 2.0,
                    Align::Right => lab.x - w,
                };
                assert!(x0 >= -l.w / 2.0 - 1e-3 && x0 + w <= l.w / 2.0 + 1e-3, "{:?}: '{}' overflows", d.fe.screen(), lab.text);
                assert!(lab.y <= l.h / 2.0 && lab.y - 7.0 * lab.px >= -l.h / 2.0, "'{}' off panel vertically", lab.text);
            }
            for b in &l.buttons {
                let w = crate::font::text_width(&b.text) as f32 * ui::button_px(b.rect);
                assert!(7.0 * ui::button_px(b.rect) <= b.rect.hh * 2.0, "button '{}' text too tall", b.text);
                assert!(w <= b.rect.hw * 2.0 + 1e-3, "button '{}' text too wide", b.text);
                assert!(b.rect.x.abs() + b.rect.hw <= l.w / 2.0 + 1e-3 && b.rect.y.abs() + b.rect.hh <= l.h / 2.0 + 1e-3);
            }
            for q in &out {
                assert!(q.pos.iter().all(|v| v.is_finite()));
                assert!((v3(q.pos[0], q.pos[1], q.pos[2]) - pose.centre).len() < 1.2);
            }
        };
        check(&mut d);
        d.click(Act::Play);
        check(&mut d);
        d.click(Act::Back);
        d.click(Act::Settings);
        check(&mut d);
        d.click(Act::Back);
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.pause(&mut d.cmds);
        check(&mut d);
        let mut r = run(1, Difficulty::Normal, Grade::SPlus, 123_456, false);
        r.full_combo = true;
        d.fe.song_finished(r, &mut d.cmds);
        check(&mut d);
        // Laser ends on the panel when pointing at a button.
        let ray = d.ray_at(Act::Retry);
        d.frame(MenuInput { rays: [Some(ray), None], ..Default::default() });
        let (_, end, over) = d.fe.pointers()[0].unwrap();
        assert!(over);
        let (x, y, _) = d.fe.pose().hit(Ray { origin: HEAD, dir: end - HEAD }).unwrap();
        let l = d.fe.layout();
        assert_eq!(l.button_at(x, y), l.find(Act::Retry));
    }

    #[test]
    fn panel_follows_when_player_turns_away() {
        let mut d = Driver::new();
        let c0 = d.fe.pose().centre;
        d.fe.update(1.0, HEAD, 0.5, &MenuInput::default(), &mut d.cmds);
        assert_eq!(d.fe.pose().centre, c0, "small turns keep the panel still");
        d.fe.update(1.1, HEAD, 1.5, &MenuInput::default(), &mut d.cmds);
        assert!((d.fe.pose().yaw - 1.5).abs() < 1e-6);
    }
}
