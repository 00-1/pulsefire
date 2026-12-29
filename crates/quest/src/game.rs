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

mod aftermath;
mod bristle;
mod clearance;
mod deflect;
mod dodge;
mod escape;
mod gnaw;
mod grade;
mod demo;
pub(crate) mod hit_body;
mod hit_glow;
pub mod hud_back;
mod hold_input;
mod listener;
mod neck;
#[cfg(test)]
mod one_window;
mod overdrive;
mod plate_ring;
mod popups;
mod posture;
mod rest;
mod rival;
mod scoring;
mod shed;
mod slither;
mod twin_lean;
mod surge;
mod split;
mod startle;
mod cower;
mod topple;
mod torn;
mod turn_away;
pub(crate) mod swoop;

pub(crate) use listener::Listener;

use self::grade::Grades;
use self::hold_input::AimQueue;
use pulsefire_core::modifier::{fade_visibility, Modifier};
use pulsefire_core::pace::{Pace, PaceLine};
use std::sync::Arc;

use pulsefire_audio::song::HitNotes;
use pulsefire_audio::synth::{Gunship, Impact, Sfx};
use pulsefire_audio::SfxCmd;
use pulsefire_core::chart::{Chart, Hand, NoteKind};
use pulsefire_core::geom::{ray_sphere, Ray, Vec3};
use pulsefire_core::judge::{Arena, Form, HoldState, Input, InputKind, Judge, Judgement, Outcome, Part, Role, Target, TargetState};
use pulsefire_core::knobs::{self, Knob};
use pulsefire_core::obstacle::Tracker;
use pulsefire_core::replay::{head_at, pose_at, HandSample, PoseSample, Replay};
use pulsefire_core::score::ScoreState;
use pulsefire_game::aim::AimPlot;
use pulsefire_game::tutorial::Demo;

use crate::blaster::{self, AXIS as GUN_AXIS, BARREL as GUN_BARREL};
use crate::boss::{self, Blow, Boss};
use crate::debris::{self, Burst, Giant, Made, Voxel};
use crate::enemies::{self, Species, Stance};
use crate::finale::{Finale, Finish};
use crate::math::{self, Quat, QUAT_ID};
use crate::mesh::{MeshId, MESH_COUNT, RING_INNER};
use crate::obstacles;
use crate::scenery::{self, beam, glow};
use crate::shock_tone;
use crate::torn_tone;
use crate::show::{self, Show, ShowTrack};
use crate::terrain;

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

/// One piece of the ride (`terrain::laid`). Its instance is read by
/// terrain.vert: offset and kick, arena colour and light, accent and flash,
/// then glint phase, sky level, beat lines and roll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub piece: u16,
    pub behind: bool,
    pub inst: Instance,
}

pub struct Scene {
    pub lists: [Vec<Instance>; MESH_COUNT],
    pub ground: Vec<Ground>,
    pub(crate) sightlines: obstacles::Sightlines,
    /// Instances left out since start because their list was full.
    pub over: u32,
    /// What moves with each hand ([`Scene::in_hand`]).
    pub(crate) held: [[Option<crate::latch::Held>; crate::latch::PARTS]; 2],
}

/// Instances reserved per mesh list up front (128 KiB each): a list that
/// first reaches a new high-water mark mid-song (particle bursts, a dense
/// passage) would otherwise reallocate on the frame thread.
pub const SCENE_RESERVE: usize = 2048;
/// Tiles carry the debris, digits and words: up to 2,067 in the charts the
/// gate's bots play, and 3,860 on RECORDS with everything won and the
/// performance display on. `bot_gate` and `monkey` check every list.
const TILE_RESERVE: usize = 5120;

pub fn reserve(list: usize) -> usize {
    if list == MeshId::Tile as usize { TILE_RESERVE } else { SCENE_RESERVE }
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            lists: std::array::from_fn(|i| Vec::with_capacity(reserve(i))),
            ground: Vec::with_capacity(8 + terrain::MAX_MOVERS),
            sightlines: obstacles::Sightlines::default(),
            over: 0,
            held: Default::default(),
        }
    }
}

impl Scene {
    pub fn clear(&mut self) {
        self.lists.iter_mut().for_each(Vec::clear);
        self.ground.clear();
        self.held = Default::default();
    }
    pub fn push(&mut self, mesh: MeshId, pos: [f32; 3], scale: [f32; 3], rot: Quat, color: [f32; 4]) {
        self.add(mesh as usize, Instance {
            pos: [pos[0], pos[1], pos[2], 0.0],
            scale: [scale[0], scale[1], scale[2], 0.0],
            rot,
            color,
        });
    }
    /// A full list leaves the rest out: growing it would copy it on the
    /// frame thread.
    pub fn add(&mut self, list: usize, i: Instance) {
        // A mirrored mesh would show its inside (`render::Pass::cull`).
        debug_assert!(!(i.scale[..3].iter().product::<f32>() < 0.0), "mesh {list} turned inside out: {:?}", i.scale);
        let l = &mut self.lists[list];
        if l.len() == l.capacity() {
            self.over = self.over.saturating_add(1);
            return;
        }
        l.push(i);
    }
    pub fn len(&self) -> usize {
        self.lists.iter().map(Vec::len).sum::<usize>() + self.ground.len()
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

    /// Turned about the hand's own left-right axis, `deg` degrees up.
    pub fn tilted(self, deg: f32) -> HandPose {
        if deg == 0.0 {
            return self;
        }
        HandPose { rot: math::quat_mul(self.rot, math::quat_axis_angle([1.0, 0.0, 0.0], deg.to_radians())), ..self }
    }
}

/// Feedback the host must dispatch immediately (audio queue / haptics).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    Sfx(SfxCmd),
    Hold { hand: usize, amplitude: f32, ms: u32, progress: u8 },
    Accent { hand: usize, amplitude: f32 },
    Haptic { hand: usize, amplitude: f32, ms: u32 },
    /// Sent ahead of a beat that is heard at monotonic `at_ns`.
    Pulse { hand: usize, amplitude: f32, ms: u32, at_ns: i64 },
}

pub const LEFT_COLOUR: [f32; 3] = [0.10, 0.85, 1.00];
pub const RIGHT_COLOUR: [f32; 3] = [1.00, 0.62, 0.12];
const ANY_COLOUR: [f32; 3] = [0.85, 0.75, 1.00];
const MINE_COLOUR: [f32; 3] = [1.00, 0.12, 0.18];
/// Mine shell (nearly black, faceted) and its slow violet thorns
/// (GAME_DESIGN §2). On a bright sky the shell shows, on a dark one the
/// thorns: `screenshot targets` measures both in every song.
const MINE_SHELL: [f32; 3] = [0.05, 0.03, 0.07];
const MINE_SHELL_GLOW: f32 = 0.25;
const MINE_RIM: [f32; 3] = [0.72, 0.34, 1.00];
/// Reach of the four diagonal thorns, and their thickness, over the shell's
/// size. An X, never a ring: a ring closed on a shell is a target's "now"
/// (CI screenshots), and colour alone does not tell them apart.
const MINE_THORN: f32 = 1.9;
const MINE_THORN_W: f32 = 0.26;
/// The thorns breathe at this rate, off any beat (mines are never shot on one).
const MINE_RIM_HZ: f64 = 0.4;

/// Mine thorn emissive at display time `t`: 0.65..0.85, phase per target id;
/// always under a target's 100% core.
fn mine_rim_glow(t: f64, id: u32) -> f32 {
    let ph = (t * MINE_RIM_HZ * std::f64::consts::TAU + f64::from(id)).sin() as f32;
    0.75 + 0.1 * ph
}
const ARENA_COLOUR: [f32; 3] = [0.20, 0.30, 0.65];
const SUN_COLOUR: [f32; 3] = [1.0, 0.35, 0.6];

const TRACER_SECS: f64 = 0.09;
/// At x8 a tracer lasts a third longer and is this much wider.
const TRACER_STREAK_SECS: f64 = 0.03;
const TRACER_STREAK_W: f32 = 0.5;
/// How much larger the muzzle's light is at x8.
const MUZZLE_STREAK: f32 = 0.4;
/// Hit-stops over the plain one (LAB: HIT STOP): a burst's last mite, a
/// whole twin or suit of armour, the boss.
const STOP_SWARM: f32 = 4.0 / 3.0;
const STOP_HEAVY: f32 = 5.0 / 3.0;
const STOP_BOSS: f32 = 8.0 / 3.0;
/// How grey the arena turns as a long streak is lost, and for how long.
const LOSS_GREY: f32 = 0.4;
const LOSS_SECS: f64 = 0.4;
/// Soft halo along a tracer (GAME_DESIGN §8): half width and level.
const TRACER_HALO_M: f32 = 0.028;
const TRACER_MUZZLE_M: f32 = 0.14;
const TRACER_HALO: f32 = 0.5;
/// Halo around a target: radius over the shell's, level at full core glow.
pub const HALO_SCALE: f32 = 2.3;
pub const HALO_LEVEL: f32 = 0.55;
/// Muzzle flash: duration and radius.
const MUZZLE_SECS: f64 = 0.06;
const MUZZLE_M: f32 = 0.09;
/// A shielded one: its body and shield to the side of the weak spot, over
/// the target's size.
const GUARD_BODY: f32 = 0.55;
const GUARD_SHIELD: f32 = deflect::SHIELD_X;
/// Centre of a left or right target's side mark, over its size: past the
/// longest wing.
const SIDE_MARK: f32 = 1.55;
const MAX_PARTICLES: usize = 512;
/// The small white ring in the middle of a bullseye.
const BULLSEYE_SECS: f32 = 0.08;
const BULLSEYE_COLOUR: [f32; 3] = [0.8, 0.8, 0.78];
/// GAME_DESIGN §8: Perfect 24 voxels, Great 16, Good 8 (burst 1, 2/3, 1/3).
const PARTICLES_PER_HIT: usize = 24;
/// GAME_DESIGN §2/§9: in a target's last 0.5 s its timing ring contracts
/// from 3x the shell radius to the shell edge while its core brightens from
/// 30% to 100% emissive; before that it holds at 30% (bright values are
/// reserved for imminent targets).
pub const RING_SECS: f32 = 0.5;
const CORE_DIM: f32 = 0.3;
/// How bright the ring is where its last 0.5 s begin.
const RING_FAINT: f32 = 0.4;

/// Seconds before its hit time at which a target's ring appears, for an
/// approach of `approach` seconds. On slow approaches it fades in earlier, so
/// that a beginner has something to time against for over half of the flight.
pub fn ring_lead(approach: f32) -> f32 {
    (knobs::get(Knob::RingLead) * approach).clamp(RING_SECS, 1.0)
}

/// Ring brightness `to_hit` seconds before the hit, for one that appears at
/// `lead`: it fades in, then brightens with the core.
pub fn ring_level(to_hit: f32, lead: f32) -> f32 {
    if to_hit < RING_SECS {
        1.0 - (1.0 - RING_FAINT) * (to_hit / RING_SECS).max(0.0)
    } else if to_hit < lead {
        RING_FAINT * (lead - to_hit) / (lead - RING_SECS)
    } else {
        0.0
    }
}

/// Core emissive `to_hit` seconds before a target's hit time (GAME_DESIGN §2).
pub fn core_glow(to_hit: f32) -> f32 {
    let k = (1.0 - to_hit / RING_SECS).clamp(0.0, 1.0);
    CORE_DIM + (1.0 - CORE_DIM) * k
}

/// Timing ring scale (outer radius) for a shell of radius `shell`; its inner
/// edge closes from 3x the shell radius to the shell edge at the hit time, and
/// at that same rate before. Further out the target is further away too, so an
/// early ring looks hardly larger than one at 3x.
pub fn ring_scale(shell: f32, to_hit: f32) -> f32 {
    let k = (to_hit / RING_SECS).max(0.0);
    shell / RING_INNER * (1.0 + 2.0 * k)
}
/// -4 dB (GAME_DESIGN §8 Good row).
const GOOD_DB_GAIN: f32 = 0.631;
/// Fail (GAME_DESIGN §4): live targets and hold tubes shrink and dim to
/// nothing over this long, inside the 1.5 s music sweep before results.
pub const DISSOLVE_SECS: f64 = 0.8;

// Shell spring (GAME_DESIGN §8): a shot that passes near a live target knocks
// its visual shell 6 cm along the impact; it springs back (ω = 60 rad/s,
// ζ = 0.75, within 5% in ~85 ms). The judge's hit volume never moves.
pub const SPRING_OMEGA: f32 = 60.0;
pub const SPRING_ZETA: f32 = 0.75;
pub const KICK_M: f32 = 0.06;
pub const KICK_CAP_M: f32 = 0.12;
/// Shots within this many hit radii of a target's centre knock its shell.
const KICK_REACH: f32 = 1.5;
const KICK_SECS: f64 = 0.25;
const MAX_KICKS: usize = 32;
/// Blaster recoil on every trigger edge: the barrel slides back this far, and
/// the drawn gun tips up and back. The aim, its sight and the tracer stay.
const RECOIL_M: f32 = 0.025;
const RECOIL_PUSH_M: f32 = 0.015;
/// Star at the muzzle: about two frames, and the length of its arms.
const STAR_SECS: f64 = 0.025;
const STAR_M: f32 = 0.11;
/// Live one-shot effects (miss ghosts, judgement marks, shock rings).
const MAX_FX: usize = 30;
/// Grade words, and as many labels above them.
const MAX_MARKS: usize = 6;
const GHOST_SECS: f64 = 0.2;
const MARK_SECS: f64 = 0.4;
/// Wrong-hand demonstration: the ghost shot fires this long before the
/// target's hit time (close to the shell, approach ring visible) and its
/// dashed tracer, X and grey flicker last `DEMO_SHOT_SECS`.
const DEMO_LEAD_SECS: f32 = 0.45;
const DEMO_SHOT_SECS: f64 = 0.4;
const FIZZLE: [f32; 3] = [0.45, 0.45, 0.5];
/// Judgement overlay: hit-volume ring colour, presses kept for the strip,
/// and the strip's span before and after NOW (seconds).
const OVERLAY_COLOUR: [f32; 3] = [0.75, 1.0, 0.75];
const OVERLAY_SHOTS: usize = 16;
const OVERLAY_PAST: f32 = 0.25;
const OVERLAY_FUTURE: f32 = 0.75;
/// Combo counter swell on milestones and red flash on a break.
const SWELL_SECS: f64 = 0.35;

/// Displacement of the critically-ish damped spring released at rest from
/// unit displacement, `tau` seconds later. Closed form, so the shell is in
/// the same place at a given display time at 72, 90 or 120 Hz (this replaces
/// the 1 ms substep integrator GAME_DESIGN §8 suggests: exact, not stepped).
/// Replay pose track cadence (both hands per sample).
pub const POSE_INTERVAL_SECS: f64 = 0.02;

/// Hands to draw while watching a replay at `frame`: the recorded track,
/// interpolated; `None` when the replay has no track (older files).
pub fn ghost_hands(track: &[PoseSample], frame: i64, rate: u32) -> Option<[HandPose; 2]> {
    if track.is_empty() {
        return None;
    }
    Some(pose_at(track, frame, rate).map(|h| h.map_or(HandPose::default(), |s| HandPose { pos: a(s.pos), rot: s.rot, valid: true })))
}

/// The recorded head while watching a replay at `frame` (interpolated);
/// `None` for files without a head slot or outside the track.
pub fn ghost_head(track: &[PoseSample], frame: i64, rate: u32) -> Option<HandPose> {
    head_at(track, frame, rate).map(|s| HandPose { pos: a(s.pos), rot: s.rot, valid: true })
}

/// Gaze marker radius (metres), how far behind the strike shell it sits
/// (targets always draw in front of it) and its dim grey.
pub const GAZE_RING_M: f32 = 0.22;
pub const GAZE_BEHIND_M: f32 = 0.5;
pub const GAZE_COLOUR: [f32; 4] = [0.30, 0.32, 0.36, 0.5];

/// Count-in ring (GAME_DESIGN §10): straight ahead, just behind the strike
/// shell, closing from `COUNT_IN_RING_M.0` to `.1` over the whole count-in
/// so it lands on the beat play starts; the beats left (4, 3, 2, 1) sit in
/// its centre and flash on each click.
pub const COUNT_IN_RING_M: (f32, f32) = (1.1, 0.5);
pub const COUNT_IN_COLOUR: [f32; 3] = [1.0, 0.82, 0.45];

/// `beats` is the time since the count-in started, in beats (`0..total`).
pub fn count_in_scene(scene: &mut Scene, arena: &Arena, beats: f64, total: u32, calm: bool) {
    if !(0.0..f64::from(total)).contains(&beats) {
        return;
    }
    let c = COUNT_IN_COLOUR;
    let h = arena.head;
    let centre = [h.x, h.y, h.z - (arena.strike + GAZE_BEHIND_M)];
    // In reduced motion keep the compact final ring and full-contrast
    // digits. Only the number changes, still on the click clock.
    let k = if calm { 1.0 } else { (beats / f64::from(total)) as f32 };
    let (r0, r1) = COUNT_IN_RING_M;
    let r = r0 + (r1 - r0) * k;
    // Ring one tone brighter per click, digits a tone down per quarter beat.
    let lit = crate::count_tone::ring(beats, total, calm);
    scene.push(MeshId::Ring, centre, [r, r, 1.0], QUAT_ID, [c[0] * lit, c[1] * lit, c[2] * lit, 1.0]);
    let left = total - beats.floor() as u32;
    let lit = crate::count_tone::digits(beats, calm);
    number(scene, u64::from(left), if left >= 10 { 2 } else { 1 }, centre, 0.3, [c[0] * lit, c[1] * lit, c[2] * lit, 1.0]);
}

/// Chart preview lane overlay colour (faint: under every target).
pub const LANE_COLOUR: [f32; 4] = [0.55, 0.58, 0.70, 0.35];
/// Lock-point marker ring radius and label pixel size at the strike shell.
const LANE_MARK_M: f32 = 0.07;
const LANE_LABEL_PX: f32 = 0.025;
/// Labels sit this far (degrees) outside the grid.
const LANE_LABEL_DEG: f32 = 6.0;

/// Chart preview (GAME_DESIGN §10): the 7x4 lock-point grid on the strike
/// shell as faint rings, column letters A-G over row 4 and row digits 1-4
/// left of column A, so a cell can be named as in a `.pfc` (`c2`).
/// `lean_deg` is the run's Easy lane lean (`judge::lean_deg`).
pub fn lane_grid_scene(scene: &mut Scene, arena: &Arena, lean_deg: f32) {
    use pulsefire_core::chart::cell_angles;
    let h = a(arena.head);
    let at = |az: f32, el: f32| {
        let d = pulsefire_core::geom::spherical(az + lean_deg, el, arena.strike, 0.0);
        [h[0] + d.x, h[1] + d.y, h[2] + d.z]
    };
    // Face the head (yaw and pitch) so rings and labels read flat.
    let face = |p: [f32; 3]| math::quat_look([p[0] - h[0], p[1] - h[1], p[2] - h[2]]);
    for col in 0..7u8 {
        for row in 1..=4u8 {
            let (az, el) = cell_angles(f32::from(col), f32::from(row), arena.seated);
            let p = at(az, el);
            scene.push(MeshId::Ring, p, [LANE_MARK_M, LANE_MARK_M, 1.0], face(p), LANE_COLOUR);
        }
        let (az, el) = cell_angles(f32::from(col), 4.0, arena.seated);
        let p = at(az, el + LANE_LABEL_DEG);
        let mut buf = [0u8; 4];
        text(scene, char::from(b'A' + col).encode_utf8(&mut buf), p, face(p), LANE_LABEL_PX, LANE_COLOUR);
    }
    for row in 1..=4u8 {
        let (az, el) = cell_angles(0.0, f32::from(row), arena.seated);
        let p = at(az - LANE_LABEL_DEG, el);
        let mut buf = [0u8; 4];
        text(scene, char::from(b'0' + row).encode_utf8(&mut buf), p, face(p), LANE_LABEL_PX, LANE_COLOUR);
    }
}

/// Where the head's forward ray (-Z) meets the strike shell around
/// `centre` (radius `strike`); `None` for a degenerate rotation.
pub fn gaze_point(head: &HandPose, centre: [f32; 3], strike: f32) -> Option<[f32; 3]> {
    let len = head.rot.iter().map(|c| c * c).sum::<f32>().sqrt();
    if !head.valid || !(len > 1e-3) {
        return None;
    }
    let q = head.rot.map(|c| c / len);
    let d = math::quat_rotate(q, [0.0, 0.0, -1.0]);
    // |o + t d - c| = R, t > 0 (o is inside the shell in any sane run).
    let oc = [head.pos[0] - centre[0], head.pos[1] - centre[1], head.pos[2] - centre[2]];
    let b = dot3(oc, d);
    let disc = b * b - (dot3(oc, oc) - strike * strike);
    if !(disc >= 0.0) {
        return None;
    }
    let t = -b + disc.sqrt();
    (t > 0.0).then(|| [head.pos[0] + d[0] * t, head.pos[1] + d[1] * t, head.pos[2] + d[2] * t])
}

pub fn spring_release(tau: f32) -> f32 {
    // Long settled (also covers "never kicked": t - f64::MIN is infinite).
    if !(0.0..1.0).contains(&tau) {
        return 0.0;
    }
    let zw = SPRING_ZETA * SPRING_OMEGA;
    let wd = SPRING_OMEGA * (1.0 - SPRING_ZETA * SPRING_ZETA).sqrt();
    (-zw * tau).exp() * ((wd * tau).cos() + zw / wd * (wd * tau).sin())
}

/// A knock on one target's shell (`target` indexes `Judge::targets`). It
/// springs from song frame `f0` on [`Play::fight_clock`], so a pause holds
/// the shell where it was knocked and a resume's count-in neither knocks it
/// again nor lets it settle. `t0`, the display time, only tells knocks
/// already seen from those of the frame being judged.
#[derive(Clone, Copy, Debug)]
struct Kick {
    target: usize,
    dir: [f32; 3],
    t0: f64,
    f0: i64,
}

impl Kick {
    /// Seconds since the knock at song clock `clock`.
    fn age(&self, clock: i64, rate: u32) -> f32 {
        (clock - self.f0) as f32 / rate as f32
    }
}

/// The shell as seen at a song frame. Shield feedback uses the same
/// position and size as the renderer, even when the hit volume differs.
struct TargetView {
    pos: [f32; 3],
    size: f32,
    to_hit: f32,
    near: f32,
    vis: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum FxKind {
    /// A missed target crumbles into grey voxels that sink 0.3 m over 200 ms.
    Ghost { size: f32 },
    /// Short floating word at the hit point.
    Mark(Judgement),
    Advice(&'static str, i64),
    /// What the hit was worth, on a line above its word.
    Gain(popups::Gain),
    /// Expanding flat ring (graded hits).
    Shock { radius: f32, secs: f32 },
    /// A mine left alone: its X folds up where it stood.
    Fold { size: f32 },
}

#[derive(Clone, Copy, Debug)]
struct Fx {
    kind: FxKind,
    pos: [f32; 3],
    t0: f64,
    colour: [f32; 3],
}

impl FxKind {
    fn word(self) -> bool {
        matches!(self, Self::Mark(_) | Self::Advice(..))
    }
}

fn fx_secs(k: FxKind) -> f64 {
    match k {
        FxKind::Ghost { .. } => GHOST_SECS,
        FxKind::Mark(_) | FxKind::Advice(..) | FxKind::Gain(_) => MARK_SECS,
        FxKind::Shock { secs, .. } => secs as f64,
        FxKind::Fold { .. } => f64::from(aftermath::FOLD_SECS),
    }
}

/// A combo of at least this is felt when it is lost (the first milestone).
pub(crate) const COMBO_LOSS: u32 = 25;

/// A target that went by: not a mine, a beam let go or a wall.
fn plain_miss(o: &Outcome) -> bool {
    o.judgement == Judgement::Miss && matches!(o.part, Part::Note | Part::Pip(_))
}

/// Combo counts that earn an accent (GAME_DESIGN §8: 25, 50, 100, every 100).
pub fn combo_milestone(before: u32, after: u32) -> bool {
    after > before && ([25, 50].iter().any(|&m| before < m && after >= m) || after / 100 > before / 100)
}

#[derive(Clone, Copy, Debug)]
struct Tracer {
    from: [f32; 3],
    to: [f32; 3],
    t0: f64,
    colour: [f32; 3],
    hand: Hand,
    /// When its shot was judged a hit.
    hit: Option<f64>,
    /// The multiplier it was fired at (`show::heat_for`).
    heat: f32,
}

impl Tracer {
    /// 0 when fired, 1 when gone.
    fn age(&self, t: f64) -> f32 {
        ((t - self.t0) / (TRACER_SECS + TRACER_STREAK_SECS * f64::from(self.heat))) as f32
    }

    /// 1 while the line rewards a hit, else 0.
    fn reward(&self, t: f64) -> f32 {
        if self.hit.is_some_and(|h| t - h < f64::from(knobs::get(Knob::TracerReward))) { 1.0 } else { 0.0 }
    }
}

pub fn hand_colour(h: Hand) -> [f32; 3] {
    match h {
        Hand::Left => LEFT_COLOUR,
        Hand::Right => RIGHT_COLOUR,
    }
}

fn kind_colour(k: NoteKind, hands: &[[f32; 3]; 2]) -> [f32; 3] {
    match k {
        NoteKind::Any => ANY_COLOUR,
        NoteKind::Left => hands[0],
        NoteKind::Right => hands[1],
        NoteKind::Mine => MINE_COLOUR,
    }
}

fn v(a: [f32; 3]) -> Vec3 {
    Vec3 { x: a[0], y: a[1], z: a[2] }
}
fn a(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
thread_local! {
    pub(crate) static HASH_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Cheap deterministic hash -> [0, 1).
pub(crate) fn hash01(mut x: u32) -> f32 {
    #[cfg(test)]
    HASH_CALLS.set(HASH_CALLS.get() + 1);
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
    /// Left and right hand colours (HAND COLOURS setting).
    pub hands: [[f32; 3]; 2],
    /// Arena base colour (platform, biome) and accent (beat sun, rims)
    /// for the song (GAME_DESIGN §6 palettes).
    pub arena: [f32; 3],
    pub sun: [f32; 3],
    /// Arena scenery of the song (`catalogue::theme`). Drawing only.
    pub theme: u8,
    /// Sky and star brightness (1 = full).
    pub sky: f32,
    /// Tutorial demonstration for this run (drawing and sound only).
    pub demo: Option<Demo>,
    /// Target shell style (`profile::SHELLS`): 0 gem, 1 gem in a lying
    /// halo, 2 spinning prism (cube), 3 upright crystal. Drawing only.
    pub shell: u8,
    /// Gun model (`profile::BLASTERS`). Drawing only.
    pub blaster: u8,
    /// Beat lines on the ground (SETTINGS > BEAT LINES).
    pub grid: bool,
    /// Speed of the land over the music's (SETTINGS > RIDE SPEED).
    pub ride: f32,
    /// Judgement overlay (SETTINGS > JUDGE OVERLAY, GAME_DESIGN §10): judged
    /// hit volumes as rings and the windows as a timeline strip.
    pub overlay: bool,
}

impl Default for View {
    fn default() -> Self {
        View {
            brightness: 1.0,
            reduce_motion: false,
            tracer: None,
            show_ms: true,
            hands: [LEFT_COLOUR, RIGHT_COLOUR],
            arena: ARENA_COLOUR,
            sun: SUN_COLOUR,
            theme: 0,
            sky: 1.0,
            demo: None,
            shell: 0,
            blaster: 0,
            grid: true,
            ride: 1.0,
            overlay: false,
        }
    }
}

impl View {
    /// How fast a song's land passes over the music's pace: RIDE SPEED and
    /// the LAB's RIDE knob. Walls and beams stand on it at this pace too
    /// (`obstacles::scene_from`); what is judged keeps the music's.
    pub(crate) fn land_pace(&self) -> f32 {
        knobs::get(Knob::Ride) * self.ride
    }
}

/// A wrong-hand ghost shot (`Demo::WrongHand`): `hand` fired at `target`.
#[derive(Clone, Copy, Debug)]
struct DemoShot {
    hand: usize,
    target: usize,
    t0: f64,
}

/// How long the early/late ms readout stays up after a hit.
const ERR_SHOW_SECS: f64 = 0.6;

fn scale3(c: [f32; 3], k: f32) -> [f32; 3] {
    [c[0] * k, c[1] * k, c[2] * k]
}

#[derive(Clone, Copy)]
struct Notice {
    at: f64,
    word: &'static str,
    positive: bool,
    cost: Option<f32>,
    reset: bool,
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
    // A hold carried through pause resumes judging its hand at this song frame.
    regrip_until: [i64; 2],
    awaiting_regrip: [bool; 2],
    /// Aim samples of held triggers waiting `late_grace` (see `hold_input`).
    aims: [AimQueue; 2],
    /// Head samples as an obstacle passes, waiting like `aims`.
    heads: AimQueue,
    /// Last display frame visited inside a dodge window, across pause rewinds.
    head_through: i64,
    /// Last drawn frame checked for gunships turning away, across rewinds.
    turned_through: i64,
    /// Obstacles for feedback: decided as they pass. The judge's own decide
    /// the score from the same samples a little later.
    dodge: Tracker,
    clearance: clearance::Clearance,
    /// Where the head rests between obstacles: dodges are measured from it.
    rest: rest::Rest,
    outcomes: Vec<Outcome>,
    tracers: Vec<Tracer>,
    pub(crate) particles: Vec<Voxel>,
    /// Display-clock seconds of the latest judged hit per hand (blaster glow).
    last_hit: [f64; 2],
    // Last graded impact per controller, in song frames.
    impact_frame: [i64; 2],
    /// Display-clock seconds of the latest trigger edge per hand (recoil).
    last_shot: [f64; 2],
    /// Live play: A or X can spend a charge (`overdrive.rs`).
    can_overdrive: bool,
    /// End of the last Overdrive whose end was told.
    overdrive_told: i64,
    /// Legacy replays show the viewer's controllers instead of ghost hands.
    ghost_hands: bool,
    kicks: Vec<Kick>,
    /// Shields struck lately, rocking back (`deflect.rs`).
    clangs: Vec<deflect::Clang>,
    /// Armour plates dulled by off-beat shots (`plate_ring.rs`).
    plate_rings: Vec<plate_ring::Ring>,
    /// Armour plates coming off their enemies (`shed.rs`).
    sheds: Vec<shed::Shed>,
    /// Shields of beaten guards falling over (`topple.rs`).
    topples: Vec<topple::Topple>,
    /// Limbs of shot creatures in the air (`torn.rs`).
    torn: Vec<torn::Torn>,
    pub(crate) quick_loss: bool,
    hinted: [Option<usize>; 3],
    first_break: Option<([f32; 3], f64)>,
    end_mark: Option<([f32; 3], f64)>,
    still_rest: Option<(usize, f32, f64)>,
    /// Missed creatures getting away (`escape.rs`).
    fleeing: Vec<escape::Fleeing>,
    /// Hits the creatures around them flinch from (`startle.rs`).
    startles: Vec<startle::Startle>,
    /// Holds just dropped, falling apart (`aftermath.rs`).
    dropped: Vec<aftermath::Dropped>,
    fx: Vec<Fx>,
    /// Display-clock seconds of the latest combo milestone / combo break.
    combo_swell: f64,
    /// The same of the latest multiplier step.
    mult_swell: f64,
    roll: popups::Roll,
    combo_ring: Option<[f32; 3]>,
    combo_break: f64,
    mine_hit: f64,
    notice: Option<Notice>,
    life_change: Option<(f64, bool)>,
    /// When a streak of [`COMBO_LOSS`] or more was last lost.
    streak_lost: f64,
    /// Display-clock seconds of the last Perfect or Great enemy hit.
    hit_glow: f64,
    hit_strength: f32,
    perfect_run: u8,
    answer_beat: u64,
    broken_phrase: Option<u64>,
    /// Beats within the flash exclusion window, fixed on the first draw.
    hit_window: std::cell::OnceCell<(f64, f64)>,
    /// The chart's tempo: how far a hit is from the music's accents.
    tempo: pulsefire_core::TempoMap,
    heat: Heat,
    /// Display-clock seconds the run failed at (health reached 0).
    fail_t: Option<f64>,
    /// Furthest song frame the play has been updated to. What a decided
    /// beat sets off (boss, shed plates, toppled shields) runs on
    /// `frame.max(reached)` ([`Play::fight_clock`]): a pause holds it, and
    /// a resume's count-in, which goes back over judged beats, does not
    /// play it again.
    reached: i64,
    /// Last judged frame of a whole song, for the HUD's progress line;
    /// None (tutorial, section loops, calibration) draws none.
    pub progress_end: Option<i64>,
    /// The finish moment of a cleared whole song (`progress_end` set).
    pub finale: Option<Finale>,
    /// Out for the end of a whole song's last drop.
    boss: Option<Boss>,
    /// Where targets swoop (`swoop.rs`).
    drops: Vec<swoop::Drop>,
    /// End frame and exact accuracy for each section.
    sections: Vec<(i64, pulsefire_core::score::Accuracy)>,
    /// Where live shots landed against their targets.
    pub aim: AimPlot,
    /// Live score difference against the player's best run of this chart.
    pace: Option<Pace>,
    /// The raced run is another player's: their colour.
    rival: Option<[f32; 3]>,
    pub(crate) milestone_key: u32,
    /// The same before the last drop's key change.
    milestone_key_home: u32,
    pub(crate) listener: Listener,
    /// The song's hit pitches; None (calibration, tests) plays them untuned.
    hit_notes: Option<Arc<HitNotes>>,
    /// Wrong-hand demo: bit 0 the first Left target done, bit 1 the first Right.
    demo_fired: u8,
    demo_shot: Option<DemoShot>,
    /// Song frame and hand of the latest presses (judgement overlay strip).
    shot_marks: Vec<(i64, Hand)>,
    modifier: Modifier,
    rate: u32,
    pub title: String,
}

/// Plays built so far, all threads (`Play::with_arena`). Frame-cost tests
/// read it around each `App::frame` to tell the rare frames that build a run
/// (start, restart, section wrap, replay watch) from steady play.
pub static PLAYS_BUILT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The click every live shot makes; `seed` only varies its timbre.
pub fn shot_click(hand: usize, seed: i64) -> SfxCmd {
    let pan = if hand == 0 { -0.5 } else { 0.5 };
    SfxCmd { sfx: Sfx::Shot, pan, gain: 0.55, variant: Sfx::shot_variant(hand, seed) }
}

impl Play {
    pub fn new(chart: &Chart, rate: u32, head: [f32; 3]) -> Play {
        Play::with_arena(chart, rate, Arena { head: v(head), ..Arena::default() })
    }

    /// A run in a given arena (head position, seated grid, note speed).
    pub fn with_arena(chart: &Chart, rate: u32, arena: Arena) -> Play {
        let mut p = Self::build(chart, rate, arena, Replay::new(chart, rate, &arena, true));
        // Reserve the pose track before live play, including count-in and tail.
        let secs = p.judge.last_frame().max(0) as f64 / f64::from(rate) + 15.0;
        p.replay.poses.reserve((secs / POSE_INTERVAL_SECS) as usize);
        p
    }

    /// WATCH already owns both tracks. Keep only their header here.
    pub(crate) fn for_watch(chart: &Chart, header: pulsefire_core::replay::ReplayHeader, ghost_hands: bool) -> Play {
        let replay = Replay { header, inputs: Vec::new(), poses: Vec::new() };
        let mut p = Self::build(chart, header.rate, header.arena(), replay);
        p.ghost_hands = ghost_hands;
        p.can_overdrive = false;
        p.set_modifier(Modifier::from_flags(header.flags));
        p.set_no_fail(header.flags & pulsefire_core::replay::FLAG_NO_FAIL != 0);
        p
    }

    fn build(chart: &Chart, rate: u32, arena: Arena, replay: Replay) -> Play {
        PLAYS_BUILT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut p = Play {
            judge: Judge::new(chart, rate, arena),
            view: View::default(),
            last_err: None,
            replay,
            score: ScoreState::new(chart.difficulty, true),
            pending: Vec::with_capacity(8),
            was_held: [false; 2],
            last_press: [i64::MIN; 2],
            regrip_until: [i64::MIN; 2],
            awaiting_regrip: [false; 2],
            aims: [AimQueue::default(); 2],
            heads: AimQueue::default(),
            head_through: i64::MIN,
            turned_through: i64::MIN,
            dodge: Tracker::default(),
            clearance: clearance::Clearance::default(),
            rest: rest::Rest::default(),
            outcomes: Vec::with_capacity(32),
            tracers: Vec::with_capacity(16),
            particles: Vec::with_capacity(MAX_PARTICLES),
            last_hit: [f64::MIN; 2],
            impact_frame: [i64::MIN; 2],
            last_shot: [f64::MIN; 2],
            can_overdrive: true,
            overdrive_told: i64::MIN,
            ghost_hands: false,
            kicks: Vec::with_capacity(MAX_KICKS),
            clangs: Vec::with_capacity(deflect::MAX_CLANGS),
            plate_rings: Vec::with_capacity(plate_ring::MAX_RINGS),
            sheds: Vec::with_capacity(shed::MAX_SHEDS),
            topples: Vec::with_capacity(topple::MAX_TOPPLES),
            quick_loss: false,
            hinted: [None; 3],
            first_break: None,
            end_mark: None,
            still_rest: None,
            torn: Vec::with_capacity(torn::MAX_TORN),
            fleeing: Vec::with_capacity(escape::MAX_FLEEING),
            startles: Vec::with_capacity(startle::MAX_STARTLES),
            dropped: Vec::with_capacity(aftermath::MAX_DROPPED),
            fx: Vec::with_capacity(MAX_FX),
            combo_swell: f64::MIN,
            mult_swell: f64::MIN,
            roll: popups::Roll::default(),
            combo_ring: None,
            combo_break: f64::MIN,
            mine_hit: f64::MIN,
            notice: None,
            life_change: None,
            streak_lost: f64::MIN,
            hit_glow: f64::MIN,
            hit_strength: 1.0,
            perfect_run: 0,
            answer_beat: 16,
            broken_phrase: None,
            hit_window: Default::default(),
            tempo: chart.tempo.clone(),
            heat: Heat::default(),
            fail_t: None,
            reached: i64::MIN,
            progress_end: None,
            finale: None,
            boss: None,
            drops: Vec::new(),
            sections: Vec::new(),
            aim: AimPlot::default(),
            pace: None,
            rival: None,
            milestone_key: SfxCmd::milestone_key(&chart.song),
            milestone_key_home: SfxCmd::milestone_key(&chart.song),
            listener: Listener::new(a(arena.head), QUAT_ID),
            hit_notes: None,
            demo_fired: 0,
            demo_shot: None,
            shot_marks: Vec::with_capacity(OVERLAY_SHOTS),
            modifier: Modifier::None,
            rate,
            title: chart.title.clone(),
        };
        p.dodge = p.judge.obstacles().clone();
        p.score.charges = arena.rules >= pulsefire_core::judge::OVERDRIVE_RULES;
        p
    }

    /// Ring hits in the song's key from now on.
    pub fn tune(&mut self, notes: &Arc<HitNotes>) {
        if self.hit_notes.is_none() {
            self.hit_notes = Some(notes.clone());
        }
    }

    /// Record both hands for the replay's ghost blasters (at most one
    /// sample per `POSE_INTERVAL_SECS`). `frame` is the song frame being
    /// drawn, so watching shows the hands where the player saw them.
    pub fn record_pose(&mut self, frame: i64, hands: &[HandPose; 2], head: &HandPose) {
        let interval = (f64::from(self.rate) * POSE_INTERVAL_SECS) as i64;
        let sample = |p: &HandPose| p.valid.then(|| HandSample { pos: v(p.pos), rot: p.rot });
        self.replay.record_pose(frame, [sample(&hands[0]), sample(&hands[1])], sample(head), interval);
    }

    /// Watching: a faint ring just behind the strike shell where the recorded head
    /// was looking (the recorded head itself sits where the viewer stands).
    pub fn gaze_scene(&self, head: &HandPose, scene: &mut Scene) {
        let c = a(self.judge.arena.head);
        let Some(p) = gaze_point(head, c, self.judge.arena.strike + GAZE_BEHIND_M) else { return };
        let face = math::quat_look([c[0] - p[0], c[1] - p[1], c[2] - p[2]]);
        let face = math::quat_mul(face, math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI));
        let r = GAZE_RING_M;
        scene.push(MeshId::Ring, p, [r, r, 1.0], face, GAZE_COLOUR);
    }

    /// No-Fail modifier for the score and the replay header.
    pub fn set_no_fail(&mut self, no_fail: bool) {
        use pulsefire_core::replay::FLAG_NO_FAIL;
        self.score.no_fail = no_fail;
        let f = &mut self.replay.header.flags;
        *f = if no_fail { *f | FLAG_NO_FAIL } else { *f & !FLAG_NO_FAIL };
    }

    /// The song's boss is out for the targets in frames `from..to`.
    pub fn set_boss(&mut self, [from, to]: [i64; 2]) {
        // As the score counts them: a Twin is one.
        let hers = self.judge.targets().iter().filter(|g| g.kind != NoteKind::Mine && (from..to).contains(&g.frame));
        let n = hers.filter(|g| !matches!(g.role, Role::TwinHalf { .. }) || g.sub == 0).count();
        self.boss = Boss::new(from, to, n as u32);
    }

    /// How the song's boss fight ended ([`Boss::outcome`]); None without one.
    pub fn boss_outcome(&self) -> Option<bool> {
        self.boss.as_ref().and_then(Boss::outcome)
    }

    pub(crate) fn boss_entrance(&self) -> Option<pulsefire_audio::mixer::FrameEvent> {
        self.boss.map(|b| b.entrance(self.rate))
    }

    /// The boss takes a blow: voxels fly off it, and all of it at the end.
    fn boss_feels(&mut self, o: &Outcome, t: f64, cues: &mut Vec<Cue>) {
        if !matches!(o.part, Part::Note | Part::Pip(_)) || matches!(o.judgement, Judgement::Stray | Judgement::MineHit | Judgement::MinePassed) {
            return;
        }
        let Some(b) = &mut self.boss else { return };
        let blow = b.decided(o.target_frame, o.judgement != Judgement::Miss, o.frame);
        if blow == Blow::None {
            return;
        }
        let plate = b.knocked_off(o.frame);
        if blow == Blow::Escaped {
            if self.fail_t.is_none() {
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::BossSink, pan: 0.0, gain: 0.9, variant: 0 }));
            }
            return;
        }
        let dead = blow == Blow::Killed;
        let reels = blow == Blow::Staggered;
        let [body, trim] = Boss::colours(&self.view);
        let giant = Giant {
            pos: boss::CENTRE,
            radius: boss::SIZE * if dead { 0.9 } else { 0.4 },
            body,
            hot: [1.0, 0.95, 0.7],
            made: Made { cells: enemies::cells(Boss::species(&self.view)), trim },
            speed: if dead { 16.0 } else { 8.0 },
            secs: if dead { 1.8 } else { 0.8 },
            hold: if dead { STOP_BOSS * knobs::get(Knob::HitStop) } else { 0.0 },
            count: if dead { 96 } else if reels { 24 } else { 4 },
            seed: o.note_id.unwrap_or(0).wrapping_mul(17),
        };
        if !self.view.reduce_motion {
            debris::fall_apart(&mut self.particles, MAX_PARTICLES, &giant, t);
            if dead {
                debris::embers(&mut self.particles, MAX_PARTICLES, &giant, t);
            }
        }
        if dead {
            self.push_fx(Fx { kind: FxKind::Shock { radius: 14.0, secs: 0.7 }, pos: boss::CENTRE, t0: t, colour: [0.5, 0.48, 0.4] });
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, pan: 0.0, gain: 0.8, variant: self.milestone_key }));
            for hand in 0..2 {
                cues.push(Cue::Haptic { hand, amplitude: 1.0, ms: 90 });
            }
        } else if reels {
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Clang, pan: 0.0, gain: 0.6, variant: Sfx::BIG_CLANG }));
            for hand in 0..2 {
                cues.push(Cue::Haptic { hand, amplitude: boss::STAGGER_BUZZ, ms: 60 });
            }
        } else if let Some(k) = plate {
            // A plate comes off: a lighter clang from where it was, under
            // the hit, so the ear counts the armour going too.
            let beat = (!self.view.reduce_motion).then(|| self.tempo.beat_at_seconds(o.frame as f64 / f64::from(self.rate)));
            let pan = self.listener.pan(v(Boss::plate_home(k, beat)));
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Clang, pan, gain: boss::PLATE_CLANG_GAIN, variant: 0 }));
        }
    }

    /// Count this run's points while a worker reads the run to race.
    pub fn begin_pace_load(&mut self) {
        let w = self.judge.windows;
        // A shot delivered exactly at Good + grace can still count.
        self.pace = Some(Pace::loading(w.good + w.late_grace + 1));
    }

    /// The run to race, and its player's colour if it is someone else's.
    pub fn finish_pace_load(&mut self, result: Option<(PaceLine, Option<[f32; 3]>)>) {
        if let (Some(pace), Some((mut line, rival))) = (&mut self.pace, result) {
            line.keep_shots_for(&self.replay.header);
            self.rival = rival;
            pace.loaded(line);
        } else {
            self.pace = None;
        }
    }

    /// Points ahead of the raced run.
    pub fn pace_delta(&self) -> Option<i64> {
        self.pace.as_ref().and_then(Pace::delta)
    }

    /// Run modifier for the score, the drawing and the replay header. MIRROR
    /// changes the chart itself: build the play from `Prepared::run_chart`.
    pub fn set_modifier(&mut self, m: Modifier) {
        self.modifier = m;
        self.score.one_life = m == Modifier::OneLife;
        let f = &mut self.replay.header.flags;
        *f = Modifier::MEDALS.iter().fold(*f, |f, m| f & !m.flag()) | m.flag();
    }

    pub fn modifier(&self) -> Modifier {
        self.modifier
    }

    /// A trigger edge at song frame `frame`, aimed along `hand_pose` at that
    /// moment. `t` is display-clock seconds (for effects). Emits the shot
    /// click immediately; the judgement follows in `update`.
    pub fn shoot(&mut self, frame: i64, hand: Hand, pose: HandPose, t: f64, cues: &mut Vec<Cue>) {
        self.trigger_feedback(hand as usize, frame, t, cues);
        self.queue_shot(frame, hand, pose, t);
    }

    /// The player pulled the trigger. None of these effects need an
    /// audio anchor. The seed varies the click's timbre only.
    pub(crate) fn trigger_feedback(&mut self, hand: usize, seed: i64, t: f64, cues: &mut Vec<Cue>) {
        cues.push(Cue::Sfx(shot_click(hand, seed)));
        cues.push(Cue::Haptic { hand, amplitude: 0.30, ms: 10 });
        self.last_shot[hand] = t;
    }

    /// Once the edge has a song frame, trace and judge it without repeating
    /// the click, haptic or muzzle flash.
    pub(crate) fn queue_shot(&mut self, frame: i64, hand: Hand, pose: HandPose, t: f64) {
        // Without a tracked origin there is no ray to judge, draw or record.
        if !pose.valid || frame < self.regrip_until[hand as usize] {
            return;
        }
        let ray = Ray { origin: v(pose.pos), dir: v(pose.forward()) };
        self.pending.push(Input { frame, hand, kind: InputKind::Press, ray });
        self.plot_aim(frame, hand, ray);
        self.trace_shot(frame, hand, ray, t);
    }

    /// Live and recorded grazes move the same shell and its shield.
    /// Only the drawing ray needs unit length. Keep the judge's ray intact.
    fn trace_shot(&mut self, frame: i64, hand: Hand, ray: Ray, t: f64) {
        self.was_held[hand as usize] = true;
        self.last_press[hand as usize] = frame;
        self.mark_shot(frame, hand);
        let dir = a(ray.dir);

        // Cosmetic tracer: end on the nearest visible target the ray crosses.
        // The nearest shell the ray passes close to gets knocked (spring).
        let mut end = 40.0f32;
        let mut knock: Option<(f32, usize, [f32; 3])> = None;
        for i in self.judge.visible_range(frame) {
            if self.judge.state(i) != TargetState::Pending {
                continue;
            }
            let tg = self.judge.targets()[i];
            // Where it is seen: early on it may still be swooping in.
            let c = v(self.seen_at(&tg, frame));
            let r = self.judge.radius * tg.radius_scale;
            if let Some(d) = self.tracer_hit(ray, &tg, c) {
                end = end.min(d);
            }
            let oc = a(c - ray.origin);
            let along = dot3(oc, dir);
            if along <= 0.0 {
                continue;
            }
            let perp = [oc[0] - dir[0] * along, oc[1] - dir[1] * along, oc[2] - dir[2] * along];
            let miss = dot3(perp, perp).sqrt();
            let nearer = match knock {
                Some((best, _, _)) => along < best,
                None => true,
            };
            if miss < KICK_REACH * r && nearer {
                // Push along the shot, and sideways away from the ray when it grazed.
                let side = if miss > 1e-4 { 0.8 / miss } else { 0.0 };
                let d = math::normalize([dir[0] + perp[0] * side, dir[1] + perp[1] * side, dir[2] + perp[2] * side]);
                knock = Some((along, i, d));
            }
        }
        if let Some((_, target, dir)) = knock {
            if self.kicks.len() >= MAX_KICKS {
                self.kicks.remove(0);
            }
            self.kicks.push(Kick { target, dir, t0: t, f0: self.fight_clock(frame) });
        }
        let to = a(ray.origin + ray.dir * end);
        if self.tracers.len() >= 16 {
            self.tracers.remove(0);
        }
        self.tracers.push(Tracer { from: a(ray.origin), to, t0: t, colour: self.view.tracer.unwrap_or(self.view.hands[hand as usize]), hand, hit: None, heat: show::heat_for(self.score.multiplier()) });
    }

    /// File the shot under the target it was aimed at: the nearest one (in
    /// its own hit radii) that this hand could hit inside the timing window.
    fn plot_aim(&mut self, frame: i64, hand: Hand, ray: Ray) {
        let d = ray.dir.norm();
        let mut best: Option<(f32, [f32; 2])> = None;
        for i in self.judge.visible_range(frame) {
            let tg = self.judge.targets()[i];
            let open = self.judge.state(i) == TargetState::Pending && (frame - tg.frame).abs() <= self.judge.windows.good;
            if !open || tg.kind == NoteKind::Mine || !tg.kind.accepts(hand) {
                continue;
            }
            let to = self.judge.position(&tg, frame) - ray.origin;
            let along = to.dot(d);
            if along <= 0.0 {
                continue;
            }
            // From the target's centre to the ray, as the player sees it.
            let off = d * along - to;
            let right = to.cross(Vec3 { x: 0.0, y: 1.0, z: 0.0 }).norm();
            let up = right.cross(to).norm();
            let r = self.judge.radius * tg.radius_scale;
            let dist = off.len() / r;
            if best.map_or(true, |b| dist < b.0) {
                best = Some((dist, [off.dot(right) / r, off.dot(up) / r]));
            }
        }
        if let Some((_, off)) = best {
            self.aim.add(hand, off);
        }
    }

    /// Where a cosmetic tracer along `ray` stops at target `tg` (centre `c`):
    /// at the ray's closest approach to the centre when the ray passes
    /// through the judged hit volume (`Judge::hit_radius`: pip scale and aim
    /// assist), so an assisted hit no longer flies on through the shell.
    fn tracer_hit(&self, ray: Ray, tg: &Target, c: Vec3) -> Option<f32> {
        ray_sphere(ray, c, self.judge.hit_radius(tg))
    }

    /// Replay playback: hand one recorded input to the judge unchanged, so
    /// the run's outcomes and score come out bit for bit. Presses also click
    /// and draw a tracer like a live shot (no haptics: nobody is holding the
    /// trigger). Feed each input once the song clock reaches its frame, then
    /// call `update`; no `shoot` or `hold_input` for a replayed run.
    pub fn feed(&mut self, input: Input, t: f64, cues: &mut Vec<Cue>) {
        let h = input.hand as usize;
        match input.kind {
            InputKind::Press => {
                cues.push(Cue::Sfx(shot_click(h, input.frame)));
                if self.ghost_hands {
                    self.last_shot[h] = t;
                }
                let ray = Ray { origin: input.ray.origin, dir: input.ray.dir.norm() };
                self.trace_shot(input.frame, input.hand, ray, t);
            }
            InputKind::Release => self.was_held[h] = false,
            InputKind::Head | InputKind::DodgeWait | InputKind::DodgeReady | InputKind::Aim | InputKind::Sync | InputKind::Overdrive => {}
        }
        self.pending.push(input);
    }

    /// Watching a replay at song frame `now`: feed the recorded `inputs`
    /// from `*next` whose frame the clock has reached, one at a time in
    /// recorded order, each judged at its own frame like
    /// `Replay::play_back`; then settle at `now`. Live play records each
    /// batch in judging order, after a Sync when it held a late input (a
    /// pause rewind, a release edge behind a later aim sample), so the
    /// watch scores exactly like the run did.
    pub fn watch(&mut self, inputs: &[Input], next: &mut usize, now: i64, t: f64, cues: &mut Vec<Cue>) {
        self.clear_outcomes();
        while let Some(&i) = inputs.get(*next).filter(|i| i.frame <= now) {
            self.feed(i, t, cues);
            *next += 1;
            self.judge_pending(i.frame, t, cues);
        }
        self.judge_pending(now, t, cues);
    }

    /// Judge pending shots and expire overdue notes at song frame `now`.
    pub fn update(&mut self, now: i64, t: f64, cues: &mut Vec<Cue>) {
        self.clear_outcomes();
        self.continue_update(now, t, cues);
    }

    pub(crate) fn clear_outcomes(&mut self) {
        self.outcomes.clear();
    }

    /// Settle another buffered poll, retaining earlier outcomes for this display frame.
    pub fn continue_update(&mut self, now: i64, t: f64, cues: &mut Vec<Cue>) {
        // Record each batch in the order the judge takes it, after a Sync
        // when it holds an input older than judgement has settled to, so
        // replays and watches (one input at a time) judge it like live play.
        pulsefire_core::judge::Judge::sort_batch(&mut self.pending);
        if let Some(sync) = self.judge.catch_up(&self.pending) {
            self.replay.record(&[sync]);
        }
        self.replay.record(&self.pending);
        self.judge_pending(now, t, cues);
    }

    fn judge_pending(&mut self, now: i64, t: f64, cues: &mut Vec<Cue>) {
        self.reached = self.reached.max(now);
        if let Some(notes) = &self.hit_notes {
            self.milestone_key = notes.key_at(self.milestone_key_home, now);
        }
        let start = self.outcomes.len();
        self.judge.update_inputs(&self.pending, now, &mut self.outcomes);
        // Judge::resolve emits one note, half or pip with a hand for
        // every press, in batch order. Keep the rays until feedback has
        // consumed them, even for two presses on the same song frame.
        let mut batch = std::mem::take(&mut self.pending);
        let mut presses = batch.iter().filter(|e| e.kind == InputKind::Press);
        let before_mult = self.score.multiplier();
        let (before_score, shown) = (self.score.score, self.roll.shown(self.score.score, t));
        let mut milestone = None;
        let mut played = start;
        for i in start..self.outcomes.len() {
            let o = self.outcomes[i];
            let press = (o.hand.is_some() && matches!(o.part, Part::Note | Part::TwinHalf | Part::Pip(_) | Part::Obstacle)).then(|| {
                let press = presses.next().expect("one press per shot outcome");
                debug_assert_eq!((press.frame, Some(press.hand)), (o.frame, o.hand));
                press
            });
            // Keep draining the judge and matching rays during the fail sweep,
            // but only report and give feedback through the fatal outcome.
            if self.score.failed {
                continue;
            }
            played = i + 1;
            if matches!(o.judgement, Judgement::Miss | Judgement::MineHit) && !matches!(o.part, Part::Tick(_)) {
                self.perfect_run = 0;
                self.broken_phrase = Some(self.beat_of(o.target_frame) / 16);
            } else if matches!(o.part, Part::Note | Part::Pip(_)) {
                match o.judgement {
                    Judgement::Perfect => self.perfect_run = self.perfect_run.saturating_add(1),
                    Judgement::Great | Judgement::Good => self.perfect_run = 0,
                    _ => {}
                }
            }
            // In WATCH, the viewer's clock cannot tell when all of the
            // recorded head samples have arrived. Use the judged outcome.
            // Live play normally answered this crossing at display time.
            if o.part == Part::Obstacle && o.hand.is_some() {
                self.slug_shot(&o, t, cues);
            } else if o.part == Part::Obstacle {
                self.judged_dodge(&o, t, cues);
            }
            let (combo, mult, points) = (self.score.combo, self.score.multiplier(), self.score.score);
            let (charged, spent) = (self.score.charged(), self.score.overdrives);
            let free = self.score.no_fail;
            let health = self.score.health;
            self.score_part(&o);
            let delta = self.score.health - health;
            if delta != 0.0 && (!self.score.one_life || self.score.no_fail) {
                self.life_change = Some((t, delta > 0.0));
            }
            // A penalty stays readable through the next successful shot.
            let notice = match (o.part, o.judgement) {
                (Part::Obstacle, Judgement::MineHit) => Some(("X COLLISION", false)),
                (Part::Obstacle, Judgement::MinePassed) if o.hand.is_some() => Some(("✓ SLUG", true)),
                (Part::Note, Judgement::MineHit) => Some(("X MINE", false)),
                (Part::Note, Judgement::MinePassed) => Some(("✓ AVOIDED", true)),
                // A free stray is explained at the target. Nag here only when it costs life.
                (_, Judgement::Stray) if delta < 0.0 => Some(("X STRAY", false)),
                _ => None,
            };
            if let Some((word, ok)) = notice {
                let protect = self.notice.is_some_and(|n| n.cost.is_some() && t - n.at < 0.65);
                let cost = (o.judgement == Judgement::MineHit).then_some(delta);
                if cost.is_some() || !protect {
                    self.notice = Some(Notice { at: t, word, positive: ok, cost, reset: combo > 0 && self.score.combo == 0 });
                }
            }
            if self.score.no_fail && !free {
                // Spared: the replay says so too, or it would end here.
                self.set_no_fail(true);
            }
            if o.part == Part::Overdrive {
                if self.score.overdrives > spent {
                    self.overdrive_feels(false, cues);
                }
                continue;
            }
            if self.score.charged() && !charged {
                self.overdrive_feels(true, cues);
            }
            if let Some(p) = &mut self.pace {
                p.scored(&o, self.score.score - points);
            }
            if self.score.failed && self.fail_t.is_none() {
                self.fail_t = Some(t);
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Fail, pan: 0.0, gain: 0.7, variant: 0 }));
                for hand in 0..2 {
                    cues.push(Cue::Haptic { hand, amplitude: 0.8, ms: crate::haptics::FAIL_MS });
                }
            }
            if matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good)
                && matches!(o.part, Part::Note | Part::TwinHalf | Part::Pip(_))
            {
                self.last_err = Some((o.error as f32 * 1000.0 / self.rate as f32, t));
            }
            if combo_milestone(combo, self.score.combo) {
                milestone = Some((self.score.combo, a(o.pos)));
            }
            if combo > 0 && self.score.combo == 0 {
                // A delayed poll can earn and lose a milestone together.
                // Don't play the arpeggio over the loss or fail sweep.
                milestone = None;
                self.combo_break = t;
            }
            let lost = combo >= COMBO_LOSS && self.score.combo == 0 && !self.score.failed;
            if lost {
                self.streak_lost = t;
                // Worth a jolt. A plain miss is heard once, louder; anything
                // else that costs the streak keeps its own sound over it.
                if !plain_miss(&o) {
                    cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Miss, pan: 0.0, gain: 0.5, variant: 0 }));
                }
                for hand in 0..2 {
                    cues.push(Cue::Haptic { hand, amplitude: 0.6, ms: crate::haptics::LOSS_MS });
                }
            }
            if let Some(press) = press.filter(|_| o.judgement == Judgement::Stray) {
                self.stray_feedback(press, i, t, delta < 0.0, cues);
                continue;
            }
            self.feedback_at(&o, press.map(|e| e.ray), now, lost, t, cues);
            self.popup(&o, combo, mult, self.score.score - points, t);
            self.boss_feels(&o, t, cues);
        }
        self.outcomes.truncate(played);
        self.answer(now, cues);
        debug_assert!(presses.next().is_none());
        batch.clear();
        self.pending = batch;
        if self.finale.is_none() && self.progress_end.is_some() && !self.score.failed && self.judge.finished() {
            self.finale = Some(Finale::new(Finish::of(&self.score), t));
        }
        if self.finale.as_mut().is_some_and(|f| f.accent_due(t)) {
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, pan: 0.0, gain: 0.7, variant: self.milestone_key }));
            for hand in 0..2 {
                cues.push(Cue::Haptic { hand, amplitude: 0.7, ms: 40 });
            }
        }
        if let Some(p) = &mut self.pace {
            // Never compare the rival's dodge points against an
            // undecided crossing on a lagging display.
            let until = self.judge.obstacles().current().map_or(now, |o| {
                now.min(o.frame + self.judge.windows.good + self.judge.windows.late_grace)
            });
            p.advance(until);
        }
        if self.score.score != before_score {
            self.roll.restart(shown, t);
        }
        self.overdrive_ends(now, cues);
        let after_mult = self.score.multiplier();
        if after_mult > before_mult {
            self.mult_swell = t;
        }
        // One accent per update, however many thresholds were crossed.
        self.heat.set(if self.overdriven(now) { show::OVERDRIVE } else { show::heat_for(after_mult) }, t);
        if milestone.is_some() || after_mult > before_mult {
            self.combo_ring = milestone.map(|(_, pos)| pos);
            let high = matches!(milestone, Some((200.., _)));
            let variant = self.milestone_key | if high { SfxCmd::HIGH_OCTAVE } else { 0 };
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, pan: 0.0, gain: 0.5, variant }));
            for hand in 0..2 {
                cues.push(if milestone.is_some() { Cue::Accent { hand, amplitude: 0.6 } } else { Cue::Haptic { hand, amplitude: 0.6, ms: 36 } });
            }
            self.combo_swell = t;
        }
        self.ghost_shot_demo(now, t, cues);
        let t_now = t;
        self.tracers.retain(|tr| tr.age(t_now) < 1.0);
        self.particles.retain(|p| p.live(t_now));
        let (clock, rate) = (self.fight_clock(now), self.rate);
        self.kicks.retain(|k| f64::from(k.age(clock, rate)) < KICK_SECS);
        self.clangs.retain(|c| c.live(clock, rate));
        self.plate_rings.retain(|r| r.age(clock, rate).is_some());
        self.sheds.retain(|s| s.at(clock, rate).is_some());
        self.topples.retain(|s| s.at(clock, rate).is_some());
        self.torn.retain(|l| l.at(t_now).is_some());
        self.fleeing.retain(|f| f.at(clock, rate).is_some());
        self.startles.retain(|s| s.live(t_now));
        self.dropped.retain(|d| d.live(t_now));
        self.fx.retain(|f| t_now - f.t0 < fx_secs(f.kind));
    }

    /// `Demo::MineShot`: the same at the first mine. `Demo::WrongHand`: just before the first Left-only and the first
    /// Right-only target arrive, the other blaster fires a ghost shot that
    /// passes through with the stray clink, buzz and a grey fizzle. The
    /// judge never sees it, so the target is still there to hit properly.
    fn ghost_shot_demo(&mut self, now: i64, t: f64, cues: &mut Vec<Cue>) {
        let lead = (DEMO_LEAD_SECS * self.rate as f32) as i64;
        let shots: &[_] = match self.view.demo {
            Some(Demo::WrongHand) => &[(0u8, NoteKind::Left, Hand::Right), (1, NoteKind::Right, Hand::Left)],
            Some(Demo::MineShot) => &[(0, NoteKind::Mine, Hand::Right)],
            _ => return,
        };
        for &(bit, kind, wrong) in shots {
            if self.demo_fired & (1 << bit) != 0 {
                continue;
            }
            let Some(i) = self.judge.targets().iter().position(|tg| tg.kind == kind) else {
                continue;
            };
            let tg = self.judge.targets()[i];
            if now < tg.frame - lead {
                continue;
            }
            self.demo_fired |= 1 << bit;
            if self.judge.state(i) != TargetState::Pending {
                continue;
            }
            let h = wrong as usize;
            self.demo_shot = Some(DemoShot { hand: h, target: i, t0: t });
            self.last_shot[h] = t;
            let pan = if wrong == Hand::Left { -0.5 } else { 0.5 };
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Stray, pan, gain: 0.5, variant: tg.id }));
            cues.push(Cue::Haptic { hand: h, amplitude: 0.20, ms: 8 });
            if self.view.reduce_motion {
                continue;
            }
            // A few grey voxels where the shot went through.
            let p = a(self.judge.position(&tg, now));
            let spark = Burst { pos: p, along: self.away(p), radius: self.judge.radius * 0.5, body: FIZZLE, hot: FIZZLE, made_of: None, force: 0.0, hold: 0.0, struck: [0.0; 2], count: 6, seed: tg.id };
            debris::shatter(&mut self.particles, MAX_PARTICLES, &spark, t);
        }
    }

    /// The wrong-hand ghost shot: a dashed tracer from the wrong blaster's
    /// muzzle through the target and on past it, and a grey X on the target.
    fn demo_shot_scene(&self, frame: i64, t: f64, hands: &[HandPose; 2], scene: &mut Scene) {
        let Some(d) = self.demo_shot else { return };
        let age = t - d.t0;
        if !(0.0..DEMO_SHOT_SECS).contains(&age) || self.judge.state(d.target) != TargetState::Pending {
            return;
        }
        let fade = 1.0 - (age / DEMO_SHOT_SECS) as f32;
        let head = a(self.judge.arena.head);
        let from = self.muzzle(d.hand, &hands[d.hand]);
        let tg = self.judge.targets()[d.target];
        let p = a(self.judge.position(&tg, frame));
        let to = [p[0] - from[0], p[1] - from[1], p[2] - from[2]];
        let len = dot3(to, to).sqrt().max(1e-3);
        let dir = [to[0] / len, to[1] / len, to[2] / len];
        // Dashes run outward, carrying on 2 m past the target: it went through.
        const DASH: f32 = 0.22;
        const PITCH: f32 = 0.4;
        // The dashes thin out instead of dimming to black.
        let c = scale3(self.view.hands[d.hand], 0.6);
        let rot = math::quat_look(dir);
        let mut s = if self.view.reduce_motion { 0.0 } else { (age as f32 * 6.0).rem_euclid(PITCH) };
        while s < len + 2.0 {
            let m = s + DASH / 2.0;
            let at = [from[0] + dir[0] * m, from[1] + dir[1] * m, from[2] + dir[2] * m];
            scene.push(MeshId::Cube, at, [0.008 * fade, 0.008 * fade, DASH], rot, [c[0], c[1], c[2], 0.8]);
            s += PITCH;
        }
        let face = math::quat_mul(math::quat_look([head[0] - p[0], 0.0, head[2] - p[2]]), math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI));
        // A mine has a dark X of its own: there it is large and red.
        let (x, px) = if tg.kind == NoteKind::Mine { ([1.0, 0.35, 0.3], 0.10) } else { (FIZZLE, 0.05) };
        let x = scale3(x, 0.5 + 0.5 * fade);
        // In front of the shell (towards the player) so the gem cannot hide it.
        let toward = math::normalize([head[0] - p[0], head[1] - p[1], head[2] - p[2]]);
        let r = self.judge.radius * if tg.kind == NoteKind::Mine { 1.9 } else { 1.2 };
        let at = [p[0] + toward[0] * r, p[1] + toward[1] * r, p[2] + toward[2] * r];
        text(scene, "X", at, face, px, [x[0], x[1], x[2], 1.0]);
    }

    fn push_fx(&mut self, fx: Fx) {
        if matches!(fx.kind, FxKind::Mark(_) | FxKind::Advice(..) | FxKind::Gain(_)) {
            let like = |f: &Fx| f.kind.word() == fx.kind.word() && (f.kind.word() || matches!(f.kind, FxKind::Gain(_)));
            if self.fx.iter().filter(|f| like(f)).count() >= MAX_MARKS {
                let oldest = self.fx.iter().position(like).unwrap();
                self.fx.remove(oldest);
            }
        }
        if self.fx.len() >= MAX_FX {
            self.fx.remove(0);
        }
        self.fx.push(fx);
    }

    /// Visual offset of target `i`'s shell when song frame `frame` is drawn
    /// (sum of its spring kicks, capped at `KICK_CAP_M`). Drawing only:
    /// never judged.
    pub fn shell_offset(&self, i: usize, frame: i64) -> [f32; 3] {
        Self::kick_offset(&self.kicks, i, self.fight_clock(frame), self.rate)
    }

    /// The offset `kicks` give target `i` at song clock `clock`.
    fn kick_offset(kicks: &[Kick], i: usize, clock: i64, rate: u32) -> [f32; 3] {
        let mut o = [0.0f32; 3];
        for k in kicks.iter().filter(|k| k.target == i) {
            let x = KICK_M * spring_release(k.age(clock, rate));
            o = [o[0] + k.dir[0] * x, o[1] + k.dir[1] * x, o[2] + k.dir[2] * x];
        }
        let len = dot3(o, o).sqrt();
        if len > KICK_CAP_M {
            let s = KICK_CAP_M / len;
            o = [o[0] * s, o[1] * s, o[2] * s];
        }
        o
    }

    #[cfg(test)]
    fn feedback(&mut self, o: &Outcome, t: f64, cues: &mut Vec<Cue>) {
        self.feedback_at(o, None, o.frame, false, t, cues);
    }

    fn beat_of(&self, frame: i64) -> u64 {
        (self.tempo.beat_at_seconds(frame as f64 / f64::from(self.rate)) + 0.0001).floor() as u64
    }

    fn accent(&self, frame: i64) -> f32 {
        if self.hit_notes.is_none() {
            return 1.0;
        }
        let beat = self.tempo.beat_at_seconds(frame as f64 / f64::from(self.rate));
        if (beat - beat.round()).abs() > 0.01 {
            return 0.72;
        }
        match beat.round() as u64 % 4 {
            0 => 1.0,
            2 => 0.94,
            _ => 0.84,
        }
    }

    fn answer(&mut self, now: i64, cues: &mut Vec<Cue>) {
        let Some(notes) = &self.hit_notes else { return };
        let at = |b| self.tempo.tick_to_frame(b * u64::from(pulsefire_core::tempo::PPQ), self.rate);
        let beat = self.answer_beat;
        let end = at(beat);
        if now < end || self.score.failed {
            return;
        }
        self.answer_beat = (self.beat_of(now) / 16 + 1) * 16;
        if now - end > i64::from(self.rate) / 16 || self.broken_phrase == Some(beat / 16 - 1) {
            return;
        }
        let targets = self.judge.targets();
        let first = targets.partition_point(|g| g.frame < at(beat - 16));
        let mut played = false;
        for (i, g) in targets.iter().enumerate().skip(first).take_while(|(_, g)| g.frame < end) {
            if g.kind != NoteKind::Mine {
                if !matches!(self.judge.state(i), TargetState::Done(Judgement::Perfect | Judgement::Great | Judgement::Good)) {
                    return;
                }
                played = true;
            }
        }
        if let (true, Some(note)) = (played, notes.at(end)) {
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Answer, variant: Sfx::tuned_variant(note, 0), gain: 0.56, pan: 0.0 }));
        }
    }

    /// Multiplier tier of a hit just scored, 0 to 3 (x8).
    pub(crate) fn tier(&self) -> u32 {
        self.score.multiplier().ilog2()
    }

    /// `lost`: this outcome ended a long streak, which is felt already.
    /// `aim`: the ray of the shot that made it, if one did.
    fn feedback_at(&mut self, o: &Outcome, aim: Option<Ray>, now: i64, lost: bool, t: f64, cues: &mut Vec<Cue>) {
        let pan = self.listener.pan(o.pos);
        let variant = o.note_id.unwrap_or(0);
        let pitch = self.hit_notes.as_ref().and_then(|n| n.at(o.target_frame));
        let tuned = pitch.map_or(Sfx::hit_seed(variant), |n| Sfx::tuned_variant(n, variant));
        let accent = self.accent(o.target_frame);
        if let (Some(hand), Some(_)) = (o.hand, pitch) {
            if matches!(o.part, Part::Note | Part::Break) || (matches!(o.part, Part::Tick(_)) && o.judgement == Judgement::Perfect) {
                if let Some(h) = self.judge.holds().iter().find(|h| Some(h.id) == o.note_id) {
                    let k = if let Part::Tick(k) = o.part { usize::from(k) } else { 0 };
                    let next = h.ticks.get(k).copied().unwrap_or(now);
                    let ms = if o.judgement == Judgement::Miss { 0 } else { ((next - now) * 1000 / i64::from(self.rate)).clamp(0, 800) as u16 };
                    let sfx = Sfx::Beam { hand: hand as u8, ms };
                    cues.push(Cue::Sfx(SfxCmd { sfx, pan, gain: 0.55, variant: tuned }));
                }
            }
        }
        match (o.part, o.judgement) {
            // Held tick: quiet pulse and light haptic (GAME_DESIGN §8).
            (Part::Tick(k), Judgement::Perfect) => {
                let hold = self.judge.holds().iter().find(|h| Some(h.id) == o.note_id);
                let count = hold.map_or(0, |h| h.ticks.len());
                if usize::from(k) == count {
                    // Held to the end: it rings and breaks like a hit.
                    cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::HitPerfect, pan, gain: 0.5, variant: Sfx::at_tier(tuned, self.tier()) }));
                    if let Some(h) = o.hand {
                        cues.push(Cue::Haptic { hand: h as usize, amplitude: 0.8, ms: 20 });
                    }
                    self.end_mark = Some((a(o.pos), t));
                    self.unravel_hold(o, variant, t);
                    return;
                }
                let variant = Sfx::hold_tick(tuned, k, count);
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::HoldTick, pan, gain: 0.5, variant }));
                if let Some(h) = o.hand {
                    // Leave a gap before the next attack, even on a late poll.
                    let next = hold.and_then(|h| h.ticks.get(usize::from(k))).copied().unwrap_or(now);
                    let remaining = (next - now) * 1000 / i64::from(self.rate);
                    let ms = (remaining - 20).clamp(8, 96) as u32;
                    cues.push(Cue::Hold { hand: h as usize, amplitude: 0.35, ms, progress: variant as u8 });
                }
                self.gnaw(o, t);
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
                // It breaks at once, under the full hit that comes with the pair.
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::HitGreat, pan, gain: 0.4, variant: Impact::TwinFirst.variant(tuned) }));
                self.shatter_note(o, 0.5, variant, t);
                self.tear_half(o, t);
                self.snap_tether(o, variant, t);
                return;
            }
            // The beam slips away: a thud, and grey blocks where it was held.
            (Part::Break, _) => {
                // A pitched miss drops out of the beam's note. Without a
                // song use the same A5 as an untuned hold tick.
                let variant = Sfx::tuned_variant(pitch.unwrap_or(81), variant);
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Miss, pan, gain: 0.35, variant }));
                if let Some(h) = o.hand {
                    cues.push(Cue::Haptic { hand: h as usize, amplitude: 0.4, ms: crate::haptics::BREAK_MS });
                }
                let size = self.judge.radius * 0.85;
                self.push_fx(Fx { kind: FxKind::Ghost { size }, pos: a(o.pos), t0: t, colour: [0.35, 0.35, 0.4] });
                // The first break of a run says HOLD instead, one word at a time.
                if self.first_break.is_some() {
                    self.say(FxKind::Advice("BREAK", 0), a(o.pos), t, [0.52; 3]);
                } else {
                    self.first_break = Some((a(o.pos), t));
                }
                if self.view.reduce_motion {
                    self.still_rest = self.judge.holds().iter().enumerate().find(|(_, h)| Some(h.id) == o.note_id)
                        .map(|(i, h)| (i, ((o.frame - h.start) as f32 / (h.end - h.start).max(1) as f32).clamp(0.0, 1.0), t));
                }
                self.drop_rest(o, t);
                return;
            }
            // Already answered by head_input, judged_dodge or slug_shot.
            (Part::Obstacle | Part::Overdrive, _) => return,
            _ => {}
        }
        self.shed_plate(o, t);
        self.topple_shield(o, t);
        // Use the tier earned on this shot, before the arena lights ease up.
        let heat = match o.judgement {
            Judgement::Perfect | Judgement::Great | Judgement::Good => show::heat_for(self.score.multiplier()),
            _ => 0.0,
        };
        // Both halves share an id. A successful Note closes the pair even
        // when the two presses were resolved in separate batches.
        let pip = matches!(o.part, Part::Pip(_));
        let target = o.hand.zip(o.note_id).and_then(|(hand, id)| {
            self.judge.targets().iter().find(|g| g.id == id && g.frame == o.target_frame && g.kind.accepts(hand)).copied()
        });
        let twin = target.and_then(|g| {
            let Role::TwinHalf { partner } = g.role else { return None };
            if o.judgement == Judgement::Miss {
                return None;
            }
            let other = &self.judge.targets()[partner];
            Some((self.judge.position(&g, o.frame) + self.judge.position(other, o.frame)) * 0.5)
        });
        // One chord for the pair: it sounds from between its halves.
        let pan = twin.map_or(pan, |mid| self.listener.pan(mid));
        let twin = twin.map(a);
        let kind = target.map(|g| g.kind);
        let form = target.map_or(Form::Plain, |g| g.form);
        let p = a(o.pos);
        // A Perfect holds its breath before the pieces fly. Drawing only.
        // The more there was to break, the longer.
        let stop = if o.judgement == Judgement::Perfect { knobs::get(Knob::HitStop) } else { 0.0 };
        let hold = stop * match form {
            _ if twin.is_some() => STOP_HEAVY,
            Form::Armour { left: 0 } => STOP_HEAVY,
            _ if pip => 0.0,
            _ => 1.0,
        };
        let graded = matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good);
        if graded {
            for tr in self.tracers.iter_mut().filter(|tr| tr.hit.is_none() && (twin.is_some() || o.hand == Some(tr.hand)) && tr.age(t) < 1.0) {
                tr.hit = Some(t);
            }
        }
        // The last shot through the armour breaks the whole suit.
        let core = graded && matches!(form, Form::Armour { left: 0 });
        if core {
            for (scale, secs, c) in [(2.4, 0.2, 0.3), (3.4, 0.3, 0.16)] {
                self.push_fx(Fx { kind: FxKind::Shock { radius: self.judge.radius * scale, secs }, pos: p, t0: t, colour: [c, c, 0.9 * c] });
            }
        }
        match o.judgement {
            Judgement::Miss => {
                let size = self.judge.radius * 0.85 * if pip { 0.6 } else { 1.0 };
                self.push_fx(Fx { kind: FxKind::Ghost { size }, pos: p, t0: t, colour: [0.35, 0.35, 0.4] });
                // The creature itself gets away.
                self.flee(o, t);
                // A missed burst says it once, at its head.
                if !pip {
                    self.say(FxKind::Mark(Judgement::Miss), p, t, [0.52; 3]);
                }
            }
            Judgement::Perfect | Judgement::Great | Judgement::Good => {
                let c = match o.judgement {
                    Judgement::Perfect => [1.0, 0.9, 0.5],
                    Judgement::Great => [0.5, 0.9, 1.0],
                    _ => [0.6, 0.6, 0.7],
                };
                let word = if o.judgement == Judgement::Perfect {
                    FxKind::Mark(Judgement::Perfect)
                } else {
                    FxKind::Advice(if o.error < 0 { "+ EARLY" } else { "LATE +" }, o.error)
                };
                self.say(word, p, t, c);
                if !pip {
                    // GAME_DESIGN §8: white flash ring, ring, dim ring (all under 40% of a target).
                    let (scale, secs, colour) = match o.judgement {
                        Judgement::Perfect => (2.4, 0.2, [0.4, 0.4, 0.38]),
                        Judgement::Great => (2.0, 0.18, [0.26, 0.28, 0.3]),
                        _ => (1.6, 0.15, [0.12, 0.12, 0.14]),
                    };
                    let radius = self.judge.radius * scale * (1.0 + 0.4 * heat);
                    let t0 = t + f64::from(hold);
                    self.push_fx(Fx { kind: FxKind::Shock { radius, secs }, pos: twin.unwrap_or(p), t0, colour });
                }
            }
            Judgement::MinePassed => {
                let size = self.judge.radius * 0.85;
                self.push_fx(Fx { kind: FxKind::Fold { size }, pos: p, t0: t, colour: scale3(MINE_RIM, self.view.brightness) });
            }
            Judgement::MineHit => {
                if !self.view.reduce_motion {
                    self.mine_hit = t;
                    self.startle(p, startle::MINE_REACH, t);
                }
                let size = self.judge.radius * bristle::at_shot(p, self.judge.radius, aim, self.view.reduce_motion, t).reach;
                self.say(FxKind::Mark(Judgement::MineHit), p, t, [0.52; 3]);
                self.push_fx(Fx { kind: FxKind::Ghost { size }, pos: p, t0: t, colour: [0.35; 3] });
            }
            _ => {}
        }
        let (sfx, colour, burst) = match o.judgement {
            Judgement::Perfect => (Some(Sfx::HitPerfect), [1.0, 0.95, 0.7], 1.0),
            Judgement::Great => (Some(Sfx::HitGreat), o.hand.map(|h| self.view.hands[h as usize]).unwrap_or(ANY_COLOUR), 2.0 / 3.0),
            Judgement::Good => (Some(Sfx::HitGood), [0.55, 0.55, 0.65], 1.0 / 3.0),
            Judgement::Miss => (Some(Sfx::Miss), [0.35, 0.08, 0.1], 0.0),
            Judgement::MineHit => (Some(Sfx::Miss), MINE_COLOUR, 0.0),
            Judgement::MinePassed | Judgement::Stray => (None, [0.0; 3], 0.0),
        };
        if let Some(sfx) = sfx {
            let gain = if o.judgement == Judgement::Miss { if lost { 0.5 } else { 0.35 } } else if pip { 0.5 } else { 0.7 };
            // GAME_DESIGN §8: Good plays 4 dB under the other hits.
            let gain = if o.judgement == Judgement::Good { gain * GOOD_DB_GAIN } else { gain };
            let impact = match form {
                _ if twin.is_some() => Impact::TwinPair,
                Form::Armour { left: 0 } => Impact::Core,
                Form::Armour { .. } => Impact::Plate,
                Form::Shard { .. } => Impact::Shard,
                Form::Plain => match o.part {
                    Part::Pip(k) if k % 2 == 1 => Impact::PipOdd,
                    Part::Pip(_) => Impact::PipEven,
                    _ => Impact::Plain,
                },
                _ => Impact::Plain,
            };
            let variant = match sfx {
                Sfx::HitPerfect | Sfx::HitGreat => Sfx::at_tier(impact.variant(tuned), self.tier()),
                Sfx::Miss => Sfx::hit_seed(variant),
                Sfx::HitGood if impact == Impact::Plain => Sfx::hit_seed(variant),
                Sfx::HitGood => impact.variant(tuned),
                _ => variant,
            };
            cues.push(Cue::Sfx(SfxCmd { sfx, pan, gain, variant }));
            if pitch.is_some() && matches!(o.judgement, Judgement::Perfect | Judgement::Great) {
                let left = o.hand == Some(Hand::Left);
                let layers = (self.perfect_run / 3).min(2);
                let weight = if o.judgement == Judgement::Perfect { 1.0 } else { 0.52 };
                let sfx = Sfx::Stroke { left, layers };
                cues.push(Cue::Sfx(SfxCmd { sfx, pan: if left { -0.28 } else { 0.28 }, gain: gain * accent * weight, variant: tuned }));
            }
            if graded && form == Form::Splitter {
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Split, pan, gain: 0.7 * gain, variant: tuned }));
            }
            if o.bullseye {
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Bullseye, pan, gain: 0.8 * gain, variant: tuned }));
            }
        }
        if plain_miss(o) && !lost && !self.score.failed {
            // A low thud in the hand it was for, or both, under any hit's.
            let wanted = self.judge.targets().iter().find(|g| Some(g.id) == o.note_id && g.frame == o.target_frame).map(|g| g.kind);
            let (amplitude, ms) = if pip { (0.2, 12) } else { (0.3, 25) };
            for hand in [Hand::Left, Hand::Right].into_iter().filter(|&h| wanted.is_none_or(|k| k.accepts(h))) {
                cues.push(Cue::Haptic { hand: hand as usize, amplitude, ms });
            }
        }
        if o.bullseye {
            // A glint on the hit, and a spark that flares while a Perfect's pieces still hang.
            self.push_fx(Fx { kind: FxKind::Shock { radius: self.judge.radius * knobs::get(Knob::BullseyeSpark), secs: BULLSEYE_SECS }, pos: twin.unwrap_or(p), t0: t, colour: BULLSEYE_COLOUR });
        }
        if let (Some(h), true) = (o.hand, graded || o.judgement == Judgement::MineHit) {
            // GAME_DESIGN §8 haptic table (scaled by the strength setting in the app).
            let hand = h as usize;
            let gap = o.frame.saturating_sub(self.impact_frame[hand]);
            // Tight runs get a shorter attack. Twins keep their shared chord
            // and mines their warning, regardless of the preceding rhythm.
            let rapid = twin.is_none() && gap > 0 && gap < i64::from(self.rate) * 150 / 1000;
            // Good, Great, Perfect in ms. Keep fast runs clipped. Otherwise
            // let plates knock, the exposed core land in full, and the
            // two light shards answer the parent (see haptics::carrier_hz).
            let [good, great, perfect] = match form {
                _ if rapid => [7, 9, 11],
                Form::Armour { left: 0 } => [24, 29, 34],
                Form::Armour { .. } => [18, 23, 28],
                Form::Shard { .. } => [13, 16, 19],
                _ => [15, 20, 25],
            };
            let (base, ms) = match o.judgement {
                Judgement::Perfect => (0.9, perfect),
                Judgement::Great => (0.7, great),
                Judgement::MineHit => (1.0, 80),
                _ => (0.5, good),
            };
            let mut amplitude = base + 0.1 * heat;
            if o.judgement != Judgement::MineHit {
                self.impact_frame[hand] = o.frame;
                if twin.is_some() {
                    self.impact_frame[1 - hand] = o.frame;
                } else {
                    // Keep even an outer-window Good perceptible over the trigger click.
                    let error = o.error.unsigned_abs() as f32 / self.judge.windows.good.max(1) as f32;
                    amplitude *= 1.0 - 0.25 * error.min(1.0);
                }
            }
            if pip && !matches!(form, Form::Armour { left: 0 }) {
                amplitude *= 0.8;
            }
            if matches!(o.judgement, Judgement::Perfect | Judgement::Great) {
                amplitude *= 0.5 + 0.5 * accent;
            }
            cues.push(Cue::Haptic { hand: h as usize, amplitude, ms });
            if graded { self.last_hit[h as usize] = t; }
            if twin.is_some() {
                let other = 1 - h as usize;
                cues.push(Cue::Haptic { hand: other, amplitude, ms });
                self.last_hit[other] = t;
            }
        }
        if burst > 0.0 && !self.view.reduce_motion {
            // Hold ticks and the first hand of a twin returned above.
            // Only a graded shot can retrigger the lights.
            if matches!(o.judgement, Judgement::Perfect | Judgement::Great) && t - self.hit_glow >= hit_glow::GAP {
                self.hit_glow = t;
                self.hit_strength = accent;
                self.hit_window.take();
            }
            self.startle(p, startle::REACH, t);
            // Wings, rotors, tails and sails come off whole.
            if let Some(tg) = &target {
                self.tear_limbs(o, tg, hold, t);
            }
            let count = (PARTICLES_PER_HIT as f32 * burst * (1.0 + 0.75 * heat) * if core { 0.75 } else if pip { 0.5 } else { 1.0 }).round() as u32;
            // Both fans get the same number.
            let count = if core { count.next_multiple_of(2) } else { count };
            // The target breaks into its own colour, with the grade's in it.
            let body = match (o.judgement, kind) {
                (Judgement::Good, _) | (_, None) => colour,
                (_, Some(k)) => kind_colour(k, &self.view.hands),
            };
            // The last mite of a burst breaking scatters the swarm it closed.
            if let Some(tg) = target.filter(|g| pip && g.form == Form::Plain) {
                if self.scatter_swarm(&tg, p, [body, colour], (burst, STOP_SWARM * stop), variant, t) {
                    return;
                }
            }
            let radius = self.judge.radius * if pip { 0.8 } else { 1.0 };
            let made_of = target.map(|g| {
                let s = self.species(&g);
                Made { cells: enemies::cells(s), trim: enemies::trim(self.view.theme, s, kind_colour(g.kind, &self.view.hands), &self.view.hands) }
            });
            // Gold flies while an Overdrive pays double.
            let hot = if self.overdriven(o.frame) && o.judgement != Judgement::Good { show::GOLD } else { colour };
            let force = burst * if core { 1.3 } else if o.bullseye { 1.2 } else { 1.0 };
            let struck = aim.map_or([0.0; 2], |ray| self.struck(ray, p, target.map_or(1.0, |g| g.radius_scale)));
            let b = Burst { pos: p, along: self.away(p), radius, body, hot, made_of, force, hold, struck, count, seed: variant.wrapping_mul(31) };
            debris::shatter(&mut self.particles, MAX_PARTICLES, &b, t);
        }
    }

    /// Breaks the target of `o` into its own colour at `force` (0..=1), with
    /// no grade in it: a twin's first half.
    fn shatter_note(&mut self, o: &Outcome, force: f32, variant: u32, t: f64) {
        if self.view.reduce_motion {
            return;
        }
        let pos = a(o.pos);
        // Which half of a twin it was is known by the hand that hit it.
        let kind = self.judge.targets().iter().find(|g| Some(g.id) == o.note_id).map(|g| g.kind);
        let body = match (kind, o.hand) {
            (Some(NoteKind::Left | NoteKind::Right), Some(h)) => self.view.hands[h as usize],
            (Some(k), _) => kind_colour(k, &self.view.hands),
            (None, _) => ANY_COLOUR,
        };
        let count = (PARTICLES_PER_HIT as f32 * force).round() as u32;
        let b = Burst { pos, along: self.away(pos), radius: self.judge.radius * 0.85, body, hot: body, made_of: None, force, hold: 0.0, struck: [0.0; 2], count, seed: variant.wrapping_mul(31) ^ 7 };
        debris::shatter(&mut self.particles, MAX_PARTICLES, &b, t);
    }

    /// The hold `o` finished comes apart down the end of the path it traced,
    /// in the holding hand's colour.
    fn unravel_hold(&mut self, o: &Outcome, variant: u32, t: f64) {
        if self.view.reduce_motion {
            return;
        }
        let Some(h) = self.judge.holds().iter().find(|h| Some(h.id) == o.note_id) else { return };
        let joints = std::array::from_fn(|k| a(self.judge.hold_point(h, debris::joint_u(k))));
        let colour = o.hand.map_or(ANY_COLOUR, |h| self.view.hands[h as usize]);
        let beam = debris::Beam { joints, along: self.away(joints[0]), radius: self.judge.radius, colour, seed: variant.wrapping_mul(31) ^ 19 };
        debris::unravel(&mut self.particles, MAX_PARTICLES, &beam, t);
    }

    /// The chain of the twin whose first half `o` broke snaps at that end.
    fn snap_tether(&mut self, o: &Outcome, variant: u32, t: f64) {
        if self.view.reduce_motion {
            return;
        }
        let targets = self.judge.targets();
        let Some((i, j)) = targets.iter().enumerate().find_map(|(i, g)| match g.role {
            Role::TwinHalf { partner } if Some(g.id) == o.note_id && partner > i => Some((i, partner)),
            _ => None,
        }) else {
            return;
        };
        let (mut from, mut to) = (self.seen_at(&targets[i], o.frame), self.seen_at(&targets[j], o.frame));
        let hit = a(o.pos);
        let gap = |p: [f32; 3]| (0..3).map(|k| (p[k] - hit[k]).powi(2)).sum::<f32>();
        if gap(to) < gap(from) {
            std::mem::swap(&mut from, &mut to);
        }
        let size = self.judge.radius * targets[i].radius_scale;
        let chain = debris::Chain { from, to, size, along: self.away(hit), colour: ANY_COLOUR, seed: variant.wrapping_mul(31) ^ 11 };
        debris::snap(&mut self.particles, MAX_PARTICLES, &chain, t);
    }

    /// When `tg` is the last mite of a burst, its swarm scatters on the line
    /// the burst ran, fliers in `body` with glints of the grade's colour.
    /// False for any other pip.
    fn scatter_swarm(&mut self, tg: &Target, pos: [f32; 3], [body, glint]: [[f32; 3]; 2], (force, hold): (f32, f32), variant: u32, t: f64) -> bool {
        let Role::Pip(k) = tg.role else { return false };
        let targets = self.judge.targets();
        let part = |sub: u8| targets.iter().find(|g| g.id == tg.id && g.sub == sub);
        if k == u8::MAX || part(k + 1).is_some() {
            return false;
        }
        let Some(before) = part(k - 1) else { return false };
        // Lock point to lock point: the line the burst was running.
        let (from, to) = (a(self.judge.position(before, before.frame)), a(self.judge.position(tg, tg.frame)));
        let swarm = debris::Swarm {
            pos,
            run: math::normalize([to[0] - from[0], to[1] - from[1], to[2] - from[2]]),
            along: self.away(pos),
            size: self.judge.radius * tg.radius_scale,
            body,
            glint,
            fliers: debris::fliers(force),
            hold,
            seed: variant.wrapping_mul(31) ^ 17,
        };
        debris::scatter(&mut self.particles, MAX_PARTICLES, &swarm, t);
        true
    }

    /// Unit direction from the head through `p`: debris flies this way.
    fn away(&self, p: [f32; 3]) -> [f32; 3] {
        let head = self.judge.arena.head;
        math::normalize([p[0] - head.x, p[1] - head.y, p[2] - head.z])
    }

    /// Where `ray` passed the target at `p`, from its middle: right and up as
    /// the player sees it, 1 at the edge of what counts as a hit.
    fn struck(&self, ray: Ray, p: [f32; 3], scale: f32) -> [f32; 2] {
        let (from, dir) = (a(ray.origin), math::normalize(a(ray.dir)));
        let d = [0, 1, 2].map(|i| p[i] - from[i]);
        let far = dot3(d, dir);
        let off = [0, 1, 2].map(|i| (far * dir[i] - d[i]) / (self.judge.radius * scale));
        let along = self.away(p);
        let right = math::normalize(math::cross(along, [0.0, 1.0, 0.0]));
        let at = [dot3(off, right), dot3(off, math::cross(right, along))];
        // Assist takes shots from further out: those are at the edge.
        at.map(|x| if x.is_finite() { x.clamp(-1.0, 1.0) } else { 0.0 })
    }

    pub fn finished(&self) -> bool {
        self.judge.finished()
    }

    /// Outcomes through failure from the latest `update` (performance HUD error ticks).
    pub fn outcomes(&self) -> &[Outcome] {
        &self.outcomes
    }

    /// The song frame what a decided beat set off is drawn at, when frame
    /// `frame` is drawn or updated: never behind the furthest frame played,
    /// so a pause or a resume's count-in holds it (`reached`).
    fn fight_clock(&self, frame: i64) -> i64 {
        frame.max(self.reached)
    }

    /// Size/glow factor for live targets and hold tubes at display time `t`:
    /// 1 until the run fails, then easing to 0 over [`DISSOLVE_SECS`].
    fn live_scale(&self, t: f64) -> f32 {
        match self.fail_t {
            None => 1.0,
            Some(f) => {
                let k = (1.0 - (t - f) / DISSOLVE_SECS).clamp(0.0, 1.0) as f32;
                k * k
            }
        }
    }

    /// The pending part of target `i`'s note just before it, if any.
    fn before(&self, i: usize) -> Option<usize> {
        let t = self.judge.targets();
        let pending = |k: &usize| t[*k].id == t[i].id && self.judge.state(*k) == TargetState::Pending;
        // Parts of one note are seconds apart at most: few targets between.
        (0..i).rev().take_while(|&k| t[k].frame >= t[i].arrive).find(pending)
    }

    /// What target `tg` is drawn as.
    fn species(&self, tg: &Target) -> Species {
        match (tg.form, tg.role) {
            (Form::Armour { .. }, _) => enemies::heavy(self.view.theme),
            (Form::Shard { .. }, _) | (_, Role::Pip(_)) => Species::Mite,
            _ => enemies::common(self.view.theme, tg.id),
        }
    }

    /// Rotation turning a flat ring at `p` to face the head (yaw only).
    fn face_head(&self, p: [f32; 3]) -> Quat {
        let face = math::quat_look([self.judge.arena.head.x - p[0], 0.0, self.judge.arena.head.z - p[2]]);
        math::quat_mul(face, math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI))
    }

    /// A boss throws its targets, and in a drop the others swoop. Twin
    /// tethers also follow this path.
    pub fn seen_at(&self, tg: &Target, frame: i64) -> [f32; 3] {
        let p = a(self.judge.position(tg, frame));
        // Keep the whole approach on the chart path in Reduce Motion,
        // including the other end of a twin and the shield strike test.
        if self.view.reduce_motion {
            return p;
        }
        let near = 1.0 - (tg.arrive - frame) as f32 / self.judge.lead_frames(tg).max(1) as f32;
        let near = near.clamp(0.0, 1.0);
        match &self.boss {
            Some(b) if b.throws(tg.frame) => b.thrown(tg.frame, frame, self.rate, near, p),
            _ => self.swooped(tg, near, p),
        }
    }

    fn target_view(&self, tg: &Target, frame: i64, live: f32, kick: impl FnOnce() -> [f32; 3]) -> Option<TargetView> {
        let rate = self.rate as f32;
        let to_hit = (tg.frame - frame) as f32 / rate;
        let near = (1.0 - to_hit / (self.judge.approach_frames() as f32 / rate)).clamp(0.0, 1.0);
        // FADE shrinks the shell, ring and glow together. Mines stay visible.
        let vis = if self.modifier == Modifier::Fade && tg.kind != NoteKind::Mine { fade_visibility(near) } else { 1.0 };
        if live <= 0.0 || vis <= 0.01 {
            return None;
        }
        let size = self.judge.radius * tg.radius_scale * (live * vis);
        let mut pos = self.seen_at(tg, frame);
        if !self.view.reduce_motion {
            pos = a(v(pos) + v(kick()));
        }
        let (pos, size) = self.off_seat(tg, frame, pos, size);
        Some(TargetView { pos, size, to_hit, near, vis })
    }

    /// Fill `scene` for song frame `frame` (at the predicted display time),
    /// display-clock seconds `t`, musical `beat` (for pulses) and hand poses.
    pub fn build_scene(&self, frame: i64, t: f64, beat: f64, hands: &[HandPose; 2], scene: &mut Scene) {
        self.build_scene_with(frame, t, beat, None, true, hands, scene);
    }

    /// [`Play::build_scene`] with the song's [`PulseTrack`]: the backdrop
    /// flashes on accents and the land's lights on kicks. Graded hits can
    /// briefly light both (§8). `None` keeps calibration on the beat alone.
    /// `sights` false draws the blasters without laser sights (paused: the
    /// menu pointer is the only laser).
    pub fn build_scene_with(&self, frame: i64, t: f64, beat: f64, pulses: Option<&PulseTrack>, sights: bool, hands: &[HandPose; 2], scene: &mut Scene) {
        let head = a(self.judge.arena.head);
        let mut grades = Grades::new(self, t, self.judge.arena.head);
        self.draw_scene(frame, t, beat, pulses, sights, hands, head, &mut grades, scene);
    }

    /// A live or watched run uses the viewer's current head for occlusion.
    /// Static captures above use the arena centre and leave the play untouched.
    pub(crate) fn build_tracked_scene(&mut self, frame: i64, t: f64, beat: f64, pulses: &PulseTrack, sights: bool, hands: &[HandPose; 2], head: [f32; 3], scene: &mut Scene) {
        let mut grades = Grades::new(self, t, v(head));
        self.draw_scene(frame, t, beat, Some(pulses), sights, hands, head, &mut grades, scene);
        grades.retire(&mut self.fx);
    }

    fn draw_scene(&self, frame: i64, t: f64, beat: f64, pulses: Option<&PulseTrack>, sights: bool, hands: &[HandPose; 2], viewer: [f32; 3], grades: &mut Grades, scene: &mut Scene) {
        let calm = self.view.reduce_motion;
        let pulse = if calm { ArenaPulse::default() } else { pulses.map_or_else(|| ArenaPulse::every_beat(beat), |p| p.at(beat)) };
        // Restore saturation over the mine shockwave's lifetime. A long
        // streak lost takes some of it for a moment as well.
        let since = |t0: f64, secs: f64| (1.0 - (t - t0) / secs).clamp(0.0, 1.0) as f32;
        let fade = if calm { 0.0 } else { since(self.mine_hit, 0.3).max(LOSS_GREY * since(self.streak_lost, LOSS_SECS)) };
        let track = pulses.filter(|_| !calm).map(|p| &p.show);
        // Leave the musical pulse alone for mines, obstacles and the HUD.
        let hit = match pulses {
            Some(p) if track.is_some() && self.fail_t.is_none() => self.hit_strength * hit_glow::between(t - self.hit_glow, beat, &self.hit_window, &self.tempo, p.accents()),
            _ => 0.0,
        };
        let ride = if calm { 0.0 } else { self.tempo.even_beat_at_seconds(frame as f64 / f64::from(self.rate)) };
        arena(scene, &self.view, if calm { 0.0 } else { beat }, Ride::Song(ride), pulse, hit, fade, track, self.heat.at(t));

        // Freeze decorative rotation and wobble only. Approach and tracking use the song frame.
        let spin_time = if calm { 0.0 } else { t };
        // Targets, back to front is unnecessary (opaque + depth test).
        let live = self.live_scale(t);
        let head = a(self.judge.arena.head);
        if let Some(b) = &self.boss {
            let lunge = if self.view.reduce_motion { 0.0 } else { b.lunge(&self.judge, frame, self.rate) };
            b.scene(frame, self.reached, self.rate, beat, &self.view, live, lunge, scene);
        }
        // Both eyes share the lattice. Use the viewer's current position,
        // including in WATCH, while the obstacle stays on its original path.
        let in_view = self.pending_obstacles().first().is_some_and(|o| o.distance(frame, self.rate) <= pulsefire_core::obstacle::VIEW_M);
        let guide = if sights && self.fail_t.is_none() { self.clearance.guide(frame, t) } else { None };
        scene.sightlines.begin(viewer, in_view || guide.is_some());
        let mut due = None;
        for i in self.judge.visible_range(frame) {
            if live <= 0.0 {
                break;
            }
            if self.judge.state(i) != TargetState::Pending {
                continue;
            }
            let tg = self.judge.targets()[i];
            // One body for all hits on an armoured one, and a splitter's two
            // ride on it until its beat: the first part left draws them.
            if self.drawn_by_another(i, frame) {
                continue;
            }
            let Some(TargetView { pos: p, size, to_hit, near, vis }) = self.target_view(&tg, frame, live, || self.shell_offset(i, frame)) else {
                continue;
            };
            let live = live * vis;
            let mut c = scale3(kind_colour(tg.kind, &self.view.hands), self.view.brightness);
            if let Some(d) = self.demo_shot.filter(|d| d.target == i && t >= d.t0 && t - d.t0 < DEMO_SHOT_SECS) {
                // Fizzle: the shell flickers grey while the ghost shot passes.
                if !calm && ((t - d.t0) * 24.0) as i64 % 2 == 0 {
                    c = FIZZLE;
                }
            }
            let error = frame - tg.frame;
            let good = self.judge.windows.good;
            let open = error.abs() <= good;
            let next = tg.kind != NoteKind::Mine && error <= good && *due.get_or_insert(tg.frame) == tg.frame;
            let peak = 1.0 - error.abs() as f32 / good.max(1) as f32;
            let strength = if open { 0.78 + 0.22 * peak } else { core_glow(to_hit).min(0.54) };
            let glow_k = strength * live;
            // Protect the aim point, including a guard's exposed spot or
            // a mine's centre. The closing ring can span several lanes.
            scene.sightlines.protect(p, size * 0.6);
            // Twin: a faint bar joins the two halves, which lean in along it.
            let partner_at = match tg.role {
                Role::TwinHalf { partner } if self.judge.state(partner) == TargetState::Pending => Some((partner, self.seen_at(&self.judge.targets()[partner], frame))),
                _ => None,
            };
            if let Some((_, q)) = partner_at.filter(|&(partner, _)| partner > i) {
                tether(scene, p, q, size, if calm { 0.0 } else { beat }, (0.35 + 0.5 * near) * vis);
            }
            if tg.kind != NoteKind::Mine {
                // Halo around the shell, growing with the core as its beat nears.
                glow(scene, head, p, size * HALO_SCALE, c, HALO_LEVEL * glow_k, false);
            }
            match tg.kind {
                NoteKind::Mine => {
                    // GAME_DESIGN §2: a dark faceted shell with slow purple
                    // thorns in an X. It never brightens like a target (bright = shoot).
                    let spin = math::quat_axis_angle([0.3, 1.0, 0.2], (spin_time as f32) * 1.3 + tg.id as f32);
                    let s = size * (0.9 + 0.15 * pulse.kick);
                    // In a gun's sights its thorns bristle: longer, rattling, never brighter.
                    let b = bristle::bristle(p, size, hands, calm, t);
                    let reach = s * MINE_THORN * b.reach;
                    grades.protect(p, reach);
                    let shell = scale3(MINE_SHELL, self.view.brightness);
                    scene.push(MeshId::Spike, p, [s, s * 1.4, s], spin, [shell[0], shell[1], shell[2], MINE_SHELL_GLOW * live]);
                    // A flat stop bar on the viewer's side of the spinning shell.
                    // Keep it level even while the thorns scissor.
                    let face = self.face_head(p);
                    let offset = math::normalize(std::array::from_fn(|i| head[i] - p[i]));
                    for (z, width, height, ink) in [(1.45, 2.1, 0.82, hud_back::INK), (1.48, 1.7, 0.38, [1.0, 0.83, 0.72, 0.65])] {
                        let centre = std::array::from_fn(|i| p[i] + offset[i] * z * s);
                        scene.push(MeshId::Tile, centre, [width * s, height * s, 1.0], face, ink);
                    }
                    let rim = scale3(MINE_RIM, self.view.brightness);
                    let col = [rim[0], rim[1], rim[2], mine_rim_glow(spin_time, tg.id) * live];
                    for turn in [std::f32::consts::FRAC_PI_4 + b.rattle, -std::f32::consts::FRAC_PI_4 - b.rattle] {
                        let q = math::quat_mul(self.face_head(p), math::quat_axis_angle([0.0, 0.0, 1.0], turn));
                        scene.push(MeshId::Cube, p, [reach * 2.0, s * MINE_THORN_W, s * MINE_THORN_W], q, col);
                    }
                }
                _ => {
                    let s = self.species(&tg);
                    let st = Stance {
                        pos: p,
                        face: self.face_head(p),
                        size,
                        body: c,
                        trim: scale3(enemies::trim(self.view.theme, s, kind_colour(tg.kind, &self.view.hands), &self.view.hands), self.view.brightness),
                        glow: glow_k,
                        beat: (!calm).then_some(beat),
                        id: tg.id,
                    };
                    let seat = st.face;
                    let st = self.posture(i, frame, st, hands, partner_at.map(|(_, q)| q), to_hit, t);
                    match tg.form {
                        Form::Guard { side } => {
                            // The weak spot glows on the judged point; its owner
                            // leans out from behind the shield. Both keep their
                            // places when it flinches or cowers, as the shield does.
                            let sign = if side == Hand::Left { -1.0 } else { 1.0 };
                            let at = |x: f32, z: f32| {
                                let o = math::quat_rotate(seat, [x * size, 0.0, z * size]);
                                [p[0] + o[0], p[1] + o[1], p[2] + o[2]]
                            };
                            enemies::draw_timed(scene, s, &Stance { pos: at(sign * GUARD_BODY, -0.5), ..st }, Some(to_hit));
                            let (steel, face) = self.shield_pose(p, size, side, &self.clangs, i, self.fight_clock(frame));
                            enemies::shield(scene, &Stance { face, ..st }, steel);
                            let spot = math::quat_mul(seat, math::quat_axis_angle([0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_4));
                            scene.push(MeshId::Cube, at(0.0, 0.3), [size * 0.62, size * 0.62, size * 0.3], spot, [c[0], c[1], c[2], (glow_k + 0.25).min(1.0)]);
                        }
                        _ => shell_scene(scene, self.view.shell, s, &st, to_hit),
                    }
                    if let Form::Armour { left } = tg.form {
                        enemies::plates_lit(scene, &st, left, plate_ring::steel(&self.plate_rings, tg.id, self.fight_clock(frame), self.rate));
                    }
                    // On its beat the riders leave: from then on they draw themselves.
                    if tg.form == Form::Splitter && frame < tg.frame {
                        // Seated by the face they leave by, flinch or not.
                        for (o, s) in self.shoulders(i, seat, size) {
                            enemies::draw(scene, Species::Mite, &Stance { pos: [p[0] + o[0], p[1] + o[1], p[2] + o[2]], size: s, ..st });
                        }
                    }
                    // Shape cue for hand-coloured targets: a notch on that side.
                    let side = match tg.kind {
                        NoteKind::Left => -1.0,
                        NoteKind::Right => 1.0,
                        _ => 0.0,
                    };
                    if side != 0.0 {
                        // Anchor to the shell even when a controller drops out.
                        // On the shield side clear its half-width (0.5) and
                        // leave dark space beyond the rim in both eyes.
                        let q = st.face;
                        let (x, z) = match tg.form {
                            Form::Guard { side: shield } if (shield == Hand::Left) == (side < 0.0) => (GUARD_SHIELD + 0.85, deflect::SHIELD_Z),
                            _ => (SIDE_MARK, 0.0),
                        };
                        let off = math::quat_rotate(q, [side * size * x, 0.0, size * z]);
                        // The moving band crosses the hand bar. Keep a dark
                        // edge between them even when both hands look alike.
                        let back = math::quat_rotate(q, [side * size * x, 0.0, size * (z + 0.05)]);
                        scene.push(MeshId::Cube, a(v(p) + v(back)), [size * 0.42, size * 1.16, size * 0.05], q, [0.03, 0.03, 0.04, 0.2]);
                        scene.push(
                            MeshId::Cube,
                            [p[0] + off[0], p[1] + off[1], p[2] + off[2]],
                            [size * 0.26, size * 1.0, size * 0.26],
                            q,
                            [c[0], c[1], c[2], 1.0],
                        );
                    }
                }
            }
            // Approach ring: closes onto the shell exactly at the hit time.
            // Mines have none (GAME_DESIGN §2): there is no beat to shoot them on.
            // A burst's pips come together: theirs all early would be a tangle.
            let lead = match tg.role {
                Role::Pip(_) => RING_SECS,
                _ => ring_lead(self.judge.approach_frames() as f32 / self.rate as f32),
            };
            if tg.kind != NoteKind::Mine && (to_hit < lead || open) && error <= good {
                let face = self.face_head(p);
                let rs = ring_scale(size, to_hit);
                let outer = rs * 1.15;
                grades.protect(p, outer.max(size * 1.6));
                let level = if open { strength } else { ring_level(to_hit, lead) * if next { 0.65 } else { 0.32 } };
                // Concentric strips share the same plane. At zero the
                // inner edge of the moving band touches the fixed rim.
                let ink = [c[0], c[1], c[2], live * level];
                scene.push(MeshId::Ring, p, [rs, rs, 1.0], face, ink);
                scene.push(MeshId::Ring, p, [size, size, 1.0], face, [0.75, 0.8, 0.85, live * if open { strength } else { 0.35 }]);
                if next || open {
                    scene.push(MeshId::Ring, p, [outer, outer, 1.0], face, ink);
                }
                if open {
                    // Four square teeth, clear of the left/right hand bar.
                    for x in [-0.91, 0.91] {
                        for y in [-0.91, 0.91] {
                            let off = math::quat_rotate(face, [x * size, y * size, 0.3 * size]);
                            scene.push(MeshId::Cube, a(v(p) + v(off)), [0.43 * size; 3], face, [1.0, 1.0, 1.0, strength * live]);
                        }
                    }
                }
            } else if tg.kind != NoteKind::Mine {
                grades.protect(p, size);
            }
        }

        if live > 0.0 {
            if let Some((i, from, _)) = self.still_rest.filter(|(_, _, start)| (0.0..0.35).contains(&(t - start))) {
                let h = &self.judge.holds()[i];
                for k in 1..=8 {
                    let p = a(self.judge.hold_point(h, from + (1.0 - from) * k as f32 / 8.0));
                    scene.push(MeshId::Cube, p, [0.11; 3], QUAT_ID, [0.4, 0.4, 0.4, 0.3]);
                }
            }
            if let Some((p, _)) = self.first_break.filter(|(_, start)| (0.0..0.85).contains(&(t - start))) {
                // Under the hit, clear of the grade that may still be above it.
                self.word(scene, [p[0], p[1] - 1.3, p[2]], "HOLD");
            }
            if let Some((p, _)) = self.end_mark.filter(|(_, start)| (0.0..0.38).contains(&(t - start))) {
                let point = |x, y| [p[0] + x, p[1] + y, p[2]];
                let ink = [1.0, 0.95, 0.65, live];
                line(scene, point(-0.19, 0.0), point(-0.05, -0.14), 0.055, ink);
                line(scene, point(-0.05, -0.14), point(0.22, 0.19), 0.055, ink);
            }
            self.hold_scene(frame, spin_time, (!calm).then_some(beat), live, grades, scene);
        }
        obstacles::scene_from(scene, &self.view, self.judge.obstacles().list(), self.first_pending(), frame, self.rate, &self.dodge_arena(), self.rest.head(self.judge.obstacles().list().get(self.first_pending())), live, pulse.kick);
        let from = self.first_pending();
        obstacles::gunner::scene(scene, &self.view, self.judge.obstacles().list(), from, frame, self.rate, self.judge.arena.head, live, pulse.kick);
        obstacles::slug::scene(scene, &self.judge.obstacles().list()[from..], frame, self.rate, self.judge.arena.head, self.rest.offset(), live, self.view.reduce_motion);

        for tr in &self.tracers {
            let shine = if self.view.reduce_motion { Shine::default() } else { Shine { reward: tr.reward(t), heat: tr.heat } };
            let colour = if self.overdriven(frame) { show::GOLD } else { tr.colour };
            tracer_scene(scene, head, tr.from, tr.to, tr.age(t), colour, shine);
        }
        self.rival_scene(frame, live, scene);

        debris::draw_all(&self.particles, t, scene);
        let clock = self.fight_clock(frame);
        shed::shed_scene(&self.sheds, clock, self.rate, scene);
        topple::topple_scene(&self.topples, clock, self.rate, scene);
        if self.live_scale(t) > 0.0 {
            torn::torn_scene(&self.torn, t, scene);
        }
        escape::fleeing_scene(&self.fleeing, clock, self.rate, scene);
        self.dropped_scene(t, scene);

        self.fx_scene(t, calm, grades, scene);
        if let Some(f) = &self.finale {
            f.scene(head, t, &self.view, scene);
        }
        self.demo_shot_scene(frame, t, hands, scene);
        match self.view.demo {
            Some(Demo::TwinGhost) => self.twin_demo_scene(frame, hands, scene),
            Some(Demo::ToughShots) => self.tough_demo_scene(frame, hands, scene),
            Some(Demo::BurstSweep) => self.burst_demo_scene(frame, scene),
            Some(Demo::SlugShot) => self.slug_demo_scene(frame, hands, scene),
            _ => {}
        }
        if self.overlay_shown() {
            self.overlay_scene(frame, scene);
        }

        for (h, hp) in hands.iter().enumerate() {
            if hp.valid {
                // GAME_DESIGN §8 hold tick: while a hold is held, the sight locks
                // onto the cursor at the tube's centre. Only the drawing changes;
                // the judge reads the real aim. The free sight hides while the
                // aim is on the cursor and fades back in as it drifts toward
                // the tube's edge, so it warns of a break instead of doubling
                // the locked line.
                let hand = if h == 0 { Hand::Left } else { Hand::Right };
                let mut sight = if sights { SIGHT_ALPHA } else { 0.0 };
                // A failed run dissolves the tubes (`live`): the lock fades
                // with them and is gone once they are.
                if let Some(i) = self.judge.active_hold(hand).filter(|_| sights && live > 0.0) {
                    let hold = &self.judge.holds()[i];
                    if hold.state == (HoldState::Active { hand, released: false }) {
                        let cursor = self.judge.hold_cursor(hold, frame);
                        let c = self.view.hands[h];
                        line(scene, barrel_tip(hp), a(cursor), SIGHT_LOCK_W, [c[0], c[1], c[2], 0.6 * live * self.hold_light(hold, frame)]);
                        let drift = ray_point_dist(v(hp.pos), v(hp.forward()), cursor) / self.judge.tube_hit_radius();
                        sight = held_sight_alpha(drift);
                    }
                }
                // The barrel runs hotter with the multiplier.
                let charge = show::heat_for(self.score.multiplier());
                if calm {
                    let look = GunLook { charge, sight, model: self.view.blaster, ..GunLook::default() };
                    scene.in_hand(h, hp, |s| blaster(s, hp, h, self.view.hands[h], look));
                    continue;
                }
                let flash = (1.0 - ((t - self.last_hit[h]) / 0.15) as f32).clamp(0.0, 1.0);
                let look = GunLook { flash, charge, sight, model: self.view.blaster, ..GunLook::default() };
                scene.in_hand(h, hp, |s| fired_blaster(s, head, hp, h, self.view.hands[h], t - self.last_shot[h], look));
            }
        }

        self.overdrive_scene(frame, beat, hands, scene);

        // One fine outer rim beyond the grade shock. No second flash.
        let age = (t - self.combo_swell) / SWELL_SECS;
        if let Some(pos) = self.combo_ring.filter(|_| !calm && (0.0..1.0).contains(&age) && live > 0.0) {
            let fade = 1.0 - age as f32;
            let r = self.judge.radius * (4.5 - 2.5 * fade * fade);
            let tone = shock_tone::level(age as f32);
            scene.push(MeshId::Shock, pos, [r, r, 1.0], self.face_head(pos), [0.34, 0.23, 0.06, tone * live]);
        }
        let swell = |t0: f64| if calm { 0.0 } else { (-((t - t0).max(0.0) / SWELL_SECS * 3.0) as f32).exp() };
        let shown = if calm { self.score.score } else { self.roll.shown(self.score.score, t) };
        let broke = (1.0 - ((t - self.combo_break) / SWELL_SECS) as f32).clamp(0.0, 1.0);
        let (base, k) = (self.hud_base(), self.hud_scale());
        hud(scene, &self.score, self.score.factor_at(frame), shown, base, k, pulse.backdrop, [swell(self.combo_swell), swell(self.mult_swell)], broke);
        let y = base[1] - 1.45 * HUD_K * k;
        let good = [0.3, 1.0, 0.55, 1.0];
        let bad = [1.0, 0.35, 0.3, 1.0];
        let badge = |scene: &mut Scene, x: f32, row: f32, word: &str, ok: bool| {
            let pos = [base[0] + x * k, y + row * 0.19 * k, base[2]];
            let px = 0.019 * k;
            hud_back::strip(scene, pos, [pulsefire_game::font::text_width(word) as f32 * px, 7.0 * px], k);
            text(scene, word, pos, QUAT_ID, px, if ok { good } else { bad });
        };
        if let Some((_, up)) = self.life_change.filter(|(at, _)| guide.is_none() && (0.0..0.55).contains(&(t - at))) {
            badge(scene, 0.97, 0.0, if up { "+" } else { "-" }, up);
        }
        if let Some(n) = self.notice.filter(|n| guide.is_none() && (0.0..0.85).contains(&(t - n.at))) {
            badge(scene, -1.56, 0.0, n.word, n.positive);
            if let Some(delta) = n.cost {
                use std::io::Write;
                let mut buf = [0; 32];
                let mut line = &mut buf[..];
                if self.score.one_life && !self.score.no_fail {
                    write!(line, "LIFE LOST").unwrap();
                } else {
                    write!(line, "{delta:.1} HP").unwrap();
                }
                let cost = std::str::from_utf8(&buf).unwrap().trim_end_matches('\0');
                badge(scene, -1.56, 1.0, cost, false);
                if n.reset {
                    badge(scene, -1.56, 2.0, "COMBO 0", false);
                }
            }
        }
        if let Some(g) = guide {
            g.draw(scene, base, k);
        }
        // The judge overlay's strip and press ticks use the same place.
        if let (Some(end), false) = (self.progress_end, self.overlay_shown()) {
            progress_line(scene, frame as f32 / end.max(1) as f32, base, k);
            let y = base[1] - (1.45 * HUD_K + PROGRESS_DROP) * k;
            hud_back::strip(scene, [base[0], y, base[2]], [3.6 * HUD_K * k, 0.018 * k], k);
        }
        let edge = hud_back::Edge::start(scene);
        if let Some((p, d)) = self.pace.as_ref().and_then(|p| Some((p, p.delta()?))) {
            pace_readout(scene, d, p.beaten(), self.rival, base, k);
        }
        if let (true, Some((ms, t0))) = (self.view.show_ms, self.last_err) {
            if t - t0 < ERR_SHOW_SECS {
                error_readout(scene, ms, base, k, (1.0 - (t - t0) / ERR_SHOW_SECS) as f32);
            }
        }
        edge.finish(scene, k);
    }

    /// The judge overlay is on and drawn: never with FADE, whose hidden
    /// targets its rings would give away.
    fn overlay_shown(&self) -> bool {
        self.view.overlay && self.modifier != Modifier::Fade
    }

    /// Centre of the score digits for this run's arena and target size
    /// ([`hud_base`]); the HUD-relative labels (REPLAY, LOOP, tutorial) use it too.
    pub fn hud_base(&self) -> [f32; 3] {
        hud_base(&self.judge.arena, self.judge.radius)
    }

    /// This run's HUD scale ([`hud_scale`]): every HUD length (including
    /// [`HUD_K`], [`HUD_SCORE_TOP`], [`HUD_BOTTOM`], [`HUD_DIST`] and the
    /// HUD-relative labels) is multiplied by it.
    pub fn hud_scale(&self) -> f32 {
        hud_scale(&self.judge.arena, self.judge.radius)
    }

    /// Miss ghosts, judgement marks and shock rings.
    /// `calm` (reduce motion) skips shock rings and crumbling debris.
    fn fx_scene(&self, t: f64, calm: bool, grades: &Grades, scene: &mut Scene) {
        let head = a(self.judge.arena.head);
        for f in &self.fx {
            // A Perfect's ring waits out its held breath.
            if t < f.t0 && matches!(f.kind, FxKind::Shock { .. }) {
                continue;
            }
            let age = (t - f.t0).max(0.0);
            let k = (age / fx_secs(f.kind)) as f32;
            if k >= 1.0 {
                continue;
            }
            let c = f.colour;
            match f.kind {
                FxKind::Ghost { .. } | FxKind::Shock { .. } | FxKind::Fold { .. } if calm => {}
                FxKind::Ghost { size } => {
                    debris::crumble(scene, f.pos, size, c, k);
                }
                FxKind::Shock { radius, .. } => {
                    let r = radius * (0.4 + 0.6 * (1.0 - (1.0 - k) * (1.0 - k)));
                    // Brightness in tone steps, size smooth (`shock_tone`).
                    scene.push(MeshId::Shock, f.pos, [r, r, 1.0], self.face_head(f.pos), [c[0], c[1], c[2], shock_tone::level(k)]);
                    // Flash inside the ring, gone well before it.
                    glow(scene, head, f.pos, radius, c, shock_tone::flash(k), false);
                }
                FxKind::Fold { size } => aftermath::fold_scene(scene, f.pos, self.face_head(f.pos), size, c, k),
                FxKind::Mark(_) | FxKind::Advice(..) | FxKind::Gain(_) => {} // Prepared together before the target loop.
            }
        }
        grades.draw(scene);
    }
}

impl Play {
    /// Sustain beams: a tube along each upcoming or active hold's path on
    /// the strike shell, an end node, and the cursor the ray must follow.
    /// `live` (1 to 0) shrinks and dims the tubes while a failed run dissolves.
    fn mark_shot(&mut self, frame: i64, hand: Hand) {
        if self.shot_marks.len() >= OVERLAY_SHOTS {
            self.shot_marks.remove(0);
        }
        self.shot_marks.push((frame, hand));
    }

    /// Judgement overlay (GAME_DESIGN §10 debug, SETTINGS > JUDGE OVERLAY).
    /// Hit volumes: a ring facing the head at each unresolved target's
    /// judged position (no shell wobble) with the radius the judge uses
    /// (`Judge::hit_radius`: pip scale and aim assist), plus a dim ring at
    /// the plain radius when assist widens it; the hold tube's judged radius
    /// around an active cursor, red while an excursion runs (`out_since`).
    /// Windows: a strip under the life bar where time runs right to left
    /// through a NOW line; Good/Great/Perfect bands around it, the notes as
    /// hand-coloured bars at their hit frames and the latest presses as
    /// taller ticks at theirs, so the gap between a shot and its note is the
    /// timing error at a glance. Drawing only.
    fn overlay_scene(&self, frame: i64, scene: &mut Scene) {
        let j = &self.judge;
        let head = j.arena.head;
        let ring = |scene: &mut Scene, p: [f32; 3], r: f32, c: [f32; 4]| {
            // Face the head in yaw and pitch: the judge tests a sphere, whose
            // outline is a circle from any angle (yaw only drew an ellipse
            // on high and low cells, understating the reach vertically).
            let face = math::quat_look([head.x - p[0], head.y - p[1], head.z - p[2]]);
            let face = math::quat_mul(face, math::quat_axis_angle([0.0, 1.0, 0.0], std::f32::consts::PI));
            // Ring mesh: outer radius 1, so the outer edge is the volume's edge.
            scene.push(MeshId::Ring, p, [r, r, 1.0], face, c);
        };
        for i in j.visible_range(frame) {
            if j.state(i) != TargetState::Pending {
                continue;
            }
            let tg = j.targets()[i];
            if tg.frame - frame > j.lead_frames(&tg) {
                continue;
            }
            let p = a(j.position(&tg, frame));
            let c = if tg.kind == NoteKind::Mine { MINE_COLOUR } else { OVERLAY_COLOUR };
            let hit = j.hit_radius(&tg);
            ring(scene, p, hit, [c[0], c[1], c[2], 0.8]);
            let plain = j.radius * tg.radius_scale;
            if hit > plain * 1.01 {
                ring(scene, p, plain, [c[0], c[1], c[2], 0.3]);
            }
        }
        for h in j.holds() {
            // Only while held: after a release the tube is no longer judged.
            if let HoldState::Active { released: false, .. } = h.state {
                let c = if h.out_since.is_some() { MINE_COLOUR } else { OVERLAY_COLOUR };
                ring(scene, a(j.hold_cursor(h, frame)), j.tube_hit_radius(), [c[0], c[1], c[2], 0.8]);
            }
        }

        // Timeline strip, world-aligned like the score HUD.
        // Lengths scale with the HUD (`hud_scale`), so the strip keeps its
        // angular size wherever the HUD sits.
        let (base, k) = (self.hud_base(), self.hud_scale());
        let w = 3.6 * HUD_K * k;
        let y = base[1] - (HUD_BOTTOM + OVERLAY_STRIP_DROP) * k;
        let z = base[2];
        let rate = self.rate as f32;
        let span = OVERLAY_PAST + OVERLAY_FUTURE;
        let now_x = base[0] - w / 2.0 + w * OVERLAY_PAST / span;
        let x_of = |f: i64| now_x + (f - frame) as f32 / rate * w / span;
        let half = |frames: i64| frames as f32 / rate * w / span;
        scene.push(MeshId::Cube, [base[0], y, z - 0.01 * k], [w, 0.2 * k, 0.01 * k], QUAT_ID, [0.1, 0.12, 0.2, 0.25]);
        let win = j.windows;
        for (frames, c) in [(win.good, [0.25, 0.3, 0.45, 0.5]), (win.great, [0.35, 0.65, 0.55, 0.6]), (win.perfect, [0.9, 0.85, 0.5, 0.8])] {
            scene.push(MeshId::Cube, [now_x, y, z], [2.0 * half(frames), 0.14 * k, 0.01 * k], QUAT_ID, c);
        }
        scene.push(MeshId::Cube, [now_x, y, z + 0.01 * k], [0.012 * k, 0.22 * k, 0.01 * k], QUAT_ID, [1.0, 1.0, 1.0, 1.0]);
        let past = (OVERLAY_PAST * rate) as i64;
        let future = (OVERLAY_FUTURE * rate) as i64;
        let ts = j.targets();
        let from = ts.partition_point(|t| t.frame < frame - past);
        let to = ts.partition_point(|t| t.frame <= frame + future);
        for (n, tg) in ts[from..to].iter().enumerate() {
            let (c, alpha) = match j.state(from + n) {
                TargetState::Pending => (kind_colour(tg.kind, &self.view.hands), 0.9),
                TargetState::Done(Judgement::Miss) => (MINE_COLOUR, 0.9),
                TargetState::Done(_) => (kind_colour(tg.kind, &self.view.hands), 0.3),
            };
            let c = if tg.kind == NoteKind::Mine { MINE_COLOUR } else { c };
            scene.push(MeshId::Cube, [x_of(tg.frame), y, z + 0.02 * k], [0.045 * k, 0.17 * k, 0.01 * k], QUAT_ID, [c[0], c[1], c[2], alpha]);
        }
        for &(f, hand) in &self.shot_marks {
            if f >= frame - past && f <= frame + future {
                let c = self.view.hands[hand as usize];
                scene.push(MeshId::Cube, [x_of(f), y, z + 0.03 * k], [0.018 * k, OVERLAY_TICK_H * k, 0.01 * k], QUAT_ID, [c[0], c[1], c[2], 1.0]);
            }
        }
    }

    // Keep both the path and the locked sight at their resting brightness.
    // The cursor still tracks the chart and drift still reveals the free sight.
    fn hold_light(&self, h: &pulsefire_core::judge::Hold, frame: i64) -> f32 {
        if self.view.reduce_motion { HOLD_REST } else { hold_beam_bright(h, frame, self.rate) }
    }

    fn word(&self, scene: &mut Scene, mut p: [f32; 3], word: &str) {
        let rot = self.face_head(p);
        let head = a(self.judge.arena.head);
        let delta = a(v(p) - v(head));
        let k = (dot3(delta, delta).sqrt() / 7.0).max(0.5);
        let up = math::quat_rotate(rot, [0.0, 0.65 * k, 0.0]);
        p = a(v(p) + v(up));
        let back = math::quat_rotate(rot, [0.0, 0.0, -0.02 * k]);
        scene.push(MeshId::Tile, a(v(p) + v(back)), [0.81 * k, 0.28 * k, 1.0], rot, [0.02, 0.02, 0.04, 0.3]);
        text(scene, word, p, rot, 0.03 * k, [1.0; 4]);
    }

    pub(crate) fn showed_hint(&self) -> bool {
        self.hinted.iter().any(Option::is_some)
    }

    pub(crate) fn hints(&mut self, frame: i64, seen: &mut u64, scene: &mut Scene) {
        if self.modifier == Modifier::Fade { return; }
        for i in self.judge.visible_range(frame) {
            let tg = &self.judge.targets()[i];
            if self.judge.state(i) != TargetState::Pending || frame >= tg.frame { continue; }
            if frame < tg.frame - self.judge.lead_frames(tg) { continue; }
            let slot = match tg.role {
                Role::HoldHead { .. } => 0,
                Role::TwinHalf { .. } => 1,
                _ if matches!(tg.form, Form::Armour { left: 1.. }) && tg.sub == 0 => 2,
                _ => continue,
            };
            if *seen & (1 << slot) == 0 {
                self.hinted[slot] = Some(i);
                *seen |= 1 << slot;
            }
            if self.hinted[slot] == Some(i) {
                self.word(scene, self.seen_at(tg, frame), ["HOLD", "BOTH", "WAIT"][slot]);
            }
        }
    }

    pub(crate) fn example(&self, stage: pulsefire_game::tutorial::Stage, hand: usize, u: f32, scene: &mut Scene) {
        use pulsefire_game::tutorial::Stage::*;
        let [x, y, z] = a(self.judge.arena.head);
        let ink = [0.74, 0.88, 1.0, 0.7];
        let point = |dx| [x + dx, y + 0.6, z - 5.0];
        let sweep = if self.view.reduce_motion { 0.5 } else { u };
        let lean = if stage == Dodge { sweep * 0.55 } else { 0.0 };
        let mut shot = |hand: usize, target: [f32; 3], fire: bool| {
            let pos = [x + lean + if hand == 0 { -0.32 } else { 0.32 }, y - 0.12, z - 1.35];
            let gun = HandPose { pos, rot: math::quat_look(a(v(target) - v(pos))), valid: true };
            blaster(scene, &gun, hand, self.view.hands[hand], GunLook::default());
            scene.push(MeshId::Gem, target, [0.14; 3], QUAT_ID, ink);
            if fire { line(scene, barrel_tip(&gun), target, 0.018, ink); }
        };
        match stage {
            Twins | Colours => {
                shot(0, point(-0.7), if stage == Twins { u >= 0.32 } else { u < 0.45 });
                shot(1, point(0.7), if stage == Twins { u >= 0.32 } else { u > 0.55 });
            }
            Holds => {
                shot(hand, point(1.6 * sweep - 0.8), true);
                line(scene, point(-0.8), point(0.8), 0.035, ink);
            }
            Bursts => {
                let i = (u * 3.0) as usize;
                shot(hand, point((i as f32 - 1.0) * 0.55), (u * 3.0).fract() > 0.25);
                for j in 0..3 {
                    if j != i { scene.push(MeshId::Gem, point((j as f32 - 1.0) * 0.55), [0.09; 3], QUAT_ID, ink); }
                }
            }
            Tough => shot(hand, point(0.0), (u * 2.0).fract() > 0.45),
            Mines => {
                shot(hand, point(0.55), true);
                text(scene, "X", point(-0.55), QUAT_ID, 0.07, ink);
            }
            Dodge => {
                shot(hand, point(0.9), u > 0.75);
                scene.push(MeshId::Cube, [x - 0.4, y, z - 3.0], [0.85, 1.5, 0.06], QUAT_ID, [0.22, 0.28, 0.35, 0.45]);
                text(scene, "LEAN", point(0.6), QUAT_ID, 0.045, ink);
            }
            Overdrive => {
                shot(hand, point(0.5), u > 0.5);
                text(scene, "A / X", point(-0.5), QUAT_ID, 0.045, ink);
            }
            Slug => {
                let p = point(sweep - 0.5);
                shot(hand, p, u >= 0.45);
            }
            Pulse | Mix => shot(hand, point(0.0), u >= 0.45),
        }
    }

    fn hold_scene(&self, frame: i64, t: f64, beat: Option<f64>, live: f32, grades: &mut Grades, scene: &mut Scene) {
        const STEPS: usize = 12;
        let approach = self.judge.approach_frames();
        let head = a(self.judge.arena.head);
        for h in self.judge.holds() {
            let (from_u, bright, colour) = match h.state {
                HoldState::Waiting if frame >= h.start - approach => {
                    let near = 1.0 - ((h.start - frame) as f32 / approach.max(1) as f32).clamp(0.0, 1.0);
                    (0.0, 0.15 + 0.35 * near * near, scale3(kind_colour(self.judge.targets()[h.target].kind, &self.view.hands), self.view.brightness))
                }
                HoldState::Active { hand, .. } => {
                    let u = (frame - h.start) as f32 / (h.end - h.start).max(1) as f32;
                    (u.clamp(0.0, 1.0), self.hold_light(h, frame), scale3(self.view.hands[hand as usize], self.view.brightness))
                }
                _ => continue,
            };
            let bright = bright * live;
            // The solid strip stops at the cursor. The untraced joints
            // retain their gaps and the arrow points down the next leg.
            let at = |u| a(self.judge.hold_point(h, u));
            let ink = [0.95, 0.98, 1.0, live];
            if h.path.len() == 1 {
                // With no path to trace, show time beside the aim point.
                let bar = |u: f32| {
                    let [x, y, z] = at(0.0);
                    [x + 0.46, y + (u - 0.5) * 0.64, z]
                };
                line(scene, bar(0.0), bar(1.0), 0.045 * live, [0.4, 0.45, 0.5, bright]);
                if from_u > 0.0 { line(scene, bar(0.0), bar(from_u), 0.085 * live, ink); }
            }
            let mut prev = at(0.0);
            for k in 1..=STEPS {
                let p = at(from_u.min(k as f32 / STEPS as f32));
                if p != prev {
                    line(scene, prev, p, 0.09 * live, ink);
                }
                prev = p;
                if k as f32 >= from_u * STEPS as f32 { break; }
            }
            // Keep the chevron in front of the thickest joint.
            let tip = at(from_u + 0.32 * (1.0 - from_u));
            let base = at(from_u + 0.22 * (1.0 - from_u));
            let dx = tip[0] - base[0];
            let dy = tip[1] - base[1];
            let len = dx.hypot(dy);
            if len > 0.06 {
                let tip = a(v(head) + (v(tip) - v(head)) * 0.96);
                for sign in [-1.0, 1.0] {
                    let wing = [tip[0] - (dx + sign * dy) * 0.19 / len,
                                tip[1] - (dy - sign * dx) * 0.19 / len, tip[2]];
                    line(scene, wing, tip, 0.045 * live, ink);
                }
            }
            for k in 1..=STEPS {
                let along = |k: f32| from_u + (1.0 - from_u) * k / STEPS as f32;
                let u = along(k as f32);
                let p = a(self.judge.hold_point(h, u));
                line(scene, prev, p, 0.05 * live, [colour[0], colour[1], colour[2], bright]);
                // A body in joints, thinner and darker towards the tail.
                let w = self.judge.radius * (0.62 - 0.3 * u) * live;
                let mid = [0, 1, 2].map(|i| (prev[i] + p[i]) / 2.0);
                let shade = crate::hold_tone::shade(k, STEPS);
                // Waiting, the body breathes on the beat; held, it keeps still.
                let across = w * slither::swell(beat.filter(|_| matches!(h.state, HoldState::Waiting)), along(k as f32 - 0.5));
                scene.sightlines.trail(mid, across * 0.7);
                scene.push(MeshId::Cube, mid, [across, across, w * 0.6], joint_rot(prev, p, head, mid), [colour[0] * shade, colour[1] * shade, colour[2] * shade, bright]);
                prev = p;
            }
            let end = a(self.judge.hold_point(h, 1.0));
            let s = self.judge.radius * 0.35 * live;
            scene.push(MeshId::Cube, end, [s * 2.1, s * 2.1, s * 0.35], self.face_head(end), ink);
            scene.push(MeshId::Gem, end, [s; 3], QUAT_ID, [colour[0], colour[1], colour[2], bright]);
            if let HoldState::Active { .. } = h.state {
                let c = a(self.judge.hold_cursor(h, frame));
                let wob = 1.0 + 0.08 * ((t * 18.0).sin() as f32);
                let s = self.judge.tube_radius() * 0.8 * wob * live;
                grades.protect(c, s);
                scene.sightlines.protect(c, s);
                let spin = math::quat_axis_angle([0.0, 1.0, 0.0], t as f32 * 4.0);
                scene.push(MeshId::Gem, c, [s; 3], spin, [colour[0], colour[1], colour[2], live]);
                glow(scene, a(self.judge.arena.head), c, s * 2.2, colour, HALO_LEVEL * bright, false);
            }
            if let (HoldState::Waiting, Some(Demo::HoldPath)) = (h.state, self.view.demo) {
                // Ghost bead with a short trail, on the hold's own clock: it
                // runs the path once per hold length and sits on the head
                // exactly when the hold starts.
                let dur = (h.end - h.start).max(1);
                let u = (frame - h.start).rem_euclid(dur) as f32 / dur as f32;
                for k in 0..3 {
                    let uu = u - 0.07 * k as f32;
                    if uu < 0.0 {
                        break;
                    }
                    let p = a(self.judge.hold_point(h, uu));
                    let s = self.judge.tube_radius() * 0.5 * (1.0 - 0.25 * k as f32);
                    let e = (0.35 + bright) * (1.0 - 0.3 * k as f32);
                    scene.push(MeshId::Gem, p, [s; 3], QUAT_ID, [0.5 + 0.5 * colour[0], 0.5 + 0.5 * colour[1], 0.5 + 0.5 * colour[2], e.min(1.0)]);
                }
            }
        }
    }
}

/// Arena and blasters without a song in play (menus, results). `beat` drives
/// the pulse from whatever music is playing (None = slow idle breathing).
/// `reduce_motion` freezes the pulse and grid scroll.
/// With the music's [`PulseTrack`] the arena flashes on its accents and
/// kicks as in play. The land passes slowly and by the clock, not the music:
/// people read here, and a new preview must not jolt it. `sights` draws the blasters' free laser sights: only
/// where no menu panel is up and the player must aim (tutorial step 1's
/// SHOOT target); menus leave it off.
pub fn ambient_scene(scene: &mut Scene, t: f64, beat: Option<(f64, Option<&PulseTrack>)>, hands: &[HandPose; 2], view: &View, sights: bool) {
    menu_scene(scene, [0.0; 3], t, beat, hands, view, sights, [None; 2]);
}

/// [`ambient_scene`] with guns that have been fired: `shots` holds each
/// hand's latest, `head` is where its muzzle flash is seen from.
#[allow(clippy::too_many_arguments)]
pub fn menu_scene(scene: &mut Scene, head: [f32; 3], t: f64, beat: Option<(f64, Option<&PulseTrack>)>, hands: &[HandPose; 2], view: &View, sights: bool, shots: [Option<f64>; 2]) {
    let reduce_motion = view.reduce_motion;
    let b = if reduce_motion { 0.0 } else { beat.map_or(t * 0.5, |(b, _)| b) };
    let pulse = match beat {
        _ if reduce_motion => ArenaPulse::default(),
        Some((b, Some(track))) => track.at(b),
        Some((b, None)) => ArenaPulse::every_beat(b),
        None => ArenaPulse::every_beat(b).scaled(0.35),
    };
    let track = match beat {
        Some((_, Some(track))) if !reduce_motion => Some(&track.show),
        _ => None,
    };
    let ride = if reduce_motion { 0.0 } else { t * f64::from(knobs::get(Knob::MenuRide)) };
    arena(scene, view, b, Ride::Menu(ride), pulse, 0.0, 0.0, track, MENU_HEAT);
    // Menus: no free sights. The menu's pointer laser (one hand at a time) is
    // the only ray, so the idle hand shows no second laser and the pointing
    // hand no 6 m sight through the panel.
    let sight = if sights { SIGHT_ALPHA } else { 0.0 };
    for (h, hp) in hands.iter().enumerate() {
        if hp.valid {
            let look = GunLook { sight, model: view.blaster, ..GunLook::default() };
            scene.in_hand(h, hp, |s| match shots[h].filter(|_| !reduce_motion) {
                Some(t0) => fired_blaster(s, head, hp, h, view.hands[h], t - t0, look),
                None => blaster(s, hp, h, view.hands[h], look),
            });
        }
    }
}

/// How far ATOM's rings lean from lying flat.
const ATOM_TILT: f32 = 0.36;
/// How far HALO's ring leans, rolling round like a spun coin.
const HALO_TILT: f32 = 0.3;

/// A ring of shell radius 1.45 lying `tilt` from flat, leaning towards `yaw`.
/// Shells never turn a ring's face to the player, who could take it for the
/// timing ring.
fn lying_ring(scene: &mut Scene, p: [f32; 3], size: f32, yaw: f32, tilt: f32, c: [f32; 4]) {
    let turn = math::quat_axis_angle([0.0, 1.0, 0.0], yaw);
    let lie = math::quat_axis_angle([1.0, 0.0, 0.0], std::f32::consts::FRAC_PI_2 - tilt);
    scene.push(MeshId::Ring, p, [size * 1.45; 3], math::quat_mul(turn, lie), c);
}

/// Points on the CROWN shell.
const CROWN_POINTS: usize = 5;

/// An enemy wearing shell style `shell` (`profile::SHELLS`).
pub fn shell_scene(scene: &mut Scene, shell: u8, species: Species, st: &Stance, to_hit: f32) {
    enemies::draw_timed(scene, species, st, Some(to_hit));
    let (p, size, id) = (st.pos, st.size, st.id as f32);
    let t = st.beat.map_or(0.0, |b| (b / 64.0).rem_euclid(1.0) as f32 * 64.0);
    let c = [st.body[0], st.body[1], st.body[2], st.glow * 0.8];
    // What stands over its head tilts with it.
    let over = |at: [f32; 3]| {
        let o = math::quat_rotate(st.face, at);
        [p[0] + o[0], p[1] + o[1], p[2] + o[2]]
    };
    match shell {
        // HALO: a thin ring lying around it, its lean going round.
        1 => lying_ring(scene, p, size, t * std::f32::consts::PI * 0.25 + id * 0.7, HALO_TILT, c),
        // PRISM: four small cubes circling over its head.
        2 => {
            for k in 0..4 {
                let (sin, cos) = (t * std::f32::consts::PI * 0.25 + k as f32 * std::f32::consts::FRAC_PI_2).sin_cos();
                scene.push(MeshId::Cube, over([0.62 * size * cos, 1.2 * size, 0.62 * size * sin]), [size * 0.24; 3], st.face, c);
            }
        }
        // DIAMOND: a tall crystal turning over its head.
        3 => {
            let turn = math::quat_axis_angle([0.0, 1.0, 0.0], t * std::f32::consts::PI * 0.25 + id);
            scene.push(MeshId::Spike, over([0.0, size * 1.45, 0.0]), [size * 0.32, size * 0.5, size * 0.32], math::quat_mul(st.face, turn), c);
        }
        // ORBIT: two moons on one tilted path, always across from each other.
        4 => {
            let (sin, cos) = (t * std::f32::consts::PI * 0.25 + id).sin_cos();
            for (k, s) in [(1.0, 0.3), (-1.0, 0.2)] {
                let at = math::quat_rotate(st.face, [1.45 * size * cos * k, 0.75 * size * cos * k, 1.45 * size * sin * k]);
                scene.push(MeshId::Cube, [p[0] + at[0], p[1] + at[1], p[2] + at[2]], [size * s; 3], st.face, c);
            }
        }
        // TOTEM: three blocks stacked over its head, each turning against
        // the one below.
        5 => {
            for (k, (y, s)) in [(1.2, 0.42), (1.53, 0.3), (1.77, 0.2)].into_iter().enumerate() {
                let way = if k % 2 == 0 { 1.0 } else { -1.0 };
                let turn = math::quat_axis_angle([0.0, 1.0, 0.0], way * t * std::f32::consts::PI * 0.25 + id);
                scene.push(MeshId::Cube, over([0.0, size * y, 0.0]), [size * s; 3], math::quat_mul(st.face, turn), c);
            }
        }
        // ATOM: two thin rings crossing, like tilted orbits.
        6 => {
            for (k, way) in [1.0f32, -1.0].into_iter().enumerate() {
                let yaw = way * t * std::f32::consts::PI * 0.25 + id + k as f32 * std::f32::consts::FRAC_PI_2;
                lying_ring(scene, p, size, yaw, ATOM_TILT, c);
            }
        }
        // CROWN: five short spikes standing in a ring over its head, the
        // ring turning slowly.
        7 => {
            let spin = t * std::f32::consts::PI * 0.125 + id;
            for k in 0..CROWN_POINTS {
                let (sin, cos) = (spin + k as f32 * std::f32::consts::TAU / CROWN_POINTS as f32).sin_cos();
                scene.push(MeshId::Spike, over([0.5 * size * cos, 1.3 * size, 0.5 * size * sin]), [size * 0.13, size * 0.3, size * 0.13], st.face, c);
            }
        }
        _ => {}
    }
}

/// The chain between the two halves of a Twin: links that light up in turn.
fn tether(scene: &mut Scene, p: [f32; 3], q: [f32; 3], size: f32, beat: f64, level: f32) {
    let rot = math::quat_look([q[0] - p[0], q[1] - p[1], q[2] - p[2]]);
    let lit = (beat * 2.0).rem_euclid(1.0) as f32;
    for k in 0..debris::LINKS {
        let u = (k as f32 + 0.5) / debris::LINKS as f32;
        // Outwards from the middle to both at once.
        let wave = (1.0 - 5.0 * ((2.0 * u - 1.0).abs() - lit).abs()).max(0.0);
        let (at, w, long) = debris::link(p, q, size, k);
        let c = scale3(ANY_COLOUR, 0.75 + 0.25 * wave);
        scene.push(MeshId::Cube, at, [w, w, long], rot, [c[0], c[1], c[2], (level + 0.5 * wave).min(1.0)]);
    }
}

/// What a tracer shows besides its colour.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shine {
    /// 0..=1: a graded hit whitens the line and doubles its halo.
    pub reward: f32,
    /// 0..=1 (`show::heat_for`): the multiplier widens it.
    pub heat: f32,
}

/// A shot's tracer from the hand at `from`, `age` 0 (fired) to 1 (gone).
pub fn tracer_scene(scene: &mut Scene, head: [f32; 3], from: [f32; 3], to: [f32; 3], age: f32, c: [f32; 3], Shine { reward, heat }: Shine) {
    let c = c.map(|v| v + (1.0 - v) * 0.7 * reward);
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let w = knobs::get(Knob::TracerCore) * (1.0 + TRACER_STREAK_W * heat) * (1.0 - age).max(0.1);
    // In tone steps: dim at the hand, full at the target (`tracer_tone`).
    let rot = math::quat_look(d);
    for k in 0..crate::tracer_tone::BLOCKS {
        let (at, l) = crate::tracer_tone::block(from, to, k);
        let s = crate::tracer_tone::shade(k, age);
        scene.push(MeshId::Cube, at, [w, w, l], rot, [c[0] * s, c[1] * s, c[2] * s, 1.0]);
    }
    // From the muzzle, not the hand behind it.
    let k = (TRACER_MUZZLE_M / len.max(TRACER_MUZZLE_M)).min(1.0);
    let muzzle = [from[0] + d[0] * k, from[1] + d[1] * k, from[2] + d[2] * k];
    beam(scene, head, muzzle, to, TRACER_HALO_M, c, TRACER_HALO * (1.0 + reward) * (1.0 - age).clamp(0.0, 1.0));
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

/// Along `from` to `to`, or facing the head where a still hold has no length.
fn joint_rot(from: [f32; 3], to: [f32; 3], head: [f32; 3], at: [f32; 3]) -> Quat {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    math::quat_look(if dot3(d, d) > 1e-6 { d } else { [0, 1, 2].map(|i| at[i] - head[i]) })
}

/// How long an arena flash takes to fade, in beats (e^-7 per beat: a
/// quarter beat later it is at 17%).
const PULSE_DECAY_PER_BEAT: f64 = 7.0;

/// Arena flash levels 0..=1 at one moment: `backdrop` (beat lines, rim and beat
/// sun) and `kick` (the biome's lights).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ArenaPulse {
    pub backdrop: f32,
    pub kick: f32,
}

impl ArenaPulse {
    /// Both flash on every beat (no song schedule: calibration, idle menus).
    pub fn every_beat(beat: f64) -> ArenaPulse {
        let k = (-beat.rem_euclid(1.0) * PULSE_DECAY_PER_BEAT).exp() as f32;
        ArenaPulse { backdrop: k, kick: k }
    }

    fn scaled(self, k: f32) -> ArenaPulse {
        ArenaPulse { backdrop: self.backdrop * k, kick: self.kick * k }
    }
}

/// Musical lighting cues in beats from the song start (GAME_DESIGN §8/§9).
/// Built once per prepared song on the song bank's worker. Hit lighting is
/// local to a play and never changes this shared schedule.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PulseTrack {
    /// Distinct beats holding a salience-3 event, ascending.
    accents: Vec<f64>,
    /// Distinct beats holding a kick, ascending.
    kicks: Vec<f64>,
    /// The song's sections, for the light show.
    pub show: ShowTrack,
}

/// Flashes of the arena in any one second: more than three can set off a
/// seizure in some people (WCAG 2.3.1), and the land's lamps are a large
/// part of the view.
pub const FLASHES_A_SECOND: usize = 3;

/// The kicks that light the land: those that would be a fourth flash within
/// a second are only heard. Kicks on the beat go first. One on an accent
/// adds no flash of its own.
fn unhurried(kicks: Vec<f64>, accents: &[f64], tempo: &pulsefire_core::TempoMap) -> Vec<f64> {
    let secs = |beat: f64| tempo.tick_to_seconds((beat * f64::from(pulsefire_core::tempo::PPQ)).round() as u64);
    let mut lit: Vec<f64> = accents.iter().map(|&b| secs(b)).collect();
    let mut keep = vec![false; kicks.len()];
    for on_beat in [true, false] {
        for (k, &beat) in kicks.iter().enumerate().filter(|(_, b)| (b.fract() == 0.0) == on_beat) {
            let t = secs(beat);
            let at = lit.partition_point(|&l| l < t);
            if lit.get(at) == Some(&t) {
                keep[k] = true;
                continue;
            }
            // With it in place, does any run of one too many fit in a second?
            lit.insert(at, t);
            let first = at.saturating_sub(FLASHES_A_SECOND);
            keep[k] = !lit[first..].windows(FLASHES_A_SECOND + 1).take(at - first + 1).any(|w| w[FLASHES_A_SECOND] - w[0] < 1.0);
            if !keep[k] {
                lit.remove(at);
            }
        }
    }
    kicks.into_iter().zip(keep).filter_map(|(b, k)| k.then_some(b)).collect()
}

impl PulseTrack {
    pub fn from_song(song: &pulsefire_audio::song::Song) -> PulseTrack {
        use pulsefire_audio::song::{SeqEvent, Song};
        fn beats(song: &Song, keep: impl Fn(&SeqEvent) -> bool) -> Vec<f64> {
            let (ppq, end) = (f64::from(pulsefire_core::tempo::PPQ), song.end_tick());
            let mut v: Vec<f64> = song.events.iter().filter(|e| e.tick <= end && keep(e)).map(|e| e.tick as f64 / ppq).collect();
            v.sort_by(f64::total_cmp);
            v.dedup();
            v
        }
        let accents = beats(song, |e| e.salience >= 3);
        let kicks = beats(song, |e| e.instr == pulsefire_audio::synth::Instr::Kick && e.vel > 0.0);
        PulseTrack {
            kicks: unhurried(kicks, &accents, &song.tempo),
            accents,
            show: ShowTrack::from_song(song),
        }
    }

    /// Flash levels at `beat`: each decays from 1 at its latest event.
    pub fn at(&self, beat: f64) -> ArenaPulse {
        let since = |v: &[f64]| {
            let i = v.partition_point(|&b| b <= beat);
            if i == 0 {
                0.0
            } else {
                (-(beat - v[i - 1]) * PULSE_DECAY_PER_BEAT).exp() as f32
            }
        };
        ArenaPulse { backdrop: since(&self.accents), kick: since(&self.kicks) }
    }

    pub fn accents(&self) -> &[f64] {
        &self.accents
    }

    pub fn kicks(&self) -> &[f64] {
        &self.kicks
    }
}

/// Light beams in menus, where no multiplier lights them: the first two pairs.
const MENU_HEAT: f32 = 1.0 / 3.0;

/// The multiplier as light (`show::heat_for`), easing to each new tier.
#[derive(Clone, Copy, Debug, Default)]
struct Heat {
    from: f32,
    to: f32,
    t0: f64,
    rate: f64,
}

/// Per second: the light rises with a tier and drops at once with a break.
const HEAT_UP: f64 = 5.0;
const HEAT_DOWN: f64 = 25.0;

impl Heat {
    fn at(&self, t: f64) -> f32 {
        self.to + (self.from - self.to) * (-(t - self.t0).max(0.0) * self.rate).exp() as f32
    }

    fn set(&mut self, to: f32, t: f64) {
        if to != self.to {
            let from = self.at(t);
            *self = Heat { from, to, t0: t, rate: if to < from { HEAT_DOWN } else { HEAT_UP } };
        }
    }
}

/// How far the land has come, in beats of 3 m.
#[derive(Clone, Copy)]
enum Ride {
    /// At the menus' own slow pace.
    Menu(f64),
    /// With the song, evenly within each beat
    /// ([`pulsefire_core::TempoMap::even_beat_at_seconds`]): a land that swung with a
    /// shuffle would surge twice a beat, the motion most likely to sicken.
    Song(f64),
}

/// `heat` 0..=1 lights the show's beams (the multiplier in play). Without a
/// `track` the light is steady and the land the plain one. `beat` times the
/// lights, `ride` everything that moves with the land.
#[allow(clippy::too_many_arguments)]
fn arena(scene: &mut Scene, view: &View, beat: f64, ride: Ride, music: ArenaPulse, hit: f32, fade: f32, track: Option<&ShowTrack>, heat: f32) {
    let show = &track.map_or_else(Show::default, |t| t.at(beat));
    // Menus show the plain land: its pieces lie at no beat of the preview.
    let drops = track.filter(|_| matches!(ride, Ride::Song(_)));
    // In a song the land may lag the music (RIDE SPEED, and the LAB's knob):
    // comfort first.
    let (ride, pace) = match ride {
        Ride::Menu(way) => (way, 1.0),
        Ride::Song(way) => {
            let pace = f64::from(view.land_pace());
            (way * pace, pace)
        }
    };
    // Each light takes the brighter cue. Never add a hit to a downbeat.
    let kick = music.kick.max(0.5 * hit);
    let pulse = music.backdrop.max(hit);
    let tint = |rgb: [f32; 3]| {
        let grey = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        rgb.map(|v| v * (1.0 - fade) + grey * fade)
    };
    let base = view.arena;
    let c = tint(base);
    crate::platform::draw(scene, c, show.level, pulse);
    let sun = tint(view.sun);
    show::sun(scene, sun, (knobs::get(Knob::SunRest) * show.level + knobs::get(Knob::SunFlash) * pulse) * view.sky);
    // The song's biome, passing below; its lights flash with the kick.
    let light = show.level * (0.5 + 0.5 * view.sky);
    let lines = if view.grid { 1.0 } else { 0.0 };
    for l in terrain::laid(view.theme, ride) {
        let inst = Instance {
            pos: [0.0, 0.0, l.z, kick],
            scale: [c[0], c[1], c[2], light],
            rot: [sun[0], sun[1], sun[2], pulse],
            // A glint passes every voxel of water in eight beats.
            color: [(beat / 8.0).rem_euclid(1.0) as f32, view.sky * show.level, lines, 0.0],
        };
        let piece = if drops.is_some_and(|t| t.in_drop(l.beat / pace)) { l.for_drop() } else { l.piece };
        scene.ground.push(Ground { piece, behind: l.behind, inst });
    }
    terrain::movers(view.theme, ride, |m| {
        let inst = Instance {
            pos: [m.pos[0], m.pos[1], m.pos[2], kick],
            scale: [c[0], c[1], c[2], light],
            rot: [sun[0], sun[1], sun[2], pulse],
            color: [0.0, view.sky * show.level, 0.0, m.roll],
        };
        scene.ground.push(Ground { piece: m.piece, behind: true, inst });
    });
    scenery::sky(scene, c, sun, pulse, view.sky * show.level, scenery::weather(view.theme, ride));
    show::draw(scene, show, beat, heat, music.backdrop, sun, view.sky);
    debris::air(scene, view.theme, ride, &debris::Air { base: c, accent: sun, pulse: music.backdrop, level: show.level * (0.5 + 0.5 * view.sky), amount: view.sky });
    debris::fountains(scene, show, sun, view.sky);
}

/// A menu quad. Glyphs and panels are a few millimetres thick, so only the
/// front is drawn, where the cube's front face would be. Deeper ones are
/// blocks (stone rim, buttons, large text) with all their sides.
pub(crate) fn flat(scene: &mut Scene, q: &pulsefire_game::Quad) {
    if q.size[2] >= pulsefire_game::ui::SOLID_DEPTH {
        scene.push(MeshId::Cube, q.pos, q.size, q.rot, q.colour);
        return;
    }
    let o = math::quat_rotate(q.rot, [0.0, 0.0, 0.5 * q.size[2]]);
    scene.push(MeshId::Tile, [q.pos[0] + o[0], q.pos[1] + o[1], q.pos[2] + o[2]], [q.size[0], q.size[1], 1.0], q.rot, q.colour);
}

/// Centred line of 5x7 bitmap text (`pulsefire_game::font`) built from tiles,
/// oriented by `rot` (+x along the text), `px` metres per font pixel.
pub(crate) fn text(scene: &mut Scene, word: &str, centre: [f32; 3], rot: Quat, px: f32, colour: [f32; 4]) {
    let w = pulsefire_game::font::text_width(word) as f32;
    pulsefire_game::font::for_each_run(word, |x, y, len| {
        let local = [(x as f32 + len as f32 * 0.5 - w * 0.5) * px, (3.5 - y as f32 - 0.5) * px, 0.0];
        let o = math::quat_rotate(rot, local);
        let p = [centre[0] + o[0], centre[1] + o[1], centre[2] + o[2]];
        scene.push(MeshId::Tile, p, [len as f32 * px, px, 1.0], rot, colour);
    });
}

const HOLD_REST: f32 = 0.7;

/// Brightness of a held hold's beam (GAME_DESIGN §8): 0.7 at rest, flashing
/// to 1.0 on the head and each judged tick and fading over about 80 ms.
fn hold_beam_bright(h: &pulsefire_core::judge::Hold, frame: i64, rate: u32) -> f32 {
    let mut last = h.ticks[..h.next_tick.min(h.ticks.len())].last().copied().unwrap_or(h.start);
    // The drawn frame is the predicted display time, a few frames ahead of
    // where the judge has settled: a tick is judged only after the display
    // passed it, so timing the flash from the judgement peaked it ~30 ms
    // into its decay (about 0.84, not 1.0). Flash the next tick when the
    // display reaches it while the aim is on the cursor (it is about to be
    // held); a drift out of the tube shows the break instead.
    if let Some(&next) = h.ticks.get(h.next_tick) {
        let held = matches!(h.state, HoldState::Active { released: false, .. }) && h.out_since.is_none();
        if held && next <= frame {
            last = next;
        }
    }
    let age = ((frame - last).max(0) as f32) / rate as f32;
    HOLD_REST + 0.3 * (-age * 25.0).exp()
}

/// Width of the sight drawn locked onto a held hold's cursor (metres).
const SIGHT_LOCK_W: f32 = 0.0045;

/// Opacity of the free laser sight.
const SIGHT_ALPHA: f32 = 0.35;

/// Free sight opacity while its hand holds a hold, from the aim's distance
/// to the cursor in judged tube radii: hidden within 0.4 (the locked line
/// already shows the aim), full from 0.9 on, so a drift toward a break
/// shows the real aim again.
fn held_sight_alpha(drift: f32) -> f32 {
    let k = ((drift - 0.4) / 0.5).clamp(0.0, 1.0);
    SIGHT_ALPHA * k * k * (3.0 - 2.0 * k)
}

/// Distance from `p` to the ray from `o` along `d` (behind the origin: to `o`).
fn ray_point_dist(o: Vec3, d: Vec3, p: Vec3) -> f32 {
    let d = d.norm();
    let w = p - o;
    (w - d * w.dot(d).max(0.0)).len()
}

/// Where the laser sight leaves the blaster.
fn barrel_tip(hp: &HandPose) -> [f32; 3] {
    let o = math::quat_rotate(hp.rot, [0.0, 0.0, -0.13]);
    [hp.pos[0] + o[0], hp.pos[1] + o[1], hp.pos[2] + o[2]]
}

/// Voxel edge, metres: the barrel's front face is [`barrel_tip`].
pub const GUN_VOXEL: f32 = 0.0155;

/// Cubes in one drawn gun.
#[cfg(test)]
pub fn gun_voxels() -> usize {
    let mut sc = Scene::default();
    blaster(&mut sc, &HandPose { pos: [0.0; 3], rot: QUAT_ID, valid: true }, 0, LEFT_COLOUR, GunLook::default());
    sc.len()
}

/// How a gun looks this frame, each 0..=1 (`kick` springs a little below).
#[derive(Clone, Copy, Debug, Default)]
struct GunLook {
    /// 1 at a hit, fading: lights the barrel.
    flash: f32,
    /// 1 at a shot: recoil.
    kick: f32,
    /// Multiplier heat: the barrel's resting glow.
    charge: f32,
    /// The laser sight's opacity (0 draws none).
    sight: f32,
    /// Which one (`blaster::MODELS`).
    model: u8,
}

/// The gun's drawn pose `kick` into its recoil.
fn recoiled(hp: &HandPose, kick: f32) -> HandPose {
    let back = math::quat_rotate(hp.rot, [0.0, 0.0, RECOIL_PUSH_M * kick]);
    HandPose { pos: [hp.pos[0] + back[0], hp.pos[1] + back[1], hp.pos[2] + back[2]], ..hp.tilted(knobs::get(Knob::RecoilTip) * kick) }
}

/// Two crossed arms at the muzzle of the recoiled `gun`.
fn muzzle_star(scene: &mut Scene, gun: &HandPose, c: [f32; 3]) {
    for roll in [0.785, -0.785] {
        let rot = math::quat_mul(gun.rot, math::quat_axis_angle([0.0, 0.0, 1.0], roll));
        scene.push(MeshId::Cube, barrel_tip(gun), [STAR_M, 0.006, 0.006], rot, [0.5 + 0.5 * c[0], 0.5 + 0.5 * c[1], 0.5 + 0.5 * c[2], 1.0]);
    }
}

/// The gun `since` seconds after a shot: recoil, and a muzzle flash whether
/// or not it hit.
fn fired_blaster(scene: &mut Scene, head: [f32; 3], hp: &HandPose, hand: usize, c: [f32; 3], since: f64, look: GunLook) {
    let kick = spring_release(since as f32);
    blaster(scene, hp, hand, c, GunLook { kick, ..look });
    if since >= 0.0 {
        let gun = recoiled(hp, kick);
        let muzzle = (1.0 - since / MUZZLE_SECS).clamp(0.0, 1.0) as f32;
        glow(scene, head, barrel_tip(&gun), MUZZLE_M * (1.0 + MUZZLE_STREAK * look.charge), c, 0.8 * muzzle * muzzle, false);
        if since < STAR_SECS {
            muzzle_star(scene, &gun, c);
        }
    }
}

/// Glow of the gun's sight voxels at rest; a hit lights them to 1.
const SIGHT_REST: f32 = 0.35;

/// Glow of the sight voxel at `row`, `col` while a hit's `flash` (1 on the
/// hit, 0 once over) runs out. It steps down in the flat shares of
/// `torn_tone` (docs/LOOK.md) instead of fading smoothly: neighbouring
/// voxels a dither apart, so the strip shows a checker of two tones for half
/// of every step. A pure function of the flash, so both eyes match.
fn sight_glow(row: usize, col: usize, flash: f32) -> f32 {
    SIGHT_REST + (1.0 - SIGHT_REST) * torn_tone::glow(row + col, 1.0 - flash)
}

/// Draws the gun recoiled, its sight along the true aim `hp`.
fn blaster(scene: &mut Scene, hp: &HandPose, hand: usize, c: [f32; 3], look: GunLook) {
    let GunLook { flash, kick, charge, sight, model } = look;
    let recoil = RECOIL_M * kick;
    let gun = recoiled(hp, kick);
    let place = |p: &HandPose, local: [f32; 3]| {
        let o = math::quat_rotate(p.rot, local);
        [p.pos[0] + o[0], p.pos[1] + o[1], p.pos[2] + o[2]]
    };
    let m = blaster::model(model);
    let outer = if hand == 0 { -1 } else { 1 };
    for k in 0..blaster::ROWS * blaster::COLS {
        let (row, col) = (k / blaster::COLS, k % blaster::COLS);
        let y = (GUN_AXIS as f32 - row as f32) * GUN_VOXEL;
        for x in [-1, 1, 0] {
            let cell = if x == 0 { m.middle[row][col] } else { m.sides[row][col] };
            let mut z = -0.13 + (col as f32 + 0.5) * GUN_VOXEL;
            // Three tones of one metal, fixed per voxel.
            let metal = |base: [f32; 3]| (scale3(base, 0.75 + 0.25 * (hash01((row * 60 + col * 3) as u32 + (x + 1) as u32) * 3.0).floor()), 0.05);
            let (c, e) = match cell {
                b'c' => {
                    z += recoil;
                    // A hit lights the whole barrel; the light runs out at the muzzle.
                    let lit = flash * GUN_BARREL as f32 > col as f32;
                    (c, if lit { 1.0 } else { 0.45 + 0.15 * (col % 2) as f32 + 0.25 * charge })
                }
                b's' => (c, sight_glow(row, col, flash)),
                // A fixed outer post, visible from behind even in MONO.
                b'm' if x == outer => (c, 1.0),
                b'd' => metal(m.dark),
                b'w' => metal(m.light),
                b't' => metal(m.trim),
                _ => continue,
            };
            if x != 0 || !m.hidden(row, col) {
                scene.push(MeshId::Cube, place(&gun, [x as f32 * GUN_VOXEL, y, z]), [GUN_VOXEL; 3], gun.rot, [c[0], c[1], c[2], e]);
            }
        }
    }
    // Faint laser sight; length keeps it out of the face at close range.
    if sight > 0.0 {
        let len = 6.0;
        scene.push(MeshId::Cube, place(hp, [0.0, 0.0, -0.13 - len / 2.0]), [0.0025, 0.0025, len], hp.rot, [c[0], c[1], c[2], sight]);
    }
}

/// Distance of the score HUD from the head at full scale, metres. Like the
/// other `HUD_*` lengths, multiply by [`hud_scale`] for a run's HUD.
pub const HUD_DIST: f32 = 5.0;
/// HUD size factor: score digits are 0.42 k half-height (2.2 deg at 5 m).
pub const HUD_K: f32 = 0.45;
/// Gap between the lowest target's shell edge and the score's top, degrees.
pub const HUD_CLEAR_DEG: f32 = 1.5;
/// Score digit half-height plus half a segment: the top edge above `hud_base`.
pub const HUD_SCORE_TOP: f32 = 0.42 * HUD_K * 1.08;
/// Life bar bottom below `hud_base`, metres.
pub const HUD_BOTTOM: f32 = 1.45 * HUD_K + 0.05;

/// Progress line below the life bar's centre, metres at full scale: clear of
/// the bar and of the 1 LIFE gem.
const PROGRESS_DROP: f32 = 0.115;

/// Judge overlay strip centre below the life bar's bottom (`HUD_BOTTOM`), metres at full scale.
const OVERLAY_STRIP_DROP: f32 = 0.16;
/// Judge overlay press tick height (the strip's tallest part), metres at full scale.
const OVERLAY_TICK_H: f32 = 0.3;
/// Lowest HUD point (the judge overlay's press ticks) below `hud_base`,
/// metres at full scale. Counted whether or not the overlay is on, so the
/// HUD does not move with that setting.
const HUD_STACK_BOTTOM: f32 = HUD_BOTTOM + OVERLAY_STRIP_DROP + OVERLAY_TICK_H / 2.0;
/// The HUD's lowest point stays this far above the floor, metres.
pub const HUD_FLOOR_CLEAR: f32 = 0.10;
/// Smallest HUD scale ([`hud_scale`]): 2 m away, as close as the menus.
const HUD_MIN_SCALE: f32 = 0.4;

/// Pitch of the score digits' top edge: [`HUD_CLEAR_DEG`] below the shell
/// edge of a target on the lowest lock-point row (row 1: -10 deg standing,
/// -14 deg seated; charts never go lower), radians.
fn hud_top_pitch(arena: &Arena, radius: f32) -> f32 {
    let (_, row1) = pulsefire_core::chart::cell_angles(3.0, 1.0, arena.seated);
    row1.to_radians() - (radius / arena.strike).atan() - HUD_CLEAR_DEG.to_radians()
}

/// HUD scale towards the head, 1 at [`HUD_DIST`]. At 5 m the combo row and
/// life bar sat 0.2-0.7 m under the floor (y = 0) for a 1.6 m eye height, so
/// the floor grid cut through them (CI play screenshots) and on a headset
/// stereo would put them inside the floor. The whole HUD shrinks about the
/// eye by this factor until its lowest point is [`HUD_FLOOR_CLEAR`] above
/// the floor: the same angles and angular size, just nearer (about 3.2 m
/// standing at 1.6 m, 2 m seated at 1.2 m).
pub fn hud_scale(arena: &Arena, radius: f32) -> f32 {
    // Lowest point below the eye at full scale.
    let drop = -HUD_DIST * hud_top_pitch(arena, radius).tan() + HUD_SCORE_TOP + HUD_STACK_BOTTOM;
    ((arena.head.y - HUD_FLOOR_CLEAR) / drop).clamp(HUD_MIN_SCALE, 1.0)
}

/// Centre of the score digits: straight ahead, [`HUD_DIST`] x [`hud_scale`]
/// away, with the digits' top edge at [`hud_top_pitch`]. Before, the score
/// sat at a fixed 0.6 m drop (-4 to -9 deg) and covered row-1 targets near
/// the centre columns (CI screenshots).
pub fn hud_base(arena: &Arena, radius: f32) -> [f32; 3] {
    let top = hud_top_pitch(arena, radius);
    let k = hud_scale(arena, radius);
    let h = arena.head;
    [h.x, h.y + k * (HUD_DIST * top.tan() - HUD_SCORE_TOP), h.z - k * HUD_DIST]
}

/// Blocks in a full life bar.
const LIFE_BLOCKS: usize = 20;

/// Seven-segment digits: score above, combo + multiplier below.
/// `factor` is the multiplier with Overdrive's. `shown` is the score to draw while it rolls up. `swell` (1 -> 0) enlarges
/// the combo after a milestone and the multiplier after a step; `broke` (1 -> 0)
/// flashes it red after a combo break. `base` is [`hud_base`], `scale` [`hud_scale`].
#[allow(clippy::too_many_arguments)]
fn hud(scene: &mut Scene, s: &ScoreState, factor: u32, shown: u64, base: [f32; 3], scale: f32, pulse: f32, [swell, step]: [f32; 2], broke: f32) {
    // Below the target field, readable with a glance down.
    let k = HUD_K * scale;
    let white = [0.85, 0.9, 1.0, 0.9];
    let edge = hud_back::Edge::start(scene);
    number(scene, shown, 7, base, 0.42 * k, white);
    let tier = popups::tier_colour(s.multiplier());
    // From x4 on it beats with the song in flat tones (`beat_tone`). A break
    // flashes red and steps back to this in flat tones (`break_tone`).
    let level = if s.multiplier() >= 4 { crate::beat_tone::level(pulse.max(swell)) } else { 0.8 };
    let combo_col = crate::break_tone::colour([tier[0], tier[1], tier[2], level], broke);
    number(scene, u64::from(s.combo), 4, [base[0] - 1.1 * k, base[1] - 0.95 * k, base[2]], 0.26 * k * (1.0 + 0.35 * swell), combo_col);
    if broke > 0.0 {
        // A broken underline, even for a streak of one.
        for side in [-1.0, 1.0] {
            scene.push(MeshId::Cube, [base[0] + (-1.1 + side * 0.18) * k, base[1] - 1.24 * k, base[2]],
                [0.28 * k, 0.045 * k, 0.02 * k], math::quat_axis_angle([0.0, 0.0, 1.0], side * 0.25), [0.5; 4]);
        }
    }
    // Multiplier: an x and its digit.
    let (mult, mc) = ([base[0] + 1.1 * k, base[1] - 0.95 * k, base[2]], [tier[0], tier[1], tier[2], 1.0]);
    // Two digits in Overdrive: the first stays clear of the x.
    let (digits, shift) = if factor > 9 { (2, 0.16 * k) } else { (1, 0.0) };
    number(scene, u64::from(factor), digits, [mult[0] + shift, mult[1], mult[2]], 0.26 * k * (1.0 + 0.35 * step), mc);
    for a in [0.785, -0.785] {
        let rot = math::quat_axis_angle([0.0, 0.0, 1.0], a);
        scene.push(MeshId::Cube, [mult[0] - 0.36 * k, mult[1] - 0.12 * k, mult[2]], [0.27 * k, 0.04 * k, 0.04 * k], rot, mc);
    }
    edge.finish(scene, scale);
    if s.one_life && !s.no_fail {
        // 1 LIFE: one gem where the bar would be, gone when it is spent.
        if !s.failed {
            let r = 0.085 * scale * (1.0 + 0.15 * pulse);
            scene.push(MeshId::Gem, [base[0], base[1] - 1.45 * k, base[2]], [r; 3], QUAT_ID, [0.3, 1.0, 0.6, 0.9]);
        }
        return;
    }
    // Life bar.
    let w = 3.6 * k;
    let life = (s.health / pulsefire_core::score::HEALTH_MAX).clamp(0.0, 1.0);
    let lc = if s.health < crate::danger::LOW { [1.0, 0.2, 0.2, 1.0] } else { [0.3, 1.0, 0.6, 0.8] };
    scene.push(MeshId::Cube, [base[0], base[1] - 1.45 * k, base[2]], [w + 0.06 * scale, 0.1 * scale, 0.02 * scale], QUAT_ID, [0.1, 0.12, 0.2, 0.2]);
    hud_back::strip(scene, [base[0], base[1] - 1.45 * k, base[2]], [w + 0.06 * scale, 0.1 * scale], scale);
    // A row of blocks; the last one lit shrinks with what is left of it.
    // Tone steps fall back from that edge (`life_tone`).
    let cell = w / LIFE_BLOCKS as f32;
    let lit = crate::life_tone::lit(life, LIFE_BLOCKS);
    for i in 0..LIFE_BLOCKS {
        let part = (life * LIFE_BLOCKS as f32 - i as f32).min(1.0);
        if part <= 0.0 {
            break;
        }
        let wide = cell * 0.86 * part;
        let x = base[0] - w / 2.0 + cell * (i as f32 + 0.07) + wide / 2.0;
        scene.push(MeshId::Tile, [x, base[1] - 1.45 * k, base[2] + 0.03 * scale], [wide, 0.07 * scale, 1.0], QUAT_ID, crate::life_tone::tint(lc, i, lit, LIFE_BLOCKS));
    }
    // ENDLESS: the part of the bar that is gone for good, a dark red cell per
    // lost block, brightest at the cap (`lost_tone`).
    let cap = s.health_cap / pulsefire_core::score::HEALTH_MAX;
    for (l, r, c) in crate::lost_tone::cells(cap, w, LIFE_BLOCKS, [0.45, 0.08, 0.12, 0.35]) {
        let x = base[0] - w / 2.0 + (l + r) / 2.0;
        scene.push(MeshId::Cube, [x, base[1] - 1.45 * k, base[2] + 0.02 * scale], [r - l, 0.035 * scale, 0.02 * scale], QUAT_ID, c);
    }
}

/// Song progress: a thin line under the life bar that fills left to right
/// until the last note.
fn progress_line(scene: &mut Scene, done: f32, base: [f32; 3], scale: f32) {
    let w = 3.6 * HUD_K * scale;
    let done = done.clamp(0.0, 1.0);
    let y = base[1] - (1.45 * HUD_K + PROGRESS_DROP) * scale;
    scene.push(MeshId::Cube, [base[0], y, base[2]], [w, 0.018 * scale, 0.01 * scale], QUAT_ID, [0.2, 0.24, 0.34, 0.3]);
    // The fill: a block per sixteenth, brightest at "now" (`progress_tone`).
    for (l, r, c) in crate::progress_tone::blocks(done, w, [0.75, 0.82, 0.95, 0.6]) {
        let x = base[0] - w / 2.0 + (l + r) / 2.0;
        scene.push(MeshId::Cube, [x, y, base[2] + 0.01 * scale], [r - l, 0.018 * scale, 0.01 * scale], QUAT_ID, c);
    }
}

/// Left edge of the pace readout right of `hud_base`, in `HUD_K` units: clear
/// of a seven-digit score.
const PACE_X: f32 = 1.45;

/// Best pace right of the score: a plus or minus, then the points. Green
/// ahead, orange behind, gold once the best score itself is beaten.
fn pace_readout(scene: &mut Scene, delta: i64, beaten: bool, rival: Option<[f32; 3]>, base: [f32; 3], scale: f32) {
    let k = HUD_K * scale;
    let h = 0.18 * k;
    let col = rival::pace_colour(delta, beaten);
    let x = base[0] + PACE_X * k;
    let (len, t) = (h * 0.8, h * 0.18);
    let mid = [x + len / 2.0, base[1], base[2]];
    if delta != 0 {
        scene.push(MeshId::Cube, mid, [len, t, t], QUAT_ID, col);
    }
    if delta > 0 {
        scene.push(MeshId::Cube, mid, [t, len, t], QUAT_ID, col);
    }
    if let Some([r, g, b]) = rival {
        // Below the digits (`h` is half their height), as wide as the sign
        // and four of them whatever the number: it does not jitter.
        let w = h * 0.55 * 1.6 * 5.0;
        scene.push(MeshId::Cube, [x + w / 2.0, base[1] - h * 1.6, base[2]], [w, t, t], QUAT_ID, [r, g, b, 0.9]);
    }
    // `number` is centred: shift it so the first digit stays put.
    let n = delta.unsigned_abs().min(9_999_999);
    let digits = n.checked_ilog10().unwrap_or(0) as usize + 1;
    let pitch = h * 0.55 * 1.6;
    number(scene, n, digits, [x + len + pitch * (digits as f32 + 1.0) / 2.0, base[1], base[2]], h, col);
}

/// Early/late readout between combo and multiplier: a minus bar for early,
/// a plus for late, then whole ms (blue early, amber late, white within 5 ms).
fn error_readout(scene: &mut Scene, ms: f32, base: [f32; 3], scale: f32, fade: f32) {
    let k = HUD_K * scale;
    let h = 0.2 * k;
    let n = ms.abs().round().min(999.0) as u64;
    let digits = if n >= 100 { 3 } else if n >= 10 { 2 } else { 1 };
    let c = if n <= 5 { [0.9, 0.95, 1.0] } else if ms < 0.0 { [0.45, 0.7, 1.0] } else { [1.0, 0.65, 0.3] };
    // It goes out in flat tones, the sign a dither ahead (`ms_tone`).
    let centre = [base[0] + 0.05 * k, base[1] - 0.95 * k, base[2]];
    number(scene, n, digits, centre, h, [c[0], c[1], c[2], crate::ms_tone::level(false, fade)]);
    let col = [c[0], c[1], c[2], crate::ms_tone::level(true, fade)];
    let w = h * 0.55;
    let t = h * 0.16;
    let x = centre[0] - w * 1.6 * (digits as f32 + 1.0) / 2.0 - w * 0.2;
    // Always signed (0 has both): a bare number here joins up with the combo.
    let minus = if n == 0 { centre[1] - w * 0.7 } else { centre[1] };
    scene.push(MeshId::Cube, [x, minus, centre[2]], [w * 0.8, t, t], QUAT_ID, col);
    if n == 0 {
        scene.push(MeshId::Cube, [x, centre[1], centre[2]], [w * 0.8, t, t], QUAT_ID, col);
    }
    if ms > 0.0 || n == 0 {
        scene.push(MeshId::Cube, [x, centre[1], centre[2]], [t, w * 0.8, t], QUAT_ID, col);
    }
}

const SEGMENTS: [u8; 10] = [0x3F, 0x06, 0x5B, 0x4F, 0x66, 0x6D, 0x7D, 0x07, 0x7F, 0x6F];

/// Seven-segment `n` (at most `digits` low digits) centred on `centre`, `h`
/// metres half-height.
fn number(scene: &mut Scene, n: u64, digits: usize, centre: [f32; 3], h: f32, col: [f32; 4]) {
    let w = h * 0.55;
    let t = h * 0.16;
    let pitch = w * 1.6;
    // Centred on the digits shown (no leading zeros or placeholders).
    let shown = (n.checked_ilog10().unwrap_or(0) as usize + 1).min(digits);
    let x0 = centre[0] + pitch * (shown as f32 - 1.0) / 2.0;
    let mut rest = n;
    for d in 0..shown {
        let x = x0 - pitch * d as f32;
        let bits = SEGMENTS[(rest % 10) as usize];
        // A 1 is only the right-hand bars: centred in its cell, 18160 does
        // not read as "18 160".
        let x = if rest % 10 == 1 { x - w / 2.0 } else { x };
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
                let scale = if *vertical { [t, h * 0.9, 1.0] } else { [w * 0.9, t, 1.0] };
                scene.push(MeshId::Tile, [x + o[0], centre[1] + o[1], centre[2]], scale, QUAT_ID, col);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::bodies;
    use pulsefire_audio::song::{find, Song};
    use pulsefire_core::chart::Difficulty;

    const RATE: u32 = 48_000;

    #[test]
    fn pace_waits_through_the_last_legal_delivery() {
        let chart = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 480 1 any d2").unwrap();
        let mut p = Play::with_arena(&chart, RATE, Arena::default());
        let mut cues = Vec::new();
        p.begin_pace_load();
        let beat = p.judge.targets()[0].frame;
        let w = p.judge.windows;
        let deadline = beat + w.good + w.late_grace;
        p.shoot(beat, Hand::Right, HandPose { pos: a(p.judge.arena.head), rot: QUAT_ID, valid: true }, 0.0, &mut cues);
        p.update(beat, 0.0, &mut cues);
        assert!(p.score.score > 0);
        let line = PaceLine::of(&p.replay, &chart).unwrap();
        p.finish_pace_load(Some((line, None)));
        p.update(deadline, 0.1, &mut cues);
        assert_eq!(p.pace_delta(), None);
        p.update(deadline + 1, 0.2, &mut cues);
        assert_eq!(p.pace_delta(), Some(0));
    }

    #[test]
    fn a_hit_obstacle_throws_blocks_unless_motion_is_reduced() {
        use pulsefire_core::obstacle::Level;
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Hard);
        for calm in [false, true] {
            let mut p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
            p.view.reduce_motion = calm;
            let o = p.judge.obstacles().list()[0];
            let mut cues = Vec::new();
            // Stands still in its way, then one frame after it has passed.
            for frame in [o.frame, o.frame + i64::from(RATE) / 10] {
                p.head_input(frame, frame, Some([0.0, 1.6, 0.0]), 5.0, &mut cues);
            }
            // Heard and felt either way.
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::MineHit)));
            assert_eq!(cues.iter().filter(|c| matches!(c, Cue::Haptic { .. })).count(), 2);
            let marks = p.fx.iter().filter(|f| matches!(f.kind, FxKind::Mark(Judgement::Miss))).count();
            assert!(!p.fx.iter().any(|f| matches!(f.kind, FxKind::Mark(Judgement::MineHit))));
            assert_eq!((p.particles.is_empty(), marks), (calm, usize::from(calm)), "reduce motion {calm}");
        }
    }

    #[test]
    fn gaze_point_lies_on_the_shell_along_the_head_forward() {
        let c = [0.0, 1.6, 0.0];
        let ahead = HandPose { pos: c, rot: math::QUAT_ID, valid: true };
        let p = gaze_point(&ahead, c, 7.0).unwrap();
        assert!((p[0]).abs() < 1e-5 && (p[1] - 1.6).abs() < 1e-5 && (p[2] + 7.0).abs() < 1e-5, "{p:?}");
        // Off-centre head looking up and left: on the shell, along its forward ray.
        let rot = math::quat_mul(math::quat_axis_angle([0.0, 1.0, 0.0], 0.5), math::quat_axis_angle([1.0, 0.0, 0.0], 0.3));
        let h = HandPose { pos: [0.3, 1.5, 0.2], rot, valid: true };
        let p = gaze_point(&h, c, 7.0).unwrap();
        let d = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
        assert!((dot3(d, d).sqrt() - 7.0).abs() < 1e-4);
        let f = math::quat_rotate(rot, [0.0, 0.0, -1.0]);
        let to = [p[0] - h.pos[0], p[1] - h.pos[1], p[2] - h.pos[2]];
        let len = dot3(to, to).sqrt();
        assert!((dot3(to, f) / len - 1.0).abs() < 1e-5, "along the forward ray");
        assert!(p[0] < 0.0 && p[1] > 1.6, "left and up: {p:?}");
        // Not tracked or degenerate: nothing.
        assert_eq!(gaze_point(&HandPose { valid: false, ..ahead }, c, 7.0), None);
        assert_eq!(gaze_point(&HandPose { rot: [0.0; 4], ..ahead }, c, 7.0), None);
        assert_eq!(gaze_point(&HandPose { rot: [f32::NAN; 4], ..ahead }, c, 7.0), None);
    }

    fn play() -> Play {
        let song = Song::generate(find("first-light").unwrap());
        Play::new(&song.chart(Difficulty::Normal), RATE, [0.0, 1.6, 0.0])
    }

    #[test]
    fn multi_hit_pulses_follow_the_actual_plate_or_shard() {
        use pulsefire_core::chart::{Note, Shape};
        let mut chart = Song::generate(find("first-light").unwrap()).chart(Difficulty::Hard);
        let mut pulses = |shape, impacts: [Impact; 3]| {
            chart.notes = vec![Note { shape, ..Note::tap(1, 960, NoteKind::Any, 2, 2.0) }];
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            [0, 1, 2].map(|i| {
                let frame = p.judge.targets()[i].frame;
                let mut cues = Vec::new();
                p.shoot(frame, Hand::Left, aim_at(&p, i, frame), 0.0, &mut cues);
                p.update(frame, 0.0, &mut cues);
                let Cue::Haptic { amplitude, ms, hand: 0 } = *cues.last().unwrap() else { panic!() };
                let mut hits = cues.iter().filter_map(|c| match c {
                    Cue::Sfx(cmd) if cmd.sfx.is_hit() => Some(Impact::from_variant(cmd.variant)),
                    _ => None,
                });
                assert_eq!(hits.next(), Some(impacts[i]));
                assert_eq!(hits.next(), None);
                (amplitude, ms)
            })
        };
        let light = 0.9 * 0.8;
        assert_eq!(pulses(Shape::Armour { n: 2, step: 480 }, [Impact::Plate, Impact::Plate, Impact::Core]), [(0.9, 28), (light, 28), (0.9, 34)]);
        assert_eq!(pulses(Shape::Burst { n: 2, step: 480, dir: (1.0, 0.0) }, [Impact::Plain, Impact::PipOdd, Impact::PipEven]), [(0.9, 25), (light, 25), (light, 25)]);
        assert_eq!(pulses(Shape::Split { step: 480, dir: (1.0, 0.0) }, [Impact::Plain, Impact::Shard, Impact::Shard]), [(0.9, 25), (light, 19), (light, 19)]);
    }

    #[test]
    fn impact_tracks_each_hand_on_song_time() {
        let mut p = play();
        let edge = p.judge.windows.good;
        let gap = i64::from(RATE) * 150 / 1000;
        let mut hit = |hand, frame, error, judgement, part| {
            let o = Outcome { note_id: None, judgement, error, hand: Some(hand), frame, target_frame: frame - error, pos: p.judge.arena.head, part, bullseye: false };
            let mut cues = Vec::new();
            p.feedback(&o, 1.0, &mut cues);
            let Cue::Haptic { amplitude, ms, .. } = *cues.last().unwrap() else { panic!() };
            (amplitude, ms)
        };
        use Hand::*;
        use Judgement::*;
        use Part::*;
        assert_eq!(hit(Left, 0, 0, Perfect, Note), (0.9, 25));
        assert_eq!(hit(Right, 1, edge, Good, Note), (0.375, 15));
        assert_eq!(hit(Left, gap - 1, 0, Perfect, Pip(1)), (0.9 * 0.8, 11));
        assert_eq!(hit(Right, gap, -edge, Good, Note), (0.375, 7));
        assert_eq!(hit(Left, gap, 0, MineHit, Note), (1.0, 80));
        assert_eq!(hit(Left, gap * 2 - 1, 0, Perfect, Note), (0.9, 25));
        let (amp, ms) = hit(Left, gap * 2, edge / 2, Great, Note);
        assert_eq!((amp, ms), (0.7 * 0.875, 9));
    }

    #[test]
    fn the_light_drops_faster_on_a_break_than_it_rises() {
        let mut h = Heat::default();
        h.set(1.0, 1.0);
        assert!(h.at(1.1) < 0.45);
        assert!(h.at(3.0) > 0.99);
        h.set(0.0, 3.0);
        assert!(h.at(3.1) < 0.1 && h.at(3.0) > 0.99, "fast, without a jump");
    }

    #[test]
    fn the_shot_knows_where_it_struck() {
        let p = play();
        let target = [1.0, 1.9, -7.0];
        let from = [0.3, 1.2, -0.3];
        let shot = |aside: f32, up: f32| {
            let to = [target[0] + aside, target[1] + up, target[2]];
            let dir = [0, 1, 2].map(|i| to[i] - from[i]);
            p.struck(Ray { origin: v(from), dir: v(dir) }, target, 1.0)
        };
        let r = p.judge.radius;
        let close = |got: [f32; 2], want: [f32; 2]| assert!((0..2).all(|i| (got[i] - want[i]).abs() < 0.06), "{got:?} {want:?}");
        close(shot(0.0, 0.0), [0.0, 0.0]);
        close(shot(0.5 * r, 0.0), [0.5, 0.0]);
        close(shot(-0.5 * r, 0.0), [-0.5, 0.0]);
        close(shot(0.0, 0.5 * r), [0.0, 0.5]);
        assert_eq!(shot(3.0 * r, 0.0)[0], 1.0, "with assist: the edge");
        assert_eq!(p.struck(Ray { origin: v(from), dir: Vec3::ZERO }, target, 1.0).map(f32::is_finite), [true; 2]);
    }

    #[test]
    fn a_tracer_at_x8_is_wider_and_lasts_longer() {
        let mut tr = Tracer { from: [0.0; 3], to: [0.0, 0.0, -7.0], t0: 1.0, colour: [0.1, 0.8, 1.0], hand: Hand::Left, hit: None, heat: 0.0 };
        assert!(tr.age(1.1) > 1.0);
        tr.heat = 1.0;
        assert!(tr.age(1.1) < 1.0 && tr.age(1.125) > 1.0);
        let wide = |heat: f32| {
            let mut s = Scene::default();
            tracer_scene(&mut s, [0.0, 1.6, 0.0], tr.from, tr.to, 0.0, tr.colour, Shine { reward: 0.0, heat });
            s.lists[MeshId::Cube as usize][0].scale[0]
        };
        assert!((wide(1.0) / wide(0.0) - 1.0 - TRACER_STREAK_W).abs() < 0.001);
    }

    #[test]
    fn only_a_hit_rewards_the_tracer_and_only_briefly() {
        let mut tr = Tracer { from: [0.0; 3], to: [0.0, 0.0, -7.0], t0: 1.0, colour: [0.1, 0.8, 1.0], hand: Hand::Left, hit: None, heat: 0.0 };
        assert_eq!(tr.reward(1.0), 0.0);
        tr.hit = Some(1.0);
        assert_eq!((tr.reward(1.02), tr.reward(1.05)), (1.0, 0.0));
        let red = |reward: f32| {
            let mut s = Scene::default();
            tracer_scene(&mut s, [0.0, 1.6, 0.0], tr.from, tr.to, 0.0, tr.colour, Shine { reward, heat: 0.0 });
            s.lists[MeshId::Cube as usize].iter().map(|i| i.color[0]).fold(0.0, f32::max)
        };
        assert!(red(1.0) > red(0.0) + 0.5, "whitened");
    }

    #[test]
    fn the_drum_builds_again_after_a_miss_but_the_phrase_does_not_answer() {
        let song = pulsefire_audio::Song::generate(pulsefire_audio::song::CATALOGUE[1]);
        let mut text = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 100.0\n");
        for i in 1..=8 {
            text.push_str(&format!("tap {} {i} any d2\n", i * 480));
        }
        let chart = Chart::parse(&text).unwrap();
        for miss in [false, true] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.tune(&Arc::new(song.hit_notes(RATE)));
            let mut cues = Vec::new();
            for i in 0..8 {
                let f = p.judge.targets()[i].frame;
                if !miss || i != 3 {
                    p.shoot(f, Hand::Right, aim_at(&p, i, f), f as f64 / RATE as f64, &mut cues);
                }
                p.update(f, f as f64 / RATE as f64, &mut cues);
                p.update(f + 12000, (f + 12000) as f64 / RATE as f64, &mut cues);
            }
            let end = chart.tempo.tick_to_frame(16 * 480, RATE);
            for f in [end, end + 1] { p.update(f, 10.0, &mut cues); }
            let mut layers = Vec::new();
            let mut answers = 0;
            for c in cues {
                if let Cue::Sfx(cmd) = c {
                    match cmd.sfx {
                        Sfx::Stroke { layers: k, .. } => layers.push(k),
                        Sfx::Answer => answers += 1,
                        _ => {}
                    }
                }
            }
            assert_eq!(answers, usize::from(!miss));
            assert_eq!(layers, if miss { vec![0,0,1,0,0,1,1] } else { vec![0,0,1,1,1,2,2,2] });
        }
    }

    #[test]
    fn perfect_impact_builds_with_each_multiplier_tier() {
        let mut p = play();
        let pos = Vec3 { x: 0.0, y: 1.6, z: -7.0 };
        let o = Outcome { note_id: Some(3), judgement: Judgement::Perfect, error: 0, hand: Some(Hand::Right), frame: 0, target_frame: 0, pos, part: Part::Note, bullseye: false };
        let mut previous = (0.0, 0.0);
        for (streak, shards) in [(0, 24), (10, 30), (30, 36), (60, 42)] {
            p.score.streak = streak;
            p.particles.clear();
            let mut cues = Vec::new();
            p.feedback(&o, 1.0, &mut cues);
            assert_eq!(p.particles.len(), shards);
            let FxKind::Shock { radius, .. } = p.fx.last().unwrap().kind else { panic!("missing ring") };
            let Cue::Haptic { amplitude, ms: 25, .. } = cues.last().unwrap() else { panic!("missing pulse") };
            assert!(radius > previous.0 && *amplitude > previous.1 && *amplitude <= 1.0);
            previous = (radius, *amplitude);
        }
    }

    #[test]
    fn hit_grades_shatter_into_24_16_8_shards_with_fading_rings() {
        // GAME_DESIGN §8: Perfect 24 shards + white flash ring, Great 16 + ring, Good 8 + dim ring.
        let mut rings = Vec::new();
        for (judgement, shards) in [(Judgement::Perfect, 24), (Judgement::Great, 16), (Judgement::Good, 8)] {
            let mut p = play();
            let mut cues = Vec::new();
            let pos = Vec3 { x: 0.0, y: 1.6, z: -7.0 };
            let o = Outcome { note_id: Some(3), judgement, error: 0, hand: Some(Hand::Right), frame: 0, target_frame: 0, pos, part: Part::Note, bullseye: false };
            p.feedback(&o, 1.0, &mut cues);
            assert_eq!(p.particles.len(), shards, "{judgement:?}");
            let ring = p.fx.iter().find_map(|x| match x.kind {
                FxKind::Shock { radius, .. } => Some((radius, x.colour[0].max(x.colour[1]).max(x.colour[2]))),
                _ => None,
            });
            rings.push(ring.unwrap_or_else(|| panic!("{judgement:?} has a ring")));
        }
        assert!(rings[0].0 > rings[1].0 && rings[1].0 > rings[2].0, "{rings:?}");
        assert!(rings[0].1 > rings[1].1 && rings[1].1 > rings[2].1 && rings[0].1 <= 0.4, "{rings:?}");
    }

    /// Play the tutorial's L/R lesson on a 90 Hz clock, shooting every
    /// target with its own hand on time. Returns the run, its cues and
    /// the number of tracer dashes drawn just after the first demo shot.
    fn colours_lesson(demo: Option<Demo>) -> (Play, Vec<Cue>, Option<usize>) {
        use pulsefire_game::tutorial::{stage_chart, Stage};
        let mut p = Play::new(&stage_chart(Stage::Colours, 4), RATE, [0.0, 1.6, 0.0]);
        p.view.demo = demo;
        let mut cues = Vec::new();
        let mut scene = Scene::default();
        let mut at_demo = None;
        let step = i64::from(RATE / 90);
        let mut next = 0;
        let mut now = p.judge.targets()[0].frame - p.judge.approach_frames();
        while !p.finished() {
            let t = now as f64 / f64::from(RATE);
            while let Some(tg) = p.judge.targets().get(next).copied().filter(|tg| tg.frame <= now) {
                let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
                let pose = aim_at(&p, next, tg.frame);
                p.shoot(tg.frame, hand, pose, t, &mut cues);
                next += 1;
            }
            p.update(now, t, &mut cues);
            if at_demo.is_none() && p.demo_shot.is_some() {
                scene.clear();
                p.build_scene(now, t + 0.05, 0.0, &[HandPose::default(); 2], &mut scene);
                let dash = |i: &&Instance| (0.001..=0.008).contains(&i.scale[0]) && i.scale[2] == 0.22;
                at_demo = Some(scene.lists[MeshId::Cube as usize].iter().filter(dash).count());
            }
            now += step;
        }
        (p, cues, at_demo)
    }

    #[test]
    fn reduced_motion_keeps_the_hand_colour_and_demo_without_flicker_or_spin() {
        use pulsefire_game::tutorial::{stage_chart, Stage};
        let mut p = Play::new(&stage_chart(Stage::Colours, 4), RATE, [0.0, 1.6, 0.0]);
        p.view.reduce_motion = true;
        p.view.demo = Some(Demo::WrongHand);
        let frame = p.judge.targets()[0].frame - (DEMO_LEAD_SECS * RATE as f32) as i64;
        p.update(frame, 1.0, &mut Vec::new());
        assert!(p.demo_shot.is_some() && p.particles.is_empty());
        let draw = |p: &Play, t| {
            let mut sc = Scene::default();
            p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut sc);
            sc
        };
        for shell in 0..=3 {
            p.view.shell = shell;
            let a = draw(&p, 1.0);
            let b = draw(&p, 1.05);
            let targets = |sc: &Scene| {
                sc.lists
                    .iter()
                    .flatten()
                    .filter(|i| i.color[..3] == p.view.hands[0])
                    .copied()
                    .collect::<Vec<_>>()
            };
            assert!(!targets(&a).is_empty());
            assert_eq!(targets(&a), targets(&b));
            let dashes = |sc: &Scene| {
                sc.lists[MeshId::Cube as usize]
                    .iter()
                    .filter(|i| i.scale[2] == 0.22)
                    .map(|i| i.pos)
                    .collect::<Vec<_>>()
            };
            assert!(!dashes(&a).is_empty());
            assert_eq!(dashes(&a), dashes(&b));
        }
    }

    #[test]
    fn wrong_hand_demo_fizzles_from_the_other_blaster_and_is_never_judged() {
        let (with, cues, at) = colours_lesson(Some(Demo::WrongHand));
        let (without, plain_cues, none) = colours_lesson(None);
        assert!(none.is_none() && !plain_cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)));
        // Exactly two demo shots: the right blaster at the first L target, then the left at the first R.
        let strays: Vec<f32> = cues.iter().filter_map(|c| match c {
            Cue::Sfx(s) if s.sfx == Sfx::Stray => Some(s.pan),
            _ => None,
        }).collect();
        assert_eq!(strays, vec![0.5, -0.5], "right blaster first, then left");
        let buzz: Vec<usize> = cues.iter().filter_map(|c| match c {
            Cue::Haptic { hand, amplitude, ms: 8 } if (*amplitude - 0.2).abs() < 1e-6 => Some(*hand),
            _ => None,
        }).collect();
        assert_eq!(buzz, vec![1, 0], "the wrong hand feels the stray buzz");
        // The judge never saw it: identical outcomes, every target still hit.
        assert_eq!(with.score.score, without.score.score);
        assert_eq!((with.score.miss, with.score.perfect), (0, without.score.perfect));
        assert!(with.score.perfect >= 8);
        // The ghost shot is drawn: dashes from the right blaster through the target and past it.
        let dashes = at.expect("demo fired");
        assert!(dashes >= 10, "dashed tracer drawn: {dashes}");
    }

    #[test]
    fn hold_demo_bead_runs_the_path_at_the_hold_pace() {
        use pulsefire_game::tutorial::{stage_chart, Stage};
        let mut p = Play::new(&stage_chart(Stage::Holds, 4), RATE, [0.0, 1.6, 0.0]);
        // The sideways sweep: a quarter hold length before its start the bead is three quarters along.
        let h = p.judge.holds()[1].clone();
        let dur = h.end - h.start;
        let frame = h.start - dur / 4;
        assert!(dur / 4 < p.judge.approach_frames(), "the hold is already approaching");
        let mut cues = Vec::new();
        p.update(frame, 0.0, &mut cues);
        let bead = a(p.judge.hold_point(&h, 0.75));
        let near_bead = |p: &Play| {
            let mut scene = Scene::default();
            p.build_scene(frame, 0.0, 0.0, &[HandPose::default(); 2], &mut scene);
            scene.lists[MeshId::Gem as usize].iter().filter(|g| {
                let d = [g.pos[0] - bead[0], g.pos[1] - bead[1], g.pos[2] - bead[2]];
                dot3(d, d) < 1e-4
            }).count()
        };
        let plain = near_bead(&p);
        p.view.demo = Some(Demo::HoldPath);
        assert_eq!(near_bead(&p), plain + 1, "bead three quarters along the sweep");
        // At the start frame it is on the head.
        let head = a(p.judge.hold_point(&h, 0.0));
        let mut scene = Scene::default();
        p.build_scene(h.start, 0.0, 0.0, &[HandPose::default(); 2], &mut scene);
        assert!(scene.lists[MeshId::Gem as usize].iter().any(|g| {
            let d = [g.pos[0] - head[0], g.pos[1] - head[1], g.pos[2] - head[2]];
            dot3(d, d) < 1e-4 && g.scale[0] < p.judge.tube_radius() * 0.6
        }));
    }

    #[test]
    fn lane_grid_marks_every_lock_point_with_labels() {
        let arena = Arena::default();
        let rings = |arena: &Arena, lean: f32| {
            let mut sc = Scene::default();
            lane_grid_scene(&mut sc, arena, lean);
            let r: Vec<[f32; 4]> = sc.lists[MeshId::Ring as usize].iter().map(|i| i.pos).collect();
            let labels = sc.lists[MeshId::Tile as usize].len();
            (r, labels)
        };
        let (r, labels) = rings(&arena, 0.0);
        assert_eq!(r.len(), 28);
        assert!(labels > 11 * 3, "A-G and 1-4 drawn");
        // d1: straight ahead at -10 deg pitch on the strike shell.
        let el = (-10.0f32).to_radians();
        let d1 = [0.0, arena.head.y + arena.strike * el.sin(), arena.head.z - arena.strike * el.cos()];
        assert!(r.iter().any(|p| (0..3).all(|k| (p[k] - d1[k]).abs() < 1e-4)), "d1 at its lock point");
        // A lean turns the whole grid.
        let (leaned, _) = rings(&arena, 6.0);
        assert!(leaned.iter().all(|p| !(0..3).all(|k| (p[k] - d1[k]).abs() < 1e-3)));
        // Seated compresses it (a1 at -24 deg yaw instead of -36).
        let seated = Arena { seated: true, ..arena };
        let (rs, _) = rings(&seated, 0.0);
        let min_x = |v: &[[f32; 4]]| v.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
        assert!(min_x(&rs) > min_x(&r));
    }

    #[test]
    fn mines_are_dark_with_a_slow_purple_x_and_never_brighten() {
        // GAME_DESIGN §2: dark faceted shell, slow purple X, no ring of any kind.
        let mut chart = Song::generate(find("first-light").unwrap()).chart(Difficulty::Normal);
        chart.notes.truncate(1);
        chart.notes[0].kind = NoteKind::Mine;
        let p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let tg = p.judge.targets()[0];
        let at_mine = |sc: &Scene, m: MeshId, frame: i64| -> Vec<[f32; 4]> {
            let at = a(p.judge.position(&tg, frame));
            sc.lists[m as usize].iter().filter(|x| (0..3).all(|k| (x.pos[k] - at[k]).abs() < 1e-3)).map(|x| x.color).collect()
        };
        for (frame, t) in [(tg.frame - RATE as i64, 0.0), (tg.frame, 0.7), (tg.frame, 1.9)] {
            let mut sc = Scene::default();
            p.build_scene(frame, t, 0.3, &[HandPose::default(); 2], &mut sc);
            let shell = at_mine(&sc, MeshId::Spike, frame);
            assert_eq!(shell.len(), 1);
            assert_eq!(shell[0], [MINE_SHELL[0], MINE_SHELL[1], MINE_SHELL[2], MINE_SHELL_GLOW], "dark and steady, also at its note time");
            assert!(at_mine(&sc, MeshId::Ring, frame).is_empty(), "a closed ring means shoot");
            let bars = at_mine(&sc, MeshId::Cube, frame);
            assert_eq!(bars.len(), 2, "the two bars of the X");
            for c in bars {
                assert_eq!(c[..3], MINE_RIM);
                assert!(c[3] >= 0.65 - 1e-6 && c[3] <= 0.85 + 1e-6 && c[3] < core_glow(0.0));
            }
        }
        // Slow: under 0.1 change in emissive per 90 Hz frame.
        assert!((mine_rim_glow(1.0, 3) - mine_rim_glow(1.0 + 1.0 / 90.0, 3)).abs() < 0.01);
    }

    #[test]
    fn mine_notice_uses_real_loss_and_survives_calm() {
        let chart = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nmine 1920 1 - d3\n").unwrap();
        for (shoot, life, change) in [(false, 60.0, 0.0), (true, 60.0, -12.0), (true, 2.0, -1.0), (true, 1.0, 0.0)] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.view.reduce_motion = true;
            p.set_no_fail(true);
            p.score.health = life;
            p.score.combo = 3;
            let frame = p.judge.targets()[0].frame;
            let mut cues = Vec::new();
            if shoot {
                p.shoot(frame, Hand::Left, aim_at(&p, 0, frame), 1.0, &mut cues);
            }
            p.update(frame + i64::from(RATE), 1.0, &mut cues);
            let n = p.notice.unwrap();
            assert_eq!((n.word, n.positive, n.cost), (if shoot { "X MINE" } else { "✓ AVOIDED" }, !shoot, shoot.then_some(change)));
            assert_eq!(p.life_change.is_some(), change != 0.0);
            assert_eq!(n.reset, shoot);
        }
    }

    #[test]
    fn mine_desaturates_arena_briefly_unless_motion_reduced() {
        let mut chart = Song::generate(find("first-light").unwrap()).chart(Difficulty::Normal);
        chart.notes.truncate(1);
        chart.notes[0].kind = NoteKind::Mine;
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let frame = p.judge.targets()[0].frame;
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, aim_at(&p, 0, frame), 1.0, &mut cues);
        p.update(frame + 10, 1.0, &mut cues);
        let grid = |p: &Play, t| {
            let mut scene = Scene::default();
            p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut scene);
            scene.lists[MeshId::Cube as usize][0].color
        };
        let grey = grid(&p, 1.0);
        assert_eq!(grey[0], grey[2]);
        let mid = grid(&p, 1.15);
        assert!((mid[2] - mid[0] - 0.225).abs() < 0.001);
        assert_eq!(grid(&p, 1.31)[..3], ARENA_COLOUR);
        // A long streak lost takes less of it.
        p.streak_lost = 2.0;
        let lost = grid(&p, 2.0);
        assert!(((lost[2] - lost[0]) / (ARENA_COLOUR[2] - ARENA_COLOUR[0]) - (1.0 - LOSS_GREY)).abs() < 0.001);
        assert_eq!(grid(&p, 2.41)[..3], ARENA_COLOUR);
        p.view.reduce_motion = true;
        assert_eq!(grid(&p, 1.0)[..3], ARENA_COLOUR);
    }

    /// Aim a hand straight at a target as it will be at `frame`.
    #[test]
    fn tilt_turns_the_hand_about_its_own_side_axis() {
        let hand = |rot| HandPose { pos: [0.1, 1.2, -0.3], rot, valid: true };
        let up = hand(QUAT_ID).tilted(10.0);
        assert!((up.forward()[1] - 10f32.to_radians().sin()).abs() < 1e-5 && up.pos == [0.1, 1.2, -0.3] && up.valid);
        // A hand rolled a quarter turn left tilts to the left.
        let side = hand(math::quat_axis_angle([0.0, 0.0, 1.0], std::f32::consts::FRAC_PI_2)).tilted(10.0).forward();
        assert!(side[0] < -0.17 && side[1].abs() < 1e-5, "{side:?}");
        assert_eq!(hand(QUAT_ID).tilted(0.0).rot, QUAT_ID);
    }

    #[test]
    fn shots_are_plotted_where_they_pass_their_target() {
        let mut p = play();
        let (mut cues, mut want) = (Vec::new(), 0.0);
        let shots = 6;
        for i in 0..shots {
            let tg = p.judge.targets()[i];
            let hand = if tg.kind.accepts(Hand::Right) { Hand::Right } else { Hand::Left };
            let aim = aim_at(&p, i, tg.frame).tilted(1.0);
            let c = p.judge.position(&tg, tg.frame);
            let dist = (c - v(aim.pos)).len();
            want += dist * 1f32.to_radians().sin() / (p.judge.radius * tg.radius_scale) / shots as f32;
            p.shoot(tg.frame, hand, aim, 0.0, &mut cues);
            p.update(tg.frame, 0.0, &mut cues);
        }
        let h = p.aim.hands;
        assert_eq!(h[0].shots + h[1].shots, shots as u32);
        let of = |axis: usize| h.iter().filter_map(|h| Some(h.mean()?[axis] * h.shots as f32)).sum::<f32>() / shots as f32;
        assert!(of(0).abs() < 0.02 && (of(1) - want).abs() < 0.02, "{} {} {want}", of(0), of(1));
        // Nothing is due now: a shot at empty air is not plotted.
        let next = p.judge.targets()[shots];
        let pose = aim_at(&p, shots, next.frame);
        p.shoot(next.frame - 2 * p.judge.windows.good, Hand::Right, pose, 0.0, &mut cues);
        assert_eq!(p.aim.hands, h);
    }

    fn aim_at(p: &Play, i: usize, frame: i64) -> HandPose {
        let origin = [0.2, 1.3, -0.3];
        let tg = p.judge.targets()[i];
        let c = a(p.judge.position(&tg, frame));
        let dir = [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]];
        HandPose { pos: origin, rot: math::quat_look(dir), valid: true }
    }

    #[test]
    fn reduced_motion_keeps_shot_feedback_without_debris_recoil_or_flash() {
        let mut p = play();
        p.view.reduce_motion = true;
        let i = plain(&p, 0);
        let frame = p.judge.targets()[i].frame;
        let pose = aim_at(&p, i, frame);
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, pose, 1.0, &mut cues);
        p.update(frame + 10, 1.0, &mut cues);
        assert!(p.particles.is_empty() && !p.tracers.is_empty());
        assert!(p.fx.iter().any(|f| f.kind == FxKind::Mark(Judgement::Perfect)));
        assert!(p.fx.iter().any(|f| matches!(f.kind, FxKind::Shock { .. })), "its ring stays");
        assert!(cues.iter().any(|c| matches!(c, Cue::Haptic { hand: 0, ms: 25, .. })));
        let draw = |p: &Play| {
            let mut sc = Scene::default();
            p.build_scene(frame, 1.01, 0.0, &[pose, HandPose::default()], &mut sc);
            sc.lists
        };
        let fired = draw(&p);
        assert_eq!(p.last_hit[0], 1.0);
        assert_eq!(p.last_shot[0], 1.0);
        p.last_hit[0] = f64::MIN;
        p.last_shot[0] = f64::MIN;
        assert!(fired == draw(&p));

        let mine = Outcome { note_id: None, judgement: Judgement::MineHit, error: 0, hand: Some(Hand::Left), frame, target_frame: frame, pos: p.judge.arena.head, part: Part::Note, bullseye: false };
        p.feedback(&mine, 1.1, &mut cues);
        assert!(p.particles.is_empty());
        assert!(p.fx.iter().any(|f| matches!(f.kind, FxKind::Mark(Judgement::MineHit))));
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
    fn mono_guard_mark_clears_the_shield_and_stays_on_the_required_side() {
        for (kind, sign) in [("L", -1.0), ("R", 1.0)] {
            for shield in ["L", "R"] {
                let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nguard 960 1 {kind} d2 shield={shield}\n");
                let mut p = Play::new(&Chart::parse(&src).unwrap(), RATE, [0.0, 1.6, 0.0]);
                p.view.hands = [[0.8; 3]; 2];
                let tg = &p.judge.targets()[0];
                let size = p.judge.radius * tg.radius_scale;
                let centre = a(p.judge.position(tg, tg.frame));
                let mut hands = [HandPose::default(); 2];
                let mut last = None;
                for tracked in [false, true] {
                    hands[0].valid = tracked;
                    hands[0].pos = [-0.7, 1.2, -0.5];
                    let mut sc = Scene::default();
                    p.build_scene(tg.frame, 1.0, 2.0, &hands, &mut sc);
                    let mark = sc.lists[MeshId::Cube as usize].iter().find(|m| m.scale[..3] == [size * 0.26, size, size * 0.26]).unwrap();
                    let inner = sign * (mark.pos[0] - centre[0]) / size - 0.13;
                    assert!(inner > if kind == shield { GUARD_SHIELD + 0.5 } else { 1.0 });
                    if let Some(pos) = last {
                        assert_eq!(mark.pos, pos);
                    }
                    last = Some(mark.pos);
                }
            }
        }
    }

    #[test]
    fn palettes_colour_hands_targets_and_arena() {
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let mut p = play();
        let i = p.judge.targets().iter().position(|t| t.kind == NoteKind::Left).unwrap();
        let frame = p.judge.targets()[i].frame - 2000;
        let draw = |p: &Play| {
            let mut sc = Scene::default();
            p.build_scene(frame, 0.0, 0.3, &hands, &mut sc);
            sc
        };
        let has = |sc: &Scene, m: MeshId, c: [f32; 3]| sc.lists[m as usize].iter().any(|x| x.color[..3] == c);
        let sc = draw(&p);
        let wears = |sc: &Scene, c: [f32; 3]| bodies(sc).any(|x| x.color[..3] == c);
        assert!(wears(&sc, LEFT_COLOUR) && has(&sc, MeshId::Cube, ARENA_COLOUR));
        let (left, right) = ([1.0, 0.25, 0.85], [0.2, 0.95, 0.4]);
        p.view.hands = [left, right];
        p.view.arena = [0.42, 0.30, 0.30];
        p.view.sun = [1.0, 0.5, 0.18];
        let sc = draw(&p);
        assert!(wears(&sc, left), "left target in the left colour");
        assert!(!wears(&sc, LEFT_COLOUR));
        assert!(has(&sc, MeshId::Cube, [0.42, 0.30, 0.30]) && !has(&sc, MeshId::Cube, ARENA_COLOUR), "grid recoloured");
        assert!(sc.lists[MeshId::Beam as usize].iter().any(|x| x.pos[2] == -48.0 && x.color[1] == 0.5 * x.color[0]), "beat sun in the accent");
        // Ambient (menu) scene: blasters in the hand colours.
        let mut sc = Scene::default();
        ambient_scene(&mut sc, 0.0, None, &hands, &p.view, false);
        assert!(has(&sc, MeshId::Cube, left) && has(&sc, MeshId::Cube, right));
        // ... without free sights (the menu pointer is the only laser).
        assert!(!sc.lists[MeshId::Cube as usize].iter().any(|c| (c.scale[2] - 6.0).abs() < 1e-6 && (c.scale[0] - 0.0025).abs() < 1e-6));
    }

    #[test]
    fn shell_styles_change_the_target_mesh_only() {
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let mut p = play();
        let i = p.judge.targets().iter().position(|t| t.kind == NoteKind::Left).unwrap();
        let frame = p.judge.targets()[i].frame - 2000;
        let at = a(p.judge.position(&p.judge.targets()[i], frame));
        let near = |x: &Instance| (0..3).all(|k| (x.pos[k] - at[k]).abs() < 1e-3);
        let draw = |p: &Play| {
            let mut sc = Scene::default();
            p.build_scene(frame, 0.0, 0.3, &hands, &mut sc);
            sc
        };
        let count = |sc: &Scene, m: MeshId| sc.lists[m as usize].iter().filter(|x| near(x)).count();
        let here = |sc: &Scene| bodies(sc).filter(|x| near(x)).count();
        let total = |sc: &Scene, m: MeshId| sc.lists[m as usize].len();
        let plain = draw(&p);
        assert_eq!(here(&plain), 1);
        p.view.shell = 1;
        let halo = draw(&p);
        // (The approach ring may also sit at the target: compare.)
        assert_eq!(count(&halo, MeshId::Ring), count(&plain, MeshId::Ring) + 1, "HALO: a ring");
        p.view.shell = 2;
        let prism = draw(&p);
        let enemies = bodies(&prism).count();
        assert_eq!(total(&prism, MeshId::Cube), total(&plain, MeshId::Cube) + 4 * enemies, "PRISM: four cubes");
        p.view.shell = 3;
        let diamond = draw(&p);
        assert_eq!(total(&diamond, MeshId::Spike), total(&plain, MeshId::Spike) + enemies, "DIAMOND: a crystal");
        assert!([&halo, &prism, &diamond].iter().all(|s| here(s) == 1), "the enemy stays");
        for (shell, mesh, n) in [(4, MeshId::Cube, 2), (5, MeshId::Cube, 3), (6, MeshId::Ring, 2), (7, MeshId::Spike, CROWN_POINTS)] {
            p.view.shell = shell;
            let sc = draw(&p);
            assert_eq!(total(&sc, mesh), total(&plain, mesh) + n * enemies, "shell {shell}");
            assert_eq!(here(&sc), 1, "the enemy stays");
        }
        // A shell's ring stays a thin ellipse from the player's eyes wherever
        // the target is: one facing them means "shoot as it closes".
        let head = a(p.judge.arena.head);
        for (shell, n) in [(1, 1), (6, 2)] {
            for tg in p.judge.targets() {
                let pos = a(p.judge.position(tg, tg.frame));
                let sight = [pos[0] - head[0], pos[1] - head[1], pos[2] - head[2]];
                let far = sight.iter().map(|v| v * v).sum::<f32>().sqrt();
                for b in 0..64 {
                    let mut sc = Scene::default();
                    let st = Stance { pos, face: QUAT_ID, size: 0.2, body: [1.0; 3], trim: [1.0; 3], glow: 1.0, beat: Some(f64::from(b)), id: tg.id };
                    shell_scene(&mut sc, shell, enemies::common(0, 0), &st, 5.0);
                    assert_eq!(sc.lists[MeshId::Ring as usize].len(), n);
                    for r in &sc.lists[MeshId::Ring as usize] {
                        let face = math::quat_rotate(r.rot, [0.0, 0.0, 1.0]);
                        let open = (0..3).map(|k| face[k] * sight[k]).sum::<f32>().abs() / far;
                        assert!(open < 0.75, "shell {shell}: {open} as wide as a ring that faces the player");
                    }
                }
            }
        }
        assert_eq!(p.judge.radius, play().judge.radius, "hit volume unchanged");
    }

    #[test]
    fn what_a_shell_carries_over_the_head_tilts_with_the_creature() {
        let pos = [0.4, 1.8, -6.0];
        let lean = math::quat_axis_angle([0.6, 0.0, 0.8], 0.45);
        let near = |x: [f32; 3], y: [f32; 3]| (0..3).all(|k| (x[k] - y[k]).abs() < 1e-5);
        for (shell, mesh) in [(2, MeshId::Cube), (3, MeshId::Spike), (5, MeshId::Cube), (7, MeshId::Spike)] {
            let draw = |face: Quat| {
                let mut sc = Scene::default();
                let st = Stance { pos, face, size: 0.2, body: [1.0; 3], trim: [1.0; 3], glow: 1.0, beat: Some(3.3), id: 4 };
                shell_scene(&mut sc, shell, enemies::common(0, 0), &st, 5.0);
                std::mem::take(&mut sc.lists[mesh as usize])
            };
            let (upright, leant) = (draw(QUAT_ID), draw(lean));
            assert!(!upright.is_empty() && upright.len() == leant.len(), "shell {shell}");
            for (u, l) in upright.iter().zip(&leant) {
                let from = [0, 1, 2].map(|k| u.pos[k] - pos[k]);
                let to = [0, 1, 2].map(|k| l.pos[k] - pos[k]);
                assert!(near(to, math::quat_rotate(lean, from)), "shell {shell}: stays over the head");
                let up = math::quat_rotate(u.rot, [0.0, 1.0, 0.0]);
                assert!(near(math::quat_rotate(l.rot, [0.0, 1.0, 0.0]), math::quat_rotate(lean, up)), "shell {shell}: and leans as it does");
            }
        }
    }

    #[test]
    fn everything_on_the_ride_shares_one_light() {
        // The renderer lights the whole ride with one ramp, worked out from
        // the first piece (`render/palette.rs`). These are all its inputs.
        let light = |i: &Instance| (i.pos[3], i.scale, i.rot, i.color[1]);
        let shared = |sc: &Scene, what: &str| {
            let first = light(&sc.ground[0].inst);
            assert!(sc.ground.iter().all(|g| light(&g.inst) == first), "{what}");
        };
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let mut movers = 0;
        for spec in pulsefire_audio::song::CATALOGUE {
            let track = PulseTrack::from_song(&Song::generate(spec));
            let (arena, sun) = pulsefire_game::catalogue::arena_palette(0, spec.id);
            let theme = pulsefire_game::catalogue::theme(spec.id);
            let mut view = View { arena, sun, theme, ..View::default() };
            for calm in [false, true] {
                view.reduce_motion = calm;
                // Off the beat and on it, over the whole song: drops too.
                for k in 0..80 {
                    let beat = f64::from(k) * 5.25;
                    let mut sc = Scene::default();
                    ambient_scene(&mut sc, beat * 0.5, Some((beat, Some(&track))), &hands, &view, false);
                    shared(&sc, &format!("{} menu, beat {beat}", spec.id));
                    let mut sc = Scene::default();
                    let show = (!calm).then_some(&track.show);
                    super::arena(&mut sc, &view, beat, super::Ride::Song(beat), track.at(beat), 0.4, 0.3, show, 1.0);
                    shared(&sc, &format!("{} song, beat {beat}", spec.id));
                    movers += sc.ground.iter().filter(|g| g.inst.color[3] != 0.0).count();
                }
            }
        }
        assert!(movers > 0, "met something that moves");
    }

    #[test]
    fn effects_vanish_instead_of_ending_as_black_shapes() {
        // Solid meshes cannot fade: dimmed ones are black over a lit arena.
        // So late in its life an effect is additive or nearly gone in size.
        let mut p = play();
        let pos = [0.0, 1.6, -7.0];
        for kind in [FxKind::Ghost { size: 0.22 }, FxKind::Mark(Judgement::Perfect), FxKind::Shock { radius: 0.7, secs: 0.3 }] {
            p.fx.clear();
            p.push_fx(Fx { kind, pos, t0: 0.0, colour: [0.9; 3] });
            let mut sc = Scene::default();
            let t = 0.97 * fx_secs(kind);
            p.fx_scene(t, false, &Grades::new(&p, t, p.judge.arena.head), &mut sc);
            assert!(!sc.is_empty());
            for (m, list) in sc.lists.iter().enumerate().filter(|(m, _)| !crate::mesh::is_glow(*m)) {
                for i in list {
                    // A tile is flat: its depth says nothing.
                    let sides = if m == MeshId::Tile as usize { 2 } else { 3 };
                    let size = i.scale[..sides].iter().fold(0.0f32, |a, &b| a.max(b));
                    assert!(size < 0.07, "{kind:?}: mesh {m} still {size} m");
                }
            }
        }
    }

    #[test]
    fn open_corners_and_scoring_agree_at_every_boundary() {
        let mut seed = 19u32;
        for d in ["easy", "normal", "hard", "expert"] {
            let src = format!("pulsefire-chart 1\nsong test\ndifficulty {d}\nseed 1\ntempo 0 120\ntap 960 1 L d2\n");
            let chart = Chart::parse(&src).unwrap();
            let mut scene = Scene::default();
            for k in 0..64 {
                let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
                p.view.reduce_motion = k % 2 == 0;
                let w = p.judge.windows.good;
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let error = [-w-1, -w, 0, w, w+1].get(k).copied().unwrap_or(i64::from(seed) % (3*w) - 3*w/2);
                let frame = p.judge.targets()[0].frame + error;
                scene.clear();
                p.build_scene(frame, 1.0, 0.0, &[HandPose::default(); 2], &mut scene);
                let side = 0.43 * p.judge.radius;
                let corners = scene.lists[MeshId::Cube as usize].iter()
                    .filter(|i| i.scale[..3] == [side; 3] && i.color[..3] == [1.0; 3]).count();
                let mut cues = Vec::new();
                p.shoot(frame, Hand::Left, aim_at(&p, 0, frame), 1.0, &mut cues);
                p.update(frame, 1.0, &mut cues);
                let hit = p.outcomes().last().unwrap().judgement != Judgement::Stray;
                assert_eq!(hit, error.abs() <= w);
                assert_eq!(corners, if hit { 4 } else { 0 }, "{d} {error}");
                if hit && error.abs() > p.judge.windows.perfect {
                    let word = if error < 0 { "+ EARLY" } else { "LATE +" };
                    assert!(p.fx.iter().any(|f| f.kind == FxKind::Advice(word, error)));
                }
            }
        }
    }


    #[test]
    fn core_glow_and_timing_ring_follow_gdd_2() {
        // GAME_DESIGN §2/§9: 30% core until the last 0.5 s, 100% at the hit;
        // the ring's inner edge closes from 3x the shell radius to its edge.
        assert_eq!(core_glow(2.0), CORE_DIM);
        assert_eq!(core_glow(RING_SECS), CORE_DIM);
        assert!((core_glow(RING_SECS * 0.5) - 0.65).abs() < 1e-6);
        assert_eq!(core_glow(0.0), 1.0);
        assert_eq!(core_glow(-0.05), 1.0, "late window stays bright");
        let shell = 0.2;
        assert!((ring_scale(shell, 0.0) * RING_INNER - shell).abs() < 1e-6, "on the shell edge");
        assert!((ring_scale(shell, RING_SECS) * RING_INNER - 3.0 * shell).abs() < 1e-6, "from 3x");
        assert!((ring_scale(shell, -0.05) * RING_INNER - shell).abs() < 1e-6);

        // Slow approaches show it earlier, fading in without a step where the
        // last 0.5 s begin and never larger to the eye than 1.25 times a 3x one.
        for (d, want) in [(Difficulty::Easy, 1.0), (Difficulty::Normal, 0.9), (Difficulty::Hard, 0.75), (Difficulty::Expert, 0.63)] {
            let approach = d.approach_secs();
            let lead = ring_lead(approach);
            assert!((lead - want).abs() < 1e-3, "{}: {lead}", d.name());
            assert_eq!(ring_level(lead, lead), 0.0);
            assert!((ring_level(RING_SECS, lead) - ring_level(RING_SECS - 1e-5, lead)).abs() < 1e-3);
            assert_eq!(ring_level(0.0, lead), 1.0);
            let seen = |t: f32| ring_scale(shell, t) / (7.0 + 17.0 * t / approach);
            for k in 0..=20 {
                let t = RING_SECS + (lead - RING_SECS) * k as f32 / 20.0;
                assert!(seen(t) < 1.25 * seen(RING_SECS), "{} {t}", d.name());
            }
        }
        assert_eq!(ring_lead(0.7), RING_SECS, "never later than before");
        assert_eq!(ring_level(0.6, RING_SECS), 0.0, "a burst's pips keep 0.5 s");

        // In the scene: a plain target far out sits at 30%, bright at its hit.
        let p = play();
        let i = plain(&p, 0);
        let tg = p.judge.targets()[i];
        let gem_glow = |frame: i64| {
            let mut sc = Scene::default();
            p.build_scene(frame, 0.0, 0.3, &[HandPose::default(); 2], &mut sc);
            let at = a(p.judge.position(&tg, frame));
            let d = |g: &Instance| (0..3).map(|k| (g.pos[k] - at[k]).powi(2)).sum::<f32>();
            let nearest = bodies(&sc).min_by(|x, y| d(x).total_cmp(&d(y))).unwrap();
            nearest.color[3]
        };
        let far = tg.frame - (RING_SECS * 1.5 * RATE as f32) as i64;
        if p.judge.visible_range(far).contains(&i) {
            assert!((gem_glow(far) - CORE_DIM).abs() < 1e-6);
        }
        assert!((gem_glow(tg.frame) - 1.0).abs() < 1e-6);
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
            let first = bodies(&sc).next().unwrap();
            first.color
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
        // The world passes, unless motion is reduced.
        let ground = |p: &Play, beat: f64| {
            let mut sc = Scene::default();
            p.build_scene((beat * 24_000.0) as i64, 0.0, beat, &hands, &mut sc);
            sc.ground.iter().map(|g| g.inst).collect::<Vec<_>>()
        };
        assert_ne!(ground(&p, 4.0)[0].pos[2], ground(&p, 4.37)[0].pos[2]);
        p.view.reduce_motion = true;
        assert_eq!(ground(&p, 4.0), ground(&p, 4.37));
        p.view.reduce_motion = false;
        // BEAT LINES off: no beat lines, nothing else changes.
        let mut with_grid = ground(&p, 4.0);
        assert!(with_grid[0].color[2] == 1.0);
        with_grid.iter_mut().for_each(|g| g.color[2] = 0.0);
        p.view.grid = false;
        assert_eq!(ground(&p, 4.0), with_grid);
        p.view.grid = true;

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
    fn one_life_shows_a_gem_until_it_is_spent_instead_of_the_bar() {
        let count = |s: &ScoreState| {
            let mut sc = Scene::default();
            hud(&mut sc, s, s.multiplier(), s.score, [0.0, 1.0, -3.0], 1.0, 0.0, [0.0; 2], 0.0);
            (sc.lists[MeshId::Gem as usize].len(), sc.lists[MeshId::Cube as usize].len())
        };
        let mut s = ScoreState::new(Difficulty::Normal, false);
        let (_, with_bar) = count(&s);
        s.one_life = true;
        assert_eq!(count(&s), (1, with_bar - 1), "no track");
        s.failed = true;
        assert_eq!(count(&s), (0, with_bar - 1));
    }

    /// A broken combo's 0 is red at the miss, steps back through flat mixes
    /// once a quarter of the flash, and ends on its tier colour without a jump.
    #[test]
    fn a_broken_combo_steps_from_red_back_to_its_tier_colour() {
        let s = ScoreState::new(Difficulty::Normal, false);
        let base = [0.0, 1.0, -3.0];
        let combo = |broke: f32| {
            let mut sc = Scene::default();
            hud(&mut sc, &s, s.multiplier(), s.score, base, 1.0, 0.0, [0.0; 2], broke);
            // The combo sits left of the multiplier, a row under the score,
            // over its dark edge (`hud_back`).
            let row = base[1] - 0.95 * HUD_K;
            let cols: Vec<[f32; 4]> = sc.lists[MeshId::Tile as usize].iter().filter(|i| i.pos[0] < -0.6 * HUD_K && (i.pos[1] - row).abs() < 0.4 * HUD_K && i.color[0] > 0.1).map(|i| i.color).collect();
            assert!(!cols.is_empty() && cols.iter().all(|c| *c == cols[0]), "one colour per digit: {cols:?}");
            cols[0]
        };
        let tier = popups::tier_colour(s.multiplier());
        let rest = [tier[0], tier[1], tier[2], 0.8];
        assert_eq!(combo(1.0), crate::break_tone::RED);
        assert_eq!(combo(0.0), rest);
        let mut seen: Vec<[f32; 4]> = Vec::new();
        for i in (0..=350).rev() {
            let c = combo(i as f32 / 350.0);
            if seen.last() != Some(&c) {
                seen.push(c);
            }
        }
        assert_eq!(seen.len(), 5, "red, three mixes, then rest: {seen:?}");
        assert!(seen.windows(2).all(|w| w[1][1] > w[0][1] || w[1][1] == rest[1]), "less red at every step: {seen:?}");
        assert_eq!(*seen.last().unwrap(), rest, "lands on the tier colour");
    }

    /// From x4 on, the combo beats with the accent flash in four flat
    /// lights (`beat_tone`), full on the accent and 0.6 between.
    #[test]
    fn a_beating_combo_steps_through_flat_lights() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        (s.streak, s.combo) = (40, 40);
        assert!(s.multiplier() >= 4);
        let base = [0.0, 1.0, -3.0];
        let light = |pulse: f32| {
            let mut sc = Scene::default();
            hud(&mut sc, &s, s.multiplier(), s.score, base, 1.0, pulse, [0.0; 2], 0.0);
            let row = base[1] - 0.95 * HUD_K;
            let lit: Vec<f32> = sc.lists[MeshId::Tile as usize].iter().filter(|i| i.pos[0] < -0.6 * HUD_K && (i.pos[1] - row).abs() < 0.4 * HUD_K && i.color[0] > 0.1).map(|i| i.color[3]).collect();
            assert!(!lit.is_empty() && lit.iter().all(|l| *l == lit[0]), "one light per digit: {lit:?}");
            lit[0]
        };
        assert_eq!(light(1.0), 1.0);
        assert_eq!(light(0.0), 0.6);
        let mut seen: Vec<f32> = Vec::new();
        for i in (0..=300).rev() {
            let l = light(i as f32 / 300.0);
            if seen.last() != Some(&l) {
                seen.push(l);
            }
        }
        assert_eq!(seen, crate::beat_tone::LEVELS.iter().rev().copied().collect::<Vec<_>>());
    }

    #[test]
    fn endless_lost_life_shows_a_dark_red_cell_per_block_right_of_the_cap() {
        let lost = |cap: f32, health: f32| {
            let mut s = ScoreState::new(Difficulty::Normal, false);
            (s.health_cap, s.health) = (cap, health);
            let mut sc = Scene::default();
            hud(&mut sc, &s, s.multiplier(), s.score, [0.0, 1.0, -3.0], 1.0, 0.0, [0.0; 2], 0.0);
            // The lost cells are the only dark red cubes.
            sc.lists[MeshId::Cube as usize].iter().filter(|i| i.color[0] > 2.0 * i.color[1] && i.color[1] < 0.1).map(|i| (i.pos[0] - i.scale[0] / 2.0, i.color)).collect::<Vec<_>>()
        };
        let max = pulsefire_core::score::HEALTH_MAX;
        assert!(lost(max, max).is_empty(), "a full cap draws nothing");
        let (quarter, half) = (lost(0.75 * max, 0.5 * max), lost(0.5 * max, 0.5 * max));
        assert_eq!(quarter.len(), LIFE_BLOCKS / 4);
        assert_eq!(half.len(), LIFE_BLOCKS / 2);
        // They start right of the middle at half and run left to right, brightest at the cap.
        assert!(half[0].0 > 0.0 && half.windows(2).all(|w| w[0].0 < w[1].0), "{half:?}");
        assert!(half.iter().all(|c| c.1[0] <= half[0].1[0]), "{half:?}");
        assert!(half.last().unwrap().1[0] < half[0].1[0], "{half:?}");
    }

    #[test]
    fn fade_hides_notes_before_their_beat_but_never_mines_and_judges_the_same() {
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let chart = Song::generate(find("glasswork").unwrap()).chart(Difficulty::Expert);
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let lead = p.judge.approach_frames();
        // Meshes centred on target `i` at `near` of its approach.
        let drawn = |p: &Play, i: usize, near: f64| {
            let tg = p.judge.targets()[i];
            let f = tg.frame - ((1.0 - near) * lead as f64) as i64;
            let mut sc = Scene::default();
            p.build_scene(f, 1.0, 0.0, &hands, &mut sc);
            let at = a(p.judge.position(&tg, f));
            [MeshId::Spike, MeshId::Ring, MeshId::Glow]
                .iter()
                .flat_map(|&m| sc.lists[m as usize].iter())
                .chain(bodies(&sc))
                .filter(|x| (0..3).all(|k| (x.pos[k] - at[k]).abs() < 1e-3))
                .count()
        };
        let of = |p: &Play, mine: bool| p.judge.targets().iter().position(|t| (t.kind == NoteKind::Mine) == mine && t.role == Role::Note).unwrap();
        let (note, mine) = (of(&p, false), of(&p, true));
        assert!(drawn(&p, note, 0.95) > 0);
        p.set_modifier(Modifier::Fade);
        p.view.overlay = true;
        assert!(drawn(&p, note, 0.3) > 0, "seen on the way in");
        assert_eq!(drawn(&p, note, 0.8), 0, "gone before the beat");
        assert_eq!(drawn(&p, note, 1.0), 0);
        assert!(drawn(&p, mine, 0.95) > 0, "mines stay visible");
        assert_eq!(p.replay.header.flags & Modifier::Fade.flag(), Modifier::Fade.flag());
        p.set_modifier(Modifier::OneLife);
        assert_eq!((Modifier::from_flags(p.replay.header.flags), p.score.one_life), (Modifier::OneLife, true), "one at a time");
    }

    #[test]
    fn a_failed_run_dissolves_its_targets_and_holds() {
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let mut p = play();
        p.set_no_fail(false);
        let mut cues = Vec::new();
        let mut f = -48_000;
        while !p.score.failed {
            assert!(f < p.judge.targets().last().unwrap().frame, "missing everything fails Normal");
            p.update(f, f as f64 / RATE as f64, &mut cues);
            f += 48_000 / 90;
        }
        let t0 = p.fail_t.expect("fail time recorded");
        let shells = |p: &Play, t: f64| {
            let mut sc = Scene::default();
            p.build_scene(f, t, 0.0, &hands, &mut sc);
            let live: Vec<[f32; 3]> = p
                .judge
                .visible_range(f)
                .filter(|&i| p.judge.state(i) == TargetState::Pending)
                .map(|i| a(p.judge.position(&p.judge.targets()[i], f)))
                .collect();
            let at = |x: &Instance| live.iter().any(|q| (0..3).all(|k| (x.pos[k] - q[k]).abs() < 1e-3));
            let n = [MeshId::Spike, MeshId::Cube].iter().flat_map(|&m| &sc.lists[m as usize]).chain(bodies(&sc)).filter(|x| at(x)).count();
            (live.len(), n)
        };
        let (pending, drawn) = shells(&p, t0);
        assert!(pending > 0 && drawn >= pending, "targets still drawn at the fail ({pending}, {drawn})");
        let (_, half) = shells(&p, t0 + DISSOLVE_SECS * 0.5);
        assert!(half >= pending, "still dissolving");
        assert_eq!(shells(&p, t0 + DISSOLVE_SECS + 0.01).1, 0, "gone before results");
        assert!(DISSOLVE_SECS < 1.5, "inside the fail sweep");
    }

    #[test]
    fn scene_contains_targets_hud_and_hands_and_effects_expire() {
        let mut p = play();
        let mut scene = Scene::default();
        let tg = p.judge.targets()[0];
        let hands = [aim_at(&p, 0, tg.frame), HandPose::default()];
        p.build_scene(tg.frame - 1000, 0.0, 0.0, &hands, &mut scene);
        assert!(bodies(&scene).count() > 0 || !scene.lists[MeshId::Spike as usize].is_empty());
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
    fn score_hud_stays_below_the_lowest_target_row() {
        // Every HUD cube (full score, combo, multiplier, life bar, early/late
        // readout) must sit under the shell of a row-1 target, standing and
        // seated, for every difficulty's target size.
        let mut s = ScoreState::new(Difficulty::Normal, true);
        (s.score, s.combo) = (8_888_888, 8888);
        for (seated, eye) in [(false, 1.6), (false, 1.9), (false, 1.3), (true, 1.6), (true, 1.2), (true, 1.0)] {
            for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
                let mut arena = Arena { seated, ..Arena::default() };
                arena.head.y = eye;
                let r = d.target_radius();
                let (base, k) = (hud_base(&arena, r), hud_scale(&arena, r));
                let mut scene = Scene::default();
                hud(&mut scene, &s, 16, s.score, base, k, 1.0, [1.0; 2], 0.0);
                error_readout(&mut scene, -88.0, base, k, 1.0);
                progress_line(&mut scene, 1.0, base, k);
                pace_readout(&mut scene, -8_888_888, false, Some([1.0; 3]), base, k);
                let (_, row1) = pulsefire_core::chart::cell_angles(3.0, 1.0, seated);
                let shell_low = row1.to_radians() - (r / arena.strike).atan();
                let mut lowest = 0.0f32;
                for i in scene.lists.iter().flatten() {
                    let dz = arena.head.z - i.pos[2];
                    let top = (i.pos[1] + i.scale[1] / 2.0 - arena.head.y).atan2(dz);
                    let bottom = (i.pos[1] - i.scale[1] / 2.0 - arena.head.y).atan2(dz);
                    assert!(top < shell_low, "{d:?} seated {seated}: HUD top {:.1} deg vs shell {:.1}", top.to_degrees(), shell_low.to_degrees());
                    lowest = lowest.min(bottom);
                    // Above the floor, so the floor grid never cuts through it
                    // (unless even the nearest HUD cannot clear a very low eye).
                    let y = i.pos[1] - i.scale[1] / 2.0;
                    assert!(y >= HUD_FLOOR_CLEAR - 1e-4 || k == HUD_MIN_SCALE, "{d:?} seated {seated} eye {eye}: HUD cube {y:.2} m above the floor");
                    assert!(base[1] - y <= HUD_STACK_BOTTOM * k + 1e-4, "HUD_STACK_BOTTOM covers the HUD");
                }
                assert!(k == 1.0 || k == HUD_MIN_SCALE || (arena.head.y - k * (-HUD_DIST * hud_top_pitch(&arena, r).tan() + HUD_SCORE_TOP + HUD_STACK_BOTTOM) - HUD_FLOOR_CLEAR).abs() < 1e-4);
                assert!((0.5..0.75).contains(&hud_scale(&Arena::default(), r)), "standing 1.6 m: 2.5-3.75 m away");
                // Still a glance, not a head tilt.
                assert!(lowest.to_degrees() > -30.0, "{d:?} seated {seated}: HUD bottom {:.1} deg", lowest.to_degrees());
                let bar = arena.head.y - (base[1] - HUD_BOTTOM * k);
                let line = bar + (PROGRESS_DROP - 0.05 + 0.01) * k;
                assert!((line / (HUD_DIST * k)).atan() >= -lowest - 0.002, "HUD_BOTTOM covers the life bar");
            }
        }
    }

    #[test]
    fn a_cleared_song_ends_in_a_finale_but_a_failed_run_or_a_lesson_does_not() {
        // (whole song, No-Fail) with nobody shooting.
        for (whole, no_fail, want) in [(true, true, Some(Finish::Clear)), (true, false, None), (false, true, None)] {
            let mut p = play();
            p.set_no_fail(no_fail);
            let end = p.judge.last_frame();
            p.progress_end = whole.then_some(end);
            let mut cues = Vec::new();
            p.update(end - RATE as i64, 1.0, &mut cues);
            assert!(p.finale.is_none(), "not before the last note");
            p.update(end + RATE as i64, 2.0, &mut cues);
            assert_eq!(p.finale.map(|f| f.finish), want, "whole {whole}, no fail {no_fail}");
        }
    }

    #[test]
    fn pace_readout_is_signed_and_starts_right_of_a_full_score() {
        let base = [0.0, 1.0, -3.0];
        let mut score = Scene::default();
        number(&mut score, 8_888_888, 7, base, 0.42 * HUD_K, [1.0; 4]);
        let right = |s: &Scene| s.lists.iter().flatten().map(|i| i.pos[0] + i.scale[0] / 2.0).fold(f32::MIN, f32::max);
        let at = |d: i64| {
            let mut s = Scene::default();
            pace_readout(&mut s, d, false, None, base, 1.0);
            let left = s.lists.iter().flatten().map(|i| i.pos[0] - i.scale[0] / 2.0).fold(f32::MAX, f32::min);
            (left, s.lists.iter().flatten().count())
        };
        for d in [-8_888_888, -7, 0, 7, 120, 8_888_888] {
            assert!(at(d).0 > right(&score) + 0.05 * HUD_K, "{d} runs into the score");
        }
        assert_eq!(at(8).1, at(-8).1 + 1, "a plus has one bar more");
        assert_eq!(at(0).1, 6, "level: no sign");
    }

    #[test]
    fn fade_keeps_the_progress_line_when_the_judge_overlay_is_on() {
        let chart = Song::generate(find("glasswork").unwrap()).chart(Difficulty::Normal);
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        p.set_modifier(Modifier::Fade);
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        let cubes = |p: &Play| {
            let mut s = Scene::default();
            p.build_scene(0, 1.0, 0.0, &hands, &mut s);
            s.lists[MeshId::Cube as usize].len()
        };
        let without = cubes(&p);
        p.progress_end = Some(1_000);
        assert_eq!(cubes(&p), without + 1);
        p.view.overlay = true;
        assert_eq!(cubes(&p), without + 1, "FADE hides the overlay, so its place is free");
    }

    #[test]
    fn progress_line_fills_left_to_right_inside_its_track() {
        let at = |done: f32| {
            let mut s = Scene::default();
            progress_line(&mut s, done, [0.0, 1.0, -3.0], 1.0);
            s.lists.iter().flatten().map(|i| (i.pos[0] - i.scale[0] / 2.0, i.pos[0] + i.scale[0] / 2.0)).collect::<Vec<_>>()
        };
        // Count-in: the track only.
        assert_eq!(at(-0.1).len(), 1);
        let (half, full) = (at(0.5), at(1.7));
        let track = half[0];
        // Half way: the blocks start at the track's left end and stop short of the middle.
        assert_eq!(half.len(), 1 + crate::progress_tone::BLOCKS / 2, "{half:?}");
        assert!((half[1].0 - track.0).abs() < 1e-5 && half.last().unwrap().1 < 1e-5, "{half:?}");
        // Done: blocks across the whole track, the last one ending a gap short of its right end.
        assert_eq!(full.len(), 1 + crate::progress_tone::BLOCKS);
        assert!((full[1].0 - full[0].0).abs() < 1e-5 && full.last().unwrap().1 <= full[0].1 + 1e-5, "{full:?}");
        assert!(full[0].1 - full.last().unwrap().1 < 0.05, "{full:?}");
    }

    #[test]
    fn the_timing_readout_always_has_a_sign() {
        let cubes = |ms: f32| {
            let mut s = Scene::default();
            error_readout(&mut s, ms, [0.0; 3], 1.0, 1.0);
            s.len()
        };
        // Digit bars, then: minus 1, plus 2, plus-minus 3.
        assert_eq!((cubes(-8.0), cubes(8.0), cubes(0.2), cubes(-0.2)), (7 + 1, 7 + 2, 6 + 3, 6 + 3));
    }

    /// The readout goes out in flat tones as `draw` fades it, its sign a
    /// dither ahead of its digits, instead of dimming smoothly.
    #[test]
    fn the_timing_readout_goes_out_in_dithered_tone_steps() {
        let (mut digit_tones, mut apart, mut last) = (Vec::<f32>::new(), 0, [f32::INFINITY; 2]);
        for i in 0..600 {
            let fade = (1.0 - f64::from(i) / 1000.0 / ERR_SHOW_SECS) as f32;
            let mut s = Scene::default();
            error_readout(&mut s, 12.0, [0.0; 3], 1.0, fade);
            let one = |m: MeshId| {
                let l = &s.lists[m as usize];
                assert!(l.windows(2).all(|w| w[0].color[3] == w[1].color[3]), "one tone per part");
                l[0].color[3]
            };
            let (digits, sign) = (one(MeshId::Tile), one(MeshId::Cube));
            assert!(sign <= digits && digits - sign <= 0.175 + 1e-5, "{sign} {digits}");
            assert!(digits <= last[0] && sign <= last[1], "never brighter later");
            last = [digits, sign];
            for v in [digits, sign] {
                assert!((v - (0.3 + 0.7 * fade)).abs() <= 0.175 + 1e-5, "{v} near the old fade {fade}");
            }
            if digit_tones.last() != Some(&digits) {
                digit_tones.push(digits);
            }
            if sign < digits {
                apart += 1;
            }
        }
        assert_eq!(digit_tones.len(), 5, "{digit_tones:?}");
        assert!(apart > 200, "two tones side by side for {apart} ms");
    }

    #[test]
    fn seven_segment_digits_have_expected_segment_counts() {
        let mut s = Scene::default();
        number(&mut s, 8, 1, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 7);
        s.clear();
        number(&mut s, 1, 1, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 2);
        assert!(s.lists[MeshId::Tile as usize].iter().all(|i| i.pos[0] == 0.0), "a 1 stands in the middle of its cell");
        s.clear();
        // No leading zeros; the digits shown are centred.
        number(&mut s, 7, 4, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 3);
        assert!(s.lists[MeshId::Tile as usize].iter().any(|i| i.pos[0] == 0.0));
        s.clear();
        number(&mut s, 0, 3, [0.0; 3], 1.0, [1.0; 4]);
        assert_eq!(s.len(), 6);
    }

    pub(super) const HOLD_CHART: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nhold 960 1 R d2 dur=960 path=d2>f2\ntap 3840 2 any d2\n";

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
        while f < 200_000 {
            if f >= head && f - 533 < head {
                p.shoot(head, Hand::Right, look(a(p.judge.position(&p.judge.targets()[0], head))), 0.0, &mut cues);
            }
            let held = f >= head && f < release;
            hands[1] = look(a(p.judge.hold_cursor(&p.judge.holds()[0], f)));
            // Release edges are reported a little before the poll that sees them.
            let edge = (f >= release && f - 533 < release).then_some(release);
            p.hold_input(f, f, [false, held], &hands, [None, edge]);
            p.update(f, f as f64 / RATE as f64, &mut cues);
            if (72_000..72_533).contains(&f) {
                p.build_scene(f, f as f64 / RATE as f64, 0.0, &hands, &mut scene);
            }
            f += 533;
        }
        assert!(p.finished());
        (p, scene)
    }

    /// The outcome of hitting `part` of the first note of `chart`, and what it gives off.
    fn felt(chart: &str, part: Part, judgement: Judgement) -> (usize, Vec<(Sfx, f32)>, [f32; 2]) {
        let mut p = Play::new(&Chart::parse(chart).unwrap(), RATE, [0.0, 1.6, 0.0]);
        let tg = p.judge.targets()[0];
        let o = Outcome { note_id: Some(tg.id), judgement, error: 0, hand: Some(Hand::Right), frame: tg.frame, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part, bullseye: false };
        let mut cues = Vec::new();
        p.feedback(&o, 1.0, &mut cues);
        let mut buzz = [0.0f32; 2];
        let mut sounds = Vec::new();
        for c in cues {
            match c {
                Cue::Hold { hand, amplitude, .. } | Cue::Haptic { hand, amplitude, .. } => buzz[hand] = buzz[hand].max(amplitude),
                Cue::Sfx(s) => sounds.push((s.sfx, s.gain)),
                Cue::Accent { .. } | Cue::Pulse { .. } => {}
            }
        }
        (p.particles.len(), sounds, buzz)
    }

    const TWIN_CHART: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntwin 960 1 - b2,f2\ntap 3840 2 any d2\n";

    #[test]
    fn reduced_motion_keeps_boss_twins_apart_from_spawn() {
        let chart = Chart::parse(TWIN_CHART).unwrap();
        for seated in [false, true] {
            let mut p = Play::with_arena(&chart, RATE, Arena { seated, ..Arena::default() });
            let tg = p.judge.targets()[0];
            let lead = p.judge.lead_frames(&tg);
            let spawn = tg.arrive - lead;
            // Up before its first target leaves it.
            p.boss = Boss::new(spawn, tg.frame + 1, 6);
            assert_eq!(p.seen_at(&tg, spawn), boss::CENTRE);
            p.view.reduce_motion = true;
            for f in [spawn, spawn + lead / 5, tg.frame] {
                let pair = &p.judge.targets()[..2];
                for target in pair {
                    assert_eq!(p.seen_at(target, f), a(p.judge.position(target, f)));
                }
                let mid = (p.judge.position(&pair[0], f) + p.judge.position(&pair[1], f)) * 0.5;
                let mut scene = Scene::default();
                p.build_scene(f, 0.0, 0.0, &[HandPose::default(); 2], &mut scene);
                assert!(scene.lists[MeshId::Cube as usize].iter().any(|link| {
                    let [x, y, z, _] = link.pos;
                    (v([x, y, z]) - mid).len() < 1e-4 && link.scale[2] > 0.0
                }), "tether spans both lanes at {f}");
            }
        }
    }

    #[test]
    fn a_shot_mine_sinks_without_a_hit_flash() {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nmine 960 1 - d3\n";
        let chart = Chart::parse(src).unwrap();
        for calm in [false, true] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.view.reduce_motion = calm;
            let frame = p.judge.targets()[0].frame;
            let t = frame as f64 / RATE as f64;
            // Drawn with the gun that shoots it on it: the X bristles.
            let gun = aim_at(&p, 0, frame);
            let mut scene = Scene::default();
            p.build_scene(frame, t, 0.0, &[gun, HandPose::default()], &mut scene);
            // The mine's thorns as drawn: the widest cubes in their colour.
            let rim = scale3(MINE_RIM, p.view.brightness);
            let thorns: Vec<Instance> = scene.lists[MeshId::Cube as usize].iter().filter(|i| i.color[..3] == rim[..]).copied().collect();
            assert_eq!(thorns.len(), 2, "the X");
            let mut cues = Vec::new();
            p.shoot(frame, Hand::Left, gun, t, &mut cues);
            p.update(frame + 1, t, &mut cues);
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Miss)));
            assert!(p.particles.is_empty());
            assert!(!p.fx.iter().any(|f| matches!(f.kind, FxKind::Shock { .. })));
            assert!(p.fx.iter().any(|f| f.kind == FxKind::Mark(Judgement::MineHit)));
        }
    }

    #[test]
    fn the_last_mite_of_a_burst_scatters_its_swarm_on_the_runs_line() {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nburst 960 1 any c2 n=2 step=240 dir=+1,0\n";
        let chart = Chart::parse(src).unwrap();
        for calm in [false, true] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.view.reduce_motion = calm;
            let lock = |p: &Play, i: usize| {
                let tg = p.judge.targets()[i];
                a(p.judge.position(&tg, tg.frame))
            };
            let (from, to) = (lock(&p, 1), lock(&p, 2));
            let run = math::normalize([to[0] - from[0], to[1] - from[1], to[2] - from[2]]);
            // Each shot's own pieces: older ones are pruned as they go.
            let mut thrown = Vec::new();
            for i in 0..3 {
                let frame = p.judge.targets()[i].frame;
                let t = frame as f64 / RATE as f64;
                p.particles.clear();
                let mut cues = Vec::new();
                p.shoot(frame, Hand::Left, aim_at(&p, i, frame), t, &mut cues);
                p.update(frame + 1, t, &mut cues);
                thrown.push((p.particles.clone(), t));
            }
            if calm {
                assert!(thrown.iter().all(|(v, _)| v.is_empty()));
                continue;
            }
            // How far each piece goes on along the run in its first 0.12 s.
            let onward = |v: &[Voxel], t: f64| -> Vec<f32> {
                v.iter()
                    .map(|x| {
                        let (mut s0, mut s1) = (Scene::default(), Scene::default());
                        x.draw(t + 0.02, &mut s0);
                        x.draw(t + 0.14, &mut s1);
                        let (x0, x1) = (s0.lists[MeshId::Cube as usize][0].pos, s1.lists[MeshId::Cube as usize][0].pos);
                        (0..3).map(|i| (x1[i] - x0[i]) * run[i]).sum()
                    })
                    .collect()
            };
            // The first mite breaks as any hit does, to both sides.
            let (first, t1) = &thrown[1];
            assert!(onward(first, *t1).iter().any(|&d| d < 0.0), "a plain pip breaks both ways");
            // A Perfect last mite frees the whole swarm, every flier on with the run.
            let (last, t2) = &thrown[2];
            assert_eq!(last.len(), debris::SWARM_VOXELS);
            for (k, d) in onward(last, *t2).into_iter().enumerate() {
                assert!(d > 0.0, "flier voxel {k} goes on with the run: {d}");
            }
            let mut drawn = Scene::default();
            last.iter().for_each(|x| x.draw(*t2, &mut drawn));
            for c in &drawn.lists[MeshId::Cube as usize] {
                let gap = (0..3).map(|k| (c.pos[k] - to[k]).powi(2)).sum::<f32>().sqrt();
                assert!(gap < p.judge.radius, "starts at the mite: {gap}");
            }
        }
    }

    #[test]
    fn a_twins_chain_snaps_where_it_was_drawn() {
        let chart = Chart::parse(TWIN_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let frame = 48000;
        let t = frame as f64 / RATE as f64;
        let mut scene = Scene::default();
        p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut scene);
        let drawn: Vec<[f32; 3]> = scene.lists[MeshId::Cube as usize].iter().map(|i| [i.pos[0], i.pos[1], i.pos[2]]).collect();
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, aim_at(&p, 0, frame), t, &mut cues);
        p.update(frame + 1, t, &mut cues);
        let mut after = Scene::default();
        p.particles.iter().for_each(|x| x.draw(t, &mut after));
        let thrown = &after.lists[MeshId::Cube as usize];
        let links = drawn.iter().filter(|d| thrown.iter().any(|c| (0..3).all(|k| (c.pos[k] - d[k]).abs() < 1e-3))).count();
        assert_eq!(links, debris::LINKS);
    }

    #[test]
    fn a_waiting_twins_halves_lean_towards_each_other_on_the_beat() {
        let chart = Chart::parse(TWIN_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let hit = p.judge.targets()[0].frame;
        // Each half's body, upright, left half first.
        let ups = |p: &Play, frame: i64, beat: f64| -> [[f32; 3]; 2] {
            let mut scene = Scene::default();
            p.build_scene(frame, frame as f64 / RATE as f64, beat, &[HandPose::default(); 2], &mut scene);
            [0, 1].map(|i| {
                let tg = p.judge.targets()[i];
                let at = p.seen_at(&tg, frame);
                let near = |c: &Instance| (0..3).map(|k| (c.pos[k] - at[k]).powi(2)).sum::<f32>();
                let body = scene.lists[crate::mesh::BASE_MESHES + p.species(&tg) as usize].iter().min_by(|x, y| near(x).total_cmp(&near(y))).expect("a body for each half");
                math::quat_rotate(body.rot, [0.0, 1.0, 0.0])
            })
        };
        let (l, r) = (p.seen_at(&p.judge.targets()[0], hit), p.seen_at(&p.judge.targets()[1], hit));
        let (left, right) = if l[0] < r[0] { (0, 1) } else { (1, 0) };
        let waiting = hit - p.judge.approach_frames() / 2;
        let (rest, tug) = (ups(&p, waiting, 4.0), ups(&p, waiting, 4.08));
        assert!(tug[left][0] > rest[left][0] + 0.1, "left half leans right on the beat: {:?} {:?}", rest[left], tug[left]);
        assert!(tug[right][0] < rest[right][0] - 0.1, "right half leans left on the beat: {:?} {:?}", rest[right], tug[right]);
        // On their own beat they stand as they always did.
        let (rest, tug) = (ups(&p, hit, 4.0), ups(&p, hit, 4.08));
        for k in 0..2 {
            assert!((tug[k][0] - rest[k][0]).abs() < 0.03, "straight on its beat: {:?} {:?}", rest[k], tug[k]);
        }
        // Reduce Motion holds them still whatever the beat.
        p.view.reduce_motion = true;
        assert_eq!(ups(&p, waiting, 4.0), ups(&p, waiting, 4.08));
    }

    #[test]
    fn a_waiting_bursts_line_surges_from_head_to_tail_on_the_beat() {
        let chart = Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\nburst 960 1 any c2 n=2 step=240 dir=+1,0\n").unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        // Each creature's body up, head first.
        let ups = |p: &Play, frame: i64, beat: f64| -> [[f32; 3]; 3] {
            let mut scene = Scene::default();
            p.build_scene(frame, frame as f64 / RATE as f64, beat, &[HandPose::default(); 2], &mut scene);
            [0, 1, 2].map(|i| {
                let tg = p.judge.targets()[i];
                let at = p.seen_at(&tg, frame);
                let near = |c: &Instance| (0..3).map(|k| (c.pos[k] - at[k]).powi(2)).sum::<f32>();
                let body = scene.lists[crate::mesh::BASE_MESHES + p.species(&tg) as usize].iter().min_by(|x, y| near(x).total_cmp(&near(y))).expect("a body for each creature");
                assert!(near(body) < 1e-6, "each stays on its point");
                math::quat_rotate(body.rot, [0.0, 1.0, 0.0])
            })
        };
        assert_eq!(p.judge.targets().iter().map(|t| t.sub).collect::<Vec<_>>(), [0, 1, 2]);
        let waiting = p.judge.targets()[0].frame - p.judge.approach_frames() / 2;
        let rest = ups(&p, waiting, 3.999);
        // The head at its height, then each mite after it. On its own beat
        // each stands as it always did: only its own slow sway moves it.
        for (k, beat) in [4.08, 4.2, 4.32].into_iter().enumerate() {
            let now = ups(&p, waiting, beat);
            let tip = now[k][0] - rest[k][0];
            assert!(tip > 0.1, "creature {k} tips along the line to the right: {:?} {:?}", rest[k], now[k]);
            let hit = p.judge.targets()[k].frame;
            let sway = ups(&p, hit, beat)[k][0] - ups(&p, hit, 3.999)[k][0];
            assert!(sway.abs() < 0.4 * tip, "creature {k} straight on its beat: {sway} {tip}");
        }
        p.view.reduce_motion = true;
        assert_eq!(ups(&p, waiting, 4.0), ups(&p, waiting, 4.08));
    }

    #[test]
    fn twin_impacts() {
        let chart = Chart::parse(TWIN_CHART).unwrap();
        for (first, calm, gap) in [(Hand::Left, false, 960), (Hand::Right, false, 960), (Hand::Left, true, 960), (Hand::Right, false, 3360)] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            let mut cues = Vec::new();
            p.view.reduce_motion = calm;
            let fire = |p: &mut Play, hand: Hand, frame, cues: &mut Vec<Cue>| {
                let t = frame as f64 / RATE as f64;
                p.shoot(frame, hand, aim_at(p, hand as usize, frame), t, cues);
                p.update(frame + 1, t, cues);
            };
            let impact = |cues: &[Cue]| {
                cues.iter().find_map(|c| match c {
                    Cue::Sfx(s) if s.sfx.is_hit() => Some(Impact::from_variant(s.variant)),
                    _ => None,
                })
            };
            fire(&mut p, first, 48000, &mut cues);
            assert_eq!(impact(&cues), Some(Impact::TwinFirst));
            // Half a hit's shards, and the chain's links.
            assert_eq!((p.particles.len(), p.score.combo), (if calm { 0 } else { 12 + debris::LINKS }, 0));
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitGreat && s.gain == 0.4)));
            cues.clear();
            fire(&mut p, if first == Hand::Left { Hand::Right } else { Hand::Left }, 48000 + gap, &mut cues);
            if gap == 3360 {
                // Both shots inside the window, but 70 ms apart.
                assert_eq!(impact(&cues), None);
                assert_eq!(p.score.miss, 1);
                assert!(!cues.iter().any(|c| matches!(c, Cue::Haptic { hand, .. } if *hand == first as usize)));
                assert!(!p.fx.iter().any(|fx| matches!(fx.kind, FxKind::Shock { .. })));
                continue;
            }
            assert_eq!(impact(&cues), Some(Impact::TwinPair));
            assert_eq!((p.particles.len(), p.score.combo), (if calm { 0 } else { 36 + debris::LINKS }, 1));
            for hand in 0..2 {
                assert!(cues.contains(&Cue::Haptic { hand, amplitude: 0.9, ms: 25 }));
            }
            assert_eq!(p.last_hit[0], p.last_hit[1]);
            let ring = p.fx.iter().find(|fx| matches!(fx.kind, FxKind::Shock { .. })).unwrap();
            assert!(ring.pos[0].abs() < 0.001);
            // The pair's chord comes from between the halves, whichever was shot last.
            let pan = cues.iter().find_map(|c| match c {
                Cue::Sfx(s) if s.sfx == Sfx::HitPerfect => Some(s.pan),
                _ => None,
            });
            assert!(pan.is_some_and(|p| p.abs() < 0.001), "{first:?} first: {pan:?}");
        }
    }

    #[test]
    fn a_twin_breaks_half_by_half_and_is_felt_in_both_hands() {
        let (shards, sounds, buzz) = felt(TWIN_CHART, Part::TwinHalf, Judgement::Perfect);
        assert_eq!((shards, buzz), (12 + debris::LINKS, [0.0, 0.5]), "half a hit and the snapped chain");
        assert_eq!(sounds, [(Sfx::HitGreat, 0.4)]);
        let (shards, sounds, buzz) = felt(TWIN_CHART, Part::Note, Judgement::Perfect);
        assert_eq!((shards, buzz), (24, [0.9, 0.9]));
        assert_eq!(sounds, [(Sfx::HitPerfect, 0.7)]);
        assert_eq!(felt(HOLD_CHART, Part::Note, Judgement::Perfect).2, [0.0, 0.9], "one hand for the rest");
    }

    #[test]
    fn only_the_broken_beam_gets_a_pitched_miss() {
        let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
        let tg = p.judge.targets()[0];
        let song = pulsefire_audio::song::Song::generate(pulsefire_audio::song::find("static-bloom").unwrap());
        let notes = Arc::new(song.hit_notes(RATE));
        let pitch = notes.at(tg.frame).unwrap();
        p.tune(&notes);
        let mut sound = |part, judgement, id| {
            let o = Outcome { note_id: Some(id), judgement, error: 0, hand: Some(Hand::Right), frame: tg.frame, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part, bullseye: false };
            let mut cues = Vec::new();
            p.feedback(&o, 1.0, &mut cues);
            cues.into_iter().find_map(|c| if let Cue::Sfx(s) = c { (!matches!(s.sfx, Sfx::Beam { .. })).then_some(s.variant) } else { None }).unwrap()
        };
        let tuned = Sfx::tuned_variant(pitch, tg.id);
        assert_eq!(sound(Part::Tick(1), Judgement::Perfect, tg.id), Sfx::hold_tick(tuned, 1, 4));
        assert_eq!(sound(Part::Tick(3), Judgement::Perfect, tg.id), Sfx::hold_tick(tuned, 3, 4));
        assert_eq!(sound(Part::Break, Judgement::Miss, tg.id), tuned);
        assert_eq!(Sfx::tuned_hz(sound(Part::Note, Judgement::Miss, u32::MAX)), 0.0);
    }

    #[test]
    fn hold_motor_tracks_the_sound_and_leaves_room_for_the_finish() {
        let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
        let h = &p.judge.holds()[0];
        let (id, ticks) = (h.id, h.ticks.clone());
        for (k, late, ms, progress) in [(1, 0, 96, 0), (3, 170, 60, 255), (3, 245, 8, 255)] {
            let frame = ticks[k as usize - 1];
            let o = Outcome { note_id: Some(id), judgement: Judgement::Perfect, error: 0, hand: Some(Hand::Right), frame, target_frame: frame, pos: p.judge.position(&p.judge.targets()[0], frame), part: Part::Tick(k), bullseye: false };
            let mut cues = Vec::new();
            p.feedback_at(&o, None, frame + late * i64::from(RATE) / 1000, false, 1.0, &mut cues);
            assert_eq!(cues[1], Cue::Hold { hand: 1, amplitude: 0.35, ms, progress });
        }
    }

    #[test]
    fn a_hold_pays_off_at_its_end_and_thuds_when_it_breaks() {
        let (shards, sounds, buzz) = felt(HOLD_CHART, Part::Tick(3), Judgement::Perfect);
        assert_eq!((shards, buzz), (debris::FLAKES, [0.0, 0.35]));
        assert_eq!(sounds, [(Sfx::HoldTick, 0.5)]);
        let (shards, sounds, buzz) = felt(HOLD_CHART, Part::Tick(4), Judgement::Perfect);
        assert_eq!((shards, buzz), (debris::BEAM_VOXELS, [0.0, 0.8]));
        assert_eq!(sounds, [(Sfx::HitPerfect, 0.5)]);
        let (_, sounds, buzz) = felt(HOLD_CHART, Part::Break, Judgement::Miss);
        assert_eq!((sounds, buzz), (vec![(Sfx::Miss, 0.35)], [0.0, 0.4]));
        // Ticks dropped after it say nothing.
        assert_eq!(felt(HOLD_CHART, Part::Tick(4), Judgement::Miss), (0, vec![], [0.0; 2]));
    }

    #[test]
    fn a_held_beam_unzips_from_its_end_along_the_path_it_traced() {
        for calm in [false, true] {
            let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
            p.view.reduce_motion = calm;
            let h = p.judge.holds()[0].clone();
            let frame = *h.ticks.last().unwrap();
            let k = h.ticks.len() as u16;
            let o = Outcome { note_id: Some(h.id), judgement: Judgement::Perfect, error: 0, hand: Some(Hand::Right), frame, target_frame: frame, pos: p.judge.hold_cursor(&h, frame), part: Part::Tick(k), bullseye: false };
            p.feedback(&o, 1.0, &mut Vec::new());
            if calm {
                assert!(p.particles.is_empty(), "Reduce Motion throws nothing");
                continue;
            }
            assert_eq!(p.particles.len(), debris::BEAM_VOXELS);
            // Drawn at the break, every piece is on the end of the beam's path.
            let mut scene = Scene::default();
            for v in &p.particles {
                v.draw(1.0, &mut scene);
            }
            let cubes = &scene.lists[MeshId::Cube as usize];
            assert_eq!(cubes.len(), debris::BEAM_VOXELS);
            let path: Vec<[f32; 3]> = (0..debris::BEAM_JOINTS).map(|j| a(p.judge.hold_point(&h, debris::joint_u(j)))).collect();
            for c in cubes {
                assert!(path.iter().any(|q| (0..3).all(|i| (c.pos[i] - q[i]).abs() < 1e-4)), "{:?} off the path", c.pos);
            }
            // In the holding hand's colour, its end bits paler.
            let hand = p.view.hands[1];
            assert!(cubes.iter().filter(|c| c.color[..3] == hand[..]).count() >= 1);
        }
    }

    #[test]
    fn a_lost_streak_cancels_the_same_polls_celebration() {
        for fatal in [false, true] {
            let last = if fatal { "mine 1440 2 - f2" } else { "tap 1440 2 any f2" };
            let chart = Chart::parse(&format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any d2\n{last}\n")).unwrap();
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.score.combo = 24;
            p.set_no_fail(false);
            p.score.one_life = fatal;
            let mut cues = Vec::new();
            let first = p.judge.targets()[0].frame;
            p.shoot(first, Hand::Right, aim_at(&p, 0, first), 2.0, &mut cues);
            if fatal {
                let mine = p.judge.targets()[1].frame;
                p.shoot(mine, Hand::Left, aim_at(&p, 1, mine), 2.0, &mut cues);
            }
            p.update(first + i64::from(RATE), 2.0, &mut cues);
            assert_eq!((p.score.max_combo, p.score.combo, p.score.failed), (25, 0, fatal));
            let (amplitude, ms) = if fatal { (0.8, 120) } else { (0.6, 45) };
            // Both hands must finish together even under the click,
            // the 25th hit and (on failure) the 80 ms mine.
            let mut pcm = crate::haptics::PcmHaptics::default();
            for hand in 0..2 {
                assert!(cues.contains(&Cue::Haptic { hand, amplitude, ms }));
                pcm.set_rate(hand, 2000.0);
            }
            for &cue in &cues {
                if let Cue::Haptic { hand, amplitude, ms } = cue {
                    pcm.add(hand, amplitude, ms);
                }
            }
            let tail = if fatal { 160 } else { 60 };
            let left = pcm.pending(0).unwrap().0;
            assert_eq!(left.len(), ms as usize * 2);
            assert_eq!(&left[tail..], &pcm.pending(1).unwrap().0[tail..]);
            assert!(!cues.iter().any(|c| matches!(c, Cue::Accent { .. } | Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, .. }))));
        }
    }

    #[test]
    fn a_plain_miss_thuds_in_the_hand_it_was_for_and_a_lost_streak_says_it_once() {
        let chart = |note: &str| Chart::parse(&format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n{note}\n")).unwrap();
        // Nobody shoots: the target goes by. (Motors, volume of each Miss.)
        let passed = |note: &str, combo: u32| {
            let mut p = Play::new(&chart(note), RATE, [0.0, 1.6, 0.0]);
            p.score.combo = combo;
            let mut cues = Vec::new();
            p.update(p.judge.targets()[0].frame + i64::from(RATE), 2.0, &mut cues);
            let felt: Vec<_> = cues.iter().filter_map(|c| match c {
                Cue::Haptic { hand, amplitude, ms } => Some((*hand, *amplitude, *ms)),
                _ => None,
            }).collect();
            let heard: Vec<f32> = cues.iter().filter_map(|c| match c {
                Cue::Sfx(s) if s.sfx == Sfx::Miss => Some(s.gain),
                _ => None,
            }).collect();
            (felt, heard)
        };
        assert_eq!(passed("tap 960 1 L d2", 0), (vec![(0, 0.3, 25)], vec![0.35]));
        assert_eq!(passed("tap 960 1 R d2", 24), (vec![(1, 0.3, 25)], vec![0.35]));
        assert_eq!(passed("tap 960 1 any d2", 0), (vec![(0, 0.3, 25), (1, 0.3, 25)], vec![0.35]));
        let ms = crate::haptics::LOSS_MS;
        assert_eq!(passed("tap 960 1 L d2", 25), (vec![(0, 0.6, ms), (1, 0.6, ms)], vec![0.5]));
        assert_eq!(passed("mine 960 1 - d2", 25), (vec![], vec![]), "a mine is meant to go by");
    }

    #[test]
    fn a_splitter_comes_apart_audibly_and_hits_carry_their_tier() {
        let chart = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nsplit 960 1 any d2 step=240 dir=1,0\n";
        let Ok(chart) = Chart::parse(chart) else { panic!("a splitter chart") };
        for (streak, tier) in [(0, 0), (60, 3)] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.score.streak = streak;
            let (frame, mut cues) = (p.judge.targets()[0].frame, Vec::new());
            p.shoot(frame, Hand::Right, aim_at(&p, 0, frame), 1.0, &mut cues);
            p.update(frame + 1, 1.0, &mut cues);
            let sounds: Vec<SfxCmd> = cues.iter().filter_map(|c| if let Cue::Sfx(s) = c { Some(*s) } else { None }).collect();
            let of = |sfx| sounds.iter().find(|s| s.sfx == sfx).unwrap_or_else(|| panic!("no {sfx:?}"));
            let hit = of(Sfx::HitPerfect);
            assert_eq!(hit.variant, Sfx::at_tier(hit.variant, tier));
            assert!(of(Sfx::Split).gain < hit.gain && of(Sfx::Bullseye).gain < hit.gain);
        }
    }

    #[test]
    fn the_boss_is_heard_when_it_reels_and_when_it_gets_away() {
        let mut notes = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n");
        for i in 1..=10 {
            notes += &format!("tap {} {i} any d2\n", 480 * i);
        }
        let chart = Chart::parse(&notes).unwrap();
        for (judgement, want) in [(Judgement::Perfect, [1, 1, 0]), (Judgement::Miss, [0, 0, 1])] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.set_boss([0, i64::MAX]);
            let mut cues = Vec::new();
            for tg in p.judge.targets().to_vec() {
                let o = Outcome { note_id: Some(tg.id), judgement, error: 0, hand: Some(Hand::Right), frame: tg.frame, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part: Part::Note, bullseye: false };
                p.boss_feels(&o, 1.0, &mut cues);
            }
            let heard = |sfx| cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == sfx && (sfx != Sfx::Clang || s.variant == Sfx::BIG_CLANG))).count();
            assert_eq!([Sfx::Clang, Sfx::Milestone, Sfx::BossSink].map(heard), want, "{judgement:?}");
        }
    }

    /// Each hit that knocks a boss plate off rings a lighter clang under it,
    /// from the side that plate was on; the stagger and the burst keep their
    /// own sounds, and hits once its armour is gone ring nothing.
    #[test]
    fn a_boss_plate_coming_off_clangs_from_its_side() {
        let mut notes = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n");
        for i in 1..=10 {
            notes += &format!("tap {} {i} any d2\n", 480 * i);
        }
        let chart = Chart::parse(&notes).unwrap();
        for calm in [false, true] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.view.reduce_motion = calm;
            p.set_boss([0, i64::MAX]);
            let mut pans = Vec::new();
            for tg in p.judge.targets().to_vec() {
                let o = Outcome { note_id: Some(tg.id), judgement: Judgement::Perfect, error: 0, hand: Some(Hand::Right), frame: tg.frame, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part: Part::Note, bullseye: false };
                let mut cues = Vec::new();
                p.boss_feels(&o, 1.0, &mut cues);
                let k = p.boss.as_ref().unwrap().knocked_off(tg.frame);
                let small: Vec<f32> = cues.iter().filter_map(|c| match c {
                    Cue::Sfx(s) if s.sfx == Sfx::Clang && s.variant != Sfx::BIG_CLANG => Some(s.pan),
                    _ => None,
                }).collect();
                if let [pan] = small[..] {
                    let beat = (!calm).then(|| p.tempo.beat_at_seconds(tg.frame as f64 / f64::from(RATE)));
                    let x = Boss::plate_home(k.expect("a clang means a plate came off"), beat)[0];
                    let fits = if x.abs() < 1.0 { pan.abs() < 0.1 } else { pan * x > 0.0 && pan.abs() < 1.0 };
                    assert!(fits, "pan {pan} for a plate at x {x}");
                    pans.push(pan);
                } else {
                    assert!(small.is_empty());
                }
            }
            // Ten notes, six to kill: hits 1, 2, 4, 5 and 6 knock plates off;
            // the third staggers it, 7 to 9 find no armour, the tenth bursts it.
            assert_eq!(pans.len(), 5, "calm {calm}");
            assert!(pans.iter().any(|&x| x < -0.1) && pans.iter().any(|&x| x > 0.1), "from both sides: {pans:?}");
        }
    }

    #[test]
    fn losing_a_long_combo_is_felt_in_both_hands() {
        for (combo, want) in [(24, 0), (25, 2)] {
            let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
            p.score.combo = combo;
            let mut cues = Vec::new();
            // Nobody shoots: the hold's head goes by.
            for f in (0..80_000).step_by(533) {
                p.update(f, f as f64 / RATE as f64, &mut cues);
                if p.score.combo == 0 {
                    break;
                }
            }
            assert_eq!(p.score.combo, 0);
            let jolts = cues.iter().filter(|c| matches!(c, Cue::Haptic { ms: crate::haptics::LOSS_MS, .. })).count();
            assert_eq!(jolts, want, "combo {combo}");
        }
    }

    #[test]
    fn missing_regrip_breaks_at_reentry_and_the_other_hand_stays_live() {
        let chart = Chart::parse(HOLD_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let mut cues = Vec::new();
        let head = p.judge.targets()[0].frame;
        let c = a(p.judge.position(&p.judge.targets()[0], head));
        let pose = HandPose { pos: [0.0, 1.6, 0.0], rot: math::quat_look([c[0], c[1] - 1.6, c[2]]), valid: true };
        p.shoot(head, Hand::Right, pose, 0.0, &mut cues);
        let from = head + 6000;
        p.update(from, 0.0, &mut cues);
        p.resume_holds(from);
        p.shoot(head, Hand::Left, pose, 0.0, &mut cues);
        for f in [head, from - 1, from] {
            p.hold_input(f, f, [false; 2], &[pose; 2], [None; 2]);
            p.update(f, 0.0, &mut cues);
            assert_eq!(p.score.holds_broken, u32::from(f == from));
            assert_eq!(p.score.stray, 1);
        }
        assert!(p.outcomes().iter().any(|o| o.part == Part::Break && o.frame == from));
        // Another pause after the break has two free hands, even when
        // the new count-in crosses the previous pause point.
        p.resume_holds(from + 1);
        p.shoot(head, Hand::Right, pose, 0.0, &mut cues);
        p.update(head, 0.0, &mut cues);
        assert_eq!(p.score.stray, 2);
    }

    #[test]
    fn regrip_keeps_pending_aim_only_on_its_own_side_of_pause() {
        let chart = Chart::parse(HOLD_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let mut cues = Vec::new();
        let head = p.judge.targets()[0].frame;
        let pose = aim_at(&p, 0, head);
        p.shoot(head, Hand::Right, pose, 0.0, &mut cues);
        p.update(head, 0.0, &mut cues);
        let from = head + 6000;
        let mut poll = |p: &mut Play, now, shown| {
            p.hold_input(now, shown, [false, true], &[pose; 2], [None; 2]);
            p.update(now, 0.0, &mut cues);
        };
        poll(&mut p, from - 500, from - 100);
        poll(&mut p, from, from + 100);
        p.resume_holds(from);
        // Changed visual offset on resume. Neither the old prediction
        // nor a new sample aimed back into the count-in should survive.
        poll(&mut p, from, from - 200);
        poll(&mut p, from + 500, from + 200);
        poll(&mut p, from + 4000, from + 3700);
        let aims: Vec<_> = p.replay.inputs.iter().filter(|i| i.kind == InputKind::Aim).map(|i| i.frame).collect();
        assert_eq!(aims, [from - 100, from + 200]);
    }

    /// A release edge delivered after judgement already settled past it
    /// (the runtime reported it 100 ms late, after a later hold tick): live
    /// play credits the tick, then breaks the hold at the edge. The replay
    /// gets one catch-up Sync, and both `play_back` and a watch fed one
    /// input at a time score exactly like the live run.
    #[test]
    fn late_release_edge_watches_and_plays_back_like_live() {
        let chart = Chart::parse(HOLD_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let mut cues = Vec::new();
        let head = p.judge.targets()[0].frame;
        let origin = [0.0, 1.6, 0.0];
        let look = |c: [f32; 3]| HandPose { pos: origin, rot: math::quat_look([c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]]), valid: true };
        let mut hands = [HandPose::default(); 2];
        let tick = p.judge.holds()[0].ticks[1];
        let release = tick - 100;
        let seen = release + 2 * p.judge.windows.late_grace;
        let mut f = head - 48_000;
        while f < 200_000 {
            if f >= head && f - 533 < head {
                p.shoot(head, Hand::Right, look(a(p.judge.position(&p.judge.targets()[0], head))), 0.0, &mut cues);
            }
            let held = f >= head && f < seen;
            hands[1] = look(a(p.judge.hold_cursor(&p.judge.holds()[0], f)));
            let edge = (f >= seen && f - 533 < seen).then_some(release);
            p.hold_input(f, f, [false, held], &hands, [None, edge]);
            p.update(f, 0.0, &mut cues);
            f += 533;
        }
        assert!(p.finished());
        assert_eq!((p.score.ticks_held, p.score.holds_broken), (2, 1), "tick 2 credited before the late edge broke the hold: {:?}", p.score);
        let syncs = p.replay.inputs.iter().filter(|i| i.kind == InputKind::Sync).count();
        assert_eq!(syncs, 1);

        let (back, _) = p.replay.play_back(&chart).unwrap();
        assert_eq!(format!("{back:?}"), format!("{:?}", p.score), "play_back");

        let saved = Replay::from_bytes(&p.replay.to_bytes()).unwrap();
        // 90, 120 and 72 Hz, then a stall across the late release.
        for step in [533, 400, 667, 9600] {
            let mut q = Play::with_arena(&chart, RATE, saved.arena());
            let mut next = 0;
            let mut f = head - 48_000;
            while f <= 210_000 {
                q.watch(&saved.inputs, &mut next, f, 0.0, &mut cues);
                f += step;
            }
            assert_eq!(next, saved.inputs.len());
            assert_eq!(format!("{:?}", q.score), format!("{:?}", p.score), "watch step {step}");
        }
    }

    #[test]
    fn pause_at_release_boundary_survives_dropped_watch_frames() {
        let chart = Chart::parse(HOLD_CHART).unwrap();
        let mut cues = Vec::new();
        // Pause relative to the last required tick, delay until the
        // trigger is seen up, and whether we saw it down at re-entry.
        for (offset, lag, regrip, edge) in [
            (-1, 0, false, None),
            (-1, 12_000, false, None),
            (0, 0, false, None),
            (0, 12_000, false, None),
            (0, 400, true, None),
            (-1000, 2000, true, Some(1500)),
        ] {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            let hold = &p.judge.holds()[0];
            let (start, cut) = (hold.start, hold.release_ok + offset);
            let release = cut + edge.unwrap_or(0);
            let early = release < hold.release_ok;
            let look = |c: Vec3| HandPose {
                pos: [0.0, 1.6, 0.0],
                rot: math::quat_look([c.x, c.y - 1.6, c.z]),
                valid: true,
            };
            p.shoot(start, Hand::Right, look(p.judge.hold_cursor(hold, start)), 0.0, &mut cues);
            p.update(start, 0.0, &mut cues);
            // Buffer aim on both sides of the cut. Only the first belongs
            // to the hold, even after song time reaches the second again.
            for shown in [cut - 1, cut + 500] {
                let hp = look(p.judge.hold_cursor(&p.judge.holds()[0], shown));
                p.hold_input(cut, shown, [false, true], &[HandPose::default(), hp], [None; 2]);
            }
            p.update(cut, 0.0, &mut cues);
            p.replay.record_pause(cut);
            p.resume_holds(cut);
            let polls = [0, cut - 1].into_iter().chain(regrip.then_some(cut)).chain([cut + lag, 210_000]);
            for now in polls {
                let held = [false, regrip && now == cut];
                let stamp = edge.filter(|_| now == cut + lag).map(|_| release);
                p.hold_input(now, now, held, &[HandPose::default(); 2], [None, stamp]);
                p.update(now, 0.0, &mut cues);
            }
            assert_eq!(p.score.holds_broken, u32::from(early));
            let file = Replay::from_bytes(&p.replay.to_bytes()).unwrap();
            let releases = file.inputs.iter().filter(|i| i.kind == InputKind::Release).map(|i| i.frame);
            assert!(releases.eq([release]));
            let aims = file.inputs.iter().filter(|i| i.kind == InputKind::Aim).map(|i| i.frame);
            assert!(aims.eq([cut - 1]));
            let (score, outcomes) = file.play_back(&chart).unwrap();
            assert_eq!(score.score, p.score.score);
            for step in [400, 533, 667, 12_000] {
                let mut watch = Play::with_arena(&chart, RATE, file.arena());
                let mut next = 0;
                let mut seen = Vec::new();
                for now in (0..=220_000).step_by(step) {
                    watch.watch(&file.inputs, &mut next, now, 0.0, &mut cues);
                    seen.extend_from_slice(watch.outcomes());
                }
                assert_eq!(seen, outcomes, "step {step}");
                assert_eq!(watch.score.score, p.score.score);
            }
        }
    }

    /// A fast hold (4 columns = 48 degrees in half a second) tracked exactly
    /// where its cursor is drawn: every aim sample is judged against the
    /// cursor at the frame it was drawn for, so neither the 50 ms input grace
    /// nor the display lead puts the ray ~0.6 m off the cursor at 7 m.
    #[test]
    fn exact_tracking_of_a_fast_hold_never_leaves_the_tube() {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nhold 960 1 R b2 dur=480 path=b2>f2\ntap 3840 2 any d2\n";
        let chart = Chart::parse(src).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let mut cues = Vec::new();
        let head = p.judge.targets()[0].frame;
        let origin = [0.0, 1.6, 0.0];
        let look = |c: [f32; 3]| HandPose { pos: origin, rot: math::quat_look([c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]]), valid: true };
        let mut hands = [HandPose::default(); 2];
        let end = p.judge.holds()[0].end;
        let lead = 1_440;
        let mut f = head - 48_000;
        while f < 200_000 {
            if f >= head && f - 533 < head {
                p.shoot(head, Hand::Right, look(a(p.judge.position(&p.judge.targets()[0], head))), 0.0, &mut cues);
            }
            let held = f >= head && f < end + 2_000;
            // Hands are located for the display 30 ms ahead, where the cursor is drawn.
            let shown = f + lead;
            hands[1] = look(a(p.judge.hold_cursor(&p.judge.holds()[0], shown)));
            p.hold_input(f, shown, [false, held], &hands, [None, None]);
            p.update(f, f as f64 / RATE as f64, &mut cues);
            f += 533;
        }
        assert!(p.finished());
        assert_eq!((p.score.holds_broken, p.score.ticks_dropped), (0, 0), "{:?}", p.score);
        assert!(p.score.ticks_held >= 2, "{:?}", p.score);
        // Aim samples go to the judge late_grace late, each with its own frame.
        let aims: Vec<i64> = p.replay.inputs.iter().filter(|i| i.kind == InputKind::Aim).map(|i| i.frame).collect();
        assert!(aims.len() > 20 && aims.windows(2).all(|w| w[1] - w[0] == 533), "{aims:?}");
        let (back, _) = p.replay.play_back(&chart).unwrap();
        assert_eq!(back.score, p.score.score, "replay reproduces the run");
    }

    #[test]
    fn song_hints_belong_to_the_player_and_begin_at_spawn() {
        use pulsefire_game::tutorial::{stage_chart, Stage};
        let mut profile = pulsefire_game::Profile::default();
        let mut scene = Scene::default();
        for (stage, bit) in [(Stage::Holds, 1), (Stage::Twins, 2), (Stage::Tough, 4)] {
            let chart = stage_chart(stage, 2);
            for first in [true, false] {
                let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
                let frame = p.judge.targets()[0].frame - p.judge.approach_frames();
                p.hints(frame - 1, &mut profile.hints, &mut scene);
                assert!(!p.showed_hint());
                p.hints(frame, &mut profile.hints, &mut scene);
                assert_eq!(p.showed_hint(), first);
                profile = pulsefire_game::Profile::parse(&profile.to_text()).unwrap();
                assert_ne!(profile.hints & bit, 0);
            }
        }
    }

    #[test]
    fn holds_follow_trigger_and_aim_and_draw_a_tube() {
        let (p, scene) = run_hold(100_000);
        assert_eq!((p.score.ticks_held, p.score.holds_broken), (4, 0), "{:?}", p.score);
        assert!(p.end_mark.is_some() && p.first_break.is_none());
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
        assert!(p.first_break.is_some() && p.end_mark.is_none());
        assert_eq!(p.score.holds_broken, 1);
    }

    #[test]
    fn mono_rear_sights_match_the_target_side_in_menus_and_play() {
        let mut p = play();
        let colour = [0.73; 3];
        p.view.hands = [colour; 2];
        for h in 0..2 {
            let mut hands = [HandPose::default(); 2];
            hands[h] = HandPose { pos: [0.0; 3], rot: QUAT_ID, valid: true };
            for menu in [true, false] {
                let mut sc = Scene::default();
                if menu {
                    ambient_scene(&mut sc, 0.0, None, &hands, &p.view, false);
                } else {
                    p.build_scene(0, 0.0, 0.0, &hands, &mut sc);
                }
                let mut posts = sc.lists[MeshId::Cube as usize].iter().filter(|m| {
                    m.color[..3] == colour && m.pos[1] == 2.0 * GUN_VOXEL && m.scale[..3] == [GUN_VOXEL; 3]
                });
                let post = posts.next().unwrap();
                assert_eq!(post.pos[0], [-GUN_VOXEL, GUN_VOXEL][h]);
                assert!(post.pos[2] > 0.0 && posts.next().is_none());
            }
        }
    }

    #[test]
    fn recoil_moves_the_gun_but_never_the_sight() {
        let hand = HandPose { pos: [0.2, 1.3, -0.3], rot: math::quat_axis_angle([0.0, 1.0, 0.0], 0.3), valid: true };
        let draw = |kick: f32| {
            let mut sc = Scene::default();
            blaster(&mut sc, &hand, 1, RIGHT_COLOUR, GunLook { kick, sight: 0.35, ..GunLook::default() });
            let mut cubes = std::mem::take(&mut sc.lists[MeshId::Cube as usize]);
            let sight = cubes.pop().unwrap();
            (cubes, sight)
        };
        let ((still, sight), (kicked, held)) = (draw(0.0), draw(1.0));
        assert_eq!((sight.pos, sight.rot, sight.scale), (held.pos, held.rot, held.scale));
        let rise = barrel_tip(&recoiled(&hand, 1.0))[1] - barrel_tip(&hand)[1];
        assert!((0.005..0.03).contains(&rise), "muzzle rises {rise} m");
        for (a, b) in still.iter().zip(&kicked) {
            let d: f32 = (0..3).map(|i| (a.pos[i] - b.pos[i]).powi(2)).sum::<f32>().sqrt();
            assert!(d > 0.001 && d < 0.06, "voxel moved {d} m");
        }
        assert_eq!(recoiled(&hand, 0.0).pos, hand.pos);
    }

    #[test]
    fn the_sight_strip_goes_out_from_a_hit_in_a_dithered_checker_of_tone_steps() {
        let hand = HandPose { pos: [0.0; 3], rot: QUAT_ID, valid: true };
        let tone = |j: usize| SIGHT_REST + (1.0 - SIGHT_REST) * j as f32 / torn_tone::STEPS;
        let tones: Vec<f32> = (0..=4).map(tone).collect();
        for model in 0..blaster::MODELS.len() as u8 {
            let m = blaster::model(model);
            let sights: Vec<(usize, usize)> = (0..blaster::ROWS)
                .flat_map(|r| (0..blaster::COLS).map(move |c| (r, c)))
                .filter(|&(r, c)| m.sides[r][c] == b's' || m.middle[r][c] == b's')
                .collect();
            assert!(sights.len() >= 2, "model {model}");
            let (mut last, mut mixed, mut seen) = (vec![f32::MAX; sights.len()], 0, Vec::new());
            for s in 0..=150 {
                let flash = 1.0 - s as f32 / 150.0;
                let mut sc = Scene::default();
                blaster(&mut sc, &hand, 0, LEFT_COLOUR, GunLook { flash, model, ..GunLook::default() });
                // Every glow drawn in the hand's colour is a sight tone, the
                // barrel's own levels, or lit.
                for c in sc.lists[MeshId::Cube as usize].iter().filter(|c| c.color[..3] == LEFT_COLOUR) {
                    let e = c.color[3];
                    assert!(tones.iter().chain(&[0.45, 0.6]).any(|t| (t - e).abs() < 1e-6), "model {model} at {flash}: {e}");
                }
                let now: Vec<f32> = sights.iter().map(|&(r, c)| sight_glow(r, c, flash)).collect();
                for (i, (&g, &(r, c))) in now.iter().zip(&sights).enumerate() {
                    let old = SIGHT_REST + (1.0 - SIGHT_REST) * flash;
                    assert!((g - old).abs() <= 0.65 * 0.19, "model {model} at {flash}: {g} vs {old}");
                    assert!(g <= last[i], "never brightens");
                    last[i] = g;
                    // Neighbours along the strip are never more than one tone apart.
                    if let Some(j) = sights.iter().position(|&n| n == (r, c + 1)) {
                        assert!((g - now[j]).abs() <= (1.0 - SIGHT_REST) / torn_tone::STEPS + 1e-6);
                    }
                }
                if now.iter().any(|&g| g != now[0]) {
                    mixed += 1;
                }
                if seen.last() != Some(&now[0]) {
                    seen.push(now[0]);
                }
            }
            assert_eq!(seen, [tone(4), tone(3), tone(2), tone(1), tone(0)], "model {model}: each tone once, then rest");
            // Two tones side by side for about half the flash: a checker, not bands.
            assert!((40..110).contains(&mixed), "model {model}: {mixed} ms mixed");
            assert_eq!(sight_glow(0, 0, 0.0), SIGHT_REST, "rest is unchanged");
        }
    }

    #[test]
    fn the_gun_ends_at_its_muzzle_and_stays_small() {
        let hand = HandPose { pos: [0.0; 3], rot: QUAT_ID, valid: true };
        for model in 0..blaster::MODELS.len() as u8 {
            let mut sc = Scene::default();
            blaster(&mut sc, &hand, 0, LEFT_COLOUR, GunLook { model, ..GunLook::default() });
            let cubes = &sc.lists[MeshId::Cube as usize];
            assert!((80..130).contains(&cubes.len()), "{} voxels", cubes.len());
            let front = cubes.iter().map(|c| c.pos[2] - c.scale[2] * 0.5).fold(f32::MAX, f32::min);
            assert!((front - barrel_tip(&hand)[2]).abs() < 1e-4, "{front}");
            let barrel: Vec<_> = cubes.iter().filter(|c| c.pos[0] == 0.0 && c.color[..3] == LEFT_COLOUR).collect();
            assert_eq!(barrel.len(), GUN_BARREL);
            assert!(barrel.iter().all(|c| c.pos[1] == 0.0), "on the aim line");
            assert!(cubes.iter().all(|c| c.pos[1] <= 2.0 * GUN_VOXEL), "nothing up in the line of sight");
        }
    }

    #[test]
    fn paused_scene_draws_blasters_without_sights() {
        let p = play();
        let hands = [HandPose { pos: [0.0, 1.3, -0.2], rot: QUAT_ID, valid: true }; 2];
        let free = |sc: &Scene| sc.lists[MeshId::Cube as usize].iter().filter(|c| (c.scale[2] - 6.0).abs() < 1e-6 && (c.scale[0] - 0.0025).abs() < 1e-6).count();
        let (mut on, mut off) = (Scene::default(), Scene::default());
        p.build_scene_with(0, 0.0, 0.0, None, true, &hands, &mut on);
        p.build_scene_with(0, 0.0, 0.0, None, false, &hands, &mut off);
        assert_eq!(free(&on), 2);
        assert_eq!(free(&off), 0);
        assert_eq!(on.lists[MeshId::Cube as usize].len(), off.lists[MeshId::Cube as usize].len() + 2, "only the sights differ");
    }

    #[test]
    fn held_free_sight_fades_in_as_the_aim_drifts_to_the_tube_edge() {
        let o = Vec3 { x: 0.0, y: 1.6, z: 0.0 };
        let fwd = Vec3 { x: 0.0, y: 0.0, z: -1.0 };
        // 7 m ahead, 0.3 m to the side: 0.3 m from the ray; behind the origin: distance to it.
        assert!((ray_point_dist(o, fwd, Vec3 { x: 0.3, y: 1.6, z: -7.0 }) - 0.3).abs() < 1e-5);
        assert!((ray_point_dist(o, fwd * 2.0, Vec3 { x: 0.0, y: 1.6, z: 2.0 }) - 2.0).abs() < 1e-5);
        assert_eq!(held_sight_alpha(0.0), 0.0);
        assert_eq!(held_sight_alpha(0.4), 0.0);
        assert!((held_sight_alpha(0.9) - SIGHT_ALPHA).abs() < 1e-6);
        assert!((held_sight_alpha(3.0) - SIGHT_ALPHA).abs() < 1e-6);
        let mut last = 0.0;
        for i in 0..=20 {
            let a = held_sight_alpha(0.4 + 0.025 * i as f32);
            assert!(a >= last, "monotonic");
            last = a;
        }
    }

    #[test]
    fn reduced_motion_tracks_the_hold_without_tick_flashes() {
        let mut p = Play::new(&Chart::parse(HOLD_CHART).unwrap(), RATE, [0.0, 1.6, 0.0]);
        p.view.reduce_motion = true;
        let h = &p.judge.holds()[0];
        let (head, tick) = (h.start, h.ticks[0]);
        let pos = a(p.judge.arena.head);
        let aim = |c: Vec3| HandPose { pos, rot: math::quat_look(a(c - v(pos))), valid: true };
        let mut cues = Vec::new();
        p.shoot(head, Hand::Right, aim(p.judge.hold_cursor(h, head)), 0.0, &mut cues);
        p.update(head, 0.0, &mut cues);
        let mut scene = Scene::default();
        let mut locks = Vec::new();
        for f in [head, tick - 1, tick] {
            scene.clear();
            let cursor = p.judge.hold_cursor(&p.judge.holds()[0], f);
            let hands = [HandPose::default(), aim(cursor)];
            p.build_scene(f, f as f64 / RATE as f64, 0.0, &hands, &mut scene);
            let cubes = &scene.lists[MeshId::Cube as usize];
            let lock = cubes.iter().find(|c| c.scale[0] == SIGHT_LOCK_W).unwrap();
            assert_eq!(lock.color[3], 0.6 * HOLD_REST);
            locks.push(lock.pos);
            let mut path = cubes.iter().filter(|c| c.scale[0] == 0.05 && c.scale[1] == 0.05 && c.color[..3] == p.view.hands[1]);
            assert_eq!(path.clone().count(), 12);
            assert!(path.all(|c| c.color[3] == HOLD_REST));
        }
        assert_ne!(locks[0], locks[2]);
    }

    #[test]
    fn a_waiting_holds_body_breathes_on_the_beat_and_keeps_its_path() {
        let chart = Chart::parse(HOLD_CHART).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let h = p.judge.holds()[0].clone();
        let frame = h.start - p.judge.approach_frames() / 2;
        let mut cues = Vec::new();
        p.update(frame, 0.0, &mut cues);
        // The joints sit half way between the path's 12 samples, head first.
        let mids: Vec<[f32; 3]> = (1..=12)
            .map(|k| {
                let (a0, a1) = (a(p.judge.hold_point(&h, (k - 1) as f32 / 12.0)), a(p.judge.hold_point(&h, k as f32 / 12.0)));
                [0, 1, 2].map(|i| (a0[i] + a1[i]) / 2.0)
            })
            .collect();
        let joints = |p: &Play, beat: f64| -> Vec<[f32; 3]> {
            let mut scene = Scene::default();
            p.build_scene(frame, frame as f64 / RATE as f64, beat, &[HandPose::default(); 2], &mut scene);
            let cubes = &scene.lists[MeshId::Cube as usize];
            mids.iter()
                .map(|m| {
                    let c = cubes.iter().find(|c| c.pos[..3] == m[..] && c.scale[0] > 0.05).expect("a joint on every mid");
                    [c.scale[0], c.scale[1], c.scale[2]]
                })
                .collect()
        };
        let on_beat = joints(&p, 8.05);
        let later = joints(&p, 8.25);
        // Just after the beat the joint behind the head swells; a quarter beat
        // on, the crest is half way down. Lengths never change, only widths.
        assert!(on_beat[0][0] > later[0][0] * 1.1, "head joint swells on the beat: {:?} {:?}", on_beat[0], later[0]);
        assert!(later[5][0] > on_beat[5][0] * 1.1, "crest half way down a quarter beat on");
        for (x, y) in on_beat.iter().zip(&later) {
            assert_eq!(x[2], y[2], "length along the path stays");
            assert_eq!(x[0], x[1]);
        }
        // Reduce Motion holds the body still whatever the beat.
        p.view.reduce_motion = true;
        assert_eq!(joints(&p, 8.0), joints(&p, 8.25));
    }

    #[test]
    fn held_hold_locks_the_sight_and_pulses_the_beam_on_ticks() {
        let is_lock = |c: &&Instance| (c.scale[0] - SIGHT_LOCK_W).abs() < 1e-6 && (c.scale[1] - SIGHT_LOCK_W).abs() < 1e-6;
        // Mid-hold (frame 72 000, held to 100 000): one locked sight, for the right hand.
        let (p, scene) = run_hold(100_000);
        let locks: Vec<_> = scene.lists[MeshId::Cube as usize].iter().filter(is_lock).collect();
        assert_eq!(locks.len(), 1, "one locked sight");
        let right = p.view.hands[1];
        assert_eq!(&locks[0].color[..3], &right[..], "in the holding hand's colour");
        // The holding hand aims at the cursor: its free sight is hidden, not drawn beside the lock.
        let is_free = |c: &&Instance| (c.scale[0] - 0.0025).abs() < 1e-6 && (c.scale[2] - 6.0).abs() < 1e-6;
        assert_eq!(scene.lists[MeshId::Cube as usize].iter().filter(is_free).count(), 0, "free sight hidden while locked on the cursor");
        // After the hold: no lock, and both free sights are back at full opacity.
        let hands = [HandPose { pos: [0.0, 1.6, 0.0], rot: QUAT_ID, valid: true }; 2];
        let mut after = Scene::default();
        p.build_scene(200_000, 200_000.0 / RATE as f64, 0.0, &hands, &mut after);
        assert_eq!(after.lists[MeshId::Cube as usize].iter().filter(is_lock).count(), 0);
        let free: Vec<_> = after.lists[MeshId::Cube as usize].iter().filter(is_free).collect();
        assert_eq!(free.len(), 2);
        assert!(free.iter().all(|c| (c.color[3] - SIGHT_ALPHA).abs() < 1e-6));
        // Beam: flashes to 1.0 on the head and on each judged tick, back to 0.7 within about 0.2 s.
        let mut h = p.judge.holds()[0].clone();
        h.next_tick = 0;
        assert!((hold_beam_bright(&h, h.start, RATE) - 1.0).abs() < 1e-6);
        assert!(hold_beam_bright(&h, h.start + RATE as i64 / 5, RATE) < 0.71);
        h.next_tick = 1;
        let tick = h.ticks[0];
        assert!((hold_beam_bright(&h, tick, RATE) - 1.0).abs() < 1e-6);
        assert!(hold_beam_bright(&h, tick + RATE as i64 / 25, RATE) < hold_beam_bright(&h, tick + RATE as i64 / 100, RATE));
        assert!((hold_beam_bright(&h, tick - 100, RATE) - 1.0).abs() < 1e-6, "drawn ahead of the judge: no negative age");
        // The display runs ahead of the judge: while the hold is held and on
        // the cursor, the next (not yet judged) tick flashes on its own frame.
        let next = h.ticks[1];
        h.state = HoldState::Active { hand: Hand::Right, released: false };
        h.out_since = None;
        assert!((hold_beam_bright(&h, next, RATE) - 1.0).abs() < 1e-6, "pending tick flashes when the display reaches it");
        assert!(hold_beam_bright(&h, next - 1, RATE) < 0.75, "not before its frame");
        // Aim out of the tube (heading for a break): no anticipated flash.
        h.out_since = Some(next - 100);
        assert!(hold_beam_bright(&h, next, RATE) < 0.75);
    }

    #[test]
    fn chimes_climb_with_the_last_drops_key_and_come_back_on_a_rewind() {
        let song = pulsefire_audio::song::Song::generate(pulsefire_audio::song::find("static-bloom").unwrap());
        let mut p = Play::new(&song.chart(Difficulty::Easy), 48_000, [0.0, 1.6, 0.0]);
        p.tune(&Arc::new(song.hit_notes(48_000)));
        let drop = song.tempo.tick_to_frame(song.last_drop_tick().unwrap(), 48_000);
        let home = SfxCmd::milestone_key("static-bloom");
        let mut cues = Vec::new();
        for (frame, key) in [(0, home), (drop - 1, home), (drop, home + 2), (drop - 1, home)] {
            p.continue_update(frame, 0.0, &mut cues);
            assert_eq!(p.milestone_key, key, "frame {frame}");
        }
    }

    #[test]
    fn spring_settles_fast_and_combo_milestones_match_design() {
        assert_eq!(spring_release(0.0), 1.0);
        assert_eq!(spring_release(-0.01), 0.0);
        assert_eq!(spring_release(f32::NAN), 0.0);
        assert_eq!(spring_release((10.0 - f64::MIN) as f32), 0.0, "never-fired hand");
        // Within 5% by ~85 ms (GAME_DESIGN §8), bounded overshoot, never blows up.
        for ms in 85..1000 {
            assert!(spring_release(ms as f32 / 1000.0).abs() < 0.05, "{ms} ms");
        }
        for ms in 0..85 {
            let x = spring_release(ms as f32 / 1000.0);
            assert!(x.is_finite() && x > -0.1 && x <= 1.0, "{ms} ms: {x}");
        }
        assert!(combo_milestone(24, 25) && combo_milestone(49, 51) && combo_milestone(99, 100) && combo_milestone(299, 300));
        assert!(!combo_milestone(25, 26) && !combo_milestone(100, 0) && !combo_milestone(60, 99) && !combo_milestone(0, 0));
    }

    /// First single tap/colour note at or after index `from`.
    fn plain(p: &Play, from: usize) -> usize {
        (from..p.judge.targets().len())
            .find(|&i| {
                let t = p.judge.targets()[i];
                t.role == Role::Note && t.kind != NoteKind::Mine
            })
            .unwrap()
    }

    /// Gem instance closest to `p` in the scene.
    fn nearest_gem(scene: &Scene, p: [f32; 3]) -> [f32; 3] {
        let d = |g: &Instance| (0..3).map(|k| (g.pos[k] - p[k]).powi(2)).sum::<f32>();
        let g = bodies(scene).min_by(|x, y| d(x).total_cmp(&d(y))).unwrap();
        [g.pos[0], g.pos[1], g.pos[2]]
    }

    #[test]
    fn judge_overlay_draws_judged_volumes_and_the_window_strip_only_when_on() {
        // Rings at the judged radius (assist doubles notes, not mines, and adds
        // a dim plain ring); the strip shows each press at its frame. Turning
        // it on never changes what is judged.
        let song = Song::generate(find("first-light").unwrap());
        let chart = song.chart(Difficulty::Normal);
        let hands = [HandPose { pos: [0.2, 1.3, -0.3], rot: QUAT_ID, valid: true }; 2];
        for assist in [false, true] {
            let mut p = Play::with_arena(&chart, RATE, Arena { assist, ..Arena::default() });
            let i = plain(&p, 0);
            let tg = p.judge.targets()[i];
            let frame = tg.frame - RATE as i64 / 4;
            let scene = |p: &Play| {
                let mut sc = Scene::default();
                p.build_scene(frame, 1.0, 0.0, &hands, &mut sc);
                sc
            };
            let off = scene(&p);
            p.view.overlay = true;
            let on = scene(&p);
            let rings = |sc: &Scene| sc.lists[MeshId::Ring as usize].iter().map(|r| r.scale[0]).collect::<Vec<_>>();
            let added = rings(&on).split_off(rings(&off).len());
            let hit = p.judge.hit_radius(&tg);
            let plain_r = p.judge.radius * tg.radius_scale;
            assert!(added.iter().any(|&r| (r - hit).abs() < 1e-5), "assist {assist}: ring at the judged radius {hit}: {added:?}");
            assert_eq!(added.iter().any(|&r| (r - plain_r).abs() < 1e-5 && assist), assist, "dim plain ring only with assist: {added:?}");
            if assist {
                assert!((hit - 2.0 * plain_r).abs() < 1e-5);
            }
            for (k, m) in [MeshId::Gem, MeshId::Spike].into_iter().enumerate() {
                assert_eq!(off.lists[m as usize].len(), on.lists[m as usize].len(), "mesh {k}: targets drawn the same");
            }
            // A press 20 ms late shows as a tick 20 ms right of the note's bar.
            let late = tg.frame + RATE as i64 * 20 / 1000;
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            p.shoot(late, hand, aim_at(&p, i, late), 1.0, &mut Vec::new());
            let mut sc = Scene::default();
            p.build_scene(tg.frame, 1.0, 0.0, &hands, &mut sc);
            let cubes = &sc.lists[MeshId::Cube as usize];
            let k = p.hud_scale();
            let sized = |c: &&Instance, s: [f32; 3]| (0..3).all(|i| (c.scale[i] - s[i] * k).abs() < 1e-6);
            let tick = cubes.iter().find(|c| sized(c, [0.018, 0.3, 0.01])).expect("press tick");
            let now = cubes.iter().find(|c| sized(c, [0.012, 0.22, 0.01])).expect("NOW line");
            let per_s = 3.6 * HUD_K * k / (OVERLAY_PAST + OVERLAY_FUTURE);
            assert!((tick.pos[0] - now.pos[0] - 0.020 * per_s).abs() < 2e-3, "tick {:?} now {:?}", tick.pos, now.pos);
            assert!(now.pos[1] < p.hud_base()[1] - HUD_BOTTOM * k, "strip under the life bar");
            assert!(tick.pos[1] - tick.scale[1] / 2.0 >= HUD_FLOOR_CLEAR - 1e-4, "strip above the floor: {:?}", tick.pos);
        }
        // Same outcomes with the overlay on and off.
        let run = |overlay: bool| {
            let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            p.view.overlay = overlay;
            let mut cues = Vec::new();
            let mut sc = Scene::default();
            for k in 0..p.judge.targets().len().min(12) {
                let tg = p.judge.targets()[k];
                if tg.kind == NoteKind::Mine {
                    continue;
                }
                let hand = if tg.kind == NoteKind::Left { Hand::Left } else { Hand::Right };
                p.shoot(tg.frame, hand, aim_at(&p, k, tg.frame), 1.0, &mut cues);
                p.update(tg.frame + 1, 1.0, &mut cues);
                sc.clear();
                p.build_scene(tg.frame, 1.0, 0.0, &hands, &mut sc);
            }
            p.score.score
        };
        assert_eq!(run(false), run(true));
    }

    #[test]
    fn tracers_stop_at_the_hit_volume_including_aim_assist() {
        // A shot 1.5 drawn radii off centre at hit time: inside the assisted
        // (2x) volume, outside the plain one. With assist it hits and the
        // tracer ends beside the shell (its closest approach), not 40 m out;
        // without assist it strays and the tracer flies on. A replayed press
        // draws the same tracer.
        let song = Song::generate(find("first-light").unwrap());
        let chart = song.chart(Difficulty::Normal);
        for assist in [false, true] {
            let mut p = Play::with_arena(&chart, RATE, Arena { assist, ..Arena::default() });
            let i = plain(&p, 0);
            let tg = p.judge.targets()[i];
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            let centre = a(p.judge.position(&tg, tg.frame));
            let r = p.judge.radius * tg.radius_scale;
            let origin = [0.0, 1.6, 0.0];
            let aim = [centre[0] + 1.5 * r, centre[1], centre[2]];
            let pose = HandPose { pos: origin, rot: math::quat_look([aim[0] - origin[0], aim[1] - origin[1], aim[2] - origin[2]]), valid: true };
            let mut cues = Vec::new();
            p.shoot(tg.frame, hand, pose, 10.0, &mut cues);
            let to = p.tracers.last().unwrap().to;
            let gap = (0..3).map(|k| (to[k] - centre[k]).powi(2)).sum::<f32>().sqrt();
            let len = (0..3).map(|k| (to[k] - origin[k]).powi(2)).sum::<f32>().sqrt();
            if assist {
                assert!(gap > r && gap < 1.6 * r, "assisted tracer ends beside the shell: gap {gap}, r {r}");
            } else {
                assert!((len - 40.0).abs() < 1e-3, "plain tracer flies past: {len}");
            }
            // Replay feed of the same recorded press draws the same end point.
            let input = p.pending.last().copied().unwrap();
            let mut q = Play::with_arena(&chart, RATE, Arena { assist, ..Arena::default() });
            q.feed(input, 10.0, &mut cues);
            let qto = q.tracers.last().unwrap().to;
            assert!((0..3).all(|k| (qto[k] - to[k]).abs() < 1e-3), "replay tracer {qto:?} vs live {to:?}");
            p.update(tg.frame + 10, 10.0, &mut cues);
            assert_eq!(p.judge.state(i) != TargetState::Pending, assist, "assist {assist}: judged as a hit");
        }
        // A dead-centre shot ends at the centre.
        let mut p = Play::with_arena(&chart, RATE, Arena { assist: true, ..Arena::default() });
        let i = plain(&p, 0);
        let tg = p.judge.targets()[i];
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        let pose = aim_at(&p, i, tg.frame);
        p.shoot(tg.frame, hand, pose, 10.0, &mut Vec::new());
        let to = p.tracers.last().unwrap().to;
        let centre = a(p.judge.position(&tg, tg.frame));
        let gap = (0..3).map(|k| (to[k] - centre[k]).powi(2)).sum::<f32>().sqrt();
        assert!(gap < 1e-3, "at the centre: {gap}");
    }

    #[test]
    fn replay_recoils_only_the_recorded_blaster_and_repeats_the_graze() {
        let chart = Song::generate(find("first-light").unwrap()).chart(Difficulty::Normal);
        let mut live = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let i = plain(&live, 0);
        let f = live.judge.targets()[i].frame - i64::from(RATE) / 2;
        let pose = aim_at(&live, i, f);
        live.shoot(f, Hand::Right, pose, 1.0, &mut Vec::new());
        live.update(f, 1.0, &mut Vec::new());
        let kick = live.shell_offset(i, f);
        assert_ne!(kick, [0.0; 3]);

        for (ghost, calm) in [(true, false), (true, true), (false, false)] {
            let mut watch = Play::for_watch(&chart, live.replay.header, ghost);
            watch.view.reduce_motion = calm;
            let mut next = 0;
            watch.watch(&live.replay.inputs, &mut next, f, 1.0, &mut Vec::new());
            assert_eq!(watch.outcomes(), live.outcomes());
            assert_eq!(watch.last_shot[0], f64::MIN);
            assert_eq!(watch.last_shot[1] == 1.0, ghost);
            assert!((v(watch.shell_offset(i, f)) - v(kick)).len() < 1e-5);
            let mut scene = Scene::default();
            watch.build_scene(f, 1.01, 0.0, &[pose; 2], &mut scene);
            let arms = scene.lists[MeshId::Cube as usize].iter().filter(|c| c.scale[..3] == [STAR_M, 0.006, 0.006]);
            assert_eq!(arms.count(), if ghost && !calm { 2 } else { 0 });
        }
    }

    #[test]
    fn near_miss_knocks_the_shell_but_never_the_hit_volume() {
        let mut p = play();
        let i = plain(&p, 0);
        let tg = p.judge.targets()[i];
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        // Early shot (outside every window) that grazes 1.2 radii from the centre.
        let f = tg.frame - RATE as i64 / 2;
        let centre = a(p.judge.position(&tg, f));
        let r = p.judge.radius * tg.radius_scale;
        let origin = [0.0, 1.6, 0.0];
        let aim = [centre[0] + 1.2 * r, centre[1], centre[2]];
        let pose = HandPose { pos: origin, rot: math::quat_look([aim[0] - origin[0], aim[1] - origin[1], aim[2] - origin[2]]), valid: true };
        let mut cues = Vec::new();
        p.shoot(f, hand, pose, 10.0, &mut cues);
        p.update(f, 10.0, &mut cues);
        assert_eq!(p.judge.state(i), TargetState::Pending, "a graze is not a hit");
        assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)), "stray clink");
        assert!(cues.contains(&Cue::Haptic { hand: hand as usize, amplitude: 0.20, ms: 8 }));
        let hands = [HandPose::default(); 2];
        let mut scene = Scene::default();
        p.build_scene(f, 10.0, 0.0, &hands, &mut scene);
        let g = nearest_gem(&scene, centre);
        let off = ((g[0] - centre[0]).powi(2) + (g[1] - centre[1]).powi(2) + (g[2] - centre[2]).powi(2)).sqrt();
        assert!((off - KICK_M).abs() < 1e-3, "kicked {off} m");
        // Pushed away from the ray (to -x here) and along the shot (away from the player).
        assert!(g[0] < centre[0] && g[2] < centre[2], "{g:?} vs {centre:?}");
        // The judge's position is untouched, and the shell is home within
        // ~100 ms of song time.
        assert_eq!(a(p.judge.position(&tg, f)), centre);
        scene.clear();
        let later = f + RATE as i64 / 10;
        let centre = a(p.judge.position(&tg, later));
        p.build_scene(later, 10.1, 0.0, &hands, &mut scene);
        let g = nearest_gem(&scene, centre);
        assert!(((g[0] - centre[0]).powi(2) + (g[2] - centre[2]).powi(2)).sqrt() < 0.003);
        // Stacked kicks never exceed the cap.
        for k in 0..8 {
            p.shoot(f, hand, pose, 20.0 + k as f64 * 0.001, &mut cues);
        }
        assert!(math::normalize(p.shell_offset(i, f)).iter().all(|c| c.is_finite()));
        let o = p.shell_offset(i, f);
        assert!((o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt() <= KICK_CAP_M + 1e-5);
        // A shot straight through the shell still hits at hit time.
        let pose = aim_at(&p, i, tg.frame);
        p.shoot(tg.frame, hand, pose, 21.0, &mut cues);
        p.update(tg.frame + 10, 21.0, &mut cues);
        assert_ne!(p.judge.state(i), TargetState::Pending);
        assert_eq!(p.score.miss, 0);
    }

    #[test]
    fn a_pause_holds_a_knocked_shell_and_the_count_in_does_not_knock_it_again() {
        let secs = |s: f64| (s * f64::from(RATE)) as i64;
        let len = |o: [f32; 3]| dot3(o, o).sqrt();
        let mut p = play();
        let i = plain(&p, 0);
        let tg = p.judge.targets()[i];
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        // An early graze, 1.2 radii off the centre: knocked, never hit.
        let f = tg.frame - RATE as i64 / 2;
        let centre = a(p.judge.position(&tg, f));
        let r = p.judge.radius * tg.radius_scale;
        let origin = [0.0, 1.6, 0.0];
        let aim = [centre[0] + 1.2 * r, centre[1], centre[2]];
        let pose = HandPose { pos: origin, rot: math::quat_look([aim[0] - origin[0], aim[1] - origin[1], aim[2] - origin[2]]), valid: true };
        p.shoot(f, hand, pose, 10.0, &mut Vec::new());
        // Paused 20 ms into the spring, then thirty seconds of menu.
        let paused = f + secs(0.02);
        p.update(paused, 10.02, &mut Vec::new());
        let held = p.shell_offset(i, paused);
        assert!(len(held) > 0.2 * KICK_M && len(held) < KICK_M, "mid-spring: {held:?}");
        p.update(paused, 40.0, &mut Vec::new());
        assert_eq!(p.kicks.len(), 1, "thirty seconds paused keep it");
        assert_eq!(p.shell_offset(i, paused), held, "and hold it");
        // The count-in plays back up to the pause, from before the graze:
        // drawn, the shell stays where the pause left it.
        for back in [secs(0.4), secs(0.01), 1] {
            p.update(paused - back, 41.0, &mut Vec::new());
            assert_eq!(p.kicks.len(), 1, "{back} frames back it is kept");
            let at = paused - back;
            let mut scene = Scene::default();
            p.build_scene(at, 41.0, 0.0, &[HandPose::default(); 2], &mut scene);
            let home = a(p.judge.position(&tg, at));
            let drawn = nearest_gem(&scene, home);
            let off = [drawn[0] - home[0], drawn[1] - home[1], drawn[2] - home[2]];
            assert!(len([off[0] - held[0], off[1] - held[1], off[2] - held[2]]) < 1e-4, "{back} frames back: drawn {off:?}, held {held:?}");
        }
        // Past the pause it springs home and is cleared in time.
        assert!(len(p.shell_offset(i, paused + secs(0.15))) < 0.003);
        p.update(f + secs(KICK_SECS + 0.01), 42.0, &mut Vec::new());
        assert!(p.kicks.is_empty());
        assert_eq!(p.judge.state(i), TargetState::Pending, "a graze is not a hit");
    }

    #[test]
    fn effects_are_the_same_at_90_and_120_hz() {
        // Same shots, different update cadence: the scene at a given display time matches.
        let run = |hz: i64| {
            let mut p = play();
            let mut cues = Vec::new();
            let tg = p.judge.targets()[plain(&p, 0)];
            let start = tg.frame - RATE as i64;
            let shot = tg.frame - RATE as i64 / 2;
            let probe = shot + RATE as i64 * 3 / 100;
            let mut f = start;
            let mut shot_done = false;
            let mut hands = [HandPose::default(); 2];
            while f < probe {
                let t = f as f64 / RATE as f64;
                if !shot_done && f >= shot {
                    let c = a(p.judge.position(&tg, shot));
                    let o = [0.0, 1.6, 0.0];
                    let aim = [c[0] + p.judge.radius, c[1], c[2]];
                    hands[0] = HandPose { pos: o, rot: math::quat_look([aim[0] - o[0], aim[1] - o[1], aim[2] - o[2]]), valid: true };
                    p.shoot(shot, Hand::Left, hands[0], shot as f64 / RATE as f64, &mut cues);
                    shot_done = true;
                }
                p.update(f, t, &mut cues);
                f += RATE as i64 / hz;
            }
            let mut scene = Scene::default();
            p.build_scene(probe, probe as f64 / RATE as f64, 0.0, &hands, &mut scene);
            scene
        };
        let (a90, a120) = (run(90), run(120));
        assert!(bodies(&a90).eq(bodies(&a120)));
        assert_eq!(a90.lists[MeshId::Cube as usize], a120.lists[MeshId::Cube as usize], "blaster recoil");
    }

    #[test]
    fn misses_leave_sinking_ghosts_and_marks_hits_show_marks_and_rings() {
        let mut p = play();
        let mut cues = Vec::new();
        let hands = [HandPose::default(); 2];
        let mut scene = Scene::default();
        p.build_scene(-(RATE as i64), 0.0, 0.0, &hands, &mut scene);
        let empty_tiles = scene.lists[MeshId::Tile as usize].len();
        // Let the first target expire.
        let tg = p.judge.targets()[0];
        let mut f = tg.frame;
        while p.score.miss == 0 {
            f += 480;
            p.update(f, 1.0, &mut cues);
        }
        let ghost = p.fx.iter().find(|x| matches!(x.kind, FxKind::Ghost { .. })).copied().unwrap();
        assert!(p.fx.iter().any(|x| x.kind == FxKind::Mark(Judgement::Miss)));
        let felt = |c: &Cue| if let Cue::Haptic { amplitude, .. } = c { Some(*amplitude) } else { None };
        assert!(cues.iter().filter_map(felt).all(|a| a == 0.3) && cues.iter().any(|c| felt(c).is_some()), "a miss is a dull thud");
        scene.clear();
        p.build_scene(f, 1.1, 0.0, &hands, &mut scene);
        // Its blocks, by their distance from where it was: half way down at half life.
        let near = |c: &&Instance| (0..3).all(|k| (c.pos[k] - ghost.pos[k]).abs() < 0.45) && c.scale[0] == c.scale[1] && c.scale[0] == c.scale[2];
        let blocks: Vec<f32> = scene.lists[MeshId::Cube as usize].iter().filter(near).map(|c| ghost.pos[1] - c.pos[1]).collect();
        assert_eq!(blocks.len(), 8, "{blocks:?}");
        assert!((blocks.iter().sum::<f32>() / 8.0 - 0.15).abs() < 1e-3, "{blocks:?}");
        assert!(scene.lists[MeshId::Tile as usize].len() > empty_tiles + 10, "MISS text");
        p.update(f, 1.5, &mut cues);
        assert!(p.fx.is_empty());

        // A Perfect: mark, flash ring, the §8 haptic, and the combo swell at 25.
        let mut p = play();
        let mut cues = Vec::new();
        let i0 = plain(&p, 0);
        let tg = p.judge.targets()[i0];
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        p.shoot(tg.frame, hand, aim_at(&p, i0, tg.frame), 2.0, &mut cues);
        p.update(tg.frame + 10, 2.0, &mut cues);
        assert!(p.fx.iter().any(|x| x.kind == FxKind::Mark(Judgement::Perfect)));
        assert!(p.fx.iter().any(|x| matches!(x.kind, FxKind::Shock { .. })));
        assert_eq!(p.tracers.last().unwrap().hit, Some(2.0), "its tracer flares");
        assert!(cues.contains(&Cue::Haptic { hand: hand as usize, amplitude: 0.30, ms: 10 }));
        assert!(cues.contains(&Cue::Haptic { hand: hand as usize, amplitude: 0.9, ms: 25 }));
        p.score.combo = 24;
        let i1 = plain(&p, i0 + 1);
        let tg = p.judge.targets()[i1];
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        cues.clear();
        p.shoot(tg.frame, hand, aim_at(&p, i1, tg.frame), 3.0, &mut cues);
        p.update(tg.frame + 10, 3.0, &mut cues);
        assert_eq!(p.score.combo, 25);
        assert_eq!(cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Milestone)).count(), 1);
        assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Milestone && s.variant == SfxCmd::milestone_key("first-light"))));
        for hand in 0..2 {
            assert!(cues.contains(&Cue::Accent { hand, amplitude: 0.6 }));
        }
        assert_eq!(p.combo_swell, 3.0);
        // Marks are capped so a burst can't flood the instance budget.
        for k in 0..20 {
            p.push_fx(Fx { kind: FxKind::Mark(Judgement::Perfect), pos: [0.0, 1.6, -7.0], t0: 3.0 + k as f64 * 0.001, colour: [1.0; 3] });
        }
        assert!(p.fx.iter().filter(|x| matches!(x.kind, FxKind::Mark(_))).count() <= MAX_MARKS);
        scene.clear();
        p.build_scene(tg.frame, 3.02, 0.0, &hands, &mut scene);
        assert!(scene.len() < 2000, "instance budget: {}", scene.len());
    }

    #[test]
    fn two_hundred_lifts_the_triad_and_adds_one_optional_rim() {
        let mut p = play();
        let i = plain(&p, 0);
        let tg = p.judge.targets()[i];
        let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
        p.score.combo = 199;
        let mut cues = Vec::new();
        p.shoot(tg.frame, hand, aim_at(&p, i, tg.frame), 2.0, &mut cues);
        p.update(tg.frame + 10, 2.0, &mut cues);
        assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Milestone && s.variant == (p.milestone_key | SfxCmd::HIGH_OCTAVE))));
        let mut rings = |age, calm| {
            p.view.reduce_motion = calm;
            let mut sc = Scene::default();
            p.build_scene(tg.frame, 2.0 + age, 0.0, &[HandPose::default(); 2], &mut sc);
            sc.lists[MeshId::Shock as usize].len()
        };
        assert_eq!(rings(0.05, false), 3, "its own, the rim and the bullseye's spark");
        assert_eq!(rings(0.05, true), 0);
        assert_eq!(rings(0.25, false), 1);
        assert_eq!(rings(0.36, false), 0);
    }

    #[test]
    fn shock_rings_and_their_flash_fade_in_tone_steps_while_they_grow_smoothly() {
        let mut p = play();
        p.fx.clear();
        let at = [0.3, 1.9, -9.0];
        let secs = 0.4;
        p.push_fx(Fx { kind: FxKind::Shock { radius: 0.5, secs }, pos: at, t0: 1.0, colour: [0.8, 0.6, 0.2] });
        let near = |i: &Instance| (0..3).all(|c| (i.pos[c] - at[c]).abs() < 1e-5);
        let (mut levels, mut last_r) = (Vec::new(), 0.0);
        for s in 0..40 {
            // Between the steps: on one, the clock's rounding picks the side.
            let k = (s as f32 + 0.5) / 40.0;
            let mut sc = Scene::default();
            let t = 1.0 + secs as f64 * f64::from(k);
            p.fx_scene(t, false, &Grades::new(&p, t, p.judge.arena.head), &mut sc);
            let ring = sc.lists[MeshId::Shock as usize].iter().find(|i| near(i)).expect("ring drawn");
            assert!(ring.scale[0] > last_r, "{s}: the ring grows every frame");
            last_r = ring.scale[0];
            assert_eq!(ring.color[3], shock_tone::level(k), "{s}");
            let flash = sc.lists[MeshId::Glow as usize].iter().find(|i| near(i)).map_or(0.0, |i| i.color[3]);
            assert_eq!(flash, shock_tone::flash(k), "{s}");
            if levels.last() != Some(&ring.color[3]) {
                levels.push(ring.color[3]);
            }
        }
        assert_eq!(levels, shock_tone::LEVELS, "each level once, in order");
        // Gone at the end, and Reduce Motion still draws none.
        for (t, calm) in [(1.0 + secs as f64, false), (1.1, true)] {
            let mut sc = Scene::default();
            p.fx_scene(t, calm, &Grades::new(&p, t, p.judge.arena.head), &mut sc);
            assert!(!sc.lists[MeshId::Shock as usize].iter().any(|i| near(i)), "{t} {calm}");
        }
    }

    #[test]
    fn reduced_motion_counts_down_without_flashing_between_clicks() {
        let digits = |beat| {
            let mut sc = Scene::default();
            count_in_scene(&mut sc, &Arena::default(), beat, 4, true);
            sc.lists[MeshId::Tile as usize].clone()
        };
        assert_eq!(digits(0.0), digits(0.99));
        assert_eq!((digits(0.0).len(), digits(3.0).len()), (4, 2));
        assert!(digits(4.0).is_empty());
    }

    #[test]
    fn count_in_ring_closes_over_the_count_in_and_shows_beats_left() {
        let arena = Arena::default();
        let ring = |beats: f64| {
            let mut sc = Scene::default();
            count_in_scene(&mut sc, &arena, beats, 4, false);
            (sc.lists[MeshId::Ring as usize].first().map(|i| i.scale[0]), sc.lists[MeshId::Tile as usize].len())
        };
        assert_eq!(ring(-0.01), (None, 0), "nothing before");
        assert_eq!(ring(4.0), (None, 0), "nothing once play starts");
        let (r0, segs4) = ring(0.0);
        let (r_mid, segs1) = ring(3.5);
        let (r_end, _) = ring(3.999);
        assert!((r0.unwrap() - COUNT_IN_RING_M.0).abs() < 1e-4);
        assert!(r_mid.unwrap() < r0.unwrap() && r_end.unwrap() < r_mid.unwrap(), "shrinks");
        assert!((r_end.unwrap() - COUNT_IN_RING_M.1).abs() < 0.01, "lands on the beat play starts");
        // 7-segment "4" has 4 segments, "1" has 2.
        assert_eq!((segs4, segs1), (4, 2));
        // Behind the strike shell, straight ahead.
        let mut sc = Scene::default();
        count_in_scene(&mut sc, &arena, 1.0, 4, false);
        let p = sc.lists[MeshId::Ring as usize][0].pos;
        assert!((arena.head.z - p[2] - arena.strike) > 0.1 && (p[0] - arena.head.x).abs() < 1e-6);
    }

    /// Beat-sun brightness (its first bar) and the kick the biome's lights get.
    fn arena_levels(sc: &Scene) -> (f32, f32) {
        let sun = sc.lists[MeshId::Beam as usize].iter().find(|x| x.pos[2] == -48.0).unwrap().color[3];
        assert!(sc.ground.iter().all(|g| g.inst.pos[3] == sc.ground[0].inst.pos[3]));
        (sun, sc.ground[0].inst.pos[3])
    }

    #[test]
    fn pulse_track_holds_the_songs_accents_and_kicks() {
        let ppq = f64::from(pulsefire_core::tempo::PPQ);
        for id in ["first-light", "glasswork"] {
            let Some(spec) = find(id) else { continue };
            let song = Song::generate(spec);
            let track = PulseTrack::from_song(&song);
            let on = |v: &[f64], b: f64| v.binary_search_by(|x| x.total_cmp(&b)).is_ok();
            for e in song.events.iter().filter(|e| e.tick <= song.end_tick()) {
                let b = e.tick as f64 / ppq;
                if e.salience >= 3 {
                    assert!(on(track.accents(), b), "{id}: accent at beat {b}");
                }
                if e.instr == pulsefire_audio::synth::Instr::Kick && e.vel > 0.0 {
                    assert!(on(track.kicks(), b), "{id}: kick at beat {b}");
                }
            }
            assert!(track.accents().windows(2).all(|w| w[0] < w[1]) && track.kicks().windows(2).all(|w| w[0] < w[1]));
            // Accents are rarer than beats (GDD §8: salience-3 only), kicks
            // more common than accents.
            let beats = song.end_tick() as f64 / ppq;
            assert!(!track.accents().is_empty() && (track.accents().len() as f64) < 0.6 * beats, "{id}: {} accents in {beats} beats", track.accents().len());
            assert!(track.kicks().len() > track.accents().len() / 2, "{id}");
            // Peaks on an event, decays after, nothing before the first.
            let k = track.kicks()[3];
            assert_eq!(track.at(k).kick, 1.0);
            assert!(track.at(k + 0.25).kick < 0.2 || track.kicks().iter().any(|&x| x > k && x <= k + 0.25));
            let first = track.accents()[0].min(track.kicks()[0]);
            assert_eq!(track.at(first - 0.01), ArenaPulse::default());
        }
    }

    #[test]
    fn the_music_never_flashes_the_arena_more_than_three_times_a_second() {
        let mut quiet = 0;
        for spec in pulsefire_audio::song::CATALOGUE {
            let song = Song::generate(spec);
            let track = PulseTrack::from_song(&song);
            let mut lit: Vec<f64> = track.kicks().iter().chain(track.accents()).map(|b| song.tempo.tick_to_seconds((b * 480.0).round() as u64)).collect();
            lit.sort_by(f64::total_cmp);
            lit.dedup();
            assert!(lit.windows(super::FLASHES_A_SECOND + 1).all(|w| w[super::FLASHES_A_SECOND] - w[0] >= 1.0), "{}", spec.id);
            let kicks = song.events.iter().filter(|e| e.instr == pulsefire_audio::synth::Instr::Kick && e.vel > 0.0 && e.tick <= song.end_tick());
            let heard = kicks.map(|e| e.tick).collect::<std::collections::BTreeSet<_>>().len();
            assert!(track.kicks().len() * 10 >= heard * 8, "{}: {} of {heard} kicks light the land", spec.id, track.kicks().len());
            quiet += heard - track.kicks().len();
        }
        assert!(quiet > 0, "some song kicks faster than the lights may follow");
    }

    #[test]
    fn menus_ride_slowly_by_the_clock_whatever_plays() {
        use pulsefire_core::tempo::PPQ;
        let view = play().view;
        let none = [HandPose::default(); 2];
        let z = |t: f64, beat: Option<f64>| {
            let mut sc = Scene::default();
            ambient_scene(&mut sc, t, beat.map(|b| (b, None)), &none, &view, false);
            sc.ground[0].inst.pos[2]
        };
        // The land moves alike in silence, with music and across its wrap.
        // (A piece may leave and the next be first.)
        let step = |a: f32, b: f32| (b - a).rem_euclid(terrain::PIECE_M as f32);
        let moved = step(z(10.0, None), z(10.5, None));
        assert!(moved > 0.0);
        for (from, to) in [(100.0, 101.5), (127.9, 0.4)] {
            assert_eq!(step(z(10.0, Some(from)), z(10.5, Some(to))), moved);
        }
        let menu = f64::from(moved) / 0.5;
        for spec in pulsefire_audio::song::CATALOGUE {
            let song = Song::generate(spec);
            let way = |beat: u64| song.tempo.tick_to_seconds(beat * u64::from(PPQ));
            let longest = (0..song.end_tick() / u64::from(PPQ)).map(|b| way(b + 1) - way(b)).fold(0.0, f64::max);
            let play = terrain::RIDE_M_PER_BEAT / longest;
            assert!(menu <= 0.3 * play + 1e-3, "{}: {menu} m/s against {play}", spec.id);
        }
    }

    /// Comfort: between two frames the land moves as far as between the two
    /// before, in every song. Only a change of tempo may change its speed, in
    /// one step. Walls and beams come at that same speed.
    #[test]
    fn the_land_never_surges_within_a_beat() {
        use pulsefire_core::obstacle::{Kind, Obstacle};
        use pulsefire_core::tempo::PPQ;
        const HZ: f64 = 90.0;
        for spec in pulsefire_audio::song::CATALOGUE {
            let chart = Song::generate(spec).chart(Difficulty::Easy);
            let tempo = &chart.tempo;
            let p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            let z = |frame: i64| {
                let mut sc = Scene::default();
                let t = frame as f64 / f64::from(RATE);
                p.build_scene_with(frame, t, tempo.beat_at_seconds(t), None, false, &[HandPose::default(); 2], &mut sc);
                f64::from(sc.ground[0].inst.pos[2])
            };
            // Four bars from the count-in on, and four over each change.
            let changes = spec.tempo_changes.iter().map(|&(bar, _)| tempo.tick_to_seconds(u64::from(bar) * 4 * u64::from(PPQ)));
            let mut steps = 0;
            for from in std::iter::once(0.0).chain(changes) {
                let at = |i: i32| z(((from + f64::from(i) / HZ) * f64::from(RATE)).round() as i64);
                let run: Vec<f64> = (-180..360).map(at).collect();
                let moved: Vec<f64> = run.windows(2).map(|w| (w[1] - w[0]).rem_euclid(f64::from(terrain::PIECE_M))).collect();
                steps += moved.windows(2).filter(|w| (w[1] - w[0]).abs() > 1e-3).count();
            }
            // A change inside a frame's step shows in two of them.
            assert!(steps <= 2 * spec.tempo_changes.len(), "{}: {steps} changes of speed", spec.id);
            let wall = Obstacle::at(Kind::Beam, 16 * u64::from(PPQ), tempo, RATE, false).speed;
            let beat = tempo.tick_to_seconds(17 * u64::from(PPQ)) - tempo.tick_to_seconds(16 * u64::from(PPQ));
            assert!((f64::from(wall) - terrain::RIDE_M_PER_BEAT / beat).abs() < 1e-3, "{}: {wall} m/s", spec.id);
        }
    }

    /// RIDE SPEED slows the land of a song only: the pieces lie where half
    /// the beats would put them, and what is judged does not move.
    #[test]
    fn ride_speed_slows_the_land_and_nothing_else() {
        let scene = |ride: f32, beat: f64| {
            let mut p = play();
            p.view.ride = ride;
            let mut sc = Scene::default();
            let frame = (beat * 24_000.0) as i64;
            p.build_scene_with(frame, 0.0, beat, None, false, &[HandPose::default(); 2], &mut sc);
            (sc.ground.iter().map(|g| g.inst.pos).collect::<Vec<_>>(), crate::enemies::bodies(&sc).map(|b| b.pos).collect::<Vec<_>>())
        };
        let (full, targets) = scene(1.0, 6.0);
        let (half, same) = scene(0.5, 6.0);
        assert_ne!(full, half);
        assert_eq!(half, scene(1.0, 3.0).0);
        assert!(!targets.is_empty());
        assert_eq!(targets, same);
    }

    #[test]
    fn backdrop_flashes_on_accents_and_the_biome_on_kicks_only() {
        let view = play().view;
        let none = [HandPose::default(); 2];
        // Accent on beat 0, kicks on beats 0 and 2: beat 2 flashes the rims only.
        let track = PulseTrack { accents: vec![0.0], kicks: vec![0.0, 2.0], ..Default::default() };
        let draw = |beat: f64, track: Option<&PulseTrack>| {
            let mut sc = Scene::default();
            ambient_scene(&mut sc, 0.0, Some((beat, track)), &none, &view, false);
            arena_levels(&sc)
        };
        let (sun0, rim0) = draw(0.0, Some(&track));
        let (sun2, rim2) = draw(2.0, Some(&track));
        let (sun_mid, rim_mid) = draw(1.5, Some(&track));
        let rest = knobs::get(Knob::SunRest);
        let full = rest + knobs::get(Knob::SunFlash);
        assert!((sun0 - full).abs() < 1e-5 && (rim0 - 1.0).abs() < 1e-5, "{sun0} {rim0}");
        assert!(sun2 < rest + 0.001, "no accent on beat 2: backdrop calm ({sun2})");
        assert!((rim2 - 1.0).abs() < 1e-5, "kick on beat 2: rims flash ({rim2})");
        assert!(sun_mid < rest + 0.001 && rim_mid < 0.04);
        // No track (calibration, idle menus): every beat flashes both.
        let (sun, rim) = draw(2.0, None);
        assert!((sun - full).abs() < 1e-5 && (rim - 1.0).abs() < 1e-5);
        // Reduce motion: no flashes at all.
        let mut calm = view;
        calm.reduce_motion = true;
        let mut sc = Scene::default();
        ambient_scene(&mut sc, 0.0, Some((0.0, Some(&track))), &none, &calm, false);
        assert_eq!(arena_levels(&sc), (rest, 0.0));
    }
}
