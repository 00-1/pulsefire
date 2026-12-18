//! Device-free gameplay for the Quest host: chart playback through
//! `pulsefire_core::Judge`, scoring, feedback cues and the per-frame scene.
//!
//! Timing contract (docs/ARCHITECTURE.md):
//! * shots carry the song frame of the trigger edge (audio clock) and are
//!   judged on the next `update`, whatever the render frame rate;
//! * `build_scene` places targets at the song frame that will be on screen at
//!   the predicted display time, so what you see matches what you hear.
//!
//! Everything here is deterministic and allocation-free per frame once the
//! vectors have grown, and is unit-tested on Linux.

use pulsefire_audio::synth::Sfx;
use pulsefire_audio::SfxCmd;
use pulsefire_core::chart::{Chart, Hand, NoteKind};
use pulsefire_core::geom::{ray_sphere, Ray, Vec3};
use pulsefire_core::judge::{Arena, HoldState, Input, InputKind, Judge, Judgement, Outcome, Part, Role, TargetState};
use pulsefire_core::replay::Replay;
use pulsefire_core::score::ScoreState;

use crate::math::{self, Quat, QUAT_ID};
use crate::mesh::{MeshId, MESH_COUNT};

/// One instanced draw (64 bytes, matches the vertex shader's instance inputs).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Instance {
    pub pos: [f32; 4],
    pub scale: [f32; 4],
    pub rot: Quat,
    /// rgb + emissive amount in alpha (0 = lit only, 1 = fully self-lit).
    pub color: [f32; 4],
}

#[derive(Default)]
pub struct Scene {
    pub lists: [Vec<Instance>; MESH_COUNT],
}

impl Scene {
    pub fn clear(&mut self) {
        self.lists.iter_mut().for_each(Vec::clear);
    }
    pub fn push(&mut self, mesh: MeshId, pos: [f32; 3], scale: [f32; 3], rot: Quat, color: [f32; 4]) {
        self.lists[mesh as usize].push(Instance {
            pos: [pos[0], pos[1], pos[2], 0.0],
            scale: [scale[0], scale[1], scale[2], 0.0],
            rot,
            color,
        });
    }
    pub fn len(&self) -> usize {
        self.lists.iter().map(Vec::len).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HandPose {
    pub pos: [f32; 3],
    pub rot: Quat,
    pub valid: bool,
}

impl HandPose {
    pub fn forward(&self) -> [f32; 3] {
        math::quat_rotate(self.rot, [0.0, 0.0, -1.0])
    }
}

/// Feedback the host must dispatch immediately (audio queue / haptics).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    Sfx(SfxCmd),
    Haptic { hand: usize, amplitude: f32, ms: u32 },
}

pub const LEFT_COLOUR: [f32; 3] = [0.10, 0.85, 1.00];
pub const RIGHT_COLOUR: [f32; 3] = [1.00, 0.62, 0.12];
const ANY_COLOUR: [f32; 3] = [0.85, 0.75, 1.00];
const MINE_COLOUR: [f32; 3] = [1.00, 0.12, 0.18];
const ARENA_COLOUR: [f32; 3] = [0.20, 0.30, 0.65];

const TRACER_SECS: f64 = 0.09;
const PARTICLE_SECS: f64 = 0.45;
const MAX_PARTICLES: usize = 512;
const PARTICLES_PER_HIT: usize = 22;
/// The approach ring closes onto the target over this many seconds.
const RING_SECS: f32 = 0.6;

#[derive(Clone, Copy, Debug)]
struct Tracer {
    from: [f32; 3],
    to: [f32; 3],
    t0: f64,
    colour: [f32; 3],
}

#[derive(Clone, Copy, Debug)]
struct Particle {
    pos: [f32; 3],
    vel: [f32; 3],
    t0: f64,
    colour: [f32; 3],
    size: f32,
}

pub fn hand_colour(h: Hand) -> [f32; 3] {
    match h {
        Hand::Left => LEFT_COLOUR,
        Hand::Right => RIGHT_COLOUR,
    }
}

fn kind_colour(k: NoteKind) -> [f32; 3] {
    match k {
        NoteKind::Any => ANY_COLOUR,
        NoteKind::Left => LEFT_COLOUR,
        NoteKind::Right => RIGHT_COLOUR,
        NoteKind::Mine => MINE_COLOUR,
    }
}

fn v(a: [f32; 3]) -> Vec3 {
    Vec3 { x: a[0], y: a[1], z: a[2] }
}
fn a(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

/// Cheap deterministic hash -> [0, 1).
fn hash01(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// Player view settings (GAME_DESIGN §12 Visual/Comfort). Cosmetic only:
/// nothing here changes judgement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Target brightness multiplier (settings 70-130 %).
    pub brightness: f32,
    /// Freeze the arena's beat pulse and grid scroll.
    pub reduce_motion: bool,
    /// Tracer colour override; None uses the hand colour.
    pub tracer: Option<[f32; 3]>,
    /// Signed early/late ms of the latest hit under the score.
    pub show_ms: bool,
}

impl Default for View {
    fn default() -> Self {
        View { brightness: 1.0, reduce_motion: false, tracer: None, show_ms: true }
    }
}

/// How long the early/late ms readout stays up after a hit.
const ERR_SHOW_SECS: f64 = 0.6;

fn scale3(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

pub struct Play {
    pub judge: Judge,
    pub view: View,
    /// Latest judged hit: (error ms, display-clock seconds) for the readout.
    last_err: Option<(f32, f64)>,
    pub score: ScoreState,
    /// Every input handed to the judge, in order (save with `to_bytes` as
    /// `replays/<song>-<diff>.pfr`; `play_back` reproduces the score).
    pub replay: Replay,
    pending: Vec<Input>,
    /// Trigger held per hand at the previous `hold_input` (release detection).
    was_held: [bool; 2],
    last_press: [i64; 2],
    outcomes: Vec<Outcome>,
    tracers: Vec<Tracer>,
    particles: Vec<Particle>,
    /// Display-clock seconds of the latest judged hit per hand (blaster glow).
    last_hit: [f64; 2],
    rate: u32,
    pub title: String,
}

impl Play {
    pub fn new(chart: &Chart, rate: u32, head: [f32; 3]) -> Play {
        Play::with_arena(chart, rate, Arena { head: v(head), ..Arena::default() })
    }

    /// A run in a given arena (head position, seated grid, note speed).
    pub fn with_arena(chart: &Chart, rate: u32, arena: Arena) -> Play {
        Play {
            judge: Judge::new(chart, rate, arena),
            view: View::default(),
            last_err: None,
            replay: Replay::new(chart, rate, &arena, true),
            score: ScoreState::new(chart.difficulty, true),
            pending: Vec::with_capacity(8),
            was_held: [false; 2],
            last_press: [i64::MIN; 2],
            outcomes: Vec::with_capacity(32),
            tracers: Vec::with_capacity(16),
            particles: Vec::with_capacity(MAX_PARTICLES),
            last_hit: [f64::MIN; 2],
            rate,
            title: chart.title.clone(),
        }
    }

    /// No-Fail modifier for the score and the replay header.
    pub fn set_no_fail(&mut self, no_fail: bool) {
        use pulsefire_core::replay::FLAG_NO_FAIL;
        self.score.no_fail = no_fail;
        let f = &mut self.replay.header.flags;
        *f = if no_fail { *f | FLAG_NO_FAIL } else { *f & !FLAG_NO_FAIL };
    }

    /// A trigger edge at song frame `frame`, aimed along `hand_pose` at that
    /// moment. `t` is display-clock seconds (for effects). Emits the shot
    /// click immediately; the judgement follows in `update`.
    pub fn shoot(&mut self, frame: i64, hand: Hand, pose: HandPose, t: f64, cues: &mut Vec<Cue>) {
        let dir = pose.forward();
        let ray = Ray { origin: v(pose.pos), dir: v(dir) };
        self.pending.push(Input { frame, hand, kind: InputKind::Press, ray });
        self.was_held[hand as usize] = true;
        self.last_press[hand as usize] = frame;
        let pan = if hand == Hand::Left { -0.5 } else { 0.5 };
        cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Shot, pan, gain: 0.55, variant: frame as u32 }));
        cues.push(Cue::Haptic { hand: hand as usize, amplitude: 0.35, ms: 12 });

        // Cosmetic tracer: end on the nearest visible target the ray crosses.
        let mut end = 40.0f32;
        for i in self.judge.visible_range(frame) {
            if self.judge.state(i) != TargetState::Pending {
                continue;
            }
            let tg = self.judge.targets()[i];
            let c = self.judge.position(&tg, frame);
            if let Some(d) = ray_sphere(ray, c, self.judge.radius) {
                end = end.min(d);
            }
        }
        let to = [pose.pos[0] + dir[0] * end, pose.pos[1] + dir[1] * end, pose.pos[2] + dir[2] * end];
        if self.tracers.len() >= 16 {
            self.tracers.remove(0);
        }
        self.tracers.push(Tracer { from: pose.pos, to, t0: t, colour: self.view.tracer.unwrap_or(hand_colour(hand)) });
    }

    /// Per-frame hold input: trigger state, release edges (song frames, when
    /// the runtime reported one) and current aim of each hand. Aim samples
    /// and releases without an edge time are stamped `late_grace` before
    /// `now` so they never overtake trigger edges still in flight; the hold
    /// rules tolerate that (an eighth note of release slack, 150 ms of tube
    /// grace). Call after `shoot` and before `update` each frame.
    pub fn hold_input(&mut self, now: i64, held: [bool; 2], hands: &[HandPose; 2], releases: [Option<i64>; 2]) {
        let frame = now - self.judge.windows.late_grace;
        for (h, hp) in hands.iter().enumerate() {
            let hand = if h == 0 { Hand::Left } else { Hand::Right };
            let ray = Ray { origin: v(hp.pos), dir: v(hp.forward()) };
            let active = self.judge.active_hold(hand).is_some();
            if let Some(edge) = releases[h].filter(|_| self.was_held[h] || active) {
                let frame = edge.max(self.last_press[h].saturating_add(1));
                self.pending.push(Input { frame, hand, kind: InputKind::Release, ray });
            } else if self.was_held[h] && !held[h] {
                // A tap shorter than the stamp lag still releases after its press.
                let frame = frame.max(self.last_press[h].saturating_add(1));
                self.pending.push(Input { frame, hand, kind: InputKind::Release, ray });
            } else if held[h] && active && hp.valid {
                self.pending.push(Input { frame, hand, kind: InputKind::Aim, ray });
            }
            self.was_held[h] = held[h];
        }
    }

    /// Judge pending shots and expire overdue notes at song frame `now`.
    pub fn update(&mut self, now: i64, t: f64, cues: &mut Vec<Cue>) {
        self.outcomes.clear();
        self.replay.record(&self.pending);
        self.judge.update_inputs(&self.pending, now, &mut self.outcomes);
        self.pending.clear();
        let before_mult = self.score.multiplier();
        for i in 0..self.outcomes.len() {
            let o = self.outcomes[i];
            self.score.apply(&o);
            if matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good)
                && matches!(o.part, Part::Note | Part::TwinHalf | Part::Pip(_))
            {
                self.last_err = Some((o.error as f32 * 1000.0 / self.rate as f32, t));
            }
            self.feedback(&o, t, cues);
        }
        let after_mult = self.score.multiplier();
        if after_mult > before_mult {
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, pan: 0.0, gain: 0.5, variant: after_mult }));
        }
        let t_now = t;
        self.tracers.retain(|tr| t_now - tr.t0 < TRACER_SECS);
        self.particles.retain(|p| t_now - p.t0 < PARTICLE_SECS);
    }

    fn feedback(&mut self, o: &Outcome, t: f64, cues: &mut Vec<Cue>) {
        let pan = (o.pos.x / 4.0).clamp(-1.0, 1.0);
        let variant = o.note_id.unwrap_or(0);
        match (o.part, o.judgement) {
            // Held tick: a light haptic pulse only (GAME_DESIGN §8).
            (Part::Tick(_), Judgement::Perfect) => {
                if let Some(h) = o.hand {
                    cues.push(Cue::Haptic { hand: h as usize, amplitude: 0.35, ms: 8 });
                }
                return;
            }
            // Dropped ticks arrive in bulk after a break or missed head.
            (Part::Tick(_), _) => return,
            // First half of a Twin: confirm the hand, score comes with the pair.
            (Part::TwinHalf, _) => {
                if let Some(h) = o.hand {
                    cues.push(Cue::Haptic { hand: h as usize, amplitude: 0.5, ms: 15 });
                    self.last_hit[h as usize] = t;
                }
                return;
            }
            (Part::Break, _) => {
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Miss, pan, gain: 0.3, variant }));
                return;
            }
            _ => {}
        }
        let pip = matches!(o.part, Part::Pip(_));
        let (sfx, colour, burst) = match o.judgement {
            Judgement::Perfect => (Some(Sfx::HitPerfect), [1.0, 0.95, 0.7], 1.0),
            Judgement::Great => (Some(Sfx::HitGood), o.hand.map(hand_colour).unwrap_or(ANY_COLOUR), 0.8),
            Judgement::Good => (Some(Sfx::HitGood), [0.55, 0.55, 0.65], 0.55),
            Judgement::Miss => (Some(Sfx::Miss), [0.35, 0.08, 0.1], 0.0),
            Judgement::MineHit => (Some(Sfx::MineHit), MINE_COLOUR, 1.0),
            Judgement::MinePassed | Judgement::Stray => (None, [0.0; 3], 0.0),
        };
        if let Some(sfx) = sfx {
            let gain = if o.judgement == Judgement::Miss { 0.35 } else if pip { 0.5 } else { 0.7 };
            cues.push(Cue::Sfx(SfxCmd { sfx, pan, gain, variant }));
        }
        if let (Some(h), true) = (o.hand, burst > 0.0) {
            let amp = if o.judgement == Judgement::MineHit { 1.0 } else { 0.5 + 0.4 * burst };
            cues.push(Cue::Haptic { hand: h as usize, amplitude: amp, ms: if o.judgement == Judgement::MineHit { 80 } else { 30 } });
            self.last_hit[h as usize] = t;
        }
        if burst > 0.0 {
            let n = (PARTICLES_PER_HIT as f32 * burst * if pip { 0.5 } else { 1.0 }) as usize;
            for k in 0..n {
                if self.particles.len() >= MAX_PARTICLES {
                    break;
                }
                let s = variant.wrapping_mul(97).wrapping_add(k as u32 * 7919);
                let dir = math::normalize([hash01(s) - 0.5, hash01(s ^ 0x55) - 0.35, hash01(s ^ 0xAA) - 0.5]);
                let speed = 3.0 + 5.0 * hash01(s ^ 0x1234) * burst;
                self.particles.push(Particle {
                    pos: a(o.pos),
                    vel: [dir[0] * speed, dir[1] * speed, dir[2] * speed],
                    t0: t,
                    colour,
                    size: 0.08 + 0.10 * hash01(s ^ 0x77),
                });
            }
        }
    }

    pub fn finished(&self) -> bool {
        self.judge.finished()
    }

    /// Outcomes judged by the latest `update` (performance HUD error ticks).
    pub fn outcomes(&self) -> &[Outcome] {
        &self.outcomes
    }

    /// Fill `scene` for song frame `frame` (at the predicted display time),
    /// display-clock seconds `t`, musical `beat` (for pulses) and hand poses.
    pub fn build_scene(&self, frame: i64, t: f64, beat: f64, hands: &[HandPose; 2], scene: &mut Scene) {
        let calm = self.view.reduce_motion;
        let pulse = if calm { 0.0 } else { (-(beat.rem_euclid(1.0) as f32) * 7.0).exp() };
        arena(scene, if calm { 0.0 } else { beat }, pulse);

        // Targets, back to front is unnecessary (opaque + depth test).
        let rate = self.rate as f32;
        let r = self.judge.radius;
        for i in self.judge.visible_range(frame) {
            if self.judge.state(i) != TargetState::Pending {
                continue;
            }
            let tg = self.judge.targets()[i];
            let p = a(self.judge.position(&tg, frame));
            let to_hit = (tg.frame - frame) as f32 / rate; // seconds until hit time
            let approach = self.judge.approach_frames() as f32 / rate;
            let near = (1.0 - to_hit / approach).clamp(0.0, 1.0);
            let c = scale3(kind_colour(tg.kind), self.view.brightness);
            let glow = 0.45 + 0.55 * near * near;
            let spin = math::quat_axis_angle([0.3, 1.0, 0.2], (t as f32) * 1.3 + tg.id as f32);
            let size = r * 0.85 * tg.radius_scale;
            // Twin: a faint bar joins the two halves.
            if let Role::TwinHalf { partner } = tg.role {
                if partner > i && self.judge.state(partner) == TargetState::Pending {
                    let q = a(self.judge.position(&self.judge.targets()[partner], frame));
                    line(scene, p, q, 0.03, [ANY_COLOUR[0], ANY_COLOUR[1], ANY_COLOUR[2], 0.25 + 0.4 * near]);
                }
            }
            match tg.kind {
                NoteKind::Mine => {
                    let s = size * (0.9 + 0.15 * pulse);
                    scene.push(MeshId::Spike, p, [s, s * 1.4, s], spin, [c[0], c[1], c[2], glow]);
                }
                _ => {
                    scene.push(MeshId::Gem, p, [size; 3], spin, [c[0], c[1], c[2], glow]);
                    // Shape cue for hand-coloured targets: a notch on that side.
                    let side = match tg.kind {
                        NoteKind::Left => -1.0,
                        NoteKind::Right => 1.0,
                        _ => 0.0,
                    };
                    if side != 0.0 {
                        let q = math::quat_look([p[0] - hands_mid(hands)[0], 0.0, p[2] - hands_mid(hands)[2]]);
                        let off = math::quat_rotate(q, [side * size * 1.25, 0.0, 0.0]);
                        scene.push(
                            MeshId::Cube,
                            [p[0] + off[0], p[1] + off[1], p[2] + off[2]],
                            [size * 0.35, size * 0.9, size * 0.35],
                            q,
                            [c[0], c[1], c[2], 1.0],
                        );
                    }
                }
            }
            // Approach ring: closes onto the shell exactly at the hit time.
            if to_hit < RING_SECS && to_hit > -0.1 {
                let k = (to_hit / RING_SECS).max(0.0);
                let rs = size * (1.15 + 2.5 * k);
                let face = math::quat_look([self.judge.arena.head.x - p[0], 0.0, self.judge.arena.head.z - p[2]]);
                let face = math::quat_mul(face, math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI));
                scene.push(MeshId::Ring, p, [rs, rs, 1.0], face, [c[0], c[1], c[2], 0.4 + 0.6 * (1.0 - k)]);
            }
        }

        self.hold_scene(frame, t, scene);

        for tr in &self.tracers {
            let age = ((t - tr.t0) / TRACER_SECS) as f32;
            let d = [tr.to[0] - tr.from[0], tr.to[1] - tr.from[1], tr.to[2] - tr.from[2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let mid = [tr.from[0] + d[0] * 0.5, tr.from[1] + d[1] * 0.5, tr.from[2] + d[2] * 0.5];
            let w = 0.012 * (1.0 - age).max(0.1);
            let c = tr.colour;
            scene.push(MeshId::Cube, mid, [w, w, len], math::quat_look(d), [c[0], c[1], c[2], 1.0]);
        }

        for p in &self.particles {
            let age = (t - p.t0) as f32;
            let k = age / PARTICLE_SECS as f32;
            let drag = 1.0 - 0.6 * k;
            let pos = [
                p.pos[0] + p.vel[0] * age * drag,
                p.pos[1] + p.vel[1] * age * drag - 1.5 * age * age,
                p.pos[2] + p.vel[2] * age * drag,
            ];
            let s = p.size * (1.0 - k);
            let c = p.colour;
            let rot = math::quat_axis_angle(p.vel, age * 9.0);
            scene.push(MeshId::Cube, pos, [s; 3], rot, [c[0], c[1], c[2], 1.0 - 0.5 * k]);
        }

        for (h, hp) in hands.iter().enumerate() {
            if hp.valid {
                let flash = (1.0 - ((t - self.last_hit[h]) / 0.15) as f32).clamp(0.0, 1.0);
                blaster(scene, hp, if h == 0 { LEFT_COLOUR } else { RIGHT_COLOUR }, flash);
            }
        }

        hud(scene, &self.score, self.judge.arena.head, pulse);
        if let (true, Some((ms, t0))) = (self.view.show_ms, self.last_err) {
            if t - t0 < ERR_SHOW_SECS {
                error_readout(scene, ms, self.judge.arena.head, (1.0 - (t - t0) / ERR_SHOW_SECS) as f32);
            }
        }
    }
}

impl Play {
    /// Sustain beams: a tube along each upcoming or active hold's path on
    /// the strike shell, an end node, and the cursor the ray must follow.
    fn hold_scene(&self, frame: i64, t: f64, scene: &mut Scene) {
        const STEPS: usize = 12;
        let approach = self.judge.approach_frames();
        for h in self.judge.holds() {
            let (from_u, bright, colour) = match h.state {
                HoldState::Waiting if frame >= h.start - approach => {
                    let near = 1.0 - ((h.start - frame) as f32 / approach.max(1) as f32).clamp(0.0, 1.0);
                    (0.0, 0.15 + 0.35 * near * near, scale3(kind_colour(self.judge.targets()[h.target].kind), self.view.brightness))
                }
                HoldState::Active { hand, .. } => {
                    let u = (frame - h.start) as f32 / (h.end - h.start).max(1) as f32;
                    (u.clamp(0.0, 1.0), 0.9, scale3(hand_colour(hand), self.view.brightness))
                }
                _ => continue,
            };
            let mut prev = a(self.judge.hold_point(h, from_u));
            for k in 1..=STEPS {
                let u = from_u + (1.0 - from_u) * k as f32 / STEPS as f32;
                let p = a(self.judge.hold_point(h, u));
                line(scene, prev, p, 0.06, [colour[0], colour[1], colour[2], bright]);
                prev = p;
            }
            let end = a(self.judge.hold_point(h, 1.0));
            let s = self.judge.radius * 0.35;
            scene.push(MeshId::Gem, end, [s; 3], QUAT_ID, [colour[0], colour[1], colour[2], bright]);
            if let HoldState::Active { .. } = h.state {
                let c = a(self.judge.hold_cursor(h, frame));
                let wob = 1.0 + 0.08 * ((t * 18.0).sin() as f32);
                let s = self.judge.tube_radius() * 0.8 * wob;
                let spin = math::quat_axis_angle([0.0, 1.0, 0.0], t as f32 * 4.0);
                scene.push(MeshId::Gem, c, [s; 3], spin, [colour[0], colour[1], colour[2], 1.0]);
            }
        }
    }
}

/// Arena and blasters without a song in play (menus, results). `beat` drives
/// the pulse from whatever music is playing (None = slow idle breathing).
/// `reduce_motion` freezes the pulse and grid scroll.
pub fn ambient_scene(scene: &mut Scene, t: f64, beat: Option<f64>, hands: &[HandPose; 2], reduce_motion: bool) {
    let b = if reduce_motion { 0.0 } else { beat.unwrap_or(t * 0.5) };
    let pulse = if reduce_motion { 0.0 } else { (-(b.rem_euclid(1.0) as f32) * 7.0).exp() * if beat.is_some() { 1.0 } else { 0.35 } };
    arena(scene, b, pulse);
    for (h, hp) in hands.iter().enumerate() {
        if hp.valid {
            blaster(scene, hp, if h == 0 { LEFT_COLOUR } else { RIGHT_COLOUR }, 0.0);
        }
    }
}

/// A straight glowing line (menu pointers).
pub fn line(scene: &mut Scene, from: [f32; 3], to: [f32; 3], width: f32, colour: [f32; 4]) {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if len <= 1e-4 {
        return;
    }
    let mid = [from[0] + d[0] * 0.5, from[1] + d[1] * 0.5, from[2] + d[2] * 0.5];
    scene.push(MeshId::Cube, mid, [width, width, len], math::quat_look(d), colour);
}

fn hands_mid(h: &[HandPose; 2]) -> [f32; 3] {
    match (h[0].valid, h[1].valid) {
        (true, true) => [(h[0].pos[0] + h[1].pos[0]) / 2.0, 0.0, (h[0].pos[2] + h[1].pos[2]) / 2.0],
        (true, false) => h[0].pos,
        (false, true) => h[1].pos,
        _ => [0.0; 3],
    }
}

fn arena(scene: &mut Scene, beat: f64, pulse: f32) {
    // Cross lines scroll one spacing per beat towards the player: tempo you can see.
    let scroll = beat.rem_euclid(1.0) as f32 * 1.5;
    let c = ARENA_COLOUR;
    // Floor grid, 1 m pitch, fading with distance via fog in the shader.
    for i in -12..=12 {
        let f = i as f32;
        let major = i % 4 == 0;
        let w = if major { 0.025 } else { 0.012 };
        let g = if major { 0.35 + 0.4 * pulse } else { 0.18 + 0.12 * pulse };
        scene.push(MeshId::Cube, [f, 0.0, -6.0], [w, 0.004, 36.0], QUAT_ID, [c[0], c[1], c[2], g]);
        scene.push(MeshId::Cube, [0.0, 0.0, -6.0 + f * 1.5 + scroll], [26.0, 0.004, w], QUAT_ID, [c[0], c[1], c[2], g]);
    }
    // Beat sun: concentric rings on the horizon that flare on every beat.
    let sun = [1.0, 0.35, 0.6];
    for (k, rad) in [11.0f32, 8.5, 6.0].into_iter().enumerate() {
        let g = (0.25 + 0.75 * pulse) * (1.0 - 0.2 * k as f32);
        scene.push(MeshId::Ring, [0.0, 16.0, -48.0], [rad, rad, 1.0], QUAT_ID, [sun[0], sun[1], sun[2], g]);
    }
    // Ring of faceted monoliths whose edges pulse with the kick.
    for k in 0..18 {
        // Half-step offset keeps the straight-ahead sightline clear.
        let ang = (k as f32 + 0.5) / 18.0 * std::f32::consts::TAU;
        let rad = 20.0;
        let h = 6.0 + 5.0 * hash01(k * 31 + 7);
        let pos = [ang.sin() * rad, h * 0.5 - 0.5, -ang.cos() * rad];
        let q = math::quat_axis_angle([0.0, 1.0, 0.0], -ang + 0.3 * hash01(k));
        let glow = 0.08 + 0.35 * pulse * hash01(k * 13 + 1);
        scene.push(MeshId::Cube, pos, [1.6, h, 1.6], q, [c[0] * 0.6, c[1] * 0.6, c[2], glow]);
        scene.push(
            MeshId::Cube,
            [pos[0], h - 0.4, pos[2]],
            [1.7, 0.06, 1.7],
            q,
            [c[0], c[1] + 0.2, 1.0, 0.5 + 0.5 * pulse],
        );
    }
}

fn blaster(scene: &mut Scene, hp: &HandPose, c: [f32; 3], flash: f32) {
    let at = |local: [f32; 3]| {
        let o = math::quat_rotate(hp.rot, local);
        [hp.pos[0] + o[0], hp.pos[1] + o[1], hp.pos[2] + o[2]]
    };
    let body = [0.2, 0.22, 0.28];
    scene.push(MeshId::Cube, at([0.0, -0.015, 0.03]), [0.035, 0.05, 0.14], hp.rot, [body[0], body[1], body[2], 0.05]);
    scene.push(MeshId::Cube, at([0.0, 0.0, -0.07]), [0.018, 0.018, 0.12], hp.rot, [c[0], c[1], c[2], 0.5 + 0.5 * flash]);
    // Faint laser sight; length keeps it out of the face at close range.
    let len = 6.0;
    scene.push(MeshId::Cube, at([0.0, 0.0, -0.13 - len / 2.0]), [0.0025, 0.0025, len], hp.rot, [c[0], c[1], c[2], 0.35]);
}

/// Seven-segment digits made from cubes: score above, combo + multiplier below.
fn hud(scene: &mut Scene, s: &ScoreState, head: Vec3, pulse: f32) {
    // Below the target field, readable with a glance down (5 m, ~10 deg low).
    let k = 0.55;
    let base = [head.x, head.y - 0.6, head.z - 5.0];
    let white = [0.85, 0.9, 1.0, 0.9];
    number(scene, s.score, 7, base, 0.42 * k, white);
    let combo_col = if s.combo >= 32 { [1.0, 0.8, 0.3, 0.6 + 0.4 * pulse] } else { [0.6, 0.8, 1.0, 0.8] };
    number(scene, u64::from(s.combo), 4, [base[0] - 1.1 * k, base[1] - 0.95 * k, base[2]], 0.26 * k, combo_col);
    number(scene, u64::from(s.multiplier()), 1, [base[0] + 1.1 * k, base[1] - 0.95 * k, base[2]], 0.26 * k, [1.0, 0.6, 0.2, 1.0]);
    // Life bar.
    let w = 3.6 * k;
    let life = (s.health / pulsefire_core::score::HEALTH_MAX).clamp(0.0, 1.0);
    let lc = if life < 0.25 { [1.0, 0.2, 0.2, 1.0] } else { [0.3, 1.0, 0.6, 0.8] };
    scene.push(MeshId::Cube, [base[0], base[1] - 1.45 * k, base[2]], [w + 0.06, 0.1, 0.02], QUAT_ID, [0.1, 0.12, 0.2, 0.2]);
    scene.push(
        MeshId::Cube,
        [base[0] - w / 2.0 + w * life / 2.0, base[1] - 1.45 * k, base[2] + 0.02],
        [w * life, 0.07, 0.02],
        QUAT_ID,
        lc,
    );
}

/// Early/late readout between combo and multiplier: a minus bar for early,
/// a plus for late, then whole ms (blue early, amber late, white within 5 ms).
fn error_readout(scene: &mut Scene, ms: f32, head: Vec3, fade: f32) {
    let k = 0.55;
    let h = 0.2 * k;
    let n = ms.abs().round().min(999.0) as u64;
    let digits = if n >= 100 { 3 } else if n >= 10 { 2 } else { 1 };
    let c = if n <= 5 { [0.9, 0.95, 1.0] } else if ms < 0.0 { [0.45, 0.7, 1.0] } else { [1.0, 0.65, 0.3] };
    let col = [c[0], c[1], c[2], 0.3 + 0.7 * fade];
    let centre = [head.x + 0.05 * k, head.y - 0.6 - 0.95 * k, head.z - 5.0];
    number(scene, n, digits, centre, h, col);
    if n == 0 {
        return;
    }
    let w = h * 0.55;
    let t = h * 0.16;
    let x = centre[0] - w * 1.6 * (digits as f32 + 1.0) / 2.0 - w * 0.2;
    scene.push(MeshId::Cube, [x, centre[1], centre[2]], [w * 0.8, t, t], QUAT_ID, col);
    if ms > 0.0 {
        scene.push(MeshId::Cube, [x, centre[1], centre[2]], [t, w * 0.8, t], QUAT_ID, col);
    }
}

const SEGMENTS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

fn number(scene: &mut Scene, n: u64, digits: usize, centre: [f32; 3], h: f32, col: [f32; 4]) {
    let w = h * 0.55;
    let t = h * 0.16;
    let pitch = w * 1.6;
    let x0 = centre[0] + pitch * (digits as f32 - 1.0) / 2.0;
    let mut rest = n;
    for d in 0..digits {
        let x = x0 - pitch * d as f32;
        if d > 0 && rest == 0 {
            // Leading zeros: a dim baseline keeps the width stable.
            scene.push(MeshId::Cube, [x, centre[1] - h, centre[2]], [w * 0.9, t, t], QUAT_ID, [0.2, 0.25, 0.35, 0.2]);
            continue;
        }
        let bits = SEGMENTS[(rest % 10) as usize];
        rest /= 10;
        // Segments a..g: (offset, vertical).
        let segs: [([f32; 2], bool); 7] = [
            ([0.0, h], false),
            ([w / 2.0, h / 2.0], true),
            ([w / 2.0, -h / 2.0], true),
            ([0.0, -h], false),
            ([-w / 2.0, -h / 2.0], true),
            ([-w / 2.0, h / 2.0], true),
            ([0.0, 0.0], false),
        ];
        for (i, (o, vertical)) in segs.iter().enumerate() {
            if bits & (1 << i) != 0 {
                let scale = if *vertical { [t, h * 0.9, t] } else { [w * 0.9, t, t] };
                scene.push(MeshId::Cube, [x + o[0], centre[1] + o[1], centre[2]], scale, QUAT_ID, col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::{find, Song};
    use pulsefire_core::chart::Difficulty;

    const RATE: u32 = 48_000;

    fn play() -> Play {
        let song = Song::generate(find("first-light").unwrap());
        Play::new(&song.chart(Difficulty::Normal), RATE, [0.0, 1.6, 0.0])
    }

    /// Aim a hand straight at a target as it will be at `frame`.
    fn aim_at(p: &Play, i: usize, frame: i64) -> HandPose {
        let origin = [0.2, 1.3, -0.3];
        let tg = p.judge.targets()[i];
        let c = a(p.judge.position(&tg, frame));
        let dir = [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]];
        HandPose { pos: origin, rot: math::quat_look(dir), valid: true }
    }

    #[test]
    fn perfect_shots_score_and_emit_feedback() {
        let mut p = play();
        let mut cues = Vec::new();
        let n = p.judge.targets().len();
        assert!(n > 20);
        for i in 0..n {
            let tg = p.judge.targets()[i];
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            if tg.kind == NoteKind::Mine {
                continue;
            }
            let pose = aim_at(&p, i, tg.frame);
            p.shoot(tg.frame, hand, pose, tg.frame as f64 / RATE as f64, &mut cues);
            p.update(tg.frame + 10, tg.frame as f64 / RATE as f64, &mut cues);
        }
        p.update(i64::MAX / 4, 1e6, &mut cues);
        assert!(p.finished());
        assert_eq!(p.score.miss, 0);
        assert!(p.score.perfect > 20);
        assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect)));
        assert!(cues.iter().any(|c| matches!(c, Cue::Haptic { .. })));
    }

    #[test]
    fn view_options_change_drawing_only() {
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let mut p = play();
        let i = p.judge.targets().iter().position(|t| t.kind != NoteKind::Mine && matches!(t.role, Role::Note)).unwrap();
        let tg = p.judge.targets()[i];
        let before = tg.frame - 2000;
        let gem_rgb = |p: &Play| {
            let mut sc = Scene::default();
            p.build_scene(before, 0.0, 0.3, &hands, &mut sc);
            sc.lists[MeshId::Gem as usize][0].color
        };
        let base = gem_rgb(&p);
        p.view.brightness = 1.3;
        let bright = gem_rgb(&p);
        assert!((bright[0] - base[0] * 1.3).abs() < 1e-5 && (bright[1] - base[1] * 1.3).abs() < 1e-5);
        assert_eq!(bright[3], base[3], "glow unchanged");

        // Reduce motion: the arena is identical on and off the beat.
        p.view.reduce_motion = true;
        let arena_at = |p: &Play, beat: f64| {
            let mut sc = Scene::default();
            p.build_scene(before, 0.0, beat, &hands, &mut sc);
            sc.lists[MeshId::Cube as usize].iter().map(|c| (c.pos, c.scale, c.color)).collect::<Vec<_>>()
        };
        assert_eq!(arena_at(&p, 4.0), arena_at(&p, 4.37));
        p.view.reduce_motion = false;
        assert_ne!(arena_at(&p, 4.0), arena_at(&p, 4.37));

        // Tracer colour override and the early/late readout after a 12 ms late hit.
        p.view.tracer = Some([0.1, 0.2, 0.3]);
        let late = tg.frame + RATE as i64 * 12 / 1000;
        let hand = if tg.kind == NoteKind::Left { Hand::Left } else { Hand::Right };
        let mut cues = Vec::new();
        p.shoot(late, hand, aim_at(&p, i, late), 1.0, &mut cues);
        assert_eq!(p.tracers.last().unwrap().colour, [0.1, 0.2, 0.3]);
        p.update(late + 10, 1.0, &mut cues);
        let (ms, _) = p.last_err.expect("hit recorded");
        assert!((ms - 12.0).abs() < 0.1, "{ms}");
        let cubes = |p: &Play, t: f64| {
            let mut sc = Scene::default();
            p.build_scene(late + 10, t, 0.0, &hands, &mut sc);
            sc.lists[MeshId::Cube as usize].len()
        };
        let shown = cubes(&p, 1.1);
        assert!(shown > cubes(&p, 1.0 + ERR_SHOW_SECS + 0.1), "readout fades out");
        p.view.show_ms = false;
        assert!(cubes(&p, 1.1) < shown, "readout off");
    }

    #[test]
    fn missing_everything_expires_notes_and_costs_life() {
        let mut p = play();
        let mut cues = Vec::new();
        let last = p.judge.targets().last().unwrap().frame;
        let mut f = -48_000;
        while f < last + 96_000 {
            p.update(f, f as f64 / RATE as f64, &mut cues);
            f += 48_000 / 90;
        }
        assert!(p.finished());
        assert!(p.score.miss > 0);
        assert_eq!(p.score.combo, 0);
    }

    #[test]
    fn scene_contains_targets_hud_and_hands_and_effects_expire() {
        let mut p = play();
        let mut scene = Scene::default();
        let tg = p.judge.targets()[0];
        let hands = [aim_at(&p, 0, tg.frame), HandPose::default()];
        p.build_scene(tg.frame - 1000, 0.0, 0.0, &hands, &mut scene);
        assert!(!scene.lists[MeshId::Gem as usize].is_empty() || !scene.lists[MeshId::Spike as usize].is_empty());
        assert!(!scene.lists[MeshId::Ring as usize].is_empty());
        let base = scene.len();
        assert!(base < 2000, "instance budget");
        let mut cues = Vec::new();
        p.shoot(tg.frame, Hand::Left, hands[0], 0.0, &mut cues);
        p.update(tg.frame, 0.0, &mut cues);
        scene.clear();
        p.build_scene(tg.frame, 0.01, 0.0, &hands, &mut scene);
        assert!(scene.len() > base / 2);
        p.update(tg.frame + 1, 5.0, &mut cues);
        assert!(p.tracers.is_empty() && p.particles.is_empty());
        assert_eq!(std::mem::size_of::<Instance>(), 64);
    }

    #[test]
    fn seven_segment_digits_have_expected_segment_counts() {
        let mut s = Scene::default();
        number(&mut s, 8, 1, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 7);
        s.clear();
        number(&mut s, 1, 1, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 2);
        s.clear();
        // "0007": three segments for 7 plus three dim leading bars.
        number(&mut s, 7, 4, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 3 + 3);
        s.clear();
        number(&mut s, 0, 3, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 6 + 2);
    }

    const HOLD_CHART: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nhold 960 1 R d2 dur=960 path=d2>f2\ntap 3840 2 any d2\n";

    /// Press the hold head, follow the cursor with the right hand each frame
    /// and let go at `release`. Returns the play and the scene mid-hold.
    fn run_hold(release: i64) -> (Play, Scene) {
        let chart = Chart::parse(HOLD_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let mut cues = Vec::new();
        let mut scene = Scene::default();
        let head = p.judge.targets()[0].frame;
        let origin = [0.0, 1.6, 0.0];
        let look = |c: [f32; 3]| HandPose { pos: origin, rot: math::quat_look([c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]]), valid: true };
        let mut hands = [HandPose::default(); 2];
        let mut f = head - 48_000;
        let grace = p.judge.windows.late_grace;
        while f < 200_000 {
            if f >= head && f - 533 < head {
                p.shoot(head, Hand::Right, look(a(p.judge.position(&p.judge.targets()[0], head))), 0.0, &mut cues);
            }
            let held = f >= head && f < release;
            hands[1] = look(a(p.judge.hold_cursor(&p.judge.holds()[0], f - grace)));
            // Release edges are reported a little before the poll that sees them.
            let edge = (f >= release && f - 533 < release).then_some(release);
            p.hold_input(f, [false, held], &hands, [None, edge]);
            p.update(f, f as f64 / RATE as f64, &mut cues);
            if (72_000..72_533).contains(&f) {
                p.build_scene(f, f as f64 / RATE as f64, 0.0, &hands, &mut scene);
            }
            f += 533;
        }
        assert!(p.finished());
        (p, scene)
    }

    #[test]
    fn holds_follow_trigger_and_aim_and_draw_a_tube() {
        let (p, scene) = run_hold(100_000);
        assert_eq!((p.score.ticks_held, p.score.holds_broken), (4, 0), "{:?}", p.score);
        assert!(scene.lists[MeshId::Cube as usize].len() >= 12, "tube segments");
        // Let go half way: the hold breaks and the rest is dropped.
        // The recorded replay reproduces the run exactly.
        let (back_score, back) = p.replay.play_back(&Chart::parse(HOLD_CHART).unwrap()).unwrap();
        assert_eq!((back_score.score, back_score.ticks_held), (p.score.score, p.score.ticks_held));
        assert!(back.iter().any(|o| matches!(o.part, Part::Tick(4))));
        let (p, _) = run_hold(70_000);
        assert_eq!((p.score.ticks_held, p.score.ticks_dropped, p.score.holds_broken), (1, 3, 1), "{:?}", p.score);
        // A tap on the head (released next frame) also breaks it.
        let (p, _) = run_hold(48_000 + 533);
        assert_eq!(p.score.holds_broken, 1);
    }
}
