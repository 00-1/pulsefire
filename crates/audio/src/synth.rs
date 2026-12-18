//! Procedural instruments and feedback sounds. Every sound is synthesised;
//! nothing is sampled. Voices are plain `Copy` structs living in fixed pools.

use crate::rng::Noise;
use core::f32::consts::{FRAC_PI_4, TAU};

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
    Pluck,
    /// Two-operator FM bell lead.
    Bell,
}

/// Gameplay / UI feedback one-shots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    /// Dry click on every trigger edge.
    Shot,
    /// Bright inharmonic ring for Perfect.
    HitPerfect,
    /// Softer falling tone for Great/Good.
    HitGood,
    Miss,
    /// Harsh buzz for shooting a decoy.
    MineHit,
    /// Rising accent on combo milestones (variant = step).
    Milestone,
    UiMove,
    UiSelect,
    /// Calibration click; variant 1 = accented downbeat.
    Metronome,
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
    t: f32,
    /// Gate length (seconds) for sustained instruments.
    gate: f32,
    /// Total length after which the voice frees itself.
    len: f32,
    freq: f32,
    vel: f32,
    gl: f32,
    gr: f32,
    ph: [f32; 3],
    lp: f32,
    lp2: f32,
    noise: Noise,
    var: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            patch: Patch::Sfx(Sfx::Shot),
            active: false,
            serial: 0,
            t: 0.0,
            gate: 0.0,
            len: 0.0,
            freq: 0.0,
            vel: 0.0,
            gl: 0.0,
            gr: 0.0,
            ph: [0.0; 3],
            lp: 0.0,
            lp2: 0.0,
            noise: Noise::new(1),
            var: 0.5,
        }
    }
}

#[inline]
fn sine(ph: f32) -> f32 {
    (ph * TAU).sin()
}
#[inline]
fn saw(ph: f32) -> f32 {
    2.0 * (ph - ph.floor()) - 1.0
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
    /// Start a voice. `freq` is ignored by unpitched patches. `var` in 0..1
    /// varies timbre only.
    pub fn start(&mut self, patch: Patch, freq: f32, vel: f32, gate: f32, pan: f32, var: f32, serial: u64) {
        let len = match patch {
            Patch::Instr(Instr::Kick) => 0.6,
            Patch::Instr(Instr::Snare) => 0.4,
            Patch::Instr(Instr::Hat) => 0.12,
            Patch::Instr(Instr::OpenHat) => 0.5,
            Patch::Instr(Instr::Bass) => gate + 0.06,
            Patch::Instr(Instr::Lead) => gate + 0.15,
            Patch::Instr(Instr::Pad) => gate + 0.6,
            Patch::Instr(Instr::Pluck) => 0.9,
            Patch::Instr(Instr::Bell) => gate + 0.9,
            Patch::Sfx(Sfx::Shot) => 0.08,
            Patch::Sfx(Sfx::HitPerfect) => 0.55,
            Patch::Sfx(Sfx::HitGood) => 0.25,
            Patch::Sfx(Sfx::Miss) => 0.35,
            Patch::Sfx(Sfx::MineHit) => 0.45,
            Patch::Sfx(Sfx::Milestone) => 0.7,
            Patch::Sfx(Sfx::UiMove) => 0.06,
            Patch::Sfx(Sfx::UiSelect) => 0.2,
            Patch::Sfx(Sfx::Metronome) => 0.06,
        };
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        *self = Voice {
            patch,
            active: true,
            serial,
            t: 0.0,
            gate,
            len,
            freq,
            vel,
            gl: a.cos(),
            gr: a.sin(),
            ph: [0.0, 0.25 * var, 0.5 * var],
            lp: 0.0,
            lp2: 0.0,
            noise: Noise::new((var * 1e6) as u32 ^ (serial as u32).wrapping_mul(2_654_435_761)),
            var,
        };
    }

    /// Next mono sample; advances time.
    #[inline]
    fn sample(&mut self, dt: f32) -> f32 {
        let t = self.t;
        self.t += dt;
        let v = self.vel;
        match self.patch {
            Patch::Instr(Instr::Kick) => {
                let f = 45.0 + 115.0 * decay(t, 0.035);
                let body = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.28);
                let click = self.noise.next() * decay(t, 0.002) * 0.35;
                (body + click) * v * 0.9
            }
            Patch::Instr(Instr::Snare) => {
                let tone = sine(adv(&mut self.ph[0], 185.0, dt)) * decay(t, 0.05) * 0.5;
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 1200.0, dt);
                let band = onepole(&mut self.lp2, n - low, 7000.0, dt);
                (tone + band * 1.3 * decay(t, 0.11)) * v * 0.6
            }
            Patch::Instr(Instr::Hat) | Patch::Instr(Instr::OpenHat) => {
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 6000.0, dt);
                let tau = if matches!(self.patch, Patch::Instr(Instr::Hat)) { 0.028 } else { 0.14 };
                (n - low) * decay(t, tau) * v * 0.35
            }
            Patch::Instr(Instr::Bass) => {
                let f = self.freq;
                let raw = saw(adv(&mut self.ph[0], f, dt)) * 0.6 + sine(adv(&mut self.ph[1], f * 0.5, dt)) * 0.6;
                let fc = 180.0 + 1600.0 * decay(t, 0.09) * v;
                let y = onepole(&mut self.lp, raw, fc, dt);
                let y = onepole(&mut self.lp2, y, fc * 1.5, dt);
                y * ar(t, 0.004, self.gate, 0.06) * v * 0.55
            }
            Patch::Instr(Instr::Lead) => {
                let vib = if t > 0.15 { 1.0 + 0.004 * sine(t * 5.5) } else { 1.0 };
                let f = self.freq * vib;
                let raw = saw(adv(&mut self.ph[0], f * 1.006, dt)) + saw(adv(&mut self.ph[1], f * 0.994, dt));
                let fc = 900.0 + 3200.0 * decay(t, 0.18);
                let y = onepole(&mut self.lp, raw * 0.5, fc, dt);
                let env = ar(t, 0.008, self.gate, 0.15) * (0.6 + 0.4 * decay(t, 0.2));
                y * env * v * 0.3
            }
            Patch::Instr(Instr::Pad) => {
                let f = self.freq;
                let raw = tri(adv(&mut self.ph[0], f * 1.003, dt)) + tri(adv(&mut self.ph[1], f * 0.997, dt)) + 0.5 * tri(adv(&mut self.ph[2], f * 2.0, dt));
                let y = onepole(&mut self.lp, raw * 0.4, 1400.0, dt);
                y * ar(t, 0.35, self.gate, 0.6) * v * 0.16
            }
            Patch::Instr(Instr::Pluck) => {
                let p = adv(&mut self.ph[0], self.freq, dt);
                let raw = if p < 0.3 { 1.0 } else { -0.43 };
                let y = onepole(&mut self.lp, raw, 300.0 + 5000.0 * decay(t, 0.06), dt);
                y * decay(t, 0.22) * v * 0.22
            }
            Patch::Instr(Instr::Bell) => {
                let f = self.freq;
                let index = 0.6 + 3.5 * decay(t, 0.12);
                let m = sine(adv(&mut self.ph[1], f * 3.5, dt)) * index;
                let p = adv(&mut self.ph[0], f, dt);
                let c = ((p + m / TAU) * TAU).sin();
                c * decay(t, 0.55) * ar(t, 0.002, self.gate + 0.6, 0.3) * v * 0.28
            }
            Patch::Sfx(Sfx::Shot) => {
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 2500.0, dt);
                let f = (1300.0 + 1200.0 * decay(t, 0.015)) * (0.95 + 0.1 * self.var);
                let blip = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.02) * 0.35;
                ((n - low) * decay(t, 0.01) + blip) * v * 0.5
            }
            Patch::Sfx(Sfx::HitPerfect) => {
                let f0 = 660.0 * (1.0 + 0.12 * self.var);
                let a = sine(adv(&mut self.ph[0], f0, dt)) * decay(t, 0.16);
                let b = sine(adv(&mut self.ph[1], f0 * 2.76, dt)) * decay(t, 0.07) * 0.6;
                let n = self.noise.next() * decay(t, 0.004) * 0.5;
                (a + b + n) * v * 0.45
            }
            Patch::Sfx(Sfx::HitGood) => {
                let f = (300.0 + 600.0 * decay(t, 0.05)) * (0.95 + 0.1 * self.var);
                let s = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.08);
                let n = onepole(&mut self.lp, self.noise.next(), 3000.0, dt) * decay(t, 0.04);
                (s + n) * v * 0.4
            }
            Patch::Sfx(Sfx::Miss) => {
                let f = 55.0 + 55.0 * decay(t, 0.1);
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.12) * v * 0.45
            }
            Patch::Sfx(Sfx::MineHit) => {
                let sq = |p: f32| if p < 0.5 { 1.0 } else { -1.0 };
                let raw = sq(adv(&mut self.ph[0], 98.0, dt)) + sq(adv(&mut self.ph[1], 103.5, dt));
                onepole(&mut self.lp, raw * 0.5, 1800.0, dt) * decay(t, 0.16) * v * 0.4
            }
            Patch::Sfx(Sfx::Milestone) => {
                let step = (t / 0.06).min(3.0) as usize;
                let ratio = [1.0, 1.25, 1.5, 2.0][step];
                let f = self.freq.max(220.0) * ratio;
                (sine(adv(&mut self.ph[0], f, dt)) * 0.7 + tri(adv(&mut self.ph[1], f * 2.0, dt)) * 0.15) * decay(t, 0.3) * v * 0.35
            }
            Patch::Sfx(Sfx::UiMove) => sine(adv(&mut self.ph[0], 1200.0, dt)) * decay(t, 0.015) * v * 0.25,
            Patch::Sfx(Sfx::UiSelect) => {
                let f = 800.0 + 800.0 * (1.0 - decay(t, 0.03));
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.06) * v * 0.3
            }
            Patch::Sfx(Sfx::Metronome) => {
                let f = if self.var > 0.5 { 1500.0 } else { 1000.0 };
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.012) * v * 0.6
            }
        }
    }

    /// Mix `frames` stereo frames into `out` (interleaved L,R).
    pub fn render_add(&mut self, out: &mut [f32], dt: f32) {
        if !self.active {
            return;
        }
        for fr in out.chunks_exact_mut(2) {
            let s = self.sample(dt);
            fr[0] += s * self.gl;
            fr[1] += s * self.gr;
        }
        if self.t >= self.len {
            self.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Patch; 18] = [
        Patch::Instr(Instr::Bell),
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
        Patch::Sfx(Sfx::HitGood),
        Patch::Sfx(Sfx::Miss),
        Patch::Sfx(Sfx::MineHit),
        Patch::Sfx(Sfx::Milestone),
        Patch::Sfx(Sfx::UiMove),
        Patch::Sfx(Sfx::UiSelect),
        Patch::Sfx(Sfx::Metronome),
    ];

    #[test]
    fn every_patch_is_finite_audible_bounded_and_ends() {
        let rate = 48_000.0;
        for p in ALL {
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
