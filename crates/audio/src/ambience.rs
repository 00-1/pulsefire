//! The sound of a song's world (GAME_DESIGN §8): wind, rain, embers, insects
//! and the like, under the menus, the pause and the quiet parts of a song.
//!
//! One synth plays every bed from a table: two bands of wandering noise
//! (wind), bright noise that can come in waves (rain, surf), a low hum, and
//! single sounds scattered at random (drops, chirps, crackles, chimes). It
//! never allocates after `new` and renders the same for any block size.

use crate::rng::{Noise, Rng};
use crate::synth::midi_to_hz;
use core::f32::consts::{PI, TAU};

/// Beds, one per `catalogue::theme` of the game crate.
pub const BEDS: usize = 13;
/// Seconds from silence to full level. A change of bed fades out first.
const FADE_SECS: f32 = 0.8;
/// Frames between updates of the slow controls.
const TICK: u32 = 32;
const GRAINS: usize = 10;

/// A short sound scattered over the bed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grain {
    /// A drop or bubble: a sine sliding up.
    Drop,
    /// Insect or bird: a trilled sine.
    Chirp,
    /// Fire or metal: a burst of noise through a narrow band.
    Crackle,
    /// A struck glass or bell on the root, fifth or octave of the song's key.
    Chime,
}

#[derive(Clone, Copy, Debug)]
struct Scatter {
    grain: Grain,
    /// Mean number per second.
    rate: f32,
    /// Pitch range, Hz (chimes: ignored, see `Bed::root`).
    hz: [f32; 2],
    secs: f32,
    gain: f32,
}

const NONE: Scatter = Scatter { grain: Grain::Drop, rate: 0.0, hz: [0.0; 2], secs: 0.0, gain: 0.0 };

#[derive(Clone, Copy, Debug)]
struct Bed {
    /// Wind level, and the range its band wanders over, Hz.
    wind: f32,
    band: [f32; 2],
    /// Bright noise above `hiss_hz`, and how often it swells (0 = steady).
    hiss: f32,
    hiss_hz: f32,
    swell_hz: f32,
    /// Level of a hum on `root`.
    hum: f32,
    /// MIDI note of the song's key.
    root: f32,
    scatter: [Scatter; 2],
}

const CALM: Bed = Bed { wind: 0.0, band: [200.0, 500.0], hiss: 0.0, hiss_hz: 3000.0, swell_hz: 0.0, hum: 0.0, root: 60.0, scatter: [NONE; 2] };

const fn scatter(grain: Grain, rate: f32, lo: f32, hi: f32, secs: f32, gain: f32) -> Scatter {
    Scatter { grain, rate, hz: [lo, hi], secs, gain }
}

static TABLE: [Bed; BEDS] = [
    // First Light: a soft dawn wind and birds.
    Bed { wind: 0.40, band: [250.0, 600.0], root: 60.0, scatter: [scatter(Grain::Chirp, 0.7, 2200.0, 3600.0, 0.22, 0.09), NONE], ..CALM },
    // Glasswork: thin cold air and glass.
    Bed { wind: 0.18, band: [700.0, 1500.0], root: 74.0, scatter: [scatter(Grain::Chime, 0.8, 0.0, 0.0, 1.6, 0.10), NONE], ..CALM },
    // Ember Relay: a fire.
    Bed { wind: 0.26, band: [110.0, 260.0], root: 45.0, hum: 0.02, scatter: [scatter(Grain::Crackle, 9.0, 900.0, 3800.0, 0.03, 0.55), scatter(Grain::Crackle, 1.2, 300.0, 800.0, 0.07, 0.75)], ..CALM },
    // Static Bloom: a warm meadow, insects and birds.
    Bed { wind: 0.28, band: [300.0, 800.0], root: 65.0, scatter: [scatter(Grain::Chirp, 2.2, 3800.0, 5200.0, 0.16, 0.035), scatter(Grain::Chirp, 0.4, 1800.0, 2800.0, 0.30, 0.07)], ..CALM },
    // Lantern Drift: a night pond, crickets and drops.
    Bed { wind: 0.28, band: [180.0, 420.0], root: 63.0, scatter: [scatter(Grain::Chirp, 2.6, 4000.0, 4400.0, 0.24, 0.045), scatter(Grain::Drop, 0.8, 500.0, 1000.0, 0.10, 0.11)], ..CALM },
    // Copper Circuit: a machine hall.
    Bed { wind: 0.24, band: [260.0, 600.0], root: 55.0, hum: 0.016, scatter: [scatter(Grain::Crackle, 2.0, 1800.0, 3200.0, 0.05, 0.45), NONE], ..CALM },
    // Undertow: under water.
    Bed { wind: 0.30, band: [90.0, 240.0], root: 49.0, hum: 0.014, scatter: [scatter(Grain::Drop, 4.5, 260.0, 900.0, 0.09, 0.08), NONE], ..CALM },
    // Parallax Engine: a storm far off and a reactor.
    Bed { wind: 0.30, band: [120.0, 420.0], root: 47.0, hum: 0.018, ..CALM },
    // Moth Parade: a street at night, a lamp's buzz.
    Bed { wind: 0.22, band: [200.0, 480.0], root: 58.0, hum: 0.012, scatter: [scatter(Grain::Chirp, 3.2, 4400.0, 4900.0, 0.18, 0.040), NONE], ..CALM },
    // Salt Radio: snow wind, whistling.
    Bed { wind: 0.28, band: [450.0, 1200.0], hiss: 0.012, hiss_hz: 4500.0, swell_hz: 0.07, root: 52.0, ..CALM },
    // Second Wind: the sea.
    Bed { wind: 0.14, band: [250.0, 700.0], hiss: 0.065, hiss_hz: 900.0, swell_hz: 0.12, root: 62.0, ..CALM },
    // Night Courier: rain on a city.
    Bed { wind: 0.16, band: [120.0, 260.0], hiss: 0.030, hiss_hz: 2600.0, hum: 0.010, root: 54.0, scatter: [scatter(Grain::Drop, 12.0, 900.0, 2400.0, 0.03, 0.035), NONE], ..CALM },
    // Tin Carousel: a fairground after closing, tin chimes.
    Bed { wind: 0.30, band: [250.0, 700.0], root: 80.0, scatter: [scatter(Grain::Chime, 0.5, 0.0, 0.0, 0.9, 0.10), scatter(Grain::Crackle, 0.5, 1200.0, 2000.0, 0.06, 0.40)], ..CALM },
];

/// A sounding grain. `pan` is the two channel gains.
#[derive(Clone, Copy, Debug)]
struct Sound {
    grain: Grain,
    /// Seconds since it began; at or past `secs` it is over.
    t: f32,
    secs: f32,
    hz: f32,
    phase: f32,
    pan: [f32; 2],
    band: Band,
}

/// Two-pole band-pass (trapezoidal state-variable filter).
#[derive(Clone, Copy, Debug, Default)]
struct Band {
    st: [f32; 2],
    a: [f32; 3],
    k: f32,
}

impl Band {
    fn tune(&mut self, hz: f32, q: f32, dt: f32) {
        let g = (PI * (hz * dt).min(0.45)).tan();
        self.k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + self.k));
        self.a = [a1, g * a1, g * g * a1];
    }

    /// Unity gain at the centre.
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let v3 = x - self.st[1];
        let v1 = self.a[0] * self.st[0] + self.a[1] * v3;
        let v2 = self.st[1] + self.a[1] * self.st[0] + self.a[2] * v3;
        self.st = [2.0 * v1 - self.st[0], 2.0 * v2 - self.st[1]];
        v1 * self.k
    }
}

/// A value that wanders inside 0..=1.
#[derive(Clone, Copy, Debug)]
struct Wander {
    now: f32,
    to: f32,
    left: f32,
}

impl Wander {
    fn step(&mut self, dt: f32, rng: &mut Rng) {
        self.left -= dt;
        if self.left <= 0.0 {
            self.to = rng.f32();
            self.left = rng.range(1.0, 4.0);
        }
        self.now += (self.to - self.now) * (dt / 1.2).min(1.0);
    }
}

pub struct Ambience {
    dt: f32,
    bed: usize,
    /// Current level, moving towards the one asked for.
    level: f32,
    tick: u32,
    rng: Rng,
    noise: [Noise; 2],
    /// Band position and strength of the wind, per channel.
    gusts: [[Wander; 2]; 2],
    wind: [Band; 2],
    wind_gain: [f32; 2],
    /// Low-pass state of the bright noise (what it loses).
    dull: [f32; 2],
    dull_k: f32,
    swell: f32,
    swell_gain: f32,
    hum: [f32; 2],
    /// Cycles per frame of the hum.
    hum_step: f32,
    grains: [Sound; GRAINS],
}

impl Ambience {
    pub fn new(rate: u32) -> Self {
        let quiet = Sound { grain: Grain::Drop, t: 1.0, secs: 0.0, hz: 0.0, phase: 0.0, pan: [0.0; 2], band: Band::default() };
        let still = Wander { now: 0.5, to: 0.5, left: 0.0 };
        let mut a = Ambience {
            dt: 1.0 / rate as f32,
            bed: 0,
            level: 0.0,
            tick: 0,
            rng: Rng::new(0xA1B),
            noise: [Noise::new(0x1234_5677), Noise::new(0x7654_3211)],
            gusts: [[still; 2]; 2],
            wind: [Band::default(); 2],
            wind_gain: [0.0; 2],
            dull: [0.0; 2],
            dull_k: 0.0,
            swell: 0.0,
            swell_gain: 1.0,
            hum: [0.0; 2],
            hum_step: 0.0,
            grains: [quiet; GRAINS],
        };
        a.enter(0);
        a
    }

    /// Start bed `bed` from silence.
    fn enter(&mut self, bed: usize) {
        self.bed = bed;
        self.tick = 0;
        self.wind = [Band::default(); 2];
        self.dull = [0.0; 2];
        self.dull_k = 1.0 - (-TAU * TABLE[bed].hiss_hz * self.dt).exp();
        self.hum_step = midi_to_hz(TABLE[bed].root) * self.dt;
        for g in &mut self.grains {
            g.secs = 0.0;
        }
    }

    /// Slow controls, every `TICK` frames.
    fn control(&mut self) {
        let b = &TABLE[self.bed];
        let dt = self.dt * TICK as f32;
        for c in 0..2 {
            let [place, force] = &mut self.gusts[c];
            place.step(dt, &mut self.rng);
            force.step(dt, &mut self.rng);
            self.wind[c].tune(b.band[0] * (b.band[1] / b.band[0]).powf(place.now), 1.1, self.dt);
            self.wind_gain[c] = b.wind * (0.35 + 0.65 * force.now);
        }
        self.swell += b.swell_hz * dt;
        self.swell -= self.swell.floor();
        // A wave gathers slowly and runs out.
        self.swell_gain = if b.swell_hz > 0.0 { 0.2 + 0.8 * (PI * self.swell.powf(1.6)).sin().powi(2) } else { 1.0 };
        for s in &b.scatter {
            // At most one of a kind per tick: ticks are far shorter than the gaps.
            if s.rate > 0.0 && self.rng.chance(s.rate * dt) {
                self.spawn(s, b.root);
            }
        }
    }

    fn spawn(&mut self, s: &Scatter, root: f32) {
        let r = &mut self.rng;
        let hz = match s.grain {
            Grain::Chime => midi_to_hz(root + [0.0, 7.0, 12.0, 19.0][r.below(4) as usize]),
            _ => s.hz[0] * (s.hz[1] / s.hz[0]).powf(r.f32()),
        };
        let gain = s.gain * r.range(0.35, 1.0);
        let (pan, secs) = (r.range(0.1, 0.9), s.secs * r.range(0.7, 1.3));
        let Some(g) = self.grains.iter_mut().find(|g| g.t >= g.secs) else { return };
        *g = Sound { grain: s.grain, t: 0.0, secs, hz, phase: 0.0, pan: [gain * (1.0 - pan).sqrt(), gain * pan.sqrt()], band: Band::default() };
        g.band.tune(hz, 6.0, self.dt);
    }

    /// Add bed `bed` to interleaved stereo, moving to `level` (0..=1).
    /// Returns at once when silent and nothing is asked for.
    pub fn render_add(&mut self, out: &mut [f32], bed: usize, level: f32) {
        let bed = bed.min(BEDS - 1);
        if self.level <= 0.0 && level <= 0.0 {
            return;
        }
        // A zero request includes suspension and calibration. Leave only
        // a short declick tail, even if the requested bed also changed.
        let step = self.dt / if level <= 0.0 { 0.005 } else { FADE_SECS };
        for fr in out.chunks_exact_mut(2) {
            if bed != self.bed && self.level <= 0.0 {
                self.enter(bed);
            }
            let to = if bed == self.bed { level } else { 0.0 };
            self.level += (to - self.level).clamp(-step, step);
            if self.tick == 0 {
                self.control();
                self.tick = TICK;
            }
            self.tick -= 1;
            let y = self.frame();
            fr[0] += y[0] * self.level;
            fr[1] += y[1] * self.level;
        }
    }

    #[inline]
    fn frame(&mut self) -> [f32; 2] {
        let b = &TABLE[self.bed];
        let dt = self.dt;
        let mut y = [0.0f32; 2];
        for c in 0..2 {
            let n = self.noise[c].next();
            y[c] = self.wind[c].run(n) * self.wind_gain[c];
            if b.hiss > 0.0 {
                self.dull[c] += (n - self.dull[c]) * self.dull_k;
                y[c] += (n - self.dull[c]) * b.hiss * self.swell_gain;
            }
        }
        if b.hum > 0.0 {
            // Two close partials an octave up beat slowly.
            let f = self.hum_step;
            self.hum[0] = (self.hum[0] + f) % 1.0;
            self.hum[1] = (self.hum[1] + f * 2.006) % 1.0;
            let h = b.hum * ((self.hum[0] * TAU).sin() + 0.5 * (self.hum[1] * TAU).sin());
            y[0] += h;
            y[1] += h;
        }
        let hit = self.noise[0];
        for g in self.grains.iter_mut().filter(|g| g.t < g.secs) {
            let k = g.t / g.secs;
            let v = match g.grain {
                Grain::Drop => {
                    g.phase += g.hz * (1.0 + 0.8 * k) * dt;
                    (g.phase * TAU).sin() * (PI * k.sqrt()).sin()
                }
                Grain::Chirp => {
                    g.phase += g.hz * (1.0 + 0.06 * (g.t * 40.0 * TAU).sin()) * dt;
                    (g.phase * TAU).sin() * (PI * k).sin() * (0.5 - 0.5 * (g.t * 28.0 * TAU).cos())
                }
                Grain::Crackle => g.band.run({ hit }.next()) * (1.0 - k) * (1.0 - k),
                Grain::Chime => {
                    g.phase += g.hz * dt;
                    // 2 ms in, then ringing out to nothing.
                    let env = (g.t / 0.002).min(1.0) * (-5.0 * k).exp() * (1.0 - k);
                    ((g.phase * TAU).sin() + 0.35 * (g.phase * 2.756 * TAU).sin() * (1.0 - k)) * env
                }
            };
            g.t += dt;
            y[0] += v * g.pan[0];
            y[1] += v * g.pan[1];
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn render(bed: usize, secs: usize, block: usize) -> Vec<f32> {
        let mut a = Ambience::new(RATE);
        let mut v = vec![0.0; RATE as usize * 2 * secs];
        for b in v.chunks_mut(2 * block) {
            a.render_add(b, bed, 1.0);
        }
        v
    }

    #[test]
    fn every_bed_is_heard_and_stays_quiet() {
        for bed in 0..BEDS {
            let v = render(bed, 12, 480);
            let v = &v[RATE as usize * 4..];
            let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt();
            let peak = v.iter().fold(0.0f32, |a, x| a.max(x.abs()));
            println!("bed {bed:2}: rms {:.1} dB peak {peak:.3}", 20.0 * rms.log10());
            assert!((0.004..0.06).contains(&rms), "bed {bed}: rms {rms}");
            assert!(peak < 0.4, "bed {bed}: peak {peak}");
        }
    }

    #[test]
    fn block_size_does_not_matter() {
        for bed in [2, 6, 11] {
            assert!(render(bed, 2, 480) == render(bed, 2, 77), "bed {bed}");
        }
    }

    #[test]
    fn mute_leaves_only_a_short_tail_on_the_same_or_another_bed() {
        for bed in [7, 0] {
            let mut a = Ambience::new(RATE);
            a.render_add(&mut vec![0.0; RATE as usize * 2], 7, 0.8);
            let mut tail = [0.0; 2 * 480];
            a.render_add(&mut tail, bed, 0.0);
            assert!(tail[..96].iter().any(|&x| x != 0.0), "no abrupt cut");
            assert!(tail[2 * 240..].iter().all(|&x| x == 0.0), "silent after 5 ms");
        }
    }

    #[test]
    fn changes_of_bed_pass_through_silence_and_off_is_exact() {
        let mut a = Ambience::new(RATE);
        let mut run = |bed, level, secs: f32| {
            let mut v = vec![0.0f32; (RATE as f32 * secs) as usize * 2];
            a.render_add(&mut v, bed, level);
            (v, a.bed, a.level)
        };
        assert!(run(7, 0.0, 0.5).0.iter().all(|x| *x == 0.0), "silent until asked");
        let (_, bed, level) = run(7, 1.0, 1.0);
        assert_eq!((bed, level), (7, 1.0));
        // Half way out: still the old bed.
        let (_, bed, level) = run(10, 1.0, 0.4);
        assert!(bed == 7 && (level - 0.5).abs() < 0.02, "{bed} {level}");
        let (_, bed, level) = run(10, 1.0, 1.3);
        assert_eq!((bed, level), (10, 1.0));
        run(10, 0.0, 1.0);
        assert!(run(10, 0.0, 0.2).0.iter().all(|x| *x == 0.0), "silent again");
    }
}
