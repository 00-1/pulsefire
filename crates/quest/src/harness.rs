//! Desktop driver for the whole [`App`]: an ideal audio device (a real
//! `Deck` rendered in lock-step, every frame presented at once), a 90 Hz
//! frame clock, a pointer that presses menu buttons and a perfect bot.
//!
//! Used by the `screenshot` binary to reach every screen through the real
//! menus and gameplay; it has no device dependencies and runs anywhere.

use std::sync::Arc;

use pulsefire_audio::{Mixer, SfxQueue};
use pulsefire_core::chart::{Hand, NoteKind};
use pulsefire_core::clock::Anchor;
use pulsefire_core::geom::Vec3;
use pulsefire_core::judge::TargetState;
use pulsefire_game::{Act, Profile, Screen};

use crate::app::{App, Host, Input, Shot};
use crate::game::{Cue, HandPose, Scene};
use crate::math;
use crate::transport::{Deck, Request, Transport};

pub const RATE: u32 = 48_000;
/// Audio frames per 90 Hz display frame.
pub const STEP: i64 = 533;

/// Frames a trigger stays down for an `Act::needs_hold` button to go through.
pub fn hold_frames() -> usize {
    (pulsefire_game::menu::HOLD_SECS * 90.0).ceil() as usize + 2
}
const NS_PER_FRAME: i64 = 1_000_000_000 / RATE as i64;
/// Right blaster position (it drives the menus).
pub const HAND: [f32; 3] = [0.2, 1.3, -0.3];
/// Left and right blaster positions.
pub const HANDS: [[f32; 3]; 2] = [[-0.2, 1.3, -0.3], HAND];
pub const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

/// How the bot plays. The default is a perfect player: every shot on its
/// note's frame at the target's centre, holds tracked exactly. The noisy
/// fields are deterministic per note (hash of `seed`, song key, note id and sub).
#[derive(Clone, Copy, Debug, Default)]
pub struct BotStyle {
    /// Shot timing error: standard deviation and clamp, ms (+ = late).
    pub jitter_ms: f32,
    pub jitter_max_ms: f32,
    /// Aim error per axis, degrees (standard deviation).
    pub aim_deg: f32,
    /// How far the hand trails a moving hold cursor, ms.
    pub hold_lag_ms: f32,
    /// Hold onset reaction, ms: after a hold's head the hand stays on the
    /// head this long, then chases the cursor at twice its speed until it is
    /// back to `hold_lag_ms` behind (0 = follows at once).
    pub hold_onset_ms: f32,
    /// A free hand points at its next target this long before the shot, ms
    /// (0 = only as it fires).
    pub aim_ahead_ms: f32,
    /// With `aim_ahead_ms`: the free hand swings there, and arrives with the
    /// shot, where it would otherwise jump. For films.
    pub glides: bool,
    /// Per-player habits drawn once from `seed`: a constant aim offset with
    /// this standard deviation per axis (degrees) and a constant timing
    /// offset with this standard deviation (ms), added to every shot.
    pub bias_deg: f32,
    pub bias_ms: f32,
    pub seed: u64,
    pub song_key: u64,
}

impl BotStyle {
    /// A steady human: 12 ms timing spread (clamped to 30 ms), 0.8 degrees
    /// of aim spread, 30 ms behind a moving hold cursor after a 150 ms
    /// onset reaction, and per-player habits (0.4 degree aim bias and 5 ms
    /// timing bias, standard deviations) drawn from `seed`.
    pub fn human(seed: u64) -> BotStyle {
        BotStyle { jitter_ms: 12.0, jitter_max_ms: 30.0, aim_deg: 0.8, hold_lag_ms: 30.0, hold_onset_ms: 150.0, aim_ahead_ms: 0.0, glides: false, bias_deg: 0.4, bias_ms: 5.0, seed, song_key: 0 }
    }

    /// Stable across catalogue reordering. Only shot noise varies by song.
    pub fn for_song(self, id: &str) -> Self {
        let song_key = id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
        Self { song_key, ..self }
    }

    fn shot_noise(self, id: u32, sub: u8, salt: u64) -> (f32, f32) {
        Self { seed: self.seed ^ self.song_key, ..self }.normals(id, sub, salt)
    }

    /// This player's constant (yaw, pitch) aim offset, degrees, and timing
    /// offset, ms.
    pub fn bias(&self) -> (f32, f32, f32) {
        let (a, b) = self.normals(u32::MAX, u8::MAX, 3);
        let (t, _) = self.normals(u32::MAX, u8::MAX, 4);
        (a * self.bias_deg, b * self.bias_deg, t * self.bias_ms)
    }

    /// Frames past a hold's start the hand points at, `tau` frames after it
    /// (the cursor clamps to the head before the start).
    pub fn hold_follow(&self, tau: i64) -> i64 {
        let ms = |v: f32| (v * RATE as f32 / 1000.0) as i64;
        let trail = tau - ms(self.hold_lag_ms);
        let onset = ms(self.hold_onset_ms);
        if onset == 0 {
            return trail;
        }
        trail.min(2 * (tau - onset)).max(0)
    }

    /// Two independent standard normals for (note id, sub, salt).
    fn normals(&self, id: u32, sub: u8, salt: u64) -> (f32, f32) {
        let mut x = self.seed ^ (u64::from(id) << 16) ^ (u64::from(sub) << 8) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut next = || {
            // splitmix64
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        };
        let (u1, u2) = (next().max(1e-12), next());
        let r = (-2.0 * u1.ln()).sqrt();
        let a = std::f64::consts::TAU * u2;
        ((r * a.cos()) as f32, (r * a.sin()) as f32)
    }

    /// Timing error for a target, song frames.
    fn jitter(&self, id: u32, sub: u8) -> i64 {
        if self.jitter_ms == 0.0 && self.bias_ms == 0.0 {
            return 0;
        }
        let ms = (self.shot_noise(id, sub, 1).0 * self.jitter_ms).clamp(-self.jitter_max_ms, self.jitter_max_ms) + self.bias().2;
        (ms * RATE as f32 / 1000.0).round() as i64
    }

    /// No target's timing error is larger, song frames.
    fn most_jitter(&self) -> i64 {
        ((self.jitter_max_ms + self.bias().2.abs()) * RATE as f32 / 1000.0).ceil() as i64 + 1
    }

    /// `d` turned by the aim error for a target.
    fn aim(&self, d: [f32; 3], id: u32, sub: u8) -> [f32; 3] {
        if self.aim_deg == 0.0 && self.bias_deg == 0.0 {
            return d;
        }
        let (a, b) = self.shot_noise(id, sub, 2);
        let (by, bp, _) = self.bias();
        turn(d, a * self.aim_deg + by, b * self.aim_deg + bp)
    }

    /// `d` turned by this player's aim bias only (tracking a hold).
    fn biased(&self, d: [f32; 3]) -> [f32; 3] {
        if self.bias_deg == 0.0 {
            return d;
        }
        let (by, bp, _) = self.bias();
        turn(d, by, bp)
    }
}

/// `d` (never vertical) turned `a` degrees sideways and `b` degrees up/down.
fn turn(d: [f32; 3], a: f32, b: f32) -> [f32; 3] {
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let n = [d[0] / len, d[1] / len, d[2] / len];
    // Two axes perpendicular to the aim.
    let mut u = [-n[2], 0.0, n[0]];
    let ul = (u[0] * u[0] + u[2] * u[2]).sqrt().max(1e-6);
    u = [u[0] / ul, 0.0, u[2] / ul];
    let w = [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]];
    let k = 1f32.to_radians();
    [0, 1, 2].map(|i| n[i] + (a * u[i] + b * w[i]) * k)
}

/// Whether a ray from `from` along `dir` passes a sphere at `centre` by more
/// than `radius`.
fn aims_wide(from: [f32; 3], dir: [f32; 3], centre: [f32; 3], radius: f32) -> bool {
    let d = math::normalize(dir);
    let w = [0, 1, 2].map(|i| centre[i] - from[i]);
    let along = w[0] * d[0] + w[1] * d[1] + w[2] * d[2];
    let off = [0, 1, 2].map(|i| w[i] - d[i] * along.max(0.0));
    (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt() > radius
}

/// Host with an in-process deck; profile and replay saves stay in memory.
pub struct SimHost {
    /// Local calendar day, independent of the monotonic frame clock.
    pub day: u32,
    pub transport: Arc<Transport>,
    pub deck: Deck,
    pub cues: usize,
    /// Perfects sounded as they were judged, not on their beat.
    pub perfects: usize,
    /// Hit sounds of any grade among the cues.
    pub hits: usize,
    /// Perfects ring on their beat where they can.
    pub on_beat: bool,
    /// Set to Some before play to capture the last profile write. Leave
    /// disabled for frame allocation measurements.
    pub saved_profile: Option<String>,
    pub replays: Vec<(String, Vec<u8>)>,
    /// The mixer's effects queue, once `Driver::listen` was called. Without
    /// it only the bare song is rendered: tests hear nothing.
    sound: Option<Arc<SfxQueue>>,
}

impl SimHost {
    fn controls(&self) -> Option<Arc<pulsefire_audio::mixer::MixerControls>> {
        self.sound.is_some().then(|| self.deck.mixer.controls())
    }
}

impl Host for SimHost {
    fn next_entrance(&self) -> Option<pulsefire_audio::mixer::BossEntrance> {
        Some(self.deck.mixer.controls().next_entrance())
    }
    fn day(&self) -> u32 {
        self.day
    }
    fn post(&mut self, req: Request) -> u32 {
        self.transport.post(req)
    }
    fn revise_warnings(&mut self, gen: u32, events: Arc<[pulsefire_audio::mixer::FrameEvent]>) {
        self.transport.revise_warnings(gen, events);
    }
    fn hit_bodies(&self) -> Option<Arc<pulsefire_audio::mixer::MixerControls>> {
        self.on_beat.then(|| self.deck.mixer.controls())
    }
    fn cue(&mut self, cue: Cue) {
        self.cues += 1;
        self.hits += usize::from(matches!(cue, Cue::Sfx(c) if c.sfx.is_hit()));
        self.perfects += usize::from(matches!(cue, Cue::Sfx(c) if c.sfx == pulsefire_audio::synth::Sfx::HitPerfect));
        if let (Cue::Sfx(cmd), Some(q)) = (cue, &self.sound) {
            q.push(cmd);
        }
    }
    fn save_profile(&mut self, _player: usize, p: &Profile) {
        if let Some(text) = &mut self.saved_profile {
            *text = p.to_text();
        }
    }
    fn volumes(&mut self, music: f32, sfx: f32) {
        if let Some(c) = self.controls() {
            c.set_music_volume(music);
            c.set_sfx_volume(sfx);
        }
    }
    fn lowpass(&mut self, hz: f32, ms: f32) {
        if let Some(c) = self.controls() {
            c.set_music_lowpass(hz, ms);
        }
    }
    fn ambience(&mut self, bed: u8, level: f32) {
        if let Some(c) = self.controls() {
            c.set_ambience(bed, level);
        }
    }
    fn heat(&mut self, heat: u8) {
        if let Some(c) = self.controls() {
            c.set_heat(heat);
        }
    }
    fn mute_warnings(&mut self) {
        self.deck.mixer.controls().mute_warnings(true);
    }
    fn save_replay(&mut self, name: &str, encode: crate::app::ReplayWriter) {
        self.replays.push((name.to_string(), encode()));
    }
    fn replay_reader(&mut self, name: &str) -> crate::app::ReplayReader {
        let bytes = self.replays.iter().rev().find(|(n, _)| n == name).map(|(_, b)| b.clone());
        Box::new(move || bytes)
    }
}

pub struct Driver {
    pub app: App,
    pub host: SimHost,
    pub scene: Scene,
    /// Most instances in one frame, and the fullest mesh list in percent of
    /// its reserve, since the last reset.
    pub peak: (usize, usize),
    /// Display clock, CLOCK_MONOTONIC-like nanoseconds.
    pub t_ns: i64,
    /// Per-hand aim directions used for the last frame.
    pub aim: [[f32; 3]; 2],
    /// Triggers held on the next frame (`bot_step` sets its own).
    pub held: [bool; 2],
    /// A/X goes down on the next frame.
    pub confirm: bool,
    /// Controllers with valid, tracked poses.
    tracked: [bool; 2],
    frozen_head: Option<[f32; 3]>,
    /// The runtime calls the head tracked, but its position is not a number.
    glitched_head: bool,
    /// The same of the way it faces.
    glitched_turn: bool,
    head: [f32; 3],
    hands: [[f32; 3]; 2],
    buf: Vec<f32>,
    queue: Arc<SfxQueue>,
    /// Bot shots judged Stray, with the targets around them (diagnostics).
    pub strays: Vec<String>,
    /// Holds the bot broke, with the hold and the shots of that frame.
    pub breaks: Vec<String>,
    /// Targets (note id, sub) whose shot this bot aimed outside the hit
    /// volume: a miss there is the player's own aim, not the chart's.
    pub wide: Vec<(u32, u8)>,
    /// Song frames between the mixer and the ear (0 = an ideal device).
    pub latency: i64,
    /// Polls without an audio timestamp. Music and player input continue.
    pub missing_anchors: usize,
    /// The bot gets out of the way of walls and beams.
    pub dodges: bool,
    /// The bot spends Overdrive as soon as a charge is full.
    pub spends: bool,
    /// The bot pulls the trigger. Without, its hands only follow the targets.
    pub fires: bool,
    /// A hand (0 left, 1 right) that follows its targets and never fires.
    pub hovers: Option<usize>,
    /// How the bot plays (perfect by default).
    pub style: BotStyle,
    /// Targets the bot already shot at in the current play (gen, last frame).
    fired: Vec<bool>,
    fired_run: (u32, i64),
    /// Wall time of the latest `App::frame` call, ns (frame-cost tests).
    pub frame_ns: u64,
    /// Allocation counter read around each `App::frame` call (a test's
    /// counting allocator); `frame_allocs` is the latest call's count.
    pub alloc_probe: Option<fn() -> u64>,
    pub frame_allocs: u64,
    /// Called with `true` just before and `false` just after each
    /// `App::frame` call (a test's allocation-site profiler).
    pub frame_hook: Option<fn(bool)>,
}

// Follow the displayed obstacle even while the judge is waiting for a
// clock sample or has already advanced to the next one. Ease back over
// half a second so a hold ray never teleports after contact.
fn dodge_at(list: &[pulsefire_core::obstacle::Obstacle], display: i64) -> Vec3 {
    let sec = i64::from(RATE);
    let i = list.partition_point(|o| o.frame < display - sec / 2);
    let Some(o) = list.get(i) else { return Vec3::ZERO };
    let until = (o.frame - display) as f32 / RATE as f32;
    let t = ((1.0 - until).min(0.5 + until) * 2.0).clamp(0.0, 1.0);
    o.way_out() * (t * t * (3.0 - 2.0 * t))
}

fn shifted([x, y, z]: [f32; 3], delta: Vec3) -> [f32; 3] {
    [x + delta.x, y + delta.y, z + delta.z]
}

impl Driver {
    /// A driver whose song bank has every song ready.
    pub fn new(profile: Profile) -> Driver {
        let transport = Arc::new(Transport::default());
        let queue = Arc::new(SfxQueue::new());
        let deck = Deck::new(Mixer::new(RATE, queue.clone()), transport.clone());
        let mut app = App::new(profile, RATE);
        app.wait_for_songs();
        Driver {
            app,
            host: SimHost { day: 20_805, transport, deck, cues: 0, perfects: 0, hits: 0, on_beat: true, saved_profile: None, replays: Vec::new(), sound: None },
            scene: Scene::default(),
            peak: (0, 0),
            t_ns: 1_000_000_000,
            aim: [[0.0, -0.1, -1.0]; 2],
            held: [false; 2],
            confirm: false,
            tracked: [true; 2],
            frozen_head: None,
            glitched_head: false,
            glitched_turn: false,
            head: HEAD,
            hands: HANDS,
            buf: vec![0.0; 2 * STEP as usize],
            queue,
            strays: Vec::new(),
            breaks: Vec::new(),
            wide: Vec::new(),
            latency: 0,
            missing_anchors: 0,
            dodges: true,
            spends: true,
            fires: true,
            hovers: None,
            style: BotStyle::default(),
            fired: Vec::new(),
            fired_run: (u32::MAX, i64::MIN),
            frame_ns: 0,
            alloc_probe: None,
            frame_allocs: 0,
            frame_hook: None,
        }
    }

    /// From here on the mix is the one a player hears: effects, the world,
    /// the multiplier's layers and the volumes. Call before the first frame.
    pub fn listen(&mut self) {
        self.host.sound = Some(self.queue.clone());
    }

    /// The last frame's sound, stereo at [`RATE`].
    pub fn heard(&self) -> &[f32] {
        &self.buf
    }

    /// Where the player's head was on the last frame.
    pub fn eye(&self) -> [f32; 3] {
        self.frozen_head.unwrap_or_else(|| shifted(self.head, self.motion()))
    }

    /// No sound is synthesised from here on: most of a frame's cost, and
    /// nothing a shot is judged by. Perfects are no longer rung on the beat.
    pub fn silence(&mut self) {
        self.host.deck.mixer.set_silent(true);
        self.host.on_beat = false;
    }

    /// Stream frame at the ear now.
    fn presented(&self) -> i64 {
        self.host.deck.mixer.stream_frame() - self.latency
    }

    /// Lower the physical rig independently of the grid compression.
    pub fn seat_player(&mut self, left_only: bool) {
        self.head[1] = 1.2;
        for hand in &mut self.hands {
            hand[1] = 0.9;
        }
        self.tracked = [true, !left_only];
    }

    pub fn screen(&self) -> Screen {
        self.app.screen()
    }

    /// Advance one 90 Hz frame and run the app; `aim` moves the right hand
    /// (the left keeps its last aim).
    pub fn step(&mut self, shots: &[Shot], aim: Option<[f32; 3]>) {
        self.step_hands(shots, [None, aim]);
    }

    /// Advance one 90 Hz frame with per-hand aims (None keeps the last one).
    pub fn step_hands(&mut self, shots: &[Shot], aim: [Option<[f32; 3]>; 2]) {
        assert!(shots.iter().all(|s| self.tracked[s.hand]));
        let tracked = self.tracked;
        self.tick_audio();
        let presented = self.presented();
        let clock = self
            .host
            .transport
            .origin_at(presented - 1)
            .map(|o| (Anchor { epoch: 1, frame: presented, ns: self.t_ns, origin: o.origin, rate: RATE }, o.gen));
        for h in 0..2 {
            if let Some(a) = aim[h] {
                self.aim[h] = a;
            }
        }
        let motion = self.motion();
        let hands = [0, 1].map(|h| HandPose { pos: shifted(self.hands[h], motion), rot: math::quat_look(self.aim[h]), valid: tracked[h] });
        let input = Input {
            t: self.t_ns as f64 / 1e9,
            now_ns: self.t_ns,
            display_ns: self.t_ns,
            head: if self.glitched_head { [f32::NAN; 3] } else { self.frozen_head.unwrap_or_else(|| shifted(self.head, motion)) },
            head_lost: self.frozen_head.is_some(),
            head_rot: if self.glitched_turn { [f32::NAN; 4] } else { math::QUAT_ID },
            yaw: 0.0,
            hands,
            aim_tracked: tracked,
            shots,
            held: self.held,
            confirm: std::mem::take(&mut self.confirm).then_some(self.t_ns),
            clock: if self.missing_anchors > 0 {
                self.missing_anchors -= 1;
                None
            } else {
                clock
            },
            ..Default::default()
        };
        let a0 = self.alloc_probe.map_or(0, |p| p());
        if let Some(h) = self.frame_hook {
            h(true);
        }
        let t0 = std::time::Instant::now();
        self.app.frame(&input, &mut self.host, &mut self.scene);
        self.frame_ns = t0.elapsed().as_nanos() as u64;
        if let Some(h) = self.frame_hook {
            h(false);
        }
        self.frame_allocs = self.alloc_probe.map_or(0, |p| p() - a0);
        let fullest = self.scene.lists.iter().enumerate().map(|(i, l)| (l.len() * 100).div_ceil(crate::game::reserve(i))).max().unwrap_or(0);
        // Full and turned away reads as over the limit.
        let fullest = if std::mem::take(&mut self.scene.over) > 0 { fullest.max(101) } else { fullest };
        self.peak = (self.peak.0.max(self.scene.len()), self.peak.1.max(fullest));
    }

    // Model a player with correctly calibrated equipment. Trigger edges
    // arrive late by INPUT. Continuous poses follow the displayed world.
    fn offset_frames(&self, key: pulsefire_game::Key) -> i64 {
        i64::from(self.app.fe.profile.settings.get(key)) * i64::from(RATE) / 1000
    }

    fn motion(&self) -> Vec3 {
        if !self.dodges || !self.app.playing() {
            return Vec3::ZERO;
        }
        let Some((play, gen, _)) = self.app.running() else { return Vec3::ZERO };
        let presented = self.presented();
        let Some(o) = self.host.transport.origin_at(presented - 1).filter(|o| o.gen == gen) else { return Vec3::ZERO };
        dodge_at(play.judge.obstacles().list(), presented - o.origin + self.offset_frames(pulsefire_game::Key::VisualOffset))
    }

    /// One display frame of audio and time with no app frame (the game is
    /// suspended or the session is not running; the device keeps playing).
    pub fn tick_audio(&mut self) {
        self.host.deck.render(&mut self.buf);
        self.t_ns += STEP * NS_PER_FRAME;
    }

    /// Idle `frames` display frames, aim unchanged.
    pub fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.step(&[], None);
        }
    }

    /// Aim at button `act` of the current screen (hover only).
    pub fn point(&mut self, act: Act) -> [f32; 3] {
        self.step(&[], None); // layout current
        let fe = &self.app.fe;
        let b = fe
            .layout()
            .buttons
            .iter()
            .find(|b| b.act == act)
            .unwrap_or_else(|| panic!("no {act:?} on {:?}", fe.screen()));
        let w = fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 });
        let h = usize::from(self.tracked[1]);
        let [x, y, z] = self.hands[h];
        let aim = [w.x - x, w.y - y, w.z - z];
        let mut aims = [None; 2];
        aims[h] = Some(aim);
        self.step_hands(&[], aims);
        aim
    }

    /// Point at button `act` and pull the right trigger (left if right is asleep).
    pub fn press(&mut self, act: Act) {
        let aim = self.point(act);
        let hand = usize::from(self.tracked[1]);
        let shot = Shot { hand, pose: HandPose { pos: self.hands[hand], rot: math::quat_look(aim), valid: true }, mono_ns: self.t_ns };
        if !act.needs_hold() {
            self.step(&[shot], None);
            return;
        }
        // QUIT and the bin go through once the trigger stays down.
        self.held[hand] = true;
        self.step(&[shot], None);
        self.idle(hold_frames());
        self.held[hand] = false;
        self.step(&[], None);
    }

    /// Shoot letter `i` of the name behind the title with the right hand.
    pub fn shoot_letter(&mut self, i: usize) {
        let w = crate::title::letter(self.app.fe.pose().centre.y, i);
        let aim = [0, 1, 2].map(|k| w[k] - self.hands[1][k]);
        self.step(&[], Some(aim));
        let shot = Shot { hand: 1, pose: HandPose { pos: self.hands[1], rot: math::quat_look(aim), valid: true }, mono_ns: self.t_ns };
        self.step(&[shot], Some(aim));
    }

    /// Tutorial step 1: shoot the big target ahead, then wait out its burst
    /// (the lessons start right after).
    pub fn shoot_start_target(&mut self) {
        self.step(&[], None); // placed in front of the head
        let Some(c) = self.app.start_target() else { return };
        let hand = usize::from(self.tracked[1]);
        let [x, y, z] = self.hands[hand];
        let aim = [c[0] - x, c[1] - y, c[2] - z];
        let shot = Shot { hand, pose: HandPose { pos: self.hands[hand], rot: math::quat_look(aim), valid: true }, mono_ns: self.t_ns };
        let mut aims = [None; 2];
        aims[hand] = Some(aim);
        self.step_hands(&[shot], aims);
        self.idle(50);
    }

    /// One frame of the bot (`style`; perfect by default): shoots every note
    /// whose shot time falls in this frame (pulse notes with a free hand),
    /// keeps holds pressed and each hand's aim on its own hold cursor.
    pub fn bot_step(&mut self) {
        let mut shots = Vec::new();
        let mut why: Vec<String> = Vec::new();
        let mut aim = [None; 2];
        self.held = [false; 2];
        self.confirm |= self.spends && self.app.playing() && self.app.running().is_some_and(|(play, ..)| play.score.charged());
        let mut wide = Vec::new();
        if let Some((play, gen, _)) = self.app.running() {
            let presented = self.presented() + STEP;
            if let Some(o) = self.host.transport.origin_at(presented - 1).filter(|o| o.gen == gen) {
                let display = presented - o.origin + self.offset_frames(pulsefire_game::Key::VisualOffset);
                let now = presented - o.origin - self.offset_frames(pulsefire_game::Key::InputOffset);
                let j = &play.judge;
                let st = self.style;
                let obstacles = if self.dodges && self.app.playing() { j.obstacles().list() } else { &[] };
                // A new run, a fresh play (section loop) or a rewind: shoot again.
                if self.fired_run.0 != gen || now < self.fired_run.1 || self.fired.len() != j.targets().len() {
                    self.fired.clear();
                    self.fired.resize(j.targets().len(), false);
                }
                self.fired_run = (gen, now);
                // Hands busy this frame: holding, or already shooting.
                let mut busy = [Hand::Left, Hand::Right].map(|h| j.active_hold(h).is_some());
                // Working out the error of every target in the song, every
                // frame, costs more than the game's own frame.
                let reach = STEP + st.most_jitter();
                for (i, t) in j.targets().iter().enumerate() {
                    if (t.frame - now).abs() > reach {
                        continue;
                    }
                    let fire = t.frame + st.jitter(t.id, t.sub);
                    if self.fires && fire <= now && fire > now - STEP && !self.fired[i] && j.state(i) == TargetState::Pending && t.kind != NoteKind::Mine {
                        self.fired[i] = true;
                        let c = j.position(t, fire);
                        // Pulse (Any) notes go to a free hand, right first.
                        let hand = match t.kind {
                            NoteKind::Left => 0,
                            NoteKind::Right => 1,
                            _ if busy[1] && !busy[0] => 0,
                            _ => 1,
                        };
                        if self.hovers == Some(hand) {
                            continue;
                        }
                        why.push(format!("hand{hand} <- #{} {:?} {:?} @{} (busy {busy:?})", t.id, t.kind, t.role, t.frame));
                        busy[hand] = true;
                        // The trigger pose predates the display pose by the
                        // fraction of this poll since the physical edge.
                        let o = shifted(self.hands[hand], dodge_at(obstacles, display - (now - fire)));
                        let d = st.aim([c.x - o[0], c.y - o[1], c.z - o[2]], t.id, t.sub);
                        if aims_wide(o, d, [c.x, c.y, c.z], j.hit_radius(t)) {
                            wide.push((t.id, t.sub));
                        }
                        let ns = self.t_ns + STEP * NS_PER_FRAME - (now - fire) * NS_PER_FRAME;
                        shots.push(Shot { hand, pose: HandPose { pos: o, rot: math::quat_look(d), valid: true }, mono_ns: ns });
                        self.held[hand] = true;
                        aim[hand] = Some(d);
                    }
                }
                let ahead = (st.aim_ahead_ms * RATE as f32 / 1000.0) as i64;
                if ahead > 0 {
                    let coming = j.targets().iter().enumerate().skip_while(|(_, t)| t.frame < now - ahead);
                    for (i, t) in coming.take_while(|(_, t)| t.frame < now + 2 * ahead) {
                        let fire = t.frame + st.jitter(t.id, t.sub);
                        if fire <= now || fire > now + ahead || self.fired[i] || t.kind == NoteKind::Mine {
                            continue;
                        }
                        let hand = usize::from(t.kind != NoteKind::Left);
                        if aim[hand].is_none() && !busy[hand] {
                            let c = j.position(t, t.frame);
                            let o = shifted(self.hands[hand], dodge_at(obstacles, display));
                            let to = st.aim([c.x - o[0], c.y - o[1], c.z - o[2]], t.id, t.sub);
                            aim[hand] = Some(if st.glides {
                                // An even share of what is left of the way.
                                let (from, to) = (math::normalize(self.aim[hand]), math::normalize(to));
                                let k = (STEP as f32 / (fire - now) as f32).min(1.0);
                                [0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * k)
                            } else {
                                to
                            });
                        }
                    }
                }
                for (h, hand) in [Hand::Left, Hand::Right].into_iter().enumerate() {
                    if let Some(i) = j.active_hold(hand) {
                        self.held[h] = true;
                        if aim[h].is_none() {
                            let hold = &j.holds()[i];
                            let c = j.hold_cursor(hold, hold.start + st.hold_follow(display - hold.start));
                            let o = shifted(self.hands[h], dodge_at(obstacles, display));
                            aim[h] = Some(st.biased([c.x - o[0], c.y - o[1], c.z - o[2]]));
                        }
                    }
                }
            }
        }
        self.wide.append(&mut wide);
        self.step_hands(&shots, aim);
        // A perfect bot should never stray: log context for any that happen.
        if let Some((play, _, _)) = self.app.running() {
            for o in play.outcomes().iter().filter(|o| o.judgement == pulsefire_core::judge::Judgement::Stray) {
                let near: Vec<String> = play
                    .judge
                    .targets()
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| (t.frame - o.frame).abs() < i64::from(RATE) / 4)
                    .map(|(i, t)| format!("#{} {:?} {:?} sub{} @{} {:?}", t.id, t.kind, t.role, t.sub, t.frame - o.frame, play.judge.state(i)))
                    .collect();
                let mine: Vec<String> = shots.iter().map(|s| format!("hand{} @{}", s.hand, s.mono_ns)).collect();
                self.strays.push(format!("stray {:?} at {} shots {mine:?} near {near:?}", o.hand, o.frame));
            }
            for o in play.outcomes().iter().filter(|o| o.part == pulsefire_core::judge::Part::Break) {
                let hold = play.judge.holds().iter().find(|h| Some(h.id) == o.note_id);
                let span = hold.map(|h| format!("start {} release_ok {} end {}", h.start, h.release_ok, h.end));
                self.breaks.push(format!("break #{:?} {:?} at {} ({span:?}); shots {why:?}", o.note_id, o.hand, o.frame));
            }
        }
    }

    /// Run the bot until `done` holds or `max_frames` pass; returns frames run.
    pub fn bot_until(&mut self, max_frames: usize, mut done: impl FnMut(&Driver) -> bool) -> usize {
        let mut n = 0;
        while n < max_frames && !done(self) {
            self.bot_step();
            n += 1;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A film shows the run the tests check: sound and gliding hands change
    /// what is heard and seen, never what is judged.
    #[test]
    fn listening_changes_the_sound_and_not_the_run() {
        let run = |film: bool| {
            let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
            d.style = BotStyle { aim_ahead_ms: 220.0, glides: film, ..BotStyle::human(3) };
            if film {
                d.listen();
            }
            d.idle(5);
            d.press(Act::Play);
            d.press(Act::Start);
            let mut power = 0.0f64;
            for _ in 0..90 * 40 {
                d.bot_step();
                power += d.heard().iter().map(|&v| f64::from(v * v)).sum::<f64>();
            }
            let (play, ..) = d.app.running().expect("still playing");
            assert!(play.score.notes_hit > 20, "{}", play.score.notes_hit);
            (play.score.score, play.score.notes_hit, play.score.miss, power)
        };
        let (plain, film) = (run(false), run(true));
        assert_eq!((plain.0, plain.1, plain.2), (film.0, film.1, film.2));
        assert!((film.3 / plain.3 - 1.0).abs() > 0.02, "effects are heard: {} {}", plain.3, film.3);
    }

    // Slow tracks are built on demand. Advance through the loading ring
    // without charging worker scheduling time to the simulated song.
    fn wait_for_track(d: &mut Driver) {
        let start = std::time::Instant::now();
        while d.app.running().is_none() {
            assert_eq!(d.screen(), Screen::Playing);
            assert!(start.elapsed().as_secs() < 60, "practice build never arrived");
            std::thread::sleep(std::time::Duration::from_millis(5));
            d.step(&[], None);
        }
    }

    fn left_only_hard() -> Driver {
        use pulsefire_core::{chart::Difficulty, modifier::Modifier};
        use pulsefire_game::Key;

        let mut profile = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
        profile.settings.set(Key::DominantHand, 0);
        let mut d = Driver::new(profile);
        d.tracked = [true, false];
        d.idle(5);
        d.press(Act::Play);
        d.press(Act::Diff(Difficulty::Hard));
        for _ in Modifier::ALL {
            if d.app.fe.chosen_modifier() == Modifier::OneHand {
                break;
            }
            d.press(Act::Mods);
        }
        assert_eq!(d.app.fe.chosen_modifier(), Modifier::OneHand);
        d
    }

    #[test]
    fn left_only_practice_climbs_to_a_ranked_song_and_keeps_its_tempo() {
        use pulsefire_core::{chart::Difficulty, modifier::Modifier};

        let mut d = left_only_hard();
        let song = d.app.fe.selected_song();
        let id = d.app.fe.songs[song].id;
        let secs = d.app.fe.songs[song].secs as usize;
        d.press(Act::Tempo);
        d.press(Act::Tempo);
        d.press(Act::Start);
        let last_note = |d: &Driver| d.app.running().unwrap().0.judge.targets().last().unwrap().frame;
        let mut end = i64::MAX;
        for speed in [75, 90, 100] {
            wait_for_track(&mut d);
            assert!(last_note(&d) < end, "chart did not accelerate at {speed}%");
            end = last_note(&d);
            d.bot_until(90 * (secs * 100 / speed as usize + 15), |d| d.screen() == Screen::Results);
            assert_eq!(d.screen(), Screen::Results);
            let (r, progress) = d.app.fe.result().unwrap();
            assert_eq!((r.song, r.difficulty, r.modifier, r.speed_pct), (song, Difficulty::Hard, Modifier::OneHand, speed));
            assert!(r.perfect_run && r.obstacles.0 > 0 && r.obstacles.0 == r.obstacles.1, "{r:?}");
            if speed < 100 {
                assert!(progress.medal.is_none() && d.host.replays.is_empty());
                assert!(d.app.fe.profile.record(id, r.difficulty).is_none());
                d.press(Act::NextStep);
            } else {
                assert_eq!(progress.medal, Some(Modifier::OneHand));
                assert_eq!(d.host.replays.len(), 1);
            }
        }
        d.press(Act::ToSongSelect);
        d.press(Act::Start);
        wait_for_track(&mut d);
        assert_eq!(last_note(&d), end, "SONGS returned to slow practice");
    }

    #[test]
    fn paused_section_changes_survive_quit_and_play() {
        fn play_then_pause(d: &mut Driver) -> (usize, i64) {
            wait_for_track(d);
            let scored = |d: &Driver| d.app.running().unwrap().0.score.perfect > 0;
            d.bot_until(90 * 30, scored);
            assert!(scored(d));
            let targets = d.app.running().unwrap().0.judge.targets();
            let chart = (targets.len(), targets.last().unwrap().frame);
            d.app.pause(&mut d.host);
            d.held = [false; 2];
            d.idle(10);
            assert_eq!(d.screen(), Screen::Paused);
            chart
        }

        let mut d = left_only_hard();
        d.press(Act::Section);
        d.press(Act::Start);
        let section = play_then_pause(&mut d);
        d.press(Act::RestartAt(75));
        let slow = play_then_pause(&mut d);
        assert_eq!(slow.0, section.0);
        assert!(slow.1 > section.1);
        d.press(Act::QuitSong);
        d.press(Act::Start);
        assert_eq!(play_then_pause(&mut d), slow);

        d.press(Act::FullSong);
        let full = play_then_pause(&mut d);
        assert!(full.0 > section.0);
        assert_eq!(d.app.fe.run_modifier(), pulsefire_core::modifier::Modifier::OneHand);
        // The first section keeps its chart times inside FULL X1.00.
        assert_eq!(d.app.running().unwrap().0.judge.targets()[section.0 - 1].frame, section.1);
        d.press(Act::QuitSong);
        assert!(d.app.fe.selected_section().is_none());
        d.press(Act::Start);
        assert_eq!(play_then_pause(&mut d), full);
    }

    #[test]
    fn a_frozen_head_is_safe_but_a_tracked_collision_ends_one_life_even_in_replay() {
        use crate::songbank::Prepared;
        use pulsefire_audio::song::CATALOGUE;
        use pulsefire_core::{chart::Difficulty, modifier::Modifier, replay::Replay, score::Grade};

        for m in [Modifier::None, Modifier::OneLife] {
            let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
            d.idle(5);
            d.press(Act::Play);
            d.press(Act::Diff(Difficulty::Hard));
            for _ in Modifier::ALL {
                if d.app.fe.chosen_modifier() == m {
                    break;
                }
                d.press(Act::Mods);
            }
            d.press(Act::Start);
            let song = d.app.fe.selected_song();
            let limit = 90 * (d.app.fe.songs[song].secs as usize + 15);
            let walls = d.app.running().unwrap().0.judge.obstacles().list();
            let total = walls.len() as u32;
            let first = walls[0].frame;
            let second = walls[1].frame;
            let reach = |d: &mut Driver, at| {
                d.bot_until(limit, |d| d.app.running().is_none_or(|(_, _, f)| f >= at));
                assert!(d.app.running().unwrap().2 >= at);
            };

            // Identical centred pose at both contacts. Only the second is tracked.
            d.dodges = false;
            reach(&mut d, first - 10 * STEP);
            d.frozen_head = Some(d.head);
            // Cover -80..+20 ms inside the 150 ms tracking grace period.
            let lost_at = d.t_ns;
            reach(&mut d, first + 3 * STEP);
            assert!(d.t_ns - lost_at < crate::lifecycle::HEAD_GRACE_NS);
            d.frozen_head = None;
            reach(&mut d, first + 20 * STEP);
            let s = &d.app.running().unwrap().0.score;
            assert_eq!((s.obstacles_passed, s.obstacles_hit), (1, 0));
            reach(&mut d, second + 4 * STEP);
            d.dodges = true;
            d.bot_until(limit, |d| d.screen() == Screen::Results);
            let (r, progress) = d.app.fe.result().unwrap();
            assert_eq!((r.modifier, r.acc_bp), (m, 10000));
            assert!(!r.full_combo && !r.perfect_run);
            let replay = Replay::from_bytes(&d.host.replays[0].1).unwrap();
            // The ghost loses only its head. The blasters keep playing.
            for (frame, tracked) in [(first, false), (second, true)] {
                let pose = replay.poses.iter().min_by_key(|p| p.frame.abs_diff(frame)).unwrap();
                assert!((pose.frame - frame).abs() < 3 * STEP);
                assert_eq!(pose.head.is_some(), tracked);
                assert!(pose.hands.iter().all(Option::is_some));
            }
            let prep = Prepared::build(CATALOGUE[song], RATE);
            let chart = prep.replay_chart(r.difficulty, &replay.header);
            let (s, _) = replay.play_back(&chart).unwrap();
            assert_eq!((s.obstacles_passed, s.obstacles_hit, s.miss), (r.obstacles.0, 1, 0));
            assert_eq!(r.counts, [s.perfect, s.great, s.good, s.miss, s.mine_hit, s.stray]);
            assert_eq!((s.score, s.max_combo), (r.score, r.max_combo));
            if m == Modifier::OneLife {
                assert_eq!((r.grade, r.obstacles), (Grade::F, (1, 2)));
                assert!(progress.medal.is_none() && s.failed);
                d.press(Act::Retry);
                reach(&mut d, second + i64::from(RATE) / 2);
                let s = &d.app.running().unwrap().0.score;
                assert!(s.one_life && s.perfect_run());
                assert_eq!((s.obstacles_passed, s.obstacles_hit), (2, 0));
                continue;
            }
            assert_eq!(r.obstacles, (total - 1, total));
            assert!(dodge::check_rays(&d, &replay) > 0, "no presses during dodges");
            assert!(replay.poses.iter().any(|p| p.head.is_some_and(|h| h.pos.y < HEAD[1] - 0.18)));
        }
    }

    #[test]
    fn seated_modifiers_round_trip() {
        use crate::songbank::Prepared;
        use pulsefire_audio::song::CATALOGUE;
        use pulsefire_core::{chart::Difficulty, modifier::Modifier, replay::Replay};
        use pulsefire_game::Key;

        // A fresh best for each modifier, so every run goes through the file codec.
        for m in Modifier::MEDALS {
            let mut profile = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
            profile.settings.set(Key::Seated, 1);
            profile.settings.set(Key::DominantHand, 0);
            profile.settings.set(Key::ApproachSpeed, 120);
            // Exercise both calibration limits and a picture leading
            // the trigger clock without adding another full-song sweep.
            let (input, visual) = match m {
                Modifier::Mirror => (-150, 150),
                Modifier::Fade => (250, -250),
                Modifier::OneLife => (0, 0),
                Modifier::OneHand => (120, -80),
                _ => unreachable!(),
            };
            profile.settings.set(Key::InputOffset, input);
            profile.settings.set(Key::VisualOffset, visual);
            let mut d = Driver::new(profile);
            d.seat_player(m == Modifier::OneHand);
            d.idle(5);
            d.press(Act::Play);
            d.press(Act::Diff(Difficulty::Hard));
            for _ in Modifier::ALL {
                if d.app.fe.chosen_modifier() == m {
                    break;
                }
                d.press(Act::Mods);
            }
            assert_eq!(d.app.fe.chosen_modifier(), m);
            let song = d.app.fe.selected_song();
            d.press(Act::Start);
            let arena = d.app.running().unwrap().0.judge.arena;
            let walls = d.app.running().unwrap().0.judge.obstacles().list().len() as u32;
            assert!(walls > 0, "{m:?}");
            assert!(arena.seated && arena.head.y == 1.2 && arena.speed_pct == 120);
            // Release the trigger in the pause menu, then reacquire the
            // same hold during the rewind. Even 1 LIFE should survive.
            let mid_hold = |d: &Driver| {
                let (p, _, at) = d.app.running().unwrap();
                [Hand::Left, Hand::Right].into_iter().any(|hand| {
                    p.judge.active_hold(hand).is_some_and(|i| {
                        let h = &p.judge.holds()[i];
                        at >= h.start + 10 * STEP && at + 10 * STEP < h.release_ok
                    })
                })
            };
            d.bot_until(90 * 60, mid_hold);
            assert!(mid_hold(&d), "{m:?}");
            let paused = d.app.running().unwrap().2;
            d.app.pause(&mut d.host);
            d.held = [false; 2];
            d.idle(90);
            assert_eq!(d.screen(), Screen::Paused);
            assert_eq!(d.app.running().unwrap().2, paused);
            d.press(Act::Resume);
            d.idle(30);
            let (play, _, at) = d.app.running().unwrap();
            assert!(at < paused);
            let hand = usize::from(play.judge.active_hold(Hand::Right).is_some());
            let pose = HandPose { pos: d.hands[hand], rot: math::quat_look(d.aim[hand]), valid: true };
            d.held[hand] = true;
            d.step(&[Shot { hand, pose, mono_ns: d.t_ns }], None);
            d.bot_until(90 * (d.app.fe.songs[song].secs as usize + 15), |d| d.screen() == Screen::Results);
            assert_eq!(d.screen(), Screen::Results, "{m:?}");
            let (r, progress) = d.app.fe.result().unwrap();
            assert_eq!((r.song, r.difficulty, r.modifier, progress.medal), (song, Difficulty::Hard, m, Some(m)));
            assert!(d.breaks.is_empty(), "{paused} {:?}", d.breaks);
            assert!(r.perfect_run && r.counts[0] > 0, "{r:?}");

            let id = d.app.fe.songs[song].id;
            assert_eq!(d.app.fe.profile.medals(id, r.difficulty), m.medal_bit());
            let [(name, bytes)] = d.host.replays.as_slice() else { panic!("expected one {m:?} best") };
            assert_eq!(*name, pulsefire_game::profile::replay_file(id, r.difficulty));
            let replay = Replay::from_bytes(bytes).unwrap();
            assert_eq!(Modifier::from_flags(replay.header.flags), m);
            assert_eq!((replay.header.input_offset_ms, replay.header.visual_offset_ms), (input, visual));
            assert_eq!(replay.arena().head, arena.head);
            assert!(replay.arena().seated && replay.arena().speed_pct == arena.speed_pct);
            assert!(dodge::check_rays(&d, &replay) > 0, "no presses during dodges");
            // Ghost blasters must follow the seated hands, including the absent right controller.
            assert!(!replay.poses.is_empty());
            for pose in &replay.poses {
                assert!((pose.head.unwrap().pos.y - d.head[1]).abs() < 0.001);
                assert_eq!(pose.hands.map(|h| h.is_some()), d.tracked);
                for (sample, hand) in pose.hands.iter().zip(d.hands) {
                    if let Some(h) = sample {
                        assert!((h.pos.y - hand[1]).abs() < 0.001);
                    }
                }
            }
            let prep = Prepared::build(CATALOGUE[song], RATE);
            let chart = prep.replay_chart(r.difficulty, &replay.header);
            let (score, outcomes) = replay.play_back(&chart).unwrap();
            // A Perfect still allows several milliseconds of clock drift.
            for o in outcomes {
                assert_eq!(o.error, 0, "{m:?} {o:?}");
            }
            assert_eq!((score.score, score.max_combo, score.perfect), (r.score, r.max_combo, r.counts[0]), "{m:?}");
            assert!(score.ticks_held > 0 && score.ticks_dropped == 0 && score.holds_broken == 0, "{m:?}");
            assert_eq!(score.one_life, m == Modifier::OneLife);
            assert_eq!(r.obstacles, (walls, walls));
            assert_eq!((score.obstacles_passed, score.obstacles_hit), (walls, 0));
            assert!(replay.poses.iter().any(|p| p.head.unwrap().pos.x.abs() > 0.01));
        }
    }

    #[test]
    fn left_hand_hold_loses_tracking_and_recovers_from_auto_pause() {
        let mut d = left_only_hard();
        d.press(Act::Start);
        let holding = |d: &Driver| d.app.running().is_some_and(|(p, _, _)| p.judge.active_hold(Hand::Left).is_some());
        d.bot_until(90 * 60, holding);
        assert!(holding(&d));
        assert_eq!(d.held, [true, false]);

        // The last pose vanishes while the trigger stays down. Only the shooting
        // hand should be named, and only after a full second without tracking.
        d.tracked = [false; 2];
        for _ in 0..90 {
            d.step(&[], None);
            assert_eq!(d.screen(), Screen::Playing);
        }
        d.step(&[], None);
        assert_eq!((d.screen(), d.app.fe.hand_lost()), (Screen::Paused, Some(Hand::Left)));
        let (play, _, paused) = d.app.running().unwrap();
        let perfect = play.score.perfect;
        d.held = [false; 2];
        d.idle(90);
        assert_eq!(d.app.running().unwrap().2, paused);
        assert_eq!(d.app.fe.hand_lost(), Some(Hand::Left));
        d.tracked = [true, false];
        d.step(&[], None);
        assert_eq!((d.screen(), d.app.fe.hand_lost()), (Screen::Paused, None));
        d.press(Act::Resume);
        let scored = |d: &Driver| d.app.running().is_some_and(|(p, _, frame)| frame > paused && p.score.perfect > perfect);
        d.bot_until(90 * 15, scored);
        assert!(scored(&d), "left hand must score again after resume");
        assert_eq!(d.screen(), Screen::Playing);
    }

    #[test]
    fn a_shot_is_wide_only_past_the_hit_volume() {
        let (from, centre) = ([0.2, 1.3, -0.3], [0.2, 1.3, -7.3]);
        let at = |deg: f32| turn([0.0, 0.0, -1.0], deg, 0.0);
        // 0.38 m at 7 m is 3.11 degrees (sine), about 3.1 in `turn`'s tangent.
        assert!(!aims_wide(from, at(0.0), centre, 0.38));
        assert!(!aims_wide(from, at(3.0), centre, 0.38));
        assert!(aims_wide(from, at(3.2), centre, 0.38));
        assert!(aims_wide(from, [0.0, 0.0, 1.0], centre, 0.38), "behind the player");
    }

    #[test]
    fn shot_errors_follow_the_song_and_habits_follow_the_player() {
        let a = BotStyle::human(0x5eed).for_song("glasswork");
        let b = a.for_song("undertow");
        let errors = |s: BotStyle| (s.jitter(142, 2), s.aim([0.0, 0.0, -1.0], 142, 2));
        assert_eq!(errors(a), errors(b.for_song("glasswork")));
        assert_ne!(errors(a).0, errors(b).0);
        assert_ne!(errors(a).1, errors(b).1);
        assert_eq!(a.bias(), b.bias());
    }

    #[test]
    fn no_shot_is_later_or_earlier_than_the_bot_looks_for() {
        for seed in 0..40 {
            let st = BotStyle { jitter_ms: 30.0, ..BotStyle::human(seed) }.for_song("glasswork");
            assert!((0..2000).all(|id| st.jitter(id, 0).abs() <= st.most_jitter()), "{seed}");
        }
        assert!((0..9).all(|id| BotStyle::default().jitter(id, 0) == 0));
    }

    #[test]
    fn human_bot_reacts_late_to_a_hold_then_catches_up_and_keeps_its_habits() {
        let perfect = BotStyle::default();
        for tau in [0, 100, 10_000] {
            assert_eq!(perfect.hold_follow(tau), tau, "perfect tracks the cursor");
        }
        assert_eq!(perfect.bias(), (0.0, 0.0, 0.0));
        let h = BotStyle::human(1);
        let ms = |v: i64| v * RATE as i64 / 1000;
        // Still on the head for the 150 ms onset, then twice the cursor speed
        // until 30 ms behind (at 270 ms), then 30 ms behind.
        assert_eq!(h.hold_follow(0), 0);
        assert_eq!(h.hold_follow(ms(150)), 0);
        assert_eq!(h.hold_follow(ms(200)), ms(100));
        assert_eq!(h.hold_follow(ms(270)), ms(240));
        assert_eq!(h.hold_follow(ms(500)), ms(470));
        let mut last = 0;
        for tau in 0..ms(600) {
            let f = h.hold_follow(tau);
            assert!(f >= last && f <= tau, "monotonic, never ahead of the cursor");
            last = f;
        }
        // Habits are fixed per player and differ between players.
        assert_eq!(h.bias(), BotStyle::human(1).bias());
        assert_ne!(h.bias(), BotStyle::human(2).bias());
        let (by, bp, bt) = h.bias();
        assert!(by.abs() < 2.0 && bp.abs() < 2.0 && bt.abs() < 25.0);
        // The aim bias turns every shot of a player the same way.
        let d = [0.0, 0.0, -1.0];
        let no_spread = BotStyle { aim_deg: 0.0, ..h };
        assert_eq!(no_spread.aim(d, 3, 0), no_spread.aim(d, 40, 1));
        assert_eq!(no_spread.aim(d, 3, 0), h.biased(d));
        let off = h.biased(d);
        let deg = (off[0] * off[0] + off[1] * off[1]).sqrt().atan2(-off[2]).to_degrees();
        assert!((deg - (by * by + bp * bp).sqrt()).abs() < 0.01, "{deg} deg");
    }

    #[test]
    fn driver_reaches_menus_and_the_bot_plays_without_misses() {
        let mut d = Driver::new(Profile::default());
        d.idle(5);
        assert_eq!(d.screen(), Screen::Title);
        d.press(Act::Settings);
        assert_eq!(d.screen(), Screen::Settings);
        d.press(Act::Back);
        assert_eq!(d.screen(), Screen::Title);
        d.press(Act::Tutorial);
        d.shoot_start_target();
        assert_eq!(d.screen(), Screen::Playing);
        // Attempts replace the play, so track the best and worst seen.
        let (mut perfect, mut miss) = (0, 0);
        d.bot_until(90 * 15, |d| {
            if let Some((p, _, _)) = d.app.running() {
                perfect = perfect.max(p.score.perfect);
                miss = miss.max(p.score.miss);
            }
            false
        });
        assert!(perfect > 0, "bot hit the first lesson targets");
        assert_eq!(miss, 0, "perfect bot misses nothing");
    }

    /// A new player who only ever presses A (and shoots) gets from the first
    /// launch to a cleared first song, with somewhere to go from there.
    #[test]
    fn first_session_on_the_default_button_alone() {
        use pulsefire_core::chart::Difficulty;
        const S: usize = 90;

        let mut d = Driver::new(Profile::default());
        d.app.fe.set_guided(true);
        d.idle(5);
        assert_eq!(d.screen(), Screen::Welcome);
        let (began, mut presses) = (d.t_ns, 0);
        let mut press = |d: &mut Driver| {
            d.confirm = true;
            d.step(&[], None);
            d.idle(2);
            presses += 1;
            presses
        };
        press(&mut d);
        assert_eq!(d.screen(), Screen::Calibrate);
        press(&mut d);
        // Tap along with the clicks.
        let mut steps = 0;
        while d.app.fe.calibration_running() {
            let presented = d.host.deck.mixer.stream_frame() + STEP;
            let due = d.app.tap_step().zip(d.host.transport.origin_at(presented - 1)).is_some_and(|((clicks, gen), o)| {
                gen == o.gen && clicks.iter().any(|c| (0..STEP).contains(&(presented - o.origin - c)))
            });
            let shot = Shot { hand: 1, pose: HandPose { pos: d.hands[1], rot: math::quat_look(d.aim[1]), valid: true }, mono_ns: d.t_ns };
            d.step(if due { std::slice::from_ref(&shot) } else { &[] }, None);
            steps += 1;
            assert!(steps < 40 * S, "the clicks end");
        }
        d.idle(3 * S / 2);
        assert!(d.app.fe.profile.calibrated, "steady taps were taken");
        // The lessons, then their results.
        d.shoot_start_target();
        d.bot_until(5 * 60 * S, |d| d.screen() == Screen::Results);
        assert_eq!(d.screen(), Screen::Results);
        assert!(d.app.fe.profile.tutorial_done);
        d.idle(2 * S);
        assert_eq!(press(&mut d), 3);
        wait_for_track(&mut d);
        assert_eq!((d.app.fe.songs[d.app.fe.selected_song()].id, d.app.fe.chosen_difficulty()), ("glasswork", Difficulty::Easy));
        let minutes = (d.t_ns - began) as f64 / 60e9;
        assert!(minutes < 3.0, "{minutes:.1} minutes before the first song");
        d.bot_until(5 * 60 * S, |d| d.screen() == Screen::Results);
        let record = d.app.fe.profile.record("glasswork", Difficulty::Easy).expect("the first clear is saved");
        assert!(record.stars > 0);
        d.idle(2 * S);
        // On to another chart, by way of song select if it is a new song.
        press(&mut d);
        if d.screen() == Screen::SongSelect {
            press(&mut d);
        }
        wait_for_track(&mut d);
        assert_ne!((d.app.fe.selected_song(), d.app.fe.chosen_difficulty()), (1, Difficulty::Easy), "something new");
        println!("first song after {minutes:.1} minutes");
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    /// The trigger pull that presses PLAY/TUTORIAL/RETRY belongs to the menu:
    /// it must not be judged (as a stray) by the run it starts.
    #[test]
    fn the_button_press_that_starts_a_run_is_not_a_stray() {
        let mut d = Driver::new(Profile::default());
        d.idle(5);
        d.press(Act::Tutorial);
        d.shoot_start_target();
        let mut first = None;
        for f in 0..90 * 3 {
            if let Some((p, gen, last)) = d.app.running() {
                if p.score.stray > 0 && first.is_none() {
                    first = Some((f, gen, last, p.outcomes().to_vec()));
                }
            }
            d.idle(1);
        }
        assert!(first.is_none(), "stray after the start press: {first:?}");
    }
}

#[cfg(test)]
mod daily;
#[cfg(test)]
mod dodge;
#[cfg(test)]
mod glitched_head;
#[cfg(test)]
mod interruption;
#[cfg(test)]
mod hit_notes;
#[cfg(test)]
mod frame_rate;
