//! A player who does anything at any moment: presses every button there is,
//! pauses, takes the headset off, loses a controller, the view or the sound,
//! hands over to another player. Nobody plays like this for long, but every
//! pair of events meets here sooner or later.
//!
//! After every frame: nothing panicked, every number drawn, played or saved
//! is sane, and no list is over its reserve. Every so often the player has
//! had enough and must find the way back to the title by the buttons on
//! show.
//!
//! A failure prints its seed and the last things done. For a longer hunt:
//! `WANDER_SEED=100 WANDER_FRAMES=2000000 cargo test --lib wander`.

use super::*;
use pulsefire_core::calibration::AudioRoute;
use pulsefire_core::chart::Difficulty;
use pulsefire_core::score::Grade;
use pulsefire_game::profile::Record;
use pulsefire_game::Key;

/// splitmix64.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.roll() % n as u64) as usize
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    /// -1..1.
    fn side(&mut self) -> f32 {
        self.below(2001) as f32 / 1000.0 - 1.0
    }
}

struct Wanderer {
    d: Driver,
    dice: Dice,
    seed: u64,
    frames: usize,
    /// The latest things done, for a failure's report.
    diary: std::collections::VecDeque<String>,
    /// Screens seen, by name.
    seen: std::collections::BTreeMap<String, usize>,
    homecomings: usize,
}

impl Drop for Wanderer {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("seed {}, frame {}, on {:?}, after:", self.seed, self.frames, self.d.screen());
            for l in &self.diary {
                eprintln!("  {l}");
            }
        }
    }
}

/// Buttons that lead away from where the player is, towards the title.
fn leads_out(a: Act) -> bool {
    matches!(a, Act::Back | Act::QuitSong | Act::ToSongSelect | Act::EndTour | Act::StopReplay | Act::CalSkip | Act::CalDone)
}

impl Wanderer {
    fn new(seed: u64) -> Wanderer {
        let mut dice = Dice(seed);
        let mut p = Profile::default();
        // Every other player is new; the others have all songs open.
        if seed % 2 == 1 {
            p.tutorial_done = true;
            p.calibrated = true;
            for s in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial) {
                for difficulty in Difficulty::ALL {
                    let r = Record { difficulty, chart_hash: 0, score: 1, acc_bp: 9_600, grade: Grade::S, full_combo: false, no_fail: false, plays: 1, stars: 3, assist: false };
                    p.insert(s.id, r);
                }
            }
            for k in Key::ALL {
                if dice.one_in(3) {
                    let (lo, hi, ..) = k.range();
                    p.settings.set(k, lo + dice.below((hi - lo + 1) as usize) as i32);
                }
            }
        }
        let mut d = Driver::new(p);
        d.host.saved_profile = Some(String::new());
        Wanderer { d, dice, seed, frames: 0, diary: Default::default(), seen: Default::default(), homecomings: 0 }
    }

    fn note(&mut self, what: String) {
        if self.diary.len() == 40 {
            self.diary.pop_front();
        }
        let line = format!("{:>7} {:?}: {what}", self.frames, self.d.screen());
        self.diary.push_back(line);
    }

    /// One frame: the bot's in play if `plays`, else `shots`.
    fn frame(&mut self, plays: bool, shots: &[Shot], aim: [Option<[f32; 3]>; 2]) {
        if plays && self.d.tracked == [true; 2] {
            self.d.bot_step();
        } else {
            self.d.step_hands(shots, aim);
        }
        self.frames += 1;
        // The host's part, as `xr_app` does it.
        let cancelled = self.d.app.take_recentre_cancel();
        if self.d.app.take_recentre() && !cancelled && self.d.app.can_recentre() {
            self.d.app.recentred();
        }
        // A track still being built gets real time to arrive in.
        if self.d.screen() == Screen::Playing && self.d.app.running().is_none() && self.frames % 8 == 0 {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        self.check();
    }

    fn check(&mut self) {
        *self.seen.entry(format!("{:?}", self.d.screen())).or_default() += 1;
        assert!(self.d.peak.1 <= 100, "a mesh list ran over its reserve");
        let ok = |i: &crate::game::Instance| {
            let sane = |v: &[f32], most: f32| v.iter().all(|x| x.is_finite() && x.abs() <= most);
            sane(&i.pos, 1e4) && sane(&i.scale, 1e4) && sane(&i.rot, 100.0) && sane(&i.color, 100.0)
        };
        for (mesh, l) in self.d.scene.lists.iter().enumerate() {
            if let Some(i) = l.iter().find(|i| !ok(i)) {
                panic!("mesh {mesh} drawn with {i:?}");
            }
        }
        if let Some(g) = self.d.scene.ground.iter().find(|g| ![g.inst.pos, g.inst.scale, g.inst.rot, g.inst.color].as_flattened().iter().all(|x| x.is_finite())) {
            panic!("ground drawn with {g:?}");
        }
        if let Some(x) = self.d.buf.iter().find(|x| !x.is_finite() || x.abs() > 1.0) {
            panic!("a sample of {x} in the sound");
        }
        let text = self.d.host.saved_profile.as_mut().expect("kept");
        if !text.is_empty() {
            let back = Profile::parse(text).unwrap_or_else(|e| panic!("a save that does not load: {e:?}\n{text}"));
            assert_eq!(&back.to_text(), text, "a save that loads as another");
            text.clear();
        }
    }

    fn idle(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(false, &[], [None; 2]);
        }
    }

    /// Point at the button of this index and pull the trigger, even if the
    /// panel has changed under the pointer by then.
    fn press(&mut self, i: usize) {
        let fe = &self.d.app.fe;
        let Some(b) = fe.layout().buttons.get(i) else { return };
        let (act, w) = (b.act, fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 }));
        self.note(format!("press {act:?}"));
        let hand = if !self.d.tracked[1] { 0 } else { 1 };
        if !self.d.tracked[hand] {
            return;
        }
        let pos = self.d.hands[hand];
        let aim = [w.x - pos[0], w.y - pos[1], w.z - pos[2]];
        let mut aims = [None; 2];
        aims[hand] = Some(aim);
        self.frame(false, &[], aims);
        let shot = Shot { hand, pose: HandPose { pos, rot: math::quat_look(aim), valid: true }, mono_ns: self.d.t_ns };
        // Some buttons want to be held, most do not mind.
        self.d.held[hand] = self.dice.one_in(4);
        self.frame(false, &[shot], aims);
        if self.d.held[hand] {
            let n = self.dice.below(150);
            self.idle(n);
            self.d.held = [false; 2];
        }
    }

    fn press_any(&mut self) {
        let n = self.d.app.fe.layout().buttons.len();
        if n > 0 {
            let i = self.dice.below(n);
            self.press(i);
        }
    }

    /// Play for a while: well, badly, or not at all.
    fn play(&mut self) {
        let long = self.dice.one_in(6);
        let n = if long { 6000 } else { 1 + self.dice.below(700) };
        let how = self.dice.below(4);
        self.note(format!("{} for {n} frames", ["plays", "plays like a human", "shoots about", "waits"][how]));
        self.d.style = if how == 1 { BotStyle::human(self.dice.roll()) } else { BotStyle::default() };
        self.d.dodges = !self.dice.one_in(3);
        for _ in 0..n {
            if self.d.screen() != Screen::Playing {
                break;
            }
            if how < 2 {
                self.frame(true, &[], [None; 2]);
            } else if how == 2 && self.dice.one_in(12) {
                let hand = self.dice.below(2);
                let aim = [self.dice.side() * 0.6, self.dice.side() * 0.4, -1.0];
                let shot = Shot { hand, pose: HandPose { pos: self.d.hands[hand], rot: math::quat_look(aim), valid: true }, mono_ns: self.d.t_ns };
                let mut aims = [None; 2];
                aims[hand] = Some(aim);
                self.d.held[hand] = self.dice.one_in(2);
                self.d.confirm = self.dice.one_in(20);
                let shots = if self.d.tracked[hand] { &[shot][..] } else { &[] };
                self.frame(false, shots, aims);
            } else {
                self.frame(false, &[], [None; 2]);
            }
        }
        self.d.held = [false; 2];
    }

    /// Something the player did not press.
    fn mishap(&mut self) {
        let n = 1 + self.dice.below(60);
        match self.dice.below(9) {
            0 => {
                self.note(format!("headset off for {n} frames"));
                let Wanderer { d, .. } = self;
                d.app.suspend(&mut d.host);
                for _ in 0..n {
                    d.tick_audio();
                }
                d.app.fe.reanchor();
                d.app.foreground(&mut d.host);
            }
            1 => {
                let hand = self.dice.below(2);
                self.note(format!("controller {hand} sleeps or wakes"));
                self.d.tracked[hand] ^= true;
            }
            2 => {
                self.note(format!("no audio clock for {n} polls"));
                self.d.missing_anchors = n;
            }
            3 => {
                let off = self.dice.one_in(2);
                self.note(format!("audio off: {off}"));
                self.d.app.set_audio_off(off);
            }
            4 => {
                let route = AudioRoute::ALL.get(self.dice.below(6)).copied();
                self.note(format!("sound to {route:?}"));
                let d = &mut self.d;
                d.app.set_audio_route(route, &mut d.host);
            }
            5 => {
                self.note(format!("a hitch of {n} frames"));
                for _ in 0..n {
                    self.d.tick_audio();
                }
            }
            6 => {
                self.note("midnight".into());
                self.d.host.day += 1;
            }
            7 => {
                self.note(format!("view lost for {n} frames, then suspended"));
                self.d.frozen_head = Some(self.d.head);
                self.idle(n);
                let d = &mut self.d;
                d.app.suspend(&mut d.host);
                self.idle(5);
                self.d.frozen_head = None;
                let d = &mut self.d;
                d.app.fe.reanchor();
                d.app.foreground(&mut d.host);
            }
            _ => {
                self.note("recentred".into());
                if self.d.app.can_recentre() {
                    self.d.app.recentred();
                }
            }
        }
    }

    fn act(&mut self) {
        if self.dice.one_in(14) {
            self.mishap();
        }
        if self.dice.one_in(25) {
            self.d.tracked = [true; 2];
        }
        let playing = matches!(self.d.screen(), Screen::Playing | Screen::Replay);
        match self.dice.below(10) {
            0 => {
                self.note("B".into());
                self.d.back = true;
            }
            1 if playing => {
                self.note("menu button".into());
                self.d.menu = true;
            }
            2 => {
                self.d.stick = [self.dice.side().round(), self.dice.side().round()];
                self.note(format!("stick {:?}", self.d.stick));
                self.d.confirm = self.dice.one_in(2);
            }
            _ if self.d.screen() == Screen::Playing => return self.play(),
            _ => self.press_any(),
        }
        // Often at once, sometimes after a look around.
        let n = if self.dice.one_in(3) { self.dice.below(90) } else { self.dice.below(4) };
        self.idle(1 + n);
        self.d.stick = [0.0; 2];
    }

    /// Back to the title with a working headset, by the buttons on show.
    fn go_home(&mut self) {
        self.note("home now".into());
        self.d.tracked = [true; 2];
        self.d.missing_anchors = 0;
        self.d.app.set_audio_off(false);
        for _ in 0..40 {
            self.idle(12);
            match self.d.screen() {
                Screen::Title => {
                    self.homecomings += 1;
                    return;
                }
                Screen::Playing => self.d.menu = true,
                Screen::Replay => self.d.back = true,
                _ => {
                    let out = self.d.app.fe.layout().buttons.iter().position(|b| b.enabled && leads_out(b.act));
                    match out {
                        Some(i) => self.press(i),
                        // Results show their buttons once the count is done.
                        None => self.idle(60),
                    }
                }
            }
        }
        let shown: Vec<_> = self.d.app.fe.layout().buttons.iter().map(|b| (b.act, b.enabled)).collect();
        panic!("no way home from {:?}: {shown:?}", self.d.screen());
    }
}

fn env(name: &str) -> Option<u64> {
    std::env::var(name).ok()?.parse().ok()
}

fn wander(seed: u64) {
    let frames = env("WANDER_FRAMES").unwrap_or(40_000) as usize;
    let mut w = Wanderer::new(seed + env("WANDER_SEED").unwrap_or(0));
    let mut next = 4_000;
    while w.frames < frames {
        w.act();
        if w.frames >= next {
            next = w.frames + 4_000;
            w.go_home();
        }
    }
    println!("seed {}: {} frames, home {} times, {:?}", w.seed, w.frames, w.homecomings, w.seen);
    assert!(w.homecomings >= 3 && w.seen.contains_key("Playing") && w.seen.contains_key("Paused"), "saw too little: {:?}", w.seen);
}

#[test]
fn a_new_player_presses_anything() {
    wander(2);
}

#[test]
fn a_new_player_presses_anything_else() {
    wander(4);
}

#[test]
fn an_old_hand_presses_anything() {
    wander(1);
}

#[test]
fn an_old_hand_presses_anything_else() {
    wander(3);
}
