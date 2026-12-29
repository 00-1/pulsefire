//! Procedural instruments and feedback sounds. Every sound is synthesised;
//! nothing is sampled. Voices are plain `Copy` structs living in fixed pools.

mod cues;
pub use cues::Charge;
mod gunship;
pub use gunship::Gunship;

use crate::kit::{self, Kit};
use crate::rng::Noise;
use core::f32::consts::{FRAC_PI_4, TAU};
use pulsefire_core::knobs::{self, Knob};

mod overhead;
mod rush;
mod smash;
pub mod thump;

/// Music instruments driven by the sequencer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Instr {
    Kick,
    Snare,
    Hat,
    OpenHat,
    Bass,
    Lead,
    Pad,
    /// Karplus-Strong plucked string.
    Pluck,
    /// Two-operator FM bell lead.
    Bell,
    /// Pulse-width-modulated lead through a resonant filter.
    Pulse,
    /// Detuned-saw "reese" bass (mono, glides).
    Reese,
    /// Three-burst hand clap.
    Clap,
    /// Filtered noise riser over the gate length (section transitions).
    Riser,
    /// Sub-bass drop on section downbeats.
    SubDrop,
    /// Long noise cymbal on phrase starts.
    Crash,
}

impl Instr {
    /// Monophonic instruments retrigger their running voice and glide.
    pub fn mono(self) -> bool {
        matches!(self, Instr::Bass | Instr::Reese)
    }
    /// Dips under each kick (`mixer`'s ducking bus).
    pub fn ducks(self) -> bool {
        matches!(self, Instr::Bass | Instr::Reese | Instr::Pad)
    }
    /// Amount sent to the stereo delay.
    pub fn send(self) -> f32 {
        match self {
            Instr::Bell => 0.35,
            Instr::Pluck => 0.3,
            Instr::Lead | Instr::Pulse | Instr::Riser => 0.25,
            Instr::Clap => 0.2,
            Instr::Pad => 0.15,
            Instr::Snare | Instr::Crash => 0.1,
            _ => 0.0,
        }
    }
    /// Amount sent to the shared room (`reverb`). The low end stays dry.
    pub fn room(self) -> f32 {
        match self {
            Instr::Pad => 0.3,
            Instr::Snare | Instr::Clap => 0.25,
            Instr::Bell | Instr::Pluck => 0.2,
            Instr::Lead | Instr::Pulse => 0.12,
            Instr::Crash | Instr::Riser => 0.1,
            Instr::Hat | Instr::OpenHat => 0.05,
            Instr::Kick | Instr::Bass | Instr::Reese | Instr::SubDrop => 0.0,
        }
    }
}

/// Karplus-Strong delay line length (supports >= 94 Hz at 48 kHz).
pub const KS_LEN: usize = 512;

/// Movement requested by an obstacle, in player space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObstacleCue {
    Left,
    Right,
    Duck,
    /// A slug is fired at the player.
    Slug,
}

/// Gameplay / UI feedback one-shots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    /// Dry click on every trigger edge (variant bit 0: 0 = left hand,
    /// pitched 10% lower, 1 = right; see [`Sfx::shot_variant`]).
    Shot,
    /// Bright ring for Perfect.
    HitPerfect,
    /// A glint two octaves over the target's note, on top of the hit, for a
    /// shot through its middle.
    Bullseye,
    /// One resonance plus a falling sine for Great (GAME_DESIGN §8).
    HitGreat,
    /// Falling sine plus filtered noise for Good (played 4 dB down).
    HitGood,
    /// Soft 300 -> 150 Hz down-sweep, no transient, for an expired note.
    /// A tuned variant adds the falling ring of a broken hold.
    Miss,
    /// Bitcrushed noise for shooting a mine (150 ms).
    MineHit,
    /// Rising accent on combo milestones (variant = step).
    Milestone,
    /// Menu focus moved: a 1200 Hz tick. [`Sfx::UI_EDGE`] makes it the
    /// dull 500 Hz bump of a stick pushed against the end of a list.
    UiMove,
    UiSelect,
    /// Results only, in the outro preview key.
    Reward(Reward),
    /// Calibration click; variant 1 = accented downbeat.
    Metronome,
    /// Dull clink for a shot that hit nothing (quieter and darker than a hit).
    Stray,
    /// Quiet filtered pulse on each held hold tick.
    HoldTick,
    /// Trigger drum, phrase answer or gated beam. All follow hit volume.
    Stroke { left: bool, layers: u8 },
    Answer,
    Beam { hand: u8, ms: u16 },
    /// The run has failed: a detuned buzz that sinks away (400 ms).
    Fail,
    /// Back out of danger: a rising fifth in the song's key (variant as
    /// [`Sfx::Milestone`]).
    Recover,
    /// A rounded whistle before the obstacle reaches the player.
    Obstacle(ObstacleCue),
    /// Air rushing by: a wall passed cleanly, or a beam overhead with its
    /// buzz sliding away ([`Sfx::whoosh_variant`]), in the biome's tone
    /// ([`Sfx::toned_whoosh`]).
    Whoosh,
    /// The boss comes up out of the valley: a growl that swells and climbs.
    BossRise,
    /// It got away: the growl falls and sinks with it.
    BossSink,
    /// A slug shot down.
    SlugPop,
    /// A splitter comes apart, on top of its hit.
    Split,
    /// A shot turned away by a shield, or the boss's armour giving
    /// ([`Sfx::BIG_CLANG`]).
    Clang,
    /// Overdrive (variant as [`Sfx::Milestone`]).
    Charge(Charge),
    /// What fires a slug comes in, or breaks.
    Gunship(Gunship),
    /// A wall, or a beam (`var` 1), closing in over the last beat before
    /// it reaches the player, ending as it arrives.
    Rush,
    /// A wall, or a beam, breaking on the player, under the mine's crunch
    /// ([`Sfx::smash_variant`]).
    Smash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reward {
    /// The numbers count up: quarter beats left until the grade.
    Tick(u8),
    /// The grade lands: a thud under the open chord.
    Grade,
    /// First, second or third star (0..3): root, fifth, octave.
    Star(u8),
    /// A better score, and nothing else new.
    Best,
    Medal,
    Unlock,
}

impl Reward {
    // One voice for the whole phrase. Each bell has its own short attack
    // and release, so the previous pitch can ring across the next strike.
    fn sample(self, root: f32, minor: f32, t: f32) -> f32 {
        let third = if minor > 0.5 { 1.1892071 } else { 1.2599211 };
        let fifth = 1.4983071;
        let bell = |start: f32, ratio: f32| {
            let age = t - start;
            if !(0.0..0.18).contains(&age) {
                return 0.0;
            }
            let phase = age * root * ratio;
            let env = (age / 0.003).min(1.0) * ((0.18 - age) / 0.025).min(1.0) * decay(age, if start < 0.24 { 0.040 } else { 0.065 });
            env * (sine(phase) + 0.24 * sine(phase * 2.0)) * 0.24
        };
        match self {
            Self::Tick(left) => {
                // Up the chord over the last beats, an octave under the bells.
                let ratio = match left {
                    0..=2 => 2.0,
                    3..=5 => fifth,
                    6..=8 => third,
                    _ => 1.0,
                };
                let env = (t / 0.002).min(1.0) * decay(t, 0.012);
                env * sine(t * root * ratio) * 0.3
            }
            Self::Grade => {
                // The thud falls from 130 to 50 Hz.
                let thud = sine(50.0 * t + 80.0 * 0.03 * (1.0 - decay(t, 0.03))) * decay(t, 0.09) * 0.55;
                let chord = sine(t * root) + sine(t * root * fifth) + 0.5 * sine(t * root * 2.0);
                (t / 0.002).min(1.0) * (thud + chord * decay(t, 0.11) * 0.13)
            }
            Self::Star(i) => bell(0.0, [1.0, fifth, 2.0][usize::from(i.min(2))]),
            Self::Best => bell(0.0, fifth) + bell(0.12, 2.0),
            Self::Medal => bell(0.0, fifth) + bell(0.08, third) + bell(0.16, fifth) + bell(0.24, 2.0),
            Self::Unlock => bell(0.0, 1.0) + bell(0.06, third) + bell(0.12, fifth) + bell(0.18, 2.0) + bell(0.24, 2.0 * third),
        }
    }
}

/// Graded hits reserve three bits below the MIDI byte for the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Impact {
    // Keep the original surfaces in bits 22..23: the mixer also
    // hashes the entire command variant for timbre variation.
    Plain = 0,
    Plate = 2,
    Core = 4,
    Shard = 6,
    PipOdd = 1,
    PipEven = 3,
    TwinFirst = 5,
    TwinPair = 7,
}

impl Impact {
    pub fn variant(self, seed: u32) -> u32 {
        (seed & !(7 << 21)) | (self as u32) << 21
    }

    pub fn from_variant(seed: u32) -> Self {
        use Impact::*;
        [Plain, PipOdd, Plate, PipEven, Core, TwinFirst, Shard, TwinPair][(seed >> 21 & 7) as usize]
    }
}

/// Marks an [`Sfx`] variant that carries a note ([`Sfx::tuned_variant`]).
const TUNED: u32 = 1 << 31;

/// GAME_DESIGN §8 "feedback never masks the beat": SFX tails end within
/// 120 ms, so a hit never smears over the next 16th at play tempos (a 16th
/// is 100-125 ms at 120-150 BPM).
pub const SFX_TAIL_SECS: f32 = 0.12;
/// Every SFX fades out linearly over its last 30 ms (no click at the cut).
pub const SFX_FADE_SECS: f32 = 0.03;
/// Level of the double octave per multiplier tier of a hit.
const TIER_GLOW: f32 = 0.08;
const INSTR_FADE_SECS: f32 = 0.004;
/// Time constant of [`Voice::set_level`].
const LEVEL_SECS: f32 = 0.004;

impl Sfx {
    /// Total length in seconds, fade included. All sounds that can play
    /// during a song end by [`SFX_TAIL_SECS`] except those the GDD §8 table
    /// times itself: the mine crunch (150 ms), the combo accent, a 3-note
    /// arpeggio at 60 ms steps that is ducked under hits, the recovery chime
    /// (200 ms), Overdrive's two notes, ducked like the accent, and the fail
    /// and the boss's escape, after which there is nothing left to mask.
    pub fn length_secs(self) -> f32 {
        match self {
            Sfx::Shot => 0.08,
            Sfx::HitPerfect | Sfx::HitGreat | Sfx::Stray | Sfx::Miss | Sfx::Whoosh => SFX_TAIL_SECS,
            Sfx::HitGood | Sfx::Bullseye => 0.1,
            Sfx::MineHit => 0.15,
            Sfx::Milestone | Sfx::Recover => 0.2,
            Sfx::Reward(Reward::Tick(_)) => 0.05,
            Sfx::Reward(Reward::Star(_)) => 0.2,
            Sfx::Reward(_) => 0.42,
            Sfx::Fail => 0.4,
            Sfx::BossRise => 1.7,
            Sfx::BossSink => 1.0,
            Sfx::SlugPop => 0.08,
            Sfx::Split | Sfx::Clang => SFX_TAIL_SECS,
            Sfx::Charge(c) => c.length_secs(),
            Sfx::Gunship(g) => g.length_secs(),
            Sfx::Rush => rush::RUSH_SECS,
            Sfx::Smash => smash::SMASH_SECS,
            Sfx::UiMove | Sfx::Metronome => 0.06,
            Sfx::UiSelect => SFX_TAIL_SECS,
            Sfx::HoldTick => 0.05,
            Sfx::Stroke { .. } => 0.085,
            Sfx::Answer => 0.30,
            Sfx::Beam { ms, .. } => f32::from(ms.min(800)) * 0.001,
            Sfx::Obstacle(ObstacleCue::Slug) => SFX_TAIL_SECS,
            Sfx::Obstacle(_) => 0.09,
        }
    }

    /// [`Sfx::Shot`] variant for `hand` (0 left, 1 right) at song `frame`:
    /// the frame seeds the timbre, bit 0 carries the hand.
    pub fn shot_variant(hand: usize, frame: i64) -> u32 {
        ((frame as u32) << 1) | (hand as u32 & 1)
    }

    /// Leave the pitch byte, impact and tier bits free even for large note IDs.
    pub fn hit_seed(id: u32) -> u32 {
        id & 0x7_FFFF
    }

    /// A hit sound's variant with the multiplier tier it is scored at, 0
    /// (x1) to 3 (x8): a Perfect and a Great brighten with it.
    pub fn at_tier(variant: u32, tier: u32) -> u32 {
        (variant & !(3 << 19)) | tier.min(3) << 19
    }

    /// The [`Sfx::Clang`] of something huge; any other variant is a shield.
    pub const BIG_CLANG: u32 = 1;

    /// Variant of a hit sound tuned to MIDI `note` (GAME_DESIGN §8: hits ring
    /// in the song's key); `id` seeds the timbre as usual.
    pub fn tuned_variant(note: u8, id: u32) -> u32 {
        TUNED | u32::from(note & 0x7F) << 24 | Self::hit_seed(id)
    }

    /// Keep the pitch byte. The low byte tracks the intermediate pulses
    /// from dark to bright. The final tick gets a full hit instead.
    pub fn hold_tick(tuned: u32, tick: u16, count: usize) -> u32 {
        let span = count.saturating_sub(2).max(1);
        let step = usize::from(tick.saturating_sub(1)).min(span);
        (tuned & !255) | (step * 255 / span) as u32
    }

    /// Pitch in Hz carried by a [`Sfx::tuned_variant`], else 0 (untuned).
    pub fn tuned_hz(variant: u32) -> f32 {
        if variant & TUNED == 0 { 0.0 } else { midi_to_hz((variant >> 24 & 0x7F) as f32) }
    }

    /// The [`Sfx::UiMove`] of a stick that met the end of a list. A high
    /// bit: the tutorial's retry tick carries a key in the low ones.
    pub const UI_EDGE: u32 = 1 << 30;

    /// Pitch in Hz of a [`Sfx::UiMove`]: a bump sits well below a move.
    pub fn ui_move_hz(variant: u32) -> f32 {
        if variant & Self::UI_EDGE != 0 { 500.0 } else { 1200.0 }
    }

    /// Pitch factor of a shot click (GAME_DESIGN §8: left hand 10% lower).
    pub fn shot_pitch(variant: u32) -> f32 {
        if variant & 1 == 0 { 0.9 } else { 1.0 }
    }

    /// Cosmetic one-shots (GAME_DESIGN §8): when every SFX voice is busy,
    /// these are dropped first. They also lose their voice to a feedback sound.
    /// Feedback sounds are the shot click, judgements, the calibration click and select.
    pub fn cosmetic(self) -> bool {
        matches!(self, Sfx::Reward(_) | Sfx::Bullseye | Sfx::Milestone | Sfx::Recover | Sfx::Answer | Sfx::Beam { .. } | Sfx::HoldTick | Sfx::Stray | Sfx::UiMove | Sfx::Whoosh | Sfx::BossRise | Sfx::BossSink | Sfx::Split | Sfx::Clang | Sfx::Charge(_) | Sfx::Gunship(_) | Sfx::Rush | Sfx::Smash)
    }

    /// A phrase over the music that ducks under a hit on the same tick.
    pub(crate) fn is_accent(self) -> bool {
        matches!(self, Sfx::Milestone | Sfx::Charge(_))
    }

    /// The boss's fight, a gunship on its way in, taking aim or turning
    /// away, or a wall or beam on its way in.
    pub(crate) fn stops_with_music(self) -> bool {
        matches!(self, Sfx::Answer | Sfx::Beam { .. } | Sfx::BossRise | Sfx::BossSink | Sfx::Gunship(Gunship::Swoop | Gunship::Gather | Gunship::Leave) | Sfx::Rush)
    }

    /// A judgement sound that a combo accent on the same tick ducks under.
    pub fn is_hit(self) -> bool {
        matches!(self, Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood | Sfx::MineHit)
    }
}

/// A pad's low-pass outside a build, and where it starts and ends in one.
const PAD_HZ: f32 = 1800.0;
const PAD_OPENS: (f32, f32) = (600.0, 4000.0);
const PAD_STEPS: f32 = 16.0;

/// The `var` of a pad `k` (0..1) of the way through a build: the fraction
/// still sets its phases, and the whole part how far its filter is open.
pub(crate) fn opening(var: f32, k: f32) -> f32 {
    var.clamp(0.0, 0.99) + 1.0 + (k.clamp(0.0, 1.0) * PAD_STEPS).round()
}

/// A pad is a small string section: saws beside the note by a few cents (as
/// frequency ratios), and where each one stands, -1 left to 1 right.
const PAD_SAWS: [(f32, f32); 5] = [(1.0, 0.0), (1.0026, 0.6), (0.9974, -0.6), (0.9945, 1.0), (1.0055, -1.0)];
/// Its filter breathes by this share, this many times a second.
const PAD_BREATH: (f32, f32) = (0.2, 0.13);
/// Level of the stereo difference: wide, but whole when folded to mono.
const PAD_WIDTH: f32 = 1.0;
/// The same for the noise of snares and claps, whose middle is 0.71.
const DRUM_WIDTH: f32 = 0.28;

pub(crate) fn pad_hz(var: f32) -> f32 {
    if var < 1.0 {
        return PAD_HZ;
    }
    PAD_OPENS.0 * (PAD_OPENS.1 / PAD_OPENS.0).powf((var.floor() - 1.0) / PAD_STEPS)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Patch {
    Instr(Instr),
    Sfx(Sfx),
}

pub fn midi_to_hz(n: f32) -> f32 {
    440.0 * ((n - 69.0) / 12.0).exp2()
}

#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub patch: Patch,
    pub active: bool,
    /// Monotonic start order, for stealing the oldest voice.
    pub serial: u64,
    /// The song layer it belongs to (`heat`), 0 for the song itself.
    pub layer: u8,
    /// The slot of a hit note that started on its beat (`body`).
    pub(crate) body: Option<u8>,
    /// The song frame of a tune note that waits for its hit (`Mixer`).
    pub(crate) asked: Option<i64>,
    /// Its level, and where that is going.
    level: f32,
    level_to: f32,
    impact: Impact,
    /// Multiplier tier of a hit, 0 to 3.
    tier: f32,
    t: f32,
    riser_resume: f32,
    /// Gate length (seconds) for sustained instruments.
    gate: f32,
    /// Total length after which the voice frees itself.
    len: f32,
    freq: f32,
    /// Shapes the drums.
    kit: &'static Kit,
    vel: f32,
    /// A pad's low-pass, Hz.
    cutoff: f32,
    pub(crate) gl: f32,
    pub(crate) gr: f32,
    ph: [f32; 5],
    lp: f32,
    lp2: f32,
    svf: [f32; 2],
    noise: Noise,
    /// Stereo difference of the last sample: added left, taken off right.
    side: f32,
    side_lp: f32,
    side_lp2: f32,
    var: f32,
    /// Already ducked under a hit (GAME_DESIGN §8); ducking never stacks.
    pub(crate) ducked: bool,
    /// Glide start frequency (mono instruments).
    glide_from: f32,
    /// Sends to the echo and to the room.
    send: [f32; 2],
    ks_len: usize,
    ks_pos: usize,
    /// Tuning allpass of the string: coefficient, last input, last output.
    ks_ap: [f32; 3],
    /// Level a retriggered mono voice starts its attack from (0 on a start).
    env0: f32,
    ks: [f32; KS_LEN],
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            patch: Patch::Sfx(Sfx::Shot),
            active: false,
            serial: 0,
            layer: 0,
            body: None,
            asked: None,
            level: 1.0,
            level_to: 1.0,
            impact: Impact::Plain,
            tier: 0.0,
            t: 0.0,
            riser_resume: -1.0,
            gate: 0.0,
            len: 0.0,
            freq: 0.0,
            kit: kit::of(0.0),
            vel: 0.0,
            cutoff: PAD_HZ,
            gl: 0.0,
            gr: 0.0,
            ph: [0.0; 5],
            lp: 0.0,
            lp2: 0.0,
            svf: [0.0; 2],
            noise: Noise::new(1),
            side: 0.0,
            side_lp: 0.0,
            side_lp2: 0.0,
            var: 0.5,
            ducked: false,
            glide_from: 0.0,
            send: [0.0; 2],
            ks_len: 0,
            ks_pos: 0,
            ks_ap: [0.0; 3],
            env0: 0.0,
            ks: [0.0; KS_LEN],
        }
    }
}

/// A hit's crack falls by 1/e in this, while its note rises.
const CRACK_SECS: f32 = 0.001;
const NOTE_RISE_SECS: f32 = 0.002;

#[inline]
fn sine(ph: f32) -> f32 {
    (ph * TAU).sin()
}
/// Band-limited step residual (PolyBLEP, Valimaki & Huovilainen 2007) at
/// phase `p` in 0..1 of an oscillator that moves `inc` per sample.
#[inline]
fn blep(p: f32, inc: f32) -> f32 {
    if p < inc {
        let x = p / inc;
        x + x - x * x - 1.0
    } else if p > 1.0 - inc {
        let x = (p - 1.0) / inc;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}
/// Band-limited saw; `ph` must lie in 0..1 (as `adv` returns it).
#[inline]
fn saw(ph: f32, inc: f32) -> f32 {
    2.0 * ph - 1.0 - blep(ph, inc)
}
/// Band-limited pulse, high for the first `width` of its period.
#[inline]
fn pulse(ph: f32, width: f32, inc: f32) -> f32 {
    let q = ph - width;
    let (y, q) = if q < 0.0 { (1.0, q + 1.0) } else { (-1.0, q) };
    y + blep(ph, inc) - blep(q, inc)
}
#[inline]
fn tri(ph: f32) -> f32 {
    let p = ph - ph.floor();
    4.0 * (p - 0.5).abs() - 1.0
}
#[inline]
fn adv(ph: &mut f32, f: f32, dt: f32) -> f32 {
    *ph += f * dt;
    if *ph >= 1.0 {
        *ph -= ph.floor();
    }
    *ph
}
#[inline]
fn onepole(state: &mut f32, x: f32, fc: f32, dt: f32) -> f32 {
    let a = (TAU * fc * dt).min(1.0);
    *state += (x - *state) * a;
    *state
}
#[inline]
fn decay(t: f32, tau: f32) -> f32 {
    (-t / tau).exp()
}
/// Resonant 2-pole low-pass (trapezoidal state-variable filter).
#[inline]
pub(crate) fn svf_lp(st: &mut [f32; 2], x: f32, fc: f32, q: f32, dt: f32) -> f32 {
    let g = (core::f32::consts::PI * (fc * dt).min(0.45)).tan();
    let k = 1.0 / q;
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    let v3 = x - st[1];
    let v1 = a1 * st[0] + a2 * v3;
    let v2 = st[1] + a2 * st[0] + a3 * v3;
    st[0] = 2.0 * v1 - st[0];
    st[1] = 2.0 * v2 - st[1];
    v2
}
/// Six detuned squares of a cymbal machine `t` seconds in, -1..=1.
#[inline]
fn metal(t: f32, var: f32, pitch: f32) -> f32 {
    let t = t * pitch;
    const HZ: [f32; 6] = [421.0, 623.1, 757.8, 1073.5, 1107.2, 1641.9];
    let sum: f32 = HZ.iter().enumerate().map(|(i, hz)| if (t * hz + var * i as f32).fract() < 0.5 { 1.0 } else { -1.0 }).sum();
    sum / HZ.len() as f32
}
/// Attack / gate / release envelope.
#[inline]
fn ar(t: f32, attack: f32, gate: f32, release: f32) -> f32 {
    if t < attack {
        t / attack
    } else if t < gate {
        1.0
    } else {
        (1.0 - (t - gate) / release).max(0.0)
    }
}

impl Voice {
    /// Start a voice. Drums read `freq` as the number of a [`kit`], other
    /// unpitched patches ignore it. `var` in 0..1
    /// varies timbre only.
    pub fn start(&mut self, patch: Patch, freq: f32, vel: f32, gate: f32, pan: f32, var: f32, serial: u64) {
        let kit = match patch {
            Patch::Instr(i) if kit::is_drum(i) => kit::of(freq),
            _ => kit::of(0.0),
        };
        let len = match patch {
            Patch::Instr(Instr::Kick) => (kit.kick_decay * 3.2).max(0.6),
            Patch::Instr(Instr::Snare) => (kit.snare_decay * 3.6).max(0.4),
            Patch::Instr(Instr::Hat) => 0.12,
            Patch::Instr(Instr::OpenHat) => 0.5,
            Patch::Instr(Instr::Bass) => gate + 0.06,
            Patch::Instr(Instr::Lead) => gate + 0.15,
            Patch::Instr(Instr::Pad) => gate + 0.6,
            Patch::Instr(Instr::Pluck) => gate + 0.3,
            Patch::Instr(Instr::Bell) => gate + 0.9,
            Patch::Instr(Instr::Pulse) => gate + 0.15,
            Patch::Instr(Instr::Reese) => gate + 0.08,
            Patch::Instr(Instr::Clap) => 0.35,
            Patch::Instr(Instr::Riser) => gate + 0.05,
            Patch::Instr(Instr::SubDrop) => 1.6,
            Patch::Instr(Instr::Crash) => 1.8,
            Patch::Sfx(s) => s.length_secs(),
        };
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        *self = Voice {
            patch,
            active: true,
            serial,
            layer: 0,
            body: None,
            asked: None,
            level: 1.0,
            level_to: 1.0,
            impact: Impact::Plain,
            tier: 0.0,
            t: 0.0,
            riser_resume: -1.0,
            gate,
            len,
            freq,
            kit,
            vel,
            cutoff: if patch == Patch::Instr(Instr::Pad) { pad_hz(var) } else { PAD_HZ },
            gl: a.cos(),
            gr: a.sin(),
            // A pad's saws start anywhere: together they would open with a buzz.
            ph: if patch == Patch::Instr(Instr::Pad) { std::array::from_fn(|i| (7.3 * var + 0.618_034 * i as f32).fract()) } else { [0.0, 0.25 * var, 0.5 * var, 0.0, 0.0] },
            lp: 0.0,
            lp2: 0.0,
            svf: [0.0; 2],
            noise: Noise::new((var * 1e6) as u32 ^ (serial as u32).wrapping_mul(2_654_435_761)),
            side: 0.0,
            side_lp: 0.0,
            side_lp2: 0.0,
            var,
            ducked: false,
            glide_from: freq,
            send: match patch {
                Patch::Instr(i) => [i.send(), i.room()],
                Patch::Sfx(_) => [0.0; 2],
            },
            ks_len: 0,
            ks_pos: 0,
            ks_ap: [0.0; 3],
            env0: 0.0,
            ks: self.ks, // contents are re-seeded on first sample
        };
    }

    /// Start fresh noise at the elapsed sweep position. Fade the cold
    /// filter in over 5 ms instead of replaying seconds of skipped samples.
    pub(crate) fn resume_riser(&mut self, elapsed: f32) {
        debug_assert_eq!(self.patch, Patch::Instr(Instr::Riser));
        self.t = elapsed;
        self.riser_resume = elapsed;
    }

    /// Shorten the voice to at most `secs` (its tail fade moves with it).
    pub fn cap_len(&mut self, secs: f32) {
        self.len = self.len.min(secs);
    }

    pub(crate) fn set_impact(&mut self, variant: u32) {
        self.impact = Impact::from_variant(variant);
        self.tier = (variant >> 19 & 3) as f32;
        self.ph[3] = 0.0;
        self.ph[2] = 0.0;
        match self.impact {
            // Both halves carry the same target pitch. Separate their
            // fundamentals so a small hand offset cannot null the note.
            Impact::TwinFirst | Impact::TwinPair => {
                if self.freq == 0.0 {
                    self.freq = 660.0;
                }
                if self.impact == Impact::TwinFirst {
                    self.freq *= 1.5;
                }
            }
            Impact::Plate => self.cap_len(0.070),
            Impact::Shard => self.cap_len(0.045),
            Impact::PipOdd | Impact::PipEven => self.cap_len(0.060),
            _ => {}
        }
    }

    // Trade part of the grade for a resonance in the same voice. Good
    // keeps its downward sweep under the pitched ring.
    fn strike(&mut self, grade: f32, t: f32, dt: f32) -> f32 {
        let root = if self.freq > 0.0 { self.freq } else { 880.0 };
        let (hz, tau) = match self.impact {
            Impact::Plain | Impact::TwinFirst => return grade,
            // Close the fifth with a root and octave. Good has only
            // the falling sweep, so supply the root itself there.
            Impact::TwinPair if self.patch == Patch::Sfx(Sfx::HitGood) => (root, 0.050),
            Impact::TwinPair => (root * 2.0, 0.050),
            Impact::Plate => (580.0 + 1000.0 * decay(t, 0.004), 0.014),
            Impact::Core => (root * 0.5, 0.080),
            Impact::Shard => (root * 4.0, 0.012),
            // Alternate harmonics so repeated notes articulate in pairs
            // without moving the fundamental or spending a second voice.
            Impact::PipOdd => (root * 2.0, 0.022),
            Impact::PipEven => (root * 3.0, 0.022),
        };
        let ring = sine(adv(&mut self.ph[2], hz.min(0.4 / dt), dt));
        grade * 0.78 + self.vel * 0.25 * ring * decay(t, tau)
    }

    /// The contact of a hit: 2 ms of noise over 2 kHz. The note swells in
    /// behind it: a sine that starts at full level buries the crack, and their
    /// peaks would add up.
    #[inline]
    fn after_crack(&mut self, note: f32, level: f32, t: f32, dt: f32) -> f32 {
        let n = self.noise.next();
        let low = onepole(&mut self.lp, n, 2_000.0, dt);
        note * (t / NOTE_RISE_SECS).min(1.0) + (n - low) * decay(t, CRACK_SECS) * level
    }

    /// Each multiplier tier adds some of the note's double octave, in key,
    /// and takes as much off the rest: brighter, not louder.
    fn brighten(&mut self, grade: f32, f0: f32, t: f32, dt: f32) -> f32 {
        if self.tier == 0.0 {
            return grade;
        }
        let k = TIER_GLOW * self.tier * if self.patch == Patch::Sfx(Sfx::HitPerfect) && self.impact == Impact::Plain && self.freq > 0.0 { 0.6 } else { 1.0 };
        grade * (1.0 - 0.5 * k) + sine(adv(&mut self.ph[3], (4.0 * f0).min(0.4 / dt), dt)) * decay(t, 0.06) * k
    }

    /// Seconds since the voice started.
    pub fn age(&self) -> f32 {
        self.t
    }

    /// Scale the voice's output by `k` once (later calls do nothing).
    pub fn duck(&mut self, k: f32) {
        if !self.ducked {
            self.ducked = true;
            self.gl *= k;
            self.gr *= k;
        }
    }

    /// The level of a voice with sends: `now` at once, then on to `to`.
    pub(crate) fn set_level(&mut self, now: Option<f32>, to: f32) {
        self.level = now.unwrap_or(self.level);
        self.level_to = to;
    }

    /// Retrigger a running mono voice: keeps phase and filter state and
    /// glides from the current pitch.
    pub fn retrigger(&mut self, freq: f32, vel: f32, gate: f32, serial: u64) {
        // Attack from the running level: a drop to zero clicks on every
        // legato note. Scaled, as the new velocity applies at once.
        self.env0 = (self.mono_env(self.t) * self.vel / vel.max(1e-3)).min(1.0);
        self.glide_from = self.current_freq();
        self.freq = freq;
        self.vel = vel;
        self.gate = gate;
        self.t = 0.0;
        self.serial = serial;
        self.len = gate + self.mono_ar().1;
        self.active = true;
    }

    /// Attack and release of the mono instruments.
    fn mono_ar(&self) -> (f32, f32) {
        if matches!(self.patch, Patch::Instr(Instr::Reese)) { (0.006, 0.08) } else { (0.003, 0.06) }
    }

    fn mono_env(&self, t: f32) -> f32 {
        let (attack, release) = self.mono_ar();
        if t < attack { self.env0 + (1.0 - self.env0) * t / attack } else { ar(t, attack, self.gate, release) }
    }

    fn current_freq(&self) -> f32 {
        self.freq + (self.glide_from - self.freq) * decay(self.t, 0.025)
    }

    /// Next mono sample; advances time.
    #[inline]
    fn sample(&mut self, dt: f32) -> f32 {
        let t = self.t;
        self.t += dt;
        let v = self.vel;
        let s = match self.patch {
            Patch::Instr(Instr::Kick) => {
                let k = self.kit;
                let f = k.kick_hz[0] + k.kick_hz[1] * decay(t, k.kick_fall);
                let body = sine(adv(&mut self.ph[0], f, dt)) * decay(t, k.kick_decay);
                let click = self.noise.next() * decay(t, 0.002) * k.kick_click;
                (body + click) * v * 0.9 * k.gain[0]
            }
            Patch::Instr(Instr::Snare) => {
                let k = self.kit;
                let tone = sine(adv(&mut self.ph[0], k.snare_hz, dt)) * decay(t, k.snare_fall) * k.snare_tone;
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, k.snare_band[0], dt);
                let band = onepole(&mut self.lp2, n - low, k.snare_band[1], dt);
                // The wires rattle on both sides, the drum in the middle.
                let n = self.noise.next();
                let low = onepole(&mut self.side_lp, n, k.snare_band[0], dt);
                let apart = onepole(&mut self.side_lp2, n - low, k.snare_band[1], dt);
                let wires = 1.3 * decay(t, k.snare_decay);
                let level = v * 0.6 * k.gain[1];
                self.side = apart * wires * level * DRUM_WIDTH;
                (tone + band * wires) * level
            }
            Patch::Instr(Instr::Hat) | Patch::Instr(Instr::OpenHat) => {
                // Ringing squares and noise, keeping only the top.
                // `var` gives each stroke its own length.
                let open = matches!(self.patch, Patch::Instr(Instr::OpenHat));
                let k = self.kit;
                let x = self.noise.next() * 1.5 * (1.0 - k.hat_metal) + metal(t, self.var, k.hat_pitch) * 1.5 * k.hat_metal;
                let a = 1.0 - (-TAU * k.hat_hz * dt).exp();
                self.lp += (x - self.lp) * a;
                let y = x - self.lp;
                self.lp2 += (y - self.lp2) * a;
                let tau = if open { 0.14 } else { 0.022 + 0.012 * self.var };
                self.svf[0] += (y - self.lp2 - self.svf[0]) * (1.0 - (-TAU * k.hat_top * dt).exp());
                self.svf[0] * decay(t, tau * k.hat_len) * v * 0.5 * k.gain[2]
            }
            Patch::Instr(Instr::Bass) => {
                let f = self.current_freq();
                let p = adv(&mut self.ph[0], f, dt);
                // A saw with a square in step with it, which doubles the
                // fundamental. (An octave lower would be 23 to 44 Hz: lost on
                // the headset's speakers, and it ate the headroom.)
                let raw = saw(p, f * dt) * 0.55 - pulse(p, 0.5, f * dt) * 0.25;
                let fc = 110.0 + 1500.0 * decay(t, 0.07) * v;
                let y = svf_lp(&mut self.svf, raw, fc, 2.2, dt);
                y * self.mono_env(t) * v * 0.44
            }
            Patch::Instr(Instr::Reese) => {
                let f = self.current_freq();
                let (fa, fb) = (f * 1.008, f * 0.992);
                let raw = saw(adv(&mut self.ph[0], fa, dt), fa * dt) + saw(adv(&mut self.ph[1], fb, dt), fb * dt);
                // Holds the note's weight while the saws beat.
                let sub = sine(adv(&mut self.ph[2], f, dt));
                let fc = 380.0 + 260.0 * sine(t * 0.35 + self.var);
                let y = svf_lp(&mut self.svf, raw * 0.45, fc, 1.4, dt);
                (y + sub * 0.32) * self.mono_env(t) * v * 0.6
            }
            Patch::Instr(Instr::Pulse) => {
                let f = self.freq;
                let width = 0.5 + 0.32 * sine(t * 0.8 + self.var);
                // Less its mean, which moves with the width and would thump.
                let square = pulse(adv(&mut self.ph[0], f, dt), width, f * dt) - (2.0 * width - 1.0);
                let raw = square * 0.7 + saw(adv(&mut self.ph[1], f * 1.004, dt), f * 1.004 * dt) * 0.3;
                let fc = 700.0 + 4200.0 * decay(t, 0.14);
                let y = svf_lp(&mut self.svf, raw, fc, 1.8, dt);
                y * ar(t, 0.004, self.gate, 0.15) * (0.65 + 0.35 * decay(t, 0.25)) * v * 0.24
            }
            Patch::Instr(Instr::Clap) => {
                // Three 8 ms bursts 10 ms apart, then a short diffuse tail.
                let burst = |o: f32| if t >= o && t < o + 0.008 { decay(t - o, 0.003) } else { 0.0 };
                let env = burst(0.0) + burst(0.010) + burst(0.020) + if t > 0.02 { 0.5 * decay(t - 0.02, 0.09) } else { 0.0 };
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 700.0, dt);
                let band = onepole(&mut self.lp2, n - low, 2600.0, dt);
                // A room full of hands, not one pair.
                let n = self.noise.next();
                let low = onepole(&mut self.side_lp, n, 700.0, dt);
                let apart = onepole(&mut self.side_lp2, n - low, 2600.0, dt);
                self.side = apart * env * v * 1.1 * DRUM_WIDTH;
                band * env * v * 1.1
            }
            Patch::Instr(Instr::Riser) => {
                let k = (t / self.gate.max(0.01)).min(1.0);
                let fc = 250.0 + 7500.0 * k * k;
                let y = svf_lp(&mut self.svf, self.noise.next(), fc, 3.0, dt);
                let tail = if t > self.gate { decay(t - self.gate, 0.012) } else { 1.0 };
                let attack = ((t - self.riser_resume) / 0.005).min(1.0);
                y * k * k * tail * v * 0.35 * attack
            }
            Patch::Instr(Instr::SubDrop) => {
                let f = 32.0 + 58.0 * decay(t, 0.22);
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.45) * ar(t, 0.004, 1.2, 0.4) * v * 0.7
            }
            Patch::Instr(Instr::Crash) => {
                // Two uncorrelated noises: a wide cymbal.
                let (a, b) = (self.noise.next(), self.noise.next());
                let (la, lb) = (onepole(&mut self.lp, a, 5000.0, dt), onepole(&mut self.side_lp, b, 5000.0, dt));
                let env = (0.6 * decay(t, 0.08) + 0.4 * decay(t, 0.5)) * ((self.len - t) / 0.2).clamp(0.0, 1.0) * v * 0.3;
                self.side = (b - lb) * env * 0.6;
                (a - la) * env
            }
            Patch::Instr(Instr::Lead) => {
                let vib = 1.0 + 0.004 * ((t - 0.15) / 0.2).clamp(0.0, 1.0) * sine(t * 5.5);
                let f = self.freq * vib;
                // The two detuned saws lean to opposite sides.
                let (fa, fb) = (f * 1.006, f * 0.994);
                let (a, b) = (saw(adv(&mut self.ph[0], fa, dt), fa * dt), saw(adv(&mut self.ph[1], fb, dt), fb * dt));
                let fc = 900.0 + 3200.0 * decay(t, 0.18);
                let y = onepole(&mut self.lp, (a + b) * 0.5, fc, dt);
                let d = onepole(&mut self.side_lp, (a - b) * 0.5, fc, dt);
                let env = ar(t, 0.008, self.gate, 0.15) * (0.6 + 0.4 * decay(t, 0.2)) * v * 0.34;
                self.side = d * env * 0.35;
                y * env
            }
            Patch::Instr(Instr::Pad) => {
                let f = self.freq;
                let (mut mid, mut wide) = (0.0, 0.0);
                for (ph, (ratio, at)) in self.ph.iter_mut().zip(PAD_SAWS) {
                    let f = f * ratio;
                    let s = saw(adv(ph, f, dt), f * dt);
                    mid += s;
                    wide += at * s;
                }
                let (share, hz) = PAD_BREATH;
                let fc = self.cutoff * (1.0 + share * sine(t * hz + self.var));
                // Two poles: the saws' edge would cover the hits' bright end.
                let y = onepole(&mut self.lp, mid, fc, dt);
                let y = onepole(&mut self.lp2, y, fc, dt);
                let d = onepole(&mut self.side_lp, wide, fc, dt);
                let d = onepole(&mut self.side_lp2, d, fc, dt);
                let env = ar(t, 0.35, self.gate, 0.6) * v * knobs::get(Knob::Pads);
                self.side = d * env * PAD_WIDTH;
                y * env
            }
            Patch::Instr(Instr::Pluck) => {
                if self.ks_len == 0 {
                    // Seed the string with a bright, slightly low-passed burst.
                    // The loop's average reads a sample ahead, so its period
                    // is len - 0.5; an allpass adds the fraction `d` that is
                    // missing to the note's (Jaffe & Smith 1983).
                    let period = 1.0 / (self.freq * dt);
                    let len = ((period + 0.4) as usize).clamp(2, KS_LEN);
                    let d = (period + 0.5 - len as f32).clamp(0.1, 1.1);
                    self.ks_ap = [(1.0 - d) / (1.0 + d), 0.0, 0.0];
                    let mut lp = 0.0;
                    for i in 0..len {
                        let n = self.noise.next();
                        lp += (n - lp) * (0.5 + 0.4 * self.var);
                        self.ks[i] = lp;
                    }
                    self.ks_len = len;
                    self.ks_pos = 0;
                }
                let i = self.ks_pos;
                let j = if i + 1 == self.ks_len { 0 } else { i + 1 };
                let y = self.ks[i];
                let x = (y + self.ks[j]) * 0.4985;
                let [c, x1, y1] = self.ks_ap;
                let tuned = c * x + x1 - c * y1;
                self.ks_ap = [c, x, tuned];
                self.ks[i] = tuned;
                self.ks_pos = j;
                y * ar(t, 0.0, self.gate, 0.3) * v * 0.55
            }
            Patch::Instr(Instr::Bell) => {
                let f = self.freq;
                // Fewer sidebands on high notes, where they would alias.
                let index = (0.6 + 3.5 * decay(t, 0.12)) * (900.0 / f).min(1.0);
                let m = sine(adv(&mut self.ph[1], f * 3.5, dt)) * index;
                let p = adv(&mut self.ph[0], f, dt);
                let c = ((p + m / TAU) * TAU).sin();
                c * decay(t, 0.55) * ar(t, 0.002, self.gate + 0.6, 0.3) * v * 0.28
            }
            Patch::Sfx(Sfx::Shot) => {
                // `freq` is a pitch factor here (0.9 left hand, 1.0 right).
                let pitch = if self.freq > 0.0 { self.freq } else { 1.0 };
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 2500.0 * pitch, dt);
                let f = (1300.0 + 1200.0 * decay(t, 0.015)) * (0.95 + 0.1 * self.var) * pitch;
                let blip = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.02) * 0.35;
                ((n - low) * decay(t, 0.01) + blip) * v * 0.5
            }
            Patch::Sfx(Sfx::Stroke { left, layers }) => {
                // A falling drum skin settles one or two octaves below the tune.
                // Its second partial carries the weight on small speakers.
                let f = self.freq * if left && self.freq >= 800.0 { 0.25 } else { 0.5 };
                let p = adv(&mut self.ph[0], f * (1.0 + 1.6 * decay(t, 0.004)), dt);
                let skin = sine(p) + if left { 0.24 } else { 0.44 } * sine(2.0 * p);
                let mut y = skin * decay(t, 0.024);
                if layers >= 1 {
                    y += 0.32 * sine(3.0 * p) * decay(t, 0.032);
                }
                if layers >= 2 {
                    y += 0.22 * sine(4.0 * p) * decay(t, 0.045);
                }
                y * v * 0.49
            }
            Patch::Sfx(Sfx::Answer) => {
                let p = adv(&mut self.ph[0], self.freq * 0.5, dt);
                let open = sine(3.0 * p) * decay(t, 0.048);
                (open + sine(p) * decay(t, 0.14)) * (t / 0.009).min(1.0) * v * 0.26
            }
            Patch::Sfx(Sfx::Beam { .. }) => {
                let p = adv(&mut self.ph[0], self.freq * 0.5, dt);
                (sine(p) + 0.28 * sine(2.0 * p)) * (t / 0.008).min(1.0) * v * 0.18
            }
            Patch::Sfx(Sfx::HitPerfect) => {
                // A crack, then the target's note and the twelfth above it.
                let f0 = if self.freq > 0.0 { self.freq } else { 660.0 };
                let a = sine(adv(&mut self.ph[0], f0, dt)) * decay(t, 0.16);
                // In tune with the song, except on pips: there `strike` rings
                // the octave and the twelfth by turns, and this must not
                // fill in the one left out.
                let ratio = if matches!(self.impact, Impact::PipOdd | Impact::PipEven) { 2.76 } else { 3.0 };
                let b = sine(adv(&mut self.ph[1], f0 * ratio, dt)) * decay(t, 0.07) * 0.6;
                let body = if self.freq > 0.0 && self.impact == Impact::Plain {
                    // Aim can predict this note. Only the trigger plays the skin.
                    (a + b) * (t / 0.009).min(1.0) * 0.64
                } else {
                    self.after_crack(a + b, 1.5, t, dt)
                };
                let grade = self.brighten(body, f0, t, dt);
                self.strike(grade * v * 0.46, t, dt)
            }
            Patch::Sfx(Sfx::Bullseye) => {
                // Over the Perfect's own partials (1 and 3), in key with them.
                let f0 = if self.freq > 0.0 { self.freq } else { 660.0 };
                let f = f0 * if f0 < 1300.0 { 4.0 } else { 2.0 };
                sine(adv(&mut self.ph[0], f, dt)) * (t / 0.001).min(1.0) * decay(t, 0.045) * v * 0.16
            }
            Patch::Sfx(Sfx::HitGreat) => {
                // A Perfect's lower partial alone, plus a quick falling sine,
                // behind a softer crack.
                let f0 = if self.freq > 0.0 { self.freq } else { 560.0 };
                let a = sine(adv(&mut self.ph[0], f0, dt)) * decay(t, 0.1);
                let f1 = 500.0 + 700.0 * decay(t, 0.03);
                let b = sine(adv(&mut self.ph[1], f1, dt)) * decay(t, 0.05) * 0.5;
                let body = self.after_crack(a + b, 0.8, t, dt);
                let grade = self.brighten(body, f0, t, dt);
                let level = if self.freq > 0.0 && self.impact == Impact::Plain { 0.30 } else { 0.40 };
                self.strike(grade * v * level, t, dt)
            }
            Patch::Sfx(Sfx::HitGood) => {
                let f = (300.0 + 600.0 * decay(t, 0.05)) * (0.95 + 0.1 * self.var);
                let s = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.08);
                let n = onepole(&mut self.lp, self.noise.next(), 3000.0, dt) * decay(t, 0.04);
                self.strike((s + n) * v * 0.4, t, dt)
            }
            Patch::Sfx(Sfx::Miss) => {
                // Soft down-sweep 300 -> 150 Hz with no transient (5 ms
                // attack). A soft triangle: its 3rd and 5th harmonics carry
                // it over the SFX bus's 250 Hz high-pass, out of the kick and
                // bass's range (GAME_DESIGN §8).
                let f = 150.0 + 150.0 * decay(t, 0.05);
                let x = tri(adv(&mut self.ph[0], f, dt));
                let soft = onepole(&mut self.lp, x, 900.0, dt);
                // A broken beam also loses its ringing pitch over one
                // octave. Keep the soft attack and the ordinary miss tail.
                let thud = soft * decay(t, 0.06) * 0.6;
                let sound = if self.freq > 0.0 {
                    let fall = decay(t, 0.025);
                    let hz = self.freq * (0.5 + 0.5 * fall);
                    thud * 0.85 + sine(adv(&mut self.ph[2], hz, dt)) * fall * 0.22
                } else {
                    thud
                };
                sound * (t / 0.005).min(1.0) * v
            }
            Patch::Sfx(Sfx::MineHit) => {
                // A three-bit sample-and-hold slows from 8 to 2 kHz as
                // the fragments settle. Reuse the seeded variant as its latch.
                let fall = decay(t, 0.035);
                let prev = self.ph[0];
                if adv(&mut self.ph[0], 2000.0 + 6000.0 * fall, dt) < prev || t == 0.0 {
                    self.var = (self.noise.next() * 4.0).floor().clamp(-4.0, 3.0) * 0.25 + 0.125;
                }
                let grit = onepole(&mut self.lp, self.var, 3200.0, dt);
                let crunch = grit - onepole(&mut self.lp2, grit, 450.0, dt);
                // Keep the impact above the bus high-pass even on small speakers.
                let knock = sine(adv(&mut self.ph[1], 340.0 + 640.0 * fall, dt));
                (crunch * 0.55 * decay(t, 0.06) + knock * 0.22 * fall) * (t / 0.001).min(1.0) * v
            }
            Patch::Sfx(Sfx::Reward(reward)) => reward.sample(self.freq, self.var, t) * v,
            Patch::Sfx(Sfx::Milestone) => {
                let f = milestone_pitch(self.freq, self.var, t);
                (sine(adv(&mut self.ph[0], f, dt)) * 0.7 + tri(adv(&mut self.ph[1], f * 2.0, dt)) * 0.15) * decay(t, 0.3) * v * 0.35
            }
            Patch::Sfx(Sfx::Fail) => {
                // Two octaves down from A4, a shade over a quarter tone apart.
                let f = 440.0 * (-2.0 * (t / self.len).min(1.0)).exp2();
                let square = |ph: &mut f32, hz| pulse(adv(ph, hz, dt), 0.5, hz * dt);
                let raw = square(&mut self.ph[0], f) + square(&mut self.ph[1], f * 1.03);
                onepole(&mut self.lp, raw * 0.5, 1600.0, dt) * (t / 0.004).min(1.0) * decay(t, 0.25) * v * 0.4
            }
            Patch::Sfx(Sfx::Recover) => {
                let f = self.freq * if t < 0.07 { 1.0 } else { 1.4983071 };
                (sine(adv(&mut self.ph[0], f, dt)) * 0.7 + tri(adv(&mut self.ph[1], f * 2.0, dt)) * 0.15) * decay(t, 0.2) * v * 0.3
            }
            Patch::Sfx(Sfx::UiMove) => {
                let f = if self.freq > 0.0 { self.freq } else { 1200.0 };
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.015) * v * 0.25
            }
            Patch::Sfx(Sfx::UiSelect) => {
                let f = 800.0 + 800.0 * (1.0 - decay(t, 0.03));
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.06) * v * 0.3
            }
            Patch::Sfx(Sfx::Metronome) => {
                let f = if self.var > 0.5 { 1500.0 } else { 1000.0 };
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.012) * v * 0.6
            }
            Patch::Sfx(Sfx::Stray) => {
                // Two inharmonic partials through a low-pass: a muted "tink".
                let f = 420.0 * (0.95 + 0.1 * self.var);
                let a = sine(adv(&mut self.ph[0], f, dt)) + 0.5 * sine(adv(&mut self.ph[1], f * 2.31, dt));
                let n = self.noise.next() * decay(t, 0.003) * 0.4;
                onepole(&mut self.lp, a + n, 1400.0, dt) * decay(t, 0.03) * v * 0.2
            }
            Patch::Sfx(Sfx::HoldTick) => {
                let n = onepole(&mut self.lp, self.noise.next(), 1200.0, dt);
                let f = if self.freq > 0.0 { self.freq } else { 880.0 };
                let s = sine(adv(&mut self.ph[0], f, dt));
                // Trade the fundamental for its octave without changing key.
                let octave = sine(2.0 * self.ph[0]);
                let tone = s * (0.4 - 0.25 * self.var * self.var) + octave * (0.36 * self.var);
                (n * 0.32 + tone) * decay(t, 0.01) * v * 0.18
            }
            Patch::Sfx(Sfx::Whoosh) if self.freq > 0.0 => self.overhead_whoosh(t, dt),
            Patch::Sfx(Sfx::Whoosh) => self.wall_whoosh(t, dt),
            Patch::Sfx(Sfx::BossRise) => {
                // Two saws a few cents apart climb a fifth, under a low-pass
                // that stays below the hits. A slow flutter makes it an animal.
                let x = (t / self.len).min(1.0);
                let f = 110.0 * (0.585 * x * x).exp2();
                let saw = |p: f32| 2.0 * p - 1.0;
                let raw = saw(adv(&mut self.ph[0], f, dt)) + saw(adv(&mut self.ph[1], f * 1.012, dt));
                let dark = onepole(&mut self.lp, raw * 0.5, 260.0 + 240.0 * x, dt);
                let dark = onepole(&mut self.lp2, dark, 600.0, dt);
                let flutter = 0.8 + 0.2 * sine(adv(&mut self.ph[2], 13.0 + 6.0 * x, dt));
                // Swells for most of it and is gone before the first target.
                let swell = (x / 0.75).min(1.0).powi(2) * ((1.0 - x) / 0.2).min(1.0);
                dark * flutter * swell * v * 0.8
            }
            Patch::Sfx(Sfx::BossSink) => self.boss_sink(t, dt),
            Patch::Sfx(Sfx::SlugPop) => self.slug_pop(t, dt),
            Patch::Sfx(Sfx::Split) => self.split(t, dt),
            Patch::Sfx(Sfx::Clang) => self.clang(t, dt),
            Patch::Sfx(Sfx::Charge(charge)) => charge.sample(self.freq, t) * v,
            Patch::Sfx(Sfx::Gunship(what)) => self.gunship(what, t, dt),
            Patch::Sfx(Sfx::Rush) => self.rush(t, dt),
            Patch::Sfx(Sfx::Smash) => self.smash(t, dt),
            Patch::Sfx(Sfx::Obstacle(ObstacleCue::Slug)) => {
                // A hollow bark that falls an octave and a half: lower and
                // longer than the arrows' chirps, and no note of the music.
                let x = (t / self.len).min(1.0);
                let p = adv(&mut self.ph[0], 170.0 + 330.0 * (-7.0 * x).exp(), dt);
                let wobble = sine(adv(&mut self.ph[1], 31.0, dt));
                let body = sine(p + 0.35 * sine(2.0 * p) * (1.0 - x));
                body * (1.0 + 0.3 * wobble) * (t / 0.004).min(1.0) * (1.0 - x).powi(2) * v * 0.34
            }
            Patch::Sfx(Sfx::Obstacle(cue)) => {
                // Pitch and pulse count survive mono. Scale the whole gesture
                // to the tail cap so even the fastest song gets both pulses.
                let x = (t / self.len).min(1.0);
                let (hz, phase) = match cue {
                    ObstacleCue::Left => (520.0 + 180.0 * x, x),
                    ObstacleCue::Right => (1040.0 + 360.0 * x, (2.0 * x).fract()),
                    ObstacleCue::Duck | ObstacleCue::Slug => (1480.0 - 1040.0 * x, x),
                };
                let envelope = 4.0 * phase * (1.0 - phase);
                let p = adv(&mut self.ph[0], hz, dt);
                (sine(p) + 0.18 * sine(2.0 * p)) * envelope * v * 0.24
            }
        };
        match self.patch {
            // GAME_DESIGN §8 tail trim: fade to zero at the voice's end.
            Patch::Sfx(_) => s * ((self.len - t) / SFX_FADE_SECS).clamp(0.0, 1.0),
            // Fade both mid and side before panning and the delay send.
            Patch::Instr(_) if self.len - t < INSTR_FADE_SECS => {
                let gain = (self.len - t) / INSTR_FADE_SECS;
                self.side *= gain;
                s * gain
            }
            Patch::Instr(_) => s,
        }
    }

    /// Mix stereo frames into `out` (interleaved L,R).
    pub fn render_add(&mut self, out: &mut [f32], dt: f32) {
        if !self.active {
            return;
        }
        for fr in out.chunks_exact_mut(2) {
            let s = self.sample(dt);
            fr[0] += s * self.gl + self.side;
            fr[1] += s * self.gr - self.side;
            if self.t >= self.len {
                self.active = false;
                break;
            }
        }
    }

    /// As `render_add`, also adding the signal times each send's amount into
    /// `echo` and `room` (same layout).
    pub fn render_add_sends(&mut self, out: &mut [f32], echo: &mut [f32], room: &mut [f32], dt: f32) {
        if !self.active {
            return;
        }
        if self.send == [0.0; 2] {
            return self.render_add(out, dt);
        }
        let [ke, kr] = self.send;
        for ((fr, e), w) in out.chunks_exact_mut(2).zip(echo.chunks_exact_mut(2)).zip(room.chunks_exact_mut(2)) {
            let s = self.sample(dt);
            if self.level != self.level_to {
                self.level += (self.level_to - self.level) * (dt / LEVEL_SECS).min(1.0);
                if (self.level_to - self.level).abs() < 1e-4 {
                    self.level = self.level_to;
                }
            }
            let (l, r) = ((s * self.gl + self.side) * self.level, (s * self.gr - self.side) * self.level);
            fr[0] += l;
            fr[1] += r;
            e[0] += l * ke;
            e[1] += r * ke;
            w[0] += l * kr;
            w[1] += r * kr;
            if self.t >= self.len {
                self.active = false;
                break;
            }
        }
    }

    pub fn patch_is(&self, p: Patch) -> bool {
        self.patch == p
    }
}

/// Spacing shared with the controller accent.
pub const MILESTONE_STEP_MS: u32 = 60;

// Equal-tempered third and fifth. Sustain the fifth through the decay.
fn milestone_pitch(root: f32, minor: f32, t: f32) -> f32 {
    let third = if minor > 0.5 { 1.1892071 } else { 1.2599211 };
    let step = MILESTONE_STEP_MS as f32 / 1000.0;
    root * if t < step { 1.0 } else if t < 2.0 * step { third } else { 1.4983071 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn snares_and_claps_spread_round_a_steady_middle() {
        for instr in [Instr::Snare, Instr::Clap] {
            for kit in [0.0, 7.0] {
                let [mut mid, mut side, mut lean] = [0.0f32; 3];
                for var in 0..20 {
                    let mut v = Voice::default();
                    v.start(Patch::Instr(instr), kit, 0.8, 0.1, 0.0, var as f32 / 20.0, 1);
                    let mut out = vec![0.0f32; 2 * 24_000];
                    v.render_add(&mut out, 1.0 / 48_000.0);
                    for s in out.chunks(2) {
                        mid += (s[0] + s[1]).powi(2);
                        side += (s[0] - s[1]).powi(2);
                        lean += s[0].powi(2) - s[1].powi(2);
                    }
                }
                let wide = side / mid;
                assert!((0.03..0.3).contains(&wide), "{instr:?} in kit {kit}: {wide}");
                assert!(lean.abs() / (mid + side) < 0.05, "{instr:?} in kit {kit} leans {lean}");
            }
        }
    }

    /// Wide, centred, whole in one ear or folded to mono, and no buzz or
    /// beat that swallows the chord.
    #[test]
    fn a_pad_is_wide_and_steady() {
        for var in [0.0, 0.31, 0.5, 0.77, 0.99] {
            let mut v = Voice::default();
            v.start(Patch::Instr(Instr::Pad), 220.0, 0.8, 4.0, 0.0, var, 1);
            let mut out = vec![0.0f32; 2 * 4 * 48_000];
            v.render_add(&mut out, 1.0 / 48_000.0);
            let rms = |f: &dyn Fn(&[f32]) -> f32, part: &[f32]| (part.chunks(2).map(|s| f(s).powi(2)).sum::<f32>() / (part.len() / 2) as f32).sqrt();
            let held = &out[2 * 24_000..];
            let (l, r) = (rms(&|s| s[0], held), rms(&|s| s[1], held));
            let (mid, side) = (rms(&|s| (s[0] + s[1]) / 2.0, held), rms(&|s| (s[0] - s[1]) / 2.0, held));
            assert!((l / r).log2().abs() < 0.35, "var {var}: {l} left, {r} right");
            assert!((0.3..1.1).contains(&(side / mid)), "var {var}: side {side}, mid {mid}");
            let quarters: Vec<f32> = held.chunks(2 * 12_000).map(|p| rms(&|s| s[0] + s[1], p)).collect();
            let (low, high) = quarters.iter().fold((f32::MAX, 0.0f32), |(a, b), &q| (a.min(q), b.max(q)));
            assert!(low > 0.35 * high, "var {var}: {low} to {high}");
            assert!(out.iter().all(|s| s.abs() < 0.5), "var {var}");
        }
    }

    #[test]
    fn instrument_tails_end_smoothly_inside_a_block() {
        for hz in [44100, 48000] {
            for instr in [Instr::Kick, Instr::Lead, Instr::Snare] {
                let render = |block| {
                    let mut v = Voice::default();
                    v.start(Patch::Instr(instr), 220.0, 1.0, 0.1, 0.0, 0.0, 1);
                    let mut dry = vec![0.0; hz * 2];
                    let (mut wet, mut room) = (dry.clone(), dry.clone());
                    for (a, b) in dry.chunks_mut(block).zip(wet.chunks_mut(block)) {
                        v.render_add_sends(a, b, &mut room[..b.len()], 1.0 / hz as f32);
                    }
                    assert!(!v.active);
                    (dry, wet)
                };
                let (dry, wet) = render(hz * 2);
                let (single, send) = render(2);
                assert!(dry == single && wet == send);
                if instr == Instr::Kick {
                    let end = hz * 6 / 10;
                    let tail = &dry[2 * (end - hz / 100)..];
                    assert!(tail.iter().any(|x| x.abs() > 0.01));
                    assert!(tail.windows(3).all(|w| (w[2] - w[0]).abs() < 0.001));
                }
            }
        }
    }

    #[test]
    fn milestone_follows_each_song_triad() {
        for s in crate::song::CATALOGUE.iter() {
            let key = crate::SfxCmd::milestone_key(s.id);
            let root = midi_to_hz(60.0 + (key & 15) as f32);
            for (t, degree) in [(0.0, 0), (0.06, 2), (0.12, 4), (0.3, 4)] {
                let expected = s.scale.note(60 + s.root % 12, degree);
                let pitch = milestone_pitch(root, (key >> 8) as f32, t);
                assert!((pitch - midi_to_hz(expected as f32)).abs() < 0.01, "{}", s.id);
            }
        }
    }

    use super::*;

    const ALL: &[Patch] = &[
        Patch::Instr(Instr::Bell),
        Patch::Instr(Instr::Pulse),
        Patch::Instr(Instr::Reese),
        Patch::Instr(Instr::Clap),
        Patch::Instr(Instr::Riser),
        Patch::Instr(Instr::SubDrop),
        Patch::Instr(Instr::Crash),
        Patch::Instr(Instr::Kick),
        Patch::Instr(Instr::Snare),
        Patch::Instr(Instr::Hat),
        Patch::Instr(Instr::OpenHat),
        Patch::Instr(Instr::Bass),
        Patch::Instr(Instr::Lead),
        Patch::Instr(Instr::Pad),
        Patch::Instr(Instr::Pluck),
        Patch::Sfx(Sfx::Shot),
        Patch::Sfx(Sfx::HitPerfect),
        Patch::Sfx(Sfx::HitGreat),
        Patch::Sfx(Sfx::Bullseye),
        Patch::Sfx(Sfx::HitGood),
        Patch::Sfx(Sfx::Miss),
        Patch::Sfx(Sfx::MineHit),
        Patch::Sfx(Sfx::Milestone),
        Patch::Sfx(Sfx::UiMove),
        Patch::Sfx(Sfx::UiSelect),
        Patch::Sfx(Sfx::Metronome),
        Patch::Sfx(Sfx::Stray),
        Patch::Sfx(Sfx::HoldTick),
        Patch::Sfx(Sfx::Fail),
        Patch::Sfx(Sfx::Recover),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Left)),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Right)),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Duck)),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Slug)),
        Patch::Sfx(Sfx::Whoosh),
        Patch::Sfx(Sfx::BossRise),
        Patch::Sfx(Sfx::BossSink),
        Patch::Sfx(Sfx::SlugPop),
        Patch::Sfx(Sfx::Split),
        Patch::Sfx(Sfx::Clang),
        Patch::Sfx(Sfx::Charge(Charge::Full)),
        Patch::Sfx(Sfx::Charge(Charge::Spent)),
        Patch::Sfx(Sfx::Charge(Charge::Over)),
        Patch::Sfx(Sfx::Charge(Charge::Refused)),
        Patch::Sfx(Sfx::Gunship(Gunship::Swoop)),
        Patch::Sfx(Sfx::Gunship(Gunship::Gather)),
        Patch::Sfx(Sfx::Gunship(Gunship::Leave)),
        Patch::Sfx(Sfx::Gunship(Gunship::Boom)),
        Patch::Sfx(Sfx::Rush),
        Patch::Sfx(Sfx::Smash),
        Patch::Sfx(Sfx::Reward(Reward::Tick(0))),
        Patch::Sfx(Sfx::Reward(Reward::Tick(9))),
        Patch::Sfx(Sfx::Reward(Reward::Grade)),
        Patch::Sfx(Sfx::Reward(Reward::Star(0))),
        Patch::Sfx(Sfx::Reward(Reward::Star(2))),
        Patch::Sfx(Sfx::Reward(Reward::Best)),
        Patch::Sfx(Sfx::Reward(Reward::Medal)),
        Patch::Sfx(Sfx::Reward(Reward::Unlock)),
    ];

    #[test]
    fn every_patch_is_finite_audible_bounded_and_ends() {
        let rate = 48_000.0;
        for &p in ALL {
            let mut v = Voice::default();
            v.start(p, 220.0, 1.0, 0.3, 0.0, 0.7, 1);
            let mut buf = vec![0.0f32; 2 * 48_000 * 2];
            for chunk in buf.chunks_mut(2 * 192) {
                v.render_add(chunk, 1.0 / rate);
            }
            let peak = buf.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(buf.iter().all(|s| s.is_finite()), "{p:?} not finite");
            assert!(peak > 0.01, "{p:?} silent ({peak})");
            assert!(peak < 1.5, "{p:?} too loud ({peak})");
            assert!(!v.active, "{p:?} never ended");
            // Tail is silent once the voice has ended.
            assert!(buf[buf.len() - 200..].iter().all(|&s| s == 0.0), "{p:?} rings past end");
        }
    }

    #[test]
    fn karplus_strong_pitch_tracks_frequency() {
        // Count rising zero crossings of a 220 Hz pluck over 0.2 s.
        let mut v = Voice::default();
        v.start(Patch::Instr(Instr::Pluck), 220.0, 1.0, 0.5, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 48_000];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        let mono: Vec<f32> = buf.chunks(2).map(|f| f[0]).skip(4_800).take(9_600).collect();
        // Low-pass the period: compare autocorrelation at the expected lag.
        let lag = (48_000.0f32 / 220.0).round() as usize;
        let corr = |l: usize| mono.iter().zip(&mono[l..]).map(|(a, b)| a * b).sum::<f32>();
        assert!(corr(lag) > 0.8 * corr(0), "{} vs {}", corr(lag), corr(0));
        assert!(corr(lag / 2) < corr(lag));
    }

    #[test]
    fn plucks_are_in_tune_across_their_range() {
        for n in [47u8, 59, 67, 72, 79, 84, 91, 96, 100] {
            let f = midi_to_hz(f32::from(n));
            let mut v = Voice::default();
            v.start(Patch::Instr(Instr::Pluck), f, 1.0, 0.5, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * 9_600];
            v.render_add(&mut buf, 1.0 / 48_000.0);
            let x: Vec<f64> = buf.chunks(2).map(|c| f64::from(c[0] + c[1])).collect();
            // The autocorrelation's peak, between samples, several periods out.
            let periods = 8.0;
            let expected = periods * 48_000.0 / f64::from(f);
            let r = |l: usize| x[480..5_280].iter().zip(&x[480 + l..]).map(|(a, b)| a * b).sum::<f64>();
            let l = (expected as usize - 4..expected as usize + 6).max_by(|&a, &b| r(a).total_cmp(&r(b))).unwrap();
            let (a, b, c) = (r(l - 1), r(l), r(l + 1));
            let lag = l as f64 + 0.5 * (a - c) / (a - 2.0 * b + c);
            let cents = 1200.0 * (expected / lag).log2();
            assert!(cents.abs() < 3.0, "MIDI {n}: {cents:+.1} cents");
        }
    }

    #[test]
    fn legato_bass_does_not_drop_to_silence() {
        for i in [Instr::Bass, Instr::Reese] {
            let mut v = Voice::default();
            v.start(Patch::Instr(i), 87.3, 0.9, 1.0, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * 4_800];
            v.render_add(&mut buf, 1.0 / 48_000.0);
            // The largest step between samples while the note just rings.
            let step = |b: &[f32]| b.chunks(2).map(|c| c[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
            let ringing = step(&buf[2 * 2_400..]);
            let last = [buf[buf.len() - 2], 0.0];
            v.retrigger(87.3, 0.9, 1.0, 2);
            let mut after = vec![0.0f32; 2 * 16];
            v.render_add(&mut after, 1.0 / 48_000.0);
            let joined: Vec<f32> = last.into_iter().chain(after).collect();
            assert!(step(&joined) < 1.5 * ringing, "{i:?}: {} against {ringing}", step(&joined));
        }
    }

    #[test]
    fn a_high_pulse_has_no_energy_between_its_harmonics() {
        // MIDI 99: its naive square folded back at -15 dB.
        let f = midi_to_hz(99.0);
        let (mut p, mut x) = (0.0, Vec::new());
        for _ in 0..48_000 {
            x.push(pulse(adv(&mut p, f, 1.0 / 48_000.0), 0.5, f / 48_000.0));
        }
        let level = |hz: f32| {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, s) in x.iter().enumerate() {
                let (sin, cos) = (std::f64::consts::TAU * f64::from(hz) * i as f64 / 48_000.0).sin_cos();
                let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / 48_000.0).cos();
                re += f64::from(*s) * cos * hann;
                im += f64::from(*s) * sin * hann;
            }
            10.0 * (re * re + im * im).log10()
        };
        let tone = level(f);
        // Where harmonics 21 and 23 fold to.
        for k in [21.0, 23.0f32] {
            let alias = level((k * f - 48_000.0).abs());
            assert!(alias < tone - 40.0, "harmonic {k}: {:.1} dB", alias - tone);
        }
    }

    #[test]
    fn mono_retrigger_glides_without_restarting_phase() {
        let mut v = Voice::default();
        v.start(Patch::Instr(Instr::Bass), 55.0, 1.0, 0.2, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 4_800];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        v.retrigger(110.0, 1.0, 0.2, 2);
        assert!((v.current_freq() - 55.0).abs() < 0.5);
        v.render_add(&mut buf, 1.0 / 48_000.0);
        assert!((v.current_freq() - 110.0).abs() < 2.0);
        assert!(v.active);
    }

    /// Peak and energy of one SFX voice at full velocity.
    fn sfx_level(sfx: Sfx) -> (f32, f32) {
        let mut v = Voice::default();
        v.start(Patch::Sfx(sfx), 0.0, 1.0, 0.0, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 24_000];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        (buf.iter().fold(0.0f32, |m, s| m.max(s.abs())), buf.iter().map(|s| s * s).sum())
    }

    #[test]
    fn a_bullseye_glints_over_the_hit_without_covering_it() {
        let ((hit, hit_e), (glint, glint_e)) = (sfx_level(Sfx::HitPerfect), sfx_level(Sfx::Bullseye));
        assert!(glint > 0.1 && glint < 0.4 * hit && glint_e < 0.1 * hit_e, "glint {glint} {glint_e} hit {hit} {hit_e}");
        assert!(Sfx::Bullseye.cosmetic() && !Sfx::Bullseye.is_hit(), "gives its voice up to a hit");
    }

    #[test]
    fn only_great_cracks_before_the_plain_tuned_note() {
        // Level over 2 kHz against level under it, from `a` to `b` ms.
        let bright = |sfx: Sfx, a: usize, b: usize| {
            let mut v = Voice::default();
            v.start(Patch::Sfx(sfx), 660.0, 1.0, 0.0, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * 4_800];
            v.render_add(&mut buf, 1.0 / 48_000.0);
            let (mut lp, mut high, mut low) = (0.0, 0.0, 0.0);
            for (i, f) in buf.chunks(2).enumerate() {
                let l = onepole(&mut lp, f[0], 2_000.0, 1.0 / 48_000.0);
                if (48 * a..48 * b).contains(&i) {
                    high += (f[0] - l).powi(2);
                    low += l * l;
                }
            }
            10.0 * (high / low).log10()
        };
        for sfx in [Sfx::HitPerfect, Sfx::HitGreat] {
            let (crack, note) = (bright(sfx, 0, 1), bright(sfx, 10, 40));
            println!("{sfx:?}: {crack:+.1} dB, then {note:+.1} dB; peak and energy {:?}", sfx_level(sfx));
            assert!((if sfx == Sfx::HitPerfect { crack < -5.0 } else { crack > 0.0 }) && note < -6.0, "{sfx:?}: {crack} dB, then {note} dB");
        }
    }

    #[test]
    fn a_hit_brightens_with_the_multiplier_without_getting_louder() {
        for sfx in [Sfx::HitPerfect, Sfx::HitGreat] {
            let render = |tier: u32| {
                let mut v = Voice::default();
                v.start(Patch::Sfx(sfx), 880.0, 1.0, 0.0, 0.0, 0.5, 1);
                v.set_impact(Sfx::at_tier(Sfx::tuned_variant(81, 7), tier));
                let mut buf = vec![0.0f32; 2 * 4_800];
                v.render_add(&mut buf, 1.0 / 48_000.0);
                buf.chunks(2).map(|f| f[0]).collect::<Vec<f32>>()
            };
            // Level of the double octave, and the peak.
            let glow = |x: &[f32]| {
                let sum = |shift: f32| x.iter().enumerate().map(|(i, s)| s * sine(i as f32 * 3520.0 / 48_000.0 + shift)).sum::<f32>();
                sum(0.0).hypot(sum(0.25))
            };
            let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            let tiers: Vec<_> = (0..4).map(render).collect();
            for w in tiers.windows(2) {
                assert!(glow(&w[1]) > 1.2 * glow(&w[0]), "{sfx:?}: {} then {}", glow(&w[0]), glow(&w[1]));
            }
            assert!(peak(&tiers[3]) < 1.06 * peak(&tiers[0]), "{sfx:?}: {} then {}", peak(&tiers[0]), peak(&tiers[3]));
        }
        assert_eq!(Impact::from_variant(Sfx::at_tier(Impact::Core.variant(Sfx::hit_seed(u32::MAX)), 2)), Impact::Core);
    }

    #[test]
    fn stray_and_hold_tick_sit_under_the_hit_sounds() {
        let (good_peak, good_e) = sfx_level(Sfx::HitGood);
        let (perfect_peak, _) = sfx_level(Sfx::HitPerfect);
        let (stray_peak, stray_e) = sfx_level(Sfx::Stray);
        let (tick_peak, tick_e) = sfx_level(Sfx::HoldTick);
        // GAME_DESIGN §8: a stray is a dull clink well below a hit; ticks are quiet.
        assert!(stray_peak < 0.6 * perfect_peak && stray_e < 0.5 * good_e, "stray {stray_peak} {stray_e} vs {good_peak} {good_e}");
        assert!(tick_peak < 0.5 * good_peak && tick_e < 0.1 * good_e, "tick {tick_peak} {tick_e}");
        assert!(stray_peak > 0.02 && tick_peak > 0.02, "audible");
    }

    #[test]
    fn great_sits_between_perfect_and_good_and_left_shots_are_lower() {
        let (perfect_peak, perfect_e) = sfx_level(Sfx::HitPerfect);
        let (great_peak, great_e) = sfx_level(Sfx::HitGreat);
        let (_, good_e) = sfx_level(Sfx::HitGood);
        assert!(great_peak > 0.1 && great_peak <= perfect_peak, "great {great_peak} perfect {perfect_peak}");
        assert!(great_e < perfect_e && great_e > 0.3 * good_e, "great {great_e} perfect {perfect_e} good {good_e}");
        // Shot pitch by hand: left 10% lower, and it changes the sound.
        assert_eq!(Sfx::shot_pitch(Sfx::shot_variant(0, 1234)), 0.9);
        assert_eq!(Sfx::shot_pitch(Sfx::shot_variant(1, 1234)), 1.0);
        let render = |pitch: f32| {
            let mut v = Voice::default();
            v.start(Patch::Sfx(Sfx::Shot), pitch, 1.0, 0.0, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * 960];
            v.render_add(&mut buf, 1.0 / 48_000.0);
            buf
        };
        assert_ne!(render(0.9), render(1.0));
        assert_eq!(render(0.0), render(1.0), "no pitch given = right-hand pitch");
    }

    #[test]
    fn sfx_tails_end_within_120_ms_and_fade_out() {
        // GAME_DESIGN §8: tails end by 120 ms; the mine crunch (150 ms) and the
        // combo accent's 3-note arpeggio, the recovery chime, the fail and the boss are the only longer sounds during play.
        let rate = 48_000.0;
        for &p in ALL {
            let Patch::Sfx(sfx) = p else { continue };
            let limit = match sfx {
                Sfx::MineHit => 0.15,
                Sfx::Milestone | Sfx::Recover => 0.2,
                Sfx::Reward(_) => 0.42, // results only
                Sfx::Fail => 0.4,
                Sfx::Gunship(Gunship::Swoop) => 0.9, // over before its shot
                Sfx::Gunship(Gunship::Gather) => 0.42, // ends on its shot
                Sfx::Gunship(Gunship::Leave) => 0.4, // gone before its slug lands
                Sfx::Gunship(Gunship::Boom) => 0.5, // low, and under the hits
                Sfx::Rush => 0.3, // in the last beat, ends as it arrives
                Sfx::Smash => 0.3, // under the crunch, gone within a beat
                Sfx::BossRise => 1.7, // before the fight, and under the hits
                Sfx::BossSink => 1.0, // after it
                Sfx::Charge(Charge::Full | Charge::Over) => 0.2,
                Sfx::Charge(Charge::Spent) => 0.3,
                _ => SFX_TAIL_SECS,
            };
            assert!(sfx.length_secs() <= limit + 1e-6, "{sfx:?} {} s", sfx.length_secs());
            let mut v = Voice::default();
            v.start(p, if matches!(sfx, Sfx::Reward(_) | Sfx::Milestone | Sfx::Recover | Sfx::Charge(_)) { 261.6 } else { 0.0 }, 1.0, 0.0, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * (1.8 * rate) as usize];
            v.render_add(&mut buf, 1.0 / rate);
            assert!(!v.active, "{sfx:?} still playing");
            let end = (sfx.length_secs() * rate) as usize;
            // (1 ms of slack for f32 time accumulation.)
            assert!(buf[2 * (end + 48)..].iter().all(|&s| s == 0.0), "{sfx:?} rings past {end}");
            // The last 2 ms before the end are already near silent (faded, no click).
            let last = buf[2 * (end - 96)..2 * end].iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(last < 0.03, "{sfx:?} ends at {last}");
        }
    }

    #[test]
    fn miss_is_a_soft_sweep_with_no_transient() {
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Miss), 0.0, 1.0, 0.0, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 4_800];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        let peak = |a: usize, b: usize| buf[2 * a..2 * b].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        // The first millisecond is much quieter than the body (5 ms attack).
        assert!(peak(0, 48) < 0.25 * peak(240, 1_440), "{} vs {}", peak(0, 48), peak(240, 1_440));
        // Pitch falls: fewer rising zero crossings late than early.
        let crossings = |a: usize, b: usize| buf[2 * a..2 * b].chunks(2).collect::<Vec<_>>().windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count();
        assert!(crossings(240, 2_160) > crossings(2_640, 4_560), "{} vs {}", crossings(240, 2_160), crossings(2_640, 4_560));
    }

    #[test]
    fn onset_is_immediate() {
        // Feedback must start at the first sample, not after an attack: the
        // first 2 ms of a shot carry energy.
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Shot), 0.0, 1.0, 0.0, 0.0, 0.3, 2);
        let mut buf = vec![0.0f32; 2 * 96];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        assert!(buf.iter().map(|s| s.abs()).sum::<f32>() > 0.5);
    }
}
