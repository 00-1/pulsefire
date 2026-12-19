//! A player who does anything at any time. Seeded random presses, shots,
//! buttons, sleeping controllers, focus, tracking and audio losses, whole
//! songs by the bot, and the app closed and opened again from its own saves.
//!
//! After every frame the picture must be finite; every save must read back
//! unchanged and never lose stars; and from wherever a run ends, a healthy
//! headset must lead back to the title. Debug assertions and overflow
//! checks are on, so a wrong sum anywhere in the app fails too.
//!
//! A failure names its seed and the last things done. Play one seed again:
//! `MONKEY_SEED=7 cargo test --lib monkey::one`. Many: `MONKEY_SEEDS=200`.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::Arc;

use pulsefire_core::calibration::AudioRoute;
use pulsefire_core::clock::Anchor;
use pulsefire_game::menu::players::PLAYERS;
use pulsefire_game::{Act, Profile, Screen};

use crate::app::{App, Host, Input, ReplayReader, ReplayWriter, Shot};
use crate::game::{Cue, HandPose};
use crate::harness::{Driver, SimHost};
use crate::math;

const S: usize = 90;
const RATE: i64 = 48_000;
const FRAME_NS: i64 = 11_111_111;

/// Formats first: the line may name the monkey's own state.
macro_rules! note {
    ($m:expr, $($what:tt)+) => {{
        let line = format!($($what)+);
        $m.note(&line);
    }};
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
    }
}

/// The simulated host with one save per player slot, as on disk.
struct Disk<'a> {
    sim: &'a mut SimHost,
    slots: &'a mut [String; PLAYERS],
    last: &'a mut usize,
    /// Slots that were not loaded: nothing of theirs may be touched.
    kept: [bool; PLAYERS],
}

impl Host for Disk<'_> {
    fn post(&mut self, req: crate::transport::Request) -> u32 {
        self.sim.post(req)
    }
    fn next_entrance(&self) -> Option<pulsefire_audio::mixer::BossEntrance> {
        self.sim.next_entrance()
    }
    fn revise_warnings(&mut self, gen: u32, events: Arc<[pulsefire_audio::mixer::FrameEvent]>) {
        self.sim.revise_warnings(gen, events);
    }
    fn hit_bodies(&self) -> Option<Arc<pulsefire_audio::mixer::MixerControls>> {
        self.sim.hit_bodies()
    }
    fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Sfx(c) => assert!(c.gain.is_finite() && c.pan.is_finite(), "{cue:?}"),
            Cue::Hold { amplitude, .. } | Cue::Accent { amplitude, .. } | Cue::Haptic { amplitude, .. } | Cue::Pulse { amplitude, .. } => {
                assert!((0.0..=1.0).contains(&amplitude), "{cue:?}");
            }
        }
        self.sim.cue(cue);
    }
    fn day(&self) -> u32 {
        self.sim.day
    }
    fn saves_allowed(&self, player: usize) -> bool {
        !self.kept[player]
    }
    fn save_profile(&mut self, player: usize, p: &Profile) {
        assert!(!self.kept[player], "slot {player} must be left alone");
        let text = p.to_text();
        let back = Profile::parse(&text).unwrap_or_else(|e| panic!("a save that does not load: {e:?}\n{text}"));
        assert_eq!(back.to_text(), text, "a save that loads as something else");
        if let Ok(old) = Profile::parse(&self.slots[player]) {
            assert!(p.total_stars() >= old.total_stars(), "stars lost: {} to {}", old.total_stars(), p.total_stars());
        }
        self.slots[player] = text;
    }
    fn player_changed(&mut self, player: usize) {
        *self.last = player;
    }
    fn clear_player(&mut self, player: usize) {
        assert!(!self.kept[player], "slot {player} must be left alone");
        self.slots[player] = String::new();
    }
    fn volumes(&mut self, m: f32, s: f32) {
        self.sim.volumes(m, s);
    }
    fn lowpass(&mut self, hz: f32, ms: f32) {
        self.sim.lowpass(hz, ms);
    }
    fn mute_warnings(&mut self) {
        self.sim.mute_warnings();
    }
    fn save_replay(&mut self, name: &str, encode: ReplayWriter) {
        self.sim.save_replay(name, encode);
    }
    fn replay_reader(&mut self, name: &str) -> ReplayReader {
        self.sim.replay_reader(name)
    }
}

/// What the player and headset do in one frame; the default is a healthy
/// headset and idle hands.
#[derive(Clone, Copy, Default)]
struct Frame {
    shots: [bool; 2],
    back: bool,
    confirm: bool,
    confirm_held: bool,
    menu: bool,
    stick: [f32; 2],
    held: [bool; 2],
}

struct Monkey {
    d: Driver,
    rng: Rng,
    slots: [String; PLAYERS],
    last: usize,
    kept: [bool; PLAYERS],
    log: VecDeque<String>,
    head: [f32; 3],
    yaw: f32,
    /// Controllers asleep.
    asleep: [bool; 2],
    head_lost: bool,
    no_clock: bool,
    epoch: u32,
    /// Screens met, each with the most tiles it drew (digits and words).
    seen: Vec<(Screen, usize)>,
}

impl Monkey {
    fn new(seed: u64, slots: [String; PLAYERS]) -> Monkey {
        let mut m = Monkey {
            d: Driver::new(Profile::default()),
            rng: Rng(seed),
            slots,
            last: 0,
            kept: [false; PLAYERS],
            log: VecDeque::new(),
            head: [0.0, 1.6, 0.0],
            yaw: 0.0,
            asleep: [false; 2],
            head_lost: false,
            no_clock: false,
            epoch: 1,
            seen: Vec::new(),
        };
        m.open();
        m
    }

    /// The app started from what is on disk.
    fn open(&mut self) {
        let load = |t: &String| Profile::parse(t).unwrap_or_default();
        let slots: [Profile; PLAYERS] = std::array::from_fn(|i| load(&self.slots[i]));
        self.d.app = App::new(slots[self.last].clone(), RATE as u32);
        self.d.app.wait_for_songs();
        self.d.app.fe.set_players(self.last, slots);
        self.d.app.fe.set_player_saves(self.kept.map(|k| !k));
        // As on the headset: an empty slot opens on the first launch.
        self.d.app.fe.set_guided(true);
    }

    fn note(&mut self, what: &str) {
        let line = format!("{:9.2} s {:?}: {what}", self.d.t_ns as f64 / 1e9, self.d.screen());
        if self.log.len() == 40 {
            self.log.pop_front();
        }
        self.log.push_back(line);
    }

    fn app(&mut self, f: impl FnOnce(&mut App, &mut Disk)) {
        let d = &mut self.d;
        f(&mut d.app, &mut Disk { sim: &mut d.host, slots: &mut self.slots, last: &mut self.last, kept: self.kept });
    }

    fn hand(&self, h: usize) -> [f32; 3] {
        let side = if h == 0 { -0.2 } else { 0.2 };
        let (s, c) = self.yaw.sin_cos();
        [self.head[0] + side * c, self.head[1] - 0.4, self.head[2] - side * s]
    }

    fn step(&mut self, f: Frame) {
        self.d.tick_audio();
        let t = self.d.t_ns;
        let presented = self.d.host.deck.mixer.stream_frame();
        let clock = self.d.host.transport.origin_at(presented - 1).filter(|_| !self.no_clock);
        let clock = clock.map(|o| (Anchor { epoch: self.epoch, frame: presented, ns: t, origin: o.origin, rate: RATE as u32 }, o.gen));
        let hands = [0, 1].map(|h| HandPose { pos: self.hand(h), rot: math::quat_look(self.d.aim[h]), valid: !self.asleep[h] });
        let edge = t - self.rng.below(FRAME_NS as usize) as i64;
        let mut shots = Vec::new();
        for h in 0..2 {
            if f.shots[h] && !self.asleep[h] {
                shots.push(Shot { hand: h, pose: hands[h], mono_ns: edge });
            }
        }
        let input = Input {
            t: t as f64 / 1e9,
            now_ns: t,
            display_ns: t + 2 * FRAME_NS,
            frame_ns: FRAME_NS,
            head: self.head,
            head_rot: math::quat_axis_angle([0.0, 1.0, 0.0], self.yaw),
            head_lost: self.head_lost,
            yaw: self.yaw,
            hands,
            aim_tracked: self.asleep.map(|a| !a),
            shots: &shots,
            held: [0, 1].map(|h| f.held[h] && !self.asleep[h]),
            releases: [0, 1].map(|h| (!f.held[h] && !self.asleep[h]).then_some(edge)),
            stick: f.stick,
            confirm: f.confirm.then_some(edge),
            confirm_held: f.confirm_held,
            back: f.back.then_some(edge),
            menu: f.menu,
            clock,
            ..Default::default()
        };
        let d = &mut self.d;
        d.scene.over = 0;
        let mut disk = Disk { sim: &mut d.host, slots: &mut self.slots, last: &mut self.last, kept: self.kept };
        d.app.frame(&input, &mut disk, &mut d.scene);
        // As the XR host does after a frame.
        d.app.take_recentre_cancel();
        if d.app.take_recentre() && d.app.can_recentre() {
            d.app.recentred();
        }
        self.check();
    }

    fn check(&mut self) {
        let screen = self.d.screen();
        let tiles = self.d.scene.lists[crate::mesh::MeshId::Tile as usize].len();
        match self.seen.iter_mut().find(|s| s.0 == screen) {
            Some(s) => s.1 = s.1.max(tiles),
            None => self.seen.push((screen, tiles)),
        }
        let all = self.d.scene.lists.iter().enumerate().flat_map(|(m, l)| l.iter().map(move |i| (m, i)));
        for (mesh, i) in all.chain(self.d.scene.ground.iter().map(|g| (usize::MAX, &g.inst))) {
            // The fourth of `pos` is packed colours, any size.
            let near = i.pos[..3].iter().chain(&i.scale[..3]).all(|v| v.abs() < 1e5);
            let ok = near && [i.pos, i.scale, i.rot, i.color].iter().flatten().all(|v| v.is_finite());
            assert!(ok, "mesh {mesh} drawn at {i:?}");
        }
    }

    /// Turns hand `h` to button `i` of the panel.
    fn aim_at(&mut self, h: usize, i: usize) {
        let fe = &self.d.app.fe;
        let Some(b) = fe.layout().buttons.get(i) else { return };
        let w = fe.pose().to_world(pulsefire_core::geom::Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 });
        let p = self.hand(h);
        self.d.aim[h] = [w.x - p[0], w.y - p[1], w.z - p[2]];
    }

    fn press(&mut self, h: usize, i: usize) {
        self.aim_at(h, i);
        self.step(Frame::default());
        let mut f = Frame::default();
        f.shots[h] = true;
        self.step(f);
    }

    /// A press that keeps the trigger down, as QUIT on pause needs.
    fn hold(&mut self, h: usize, i: usize) {
        self.aim_at(h, i);
        self.step(Frame::default());
        let mut f = Frame::default();
        f.shots[h] = true;
        f.held[h] = true;
        self.step(f);
        for _ in 0..crate::harness::hold_frames() {
            let mut f = Frame::default();
            f.held[h] = true;
            self.step(f);
        }
    }

    fn act(&mut self) {
        let h = self.rng.below(2);
        match self.rng.below(100) {
            0..=44 => {
                let n = self.d.app.fe.layout().buttons.len();
                if self.d.screen() == Screen::Playing || n == 0 {
                    return self.spray();
                }
                let i = self.rng.below(n);
                let act = self.d.app.fe.layout().buttons[i].act;
                note!(self, "press {act:?}");
                self.press(h, i);
            }
            45..=54 => self.spray(),
            55..=59 => {
                let f = Frame { back: self.rng.one_in(3), confirm: self.rng.one_in(2), menu: self.rng.one_in(3), ..Frame::default() };
                note!(self, "back {} confirm {} menu {}", f.back, f.confirm, f.menu);
                self.step(f);
            }
            60..=64 => {
                let stick = [self.rng.unit(), self.rng.unit()].map(|v| v.signum());
                let n = 1 + self.rng.below(60);
                note!(self, "stick {stick:?} for {n}");
                for _ in 0..n {
                    self.step(Frame { stick, confirm_held: stick[0] > 0.0, held: [stick[1] > 0.0; 2], ..Frame::default() });
                }
            }
            65..=72 => self.bot(),
            73..=77 => {
                let n = self.rng.below(6 * S);
                note!(self, "wait {n}");
                for _ in 0..n {
                    self.step(Frame::default());
                }
            }
            78..=80 => {
                self.note("focus lost");
                self.app(|a, host| a.pause(host));
            }
            81..=83 => {
                let secs = self.rng.below(20) as i64;
                note!(self, "away {secs} s");
                self.app(|a, host| a.suspend(host));
                self.d.t_ns += secs * 1_000_000_000;
                self.d.host.day += u32::from(self.rng.one_in(3));
                self.app(|a, host| a.foreground(host));
            }
            84..=86 => {
                self.asleep[h] = !self.asleep[h];
                note!(self, "hand {h} asleep {}", self.asleep[h]);
            }
            87..=88 => {
                self.head_lost = !self.head_lost;
                note!(self, "head lost {}", self.head_lost);
            }
            89..=91 => {
                self.no_clock = !self.no_clock;
                self.epoch += u32::from(!self.no_clock && self.rng.one_in(2));
                note!(self, "no clock {}, epoch {}", self.no_clock, self.epoch);
            }
            92..=93 => {
                let off = self.rng.one_in(2);
                note!(self, "audio off {off}");
                self.d.app.set_audio_off(off);
            }
            94..=95 => {
                let route = AudioRoute::ALL.get(self.rng.below(6)).copied();
                note!(self, "route {route:?}");
                self.app(|a, host| a.set_audio_route(route, host));
            }
            96..=97 => {
                self.head = [self.rng.unit(), 1.4 + 0.4 * self.rng.unit(), self.rng.unit()];
                self.yaw = self.rng.unit() * std::f32::consts::PI;
                note!(self, "moved to {:?}, yaw {}", self.head, self.yaw);
                if self.d.app.can_recentre() {
                    self.d.app.recentred();
                }
            }
            _ => {
                self.note("closed and opened again");
                self.app(|a, host| a.suspend(host));
                // Now and then a slot cannot be read this time.
                for n in 0..PLAYERS {
                    self.kept[n] = self.rng.one_in(6);
                }
                note!(self, "slots kept as they are: {:?}", self.kept);
                self.open();
            }
        }
    }

    /// Wild shots, ahead and all round, some with held triggers.
    fn spray(&mut self) {
        let n = 1 + self.rng.below(2 * S);
        note!(self, "spray {n}");
        for _ in 0..n {
            for h in 0..2 {
                if self.rng.one_in(4) {
                    self.d.aim[h] = [self.rng.unit(), 0.5 * self.rng.unit(), -0.2 - self.rng.unit().abs()];
                }
            }
            let shots = [self.rng.one_in(12), self.rng.one_in(12)];
            let held = [self.rng.one_in(3), self.rng.one_in(3)];
            let confirm = self.rng.one_in(90);
            // A/X would press a menu's focused button; that is `act`'s job.
            let playing = self.d.screen() == Screen::Playing;
            self.step(Frame { shots, held, confirm: confirm && playing, ..Frame::default() });
        }
    }

    /// A good player takes over, often to the end of the song.
    fn bot(&mut self) {
        if !self.d.app.playing() || self.asleep != [false; 2] || self.no_clock {
            return self.spray();
        }
        let n = if self.rng.one_in(3) { 200 * S } else { self.rng.below(20 * S) };
        note!(self, "bot for {n}");
        // The bot's frames bypass `Disk`: take its save from the host.
        self.d.host.saved_profile = Some(String::new());
        for _ in 0..n {
            if !self.d.app.playing() {
                break;
            }
            self.d.scene.over = 0;
            self.d.bot_step();
            self.check();
        }
        if self.d.host.saved_profile.take().is_some_and(|s| !s.is_empty()) {
            let p = self.d.app.fe.profile.clone();
            let n = self.d.app.fe.player();
            if !self.kept[n] {
                self.app(|_, host| host.save_profile(n, &p));
            }
        }
    }

    /// With everything working again, quitting leads to the title.
    fn go_home(&mut self) {
        self.asleep = [false; 2];
        self.head_lost = false;
        self.no_clock = false;
        self.d.app.set_audio_off(false);
        self.note("going home");
        for _ in 0..120 {
            let screen = self.d.screen();
            if screen == Screen::Title {
                return;
            }
            let out = |a: &Act| {
                [Act::QuitSong, Act::StopReplay, Act::EndTour, Act::ToSongSelect, Act::CalSkip, Act::CalDone, Act::Back, Act::Posture(false)]
                    .iter()
                    .position(|o| o == a)
            };
            let buttons = self.d.app.fe.layout().buttons.iter().enumerate();
            let best = buttons.filter(|(_, b)| b.enabled).filter_map(|(i, b)| Some((out(&b.act)?, i))).min();
            match best {
                Some((_, i)) if screen != Screen::Playing => {
                    let act = self.d.app.fe.layout().buttons[i].act;
                    note!(self, "home by {act:?}");
                    if act.needs_hold() {
                        self.hold(1, i);
                    } else {
                        self.press(1, i);
                    }
                }
                _ => self.step(Frame { menu: true, back: screen != Screen::Playing, ..Frame::default() }),
            }
            for _ in 0..S / 2 {
                self.step(Frame::default());
            }
        }
        panic!("no way back to the title from {:?}", self.d.screen());
    }
}

/// Plays `seed` for about `frames`: the screens it met, or what it did
/// before it failed.
fn play(seed: u64, frames: usize, slots: [String; PLAYERS]) -> Result<Vec<(Screen, usize)>, String> {
    let mut m = Monkey::new(seed, slots);
    let end = m.d.t_ns + frames as i64 * FRAME_NS;
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        while m.d.t_ns < end {
            m.act();
        }
        m.go_home();
    }));
    if let Err(e) = run {
        let why = e.downcast_ref::<String>().map(String::as_str).or(e.downcast_ref::<&str>().copied()).unwrap_or("?");
        let mut s = format!("seed {seed}: {why}\n");
        for l in &m.log {
            let _ = writeln!(s, "{l}");
        }
        return Err(s);
    }
    Ok(m.seen)
}

/// Every song open, so that the whole game is in reach.
fn veteran() -> String {
    use pulsefire_core::{chart::Difficulty, score::Grade};
    let mut p = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    for s in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial) {
        for difficulty in Difficulty::ALL {
            p.insert(s.id, pulsefire_game::profile::Record {
                difficulty, chart_hash: 0, score: 1, acc_bp: 9_600, grade: Grade::S,
                full_combo: false, no_fail: false, plays: 1, stars: 2, assist: false,
            });
        }
    }
    p.to_text()
}

/// `n` seeds from `first`, every other one a first launch.
fn many(first: u64) {
    let n = std::env::var("MONKEY_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(4);
    let (mut seen, mut failed) = (Vec::<(Screen, usize)>::new(), Vec::new());
    for seed in first..first + n {
        let slots = if seed % 2 == 0 { [veteran(), String::new(), veteran(), String::new()] } else { Default::default() };
        match play(seed, 240 * S, slots) {
            Ok(s) => seen.extend(s),
            Err(e) => failed.push(e),
        }
    }
    seen.sort_by_key(|&(s, n)| (s as u8, std::cmp::Reverse(n)));
    seen.dedup_by_key(|s| s.0);
    println!("most tiles per screen: {seen:?}");
    assert!(failed.is_empty(), "{} of {n} seeds failed:\n{}", failed.len(), failed.join("\n"));
}

// Four tests so that they run side by side.
#[test]
fn anything_goes_1() {
    many(0);
}
#[test]
fn anything_goes_2() {
    many(1_000);
}
#[test]
fn anything_goes_3() {
    many(2_000);
}
#[test]
fn anything_goes_4() {
    many(3_000);
}

/// `MONKEY_SEED=7`: that seed alone.
#[test]
fn one() {
    let Some(seed) = std::env::var("MONKEY_SEED").ok().and_then(|s| s.parse().ok()) else { return };
    let slots = if seed % 2 == 0 { [veteran(), String::new(), veteran(), String::new()] } else { Default::default() };
    println!("{:?}", play(seed, 240 * S, slots).unwrap_or_else(|e| panic!("{e}")));
}

/// Damage a save as a bad write or a careless edit would.
fn damaged(text: &str, rng: &mut Rng) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(lines.len() - 1) + 1;
        match rng.below(5) {
            0 => drop(lines.remove(at)),
            1 => {
                let l = lines[rng.below(lines.len() - 1) + 1].clone();
                lines.insert(at, l);
            }
            _ => {
                let mut f: Vec<String> = lines[at].split(' ').map(str::to_string).collect();
                let i = rng.below(f.len());
                let odd = ["0", "-1", "255", "65535", "4294967295", "2147483647", "-2147483648", "18446744073709551615", "NaN", "", "x"];
                // Mostly numbers, where a number was.
                if f[i].parse::<f64>().is_ok() || rng.one_in(6) {
                    f[i] = odd[rng.below(odd.len())].into();
                }
                lines[at] = f.join(" ");
            }
        }
        if lines.len() < 3 {
            break;
        }
    }
    lines.join("\n")
}

/// A save that loads, however odd its numbers, must not bring the game down.
#[test]
fn a_damaged_save_is_refused_or_playable() {
    let full = {
        let mut t = veteran();
        t.push_str("career 5 6 7\ndaily 20804 glasswork 1 1 3 4\ntour endless hard 4 900 0\npractice glasswork hard 8 9000 1 8\n");
        t.push_str("medal glasswork hard 3\nmission glasswork hard 7\noffsets bluetooth 40 60\nroute builtin\nseen glasswork\ndrawn glasswork\n");
        t
    };
    Profile::parse(&full).expect("the undamaged save loads");
    let mut rng = Rng(99);
    let mut loaded = 0;
    for seed in 0..400 {
        let text = damaged(&full, &mut rng);
        let Ok(p) = Profile::parse(&text) else { continue };
        let again = Profile::parse(&p.to_text()).unwrap_or_else(|e| panic!("{e:?} on saving\n{text}"));
        assert_eq!(again.to_text(), p.to_text(), "{text}");
        loaded += 1;
        // Playing takes longer: a few of them, for half a minute each.
        if loaded % 12 == 0 {
            let slots = [text.clone(), String::new(), String::new(), String::new()];
            play(seed, 30 * S, slots).unwrap_or_else(|e| panic!("{e}\n{text}"));
        }
    }
    assert!(loaded > 40, "only {loaded} loaded");
}

/// Tiles on the fullest RECORDS page of a player who has won everything.
fn records_tiles(perf_hud: bool) -> usize {
    let mut p = Profile::parse(&veteran()).expect("the veteran's save");
    p.settings.set(pulsefire_game::Key::PerfHud, i32::from(perf_hud));
    for s in pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial) {
        for d in pulsefire_core::chart::Difficulty::ALL {
            p.add_missions(s.id, d, 7);
            p.add_medals(s.id, d, 0xff);
        }
    }
    let text = p.to_text();
    let mut m = Monkey::new(1, std::array::from_fn(|_| text.clone()));
    for _ in 0..2 * S {
        m.step(Frame::default());
    }
    let mut most = 0;
    for act in [Act::Records, Act::Crowns, Act::Crowns].into_iter().chain([Act::RecordFilter; 8]) {
        let i = m.d.app.fe.layout().find(act).unwrap_or_else(|| panic!("no {act:?}"));
        m.press(1, i);
        m.step(Frame::default());
        // Each button in turn, for its line at the foot of the page.
        for i in 0..m.d.app.fe.layout().buttons.len() {
            m.aim_at(1, i);
            m.step(Frame::default());
            most = most.max(m.d.scene.lists[crate::mesh::MeshId::Tile as usize].len());
        }
    }
    most
}

/// RECORDS once left out its last tiles (the monkey found it).
#[test]
fn records_fit_with_everything_won() {
    let most = [false, true].map(records_tiles);
    let room = crate::game::reserve(crate::mesh::MeshId::Tile as usize);
    println!("most tiles on RECORDS without and with the performance display: {most:?} of {room}");
    assert!(most[1] * 10 <= room * 9, "{most:?} of {room} tiles");
}
