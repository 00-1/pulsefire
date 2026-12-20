//! Feedback sounds placed around the player's head.
//!
//! A pan makes one ear louder by the same amount at every pitch, and at the
//! side leaves the other ear silent: on headphones the sound sticks to an
//! ear. A head does two things instead. It shades the far ear, high notes
//! much more than low ones, and the sound arrives there up to 0.66 ms later.
//!
//! The model is the spherical head of Brown & Duda 1998 ("A structural model
//! for binaural sound synthesis", eqs. 2 to 8): a first-order shadow filter
//! per ear and Woodworth's delay. Two changes keep the mix as it was. The
//! filter is divided by its own answer straight ahead, so a sound there is
//! left as it is; and the ears' power is held level, as a pan does
//! (the far ear is then a little less dark in the middle of the range). The near
//! ear is never delayed.
//!
//! It knows left from right, not front from back or up from down.

use crate::synth::{Sfx, Voice};
use std::f32::consts::{PI, TAU};

/// Head radius over the speed of sound, in seconds.
const HEAD_SECS: f32 = 0.0875 / 343.0;
/// The ears sit a little behind the middle of the head.
const EAR: f32 = 100.0 * PI / 180.0;
/// Delay line, in frames: 0.66 ms at up to 96 kHz.
const LINE: usize = 64;
/// How fast a sound follows the head. The head's angle arrives once a
/// picture; following it in steps would be heard as a buzz.
const FOLLOW_SECS: f32 = 0.01;
/// Frames rendered at a time.
const BLOCK: usize = 48;

/// Sounds that come from a spot in the arena. Movement warnings lean towards
/// the way out, and rewards and menus belong to no place: those keep the pan.
pub fn placed(sfx: Sfx) -> bool {
    matches!(
        sfx,
        Sfx::Shot | Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood | Sfx::Bullseye | Sfx::HoldTick | Sfx::Stray | Sfx::Miss | Sfx::MineHit | Sfx::Smash | Sfx::SlugPop | Sfx::Clang | Sfx::Gunship(crate::synth::Gunship::Boom)
    )
}

/// The angle to the right, in radians, that the game's pan stands for. It pans
/// by `1.75 s / (1 + 0.75 s^2)`, `s` the sine of that angle
/// (`quest/src/game/listener.rs`).
pub fn angle_of_pan(pan: f32) -> f32 {
    let p = if pan.is_finite() { pan.clamp(-1.0, 1.0) } else { 0.0 };
    (2.0 * p / (1.75 + (3.0625 - 3.0 * p * p).max(0.0).sqrt())).clamp(-1.0, 1.0).asin()
}

fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}

/// High-frequency gain of one ear's shadow, for a sound `angle` from its axis.
fn shadow(angle: f32) -> f32 {
    1.05 + 0.95 * (wrap(angle).abs() * 1.2).cos()
}

/// What each ear gets from a sound `az` to the right: the gain of the highest
/// notes against straight ahead, and the delay in seconds.
fn ears(az: f32) -> [(f32, f32); 2] {
    if az == 0.0 {
        return [(1.0, 0.0); 2];
    }
    let (l, r) = (shadow(az + EAR), shadow(az - EAR));
    let level = (2.0 / (l * l + r * r)).sqrt();
    // Behind is heard as its mirror image in front.
    let side = az.abs().min(PI - az.abs());
    let late = HEAD_SECS * (side + side.sin());
    if az >= 0.0 { [(l * level, late), (r * level, 0.0)] } else { [(l * level, 0.0), (r * level, late)] }
}

/// Where one voice stands, and what its two ears remember of it.
#[derive(Clone, Copy)]
pub(crate) struct Space {
    on: bool,
    /// Angle to the right, if the head had not turned since the start.
    start: f32,
    /// The head's angle then.
    head: f32,
    az: f32,
    /// The last frames: the sound, and its part that the shadow changes.
    line: [[f32; 2]; LINE],
    at: usize,
    x1: f32,
    d1: f32,
}

impl Default for Space {
    fn default() -> Self {
        Space { on: false, start: 0.0, head: 0.0, az: 0.0, line: [[0.0; 2]; LINE], at: 0, x1: 0.0, d1: 0.0 }
    }
}

impl Space {
    pub fn place(&mut self, pan: f32, head: f32) {
        let az = angle_of_pan(pan);
        *self = Space { on: true, start: az, head, az, ..Space::default() };
    }

    pub fn clear(&mut self) {
        self.on = false;
    }

    /// `Voice::render_add`, through the head if the voice has a place. Such a
    /// voice is started in the middle, so that its channels are the same.
    pub fn render_add(&mut self, voice: &mut Voice, out: &mut [f32], dt: f32, head: f32) {
        if !self.on {
            return voice.render_add(out, dt);
        }
        for out in out.chunks_mut(2 * BLOCK) {
            if !voice.active {
                return;
            }
            let mut dry = [0.0; 2 * BLOCK];
            let dry = &mut dry[..out.len()];
            voice.render_add(dry, dt);
            self.mix(dry, out, dt, head);
        }
    }

    fn mix(&mut self, dry: &[f32], out: &mut [f32], dt: f32, head: f32) {
        let n = (out.len() / 2) as f32;
        let from = ears(self.az);
        let left = wrap(self.start - wrap(head - self.head) - self.az);
        if left.is_finite() && left.abs() > 1e-4 {
            self.az = wrap(self.az + left * (1.0 - (-n * dt / FOLLOW_SECS).exp()));
        }
        let to = ears(self.az);
        // The shadow filter over its answer straight ahead is
        // 1 + (gain - 1) * D, with D the same for both ears.
        let (beta, k, ahead) = (2.0 / HEAD_SECS, 2.0 / dt, shadow(EAR));
        let (a0, a1) = (beta + ahead * k, beta - ahead * k);
        let last = (LINE - 2) as f32;
        for (i, (dry, out)) in dry.chunks_exact(2).zip(out.chunks_exact_mut(2)).enumerate() {
            let x = dry[0];
            let d = (ahead * k * (x - self.x1) - a1 * self.d1) / a0;
            (self.x1, self.d1) = (x, d);
            self.at = (self.at + 1) % LINE;
            self.line[self.at] = [x, d];
            let t = (i + 1) as f32 / n;
            for (e, o) in out.iter_mut().enumerate() {
                let gain = from[e].0 + (to[e].0 - from[e].0) * t;
                let late = ((from[e].1 + (to[e].1 - from[e].1) * t) / dt).clamp(0.0, last);
                let whole = late as usize;
                let part = late - whole as f32;
                let [a, b] = [0, 1].map(|j| self.line[(self.at + LINE - whole - j) % LINE]);
                let [x, d] = [0, 1].map(|c| a[c] + (b[c] - a[c]) * part);
                *o += x + (gain - 1.0) * d;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mixer, SfxCmd, SfxQueue};
    use std::sync::Arc;

    const RATE: u32 = 48_000;
    const DT: f32 = 1.0 / RATE as f32;

    fn standing(az: f32) -> Space {
        Space { on: true, start: az, az, ..Space::default() }
    }

    /// Both ears' answer to a tone of amplitude 1, as `(level, phase)`, with
    /// the head held at 0.
    fn tone(az: f32, hz: f32) -> [(f32, f32); 2] {
        let n = RATE as usize / 5;
        let w = std::f32::consts::TAU * hz / RATE as f32;
        let dry: Vec<f32> = (0..n).flat_map(|i| [(w * i as f32).sin(); 2]).collect();
        let mut out = vec![0.0; 2 * n];
        standing(az).mix(&dry, &mut out, DT, 0.0);
        [0, 1].map(|e| {
            let (mut s, mut c) = (0.0f64, 0.0f64);
            for i in n / 2..n {
                let a = f64::from(w * i as f32);
                s += f64::from(out[2 * i + e]) * a.sin();
                c += f64::from(out[2 * i + e]) * a.cos();
            }
            let k = 4.0 / n as f64;
            ((s.hypot(c) * k) as f32, c.atan2(s) as f32)
        })
    }

    fn db(x: f32) -> f32 {
        20.0 * x.log10()
    }

    #[test]
    fn the_games_pan_gives_its_angle_back() {
        for deg in -90i32..=90 {
            let s = (deg as f32).to_radians().sin();
            let a = angle_of_pan(1.75 * s / (1.0 + 0.75 * s * s)).to_degrees();
            // The pan is flat at the ear: there a rounding is worth a degree.
            assert!((a - deg as f32).abs() < if deg.abs() > 80 { 1.5 } else { 0.1 }, "{deg}: {a}");
        }
        assert_eq!((angle_of_pan(0.0), angle_of_pan(f32::NAN)), (0.0, 0.0));
    }

    /// Delays and level differences against the model as published (the table
    /// in docs/research/cloud-20261219-2105.md). The delays and the highest
    /// notes are its own. Equal power at every angle costs the rest some of
    /// the difference (the share kept at 4 kHz is the third column); left
    /// alone, the top would be 3.8 dB louder at 35 degrees than ahead. Low
    /// notes are placed by the delay.
    #[test]
    fn the_far_ear_is_darker_and_later_as_at_a_real_head() {
        for (deg, at_4k, kept, micros) in [(10.0f32, 3.7, 0.95, 89.0), (20.0, 7.3, 0.85, 176.0), (35.0, 11.7, 0.7, 302.0), (60.0, 15.2, 0.55, 488.0)] {
            for side in [1.0, -1.0] {
                let az = side * deg.to_radians();
                let near = usize::from(side > 0.0);
                let diff = |hz| {
                    let e = tone(az, hz);
                    (db(e[near].0 / e[1 - near].0), e[near].1 - e[1 - near].1)
                };
                let (low, high) = (diff(500.0).0, diff(4000.0).0);
                assert!((0.0..1.0).contains(&low), "{deg}: {low} dB at 500 Hz");
                assert!(high > kept * at_4k && high < at_4k + 1.0, "{deg}: {high} dB at 4 kHz");
                let top = db(ears(az)[near].0 / ears(az)[1 - near].0);
                let published = db(shadow(az.abs() - EAR) / shadow(az.abs() + EAR));
                assert!((top - published).abs() < 0.01, "{deg}: {top} dB at the top");
                let late = ears(az)[1 - near].1 * 1e6;
                assert!((late - micros).abs() < 2.0 && ears(az)[near].1 == 0.0, "{deg}: {late} us");
            }
        }
    }

    /// Hits were levelled against the music in the middle: they must be as
    /// loud anywhere else.
    #[test]
    fn a_sound_is_as_loud_at_the_side_as_ahead() {
        for hz in [200.0, 1000.0, 4000.0, 10_000.0] {
            for deg in [0.0f32, 15.0, 35.0, 60.0, 90.0] {
                let [l, r] = tone(deg.to_radians(), hz).map(|e| e.0);
                let power = 10.0 * ((l * l + r * r) / 2.0).log10();
                assert!(power.abs() < 1.5, "{hz} Hz at {deg}: {power} dB");
            }
        }
    }

    #[test]
    fn straight_ahead_changes_nothing() {
        let dry: Vec<f32> = (0..960).flat_map(|i| [((i * i) as f32 * 0.01).sin(); 2]).collect();
        let mut out = vec![0.0; dry.len()];
        standing(0.0).mix(&dry, &mut out, DT, 0.0);
        assert_eq!(out, dry);
    }

    #[test]
    fn a_turn_of_the_head_does_not_click() {
        let n = RATE as usize / 10;
        let dry: Vec<f32> = (0..n).flat_map(|i| [(i as f32 * std::f32::consts::TAU * 1000.0 * DT).sin(); 2]).collect();
        // The largest bend between neighbouring samples shows a step or a
        // kink that a smooth tone has not.
        let bend = |turn: f32, block: usize| {
            let mut s = standing(60f32.to_radians());
            let mut out = vec![0.0; 2 * n];
            for (i, (dry, out)) in dry.chunks(2 * block).zip(out.chunks_mut(2 * block)).enumerate() {
                // The head's angle arrives 90 times a second.
                let picture = (i * block / 533) as f32 / 9.0;
                s.mix(dry, out, DT, turn * picture.min(1.0));
            }
            (0..2).flat_map(|e| (200..n - 1).map(move |i| (i, e))).map(|(i, e)| (out[2 * i + 2 + e] - 2.0 * out[2 * i + e] + out[2 * i - 2 + e]).abs()).fold(0.0, f32::max)
        };
        // 120 degrees in a tenth of a second, faster than anyone turns.
        let loudest = tone(60f32.to_radians(), 1000.0)[1].0 * (std::f32::consts::TAU * 1000.0 * DT).powi(2);
        // A stolen voice fades out one frame at a time.
        for block in [BLOCK, 1] {
            let turning = bend(120f32.to_radians(), block);
            assert!(turning <= 1.25 * loudest, "{turning} against {loudest} in blocks of {block}");
        }
    }

    fn mixer(placed: bool) -> (Mixer, Arc<SfxQueue>) {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(RATE, q.clone());
        m.dry_hits = true;
        m.controls().set_placed(placed);
        (m, q)
    }

    fn render(m: &mut Mixer, frames: usize) -> [f32; 2] {
        let mut out = vec![0.0; 2 * frames];
        for block in out.chunks_mut(2 * 192) {
            m.render(block);
        }
        [0, 1].map(|e| out.iter().skip(e).step_by(2).map(|s| s * s).sum::<f32>())
    }

    #[test]
    fn warnings_and_rewards_keep_their_pan() {
        use crate::synth::{ObstacleCue, Reward};
        for sfx in [Sfx::Obstacle(ObstacleCue::Left), Sfx::Reward(Reward::Unlock), Sfx::Milestone, Sfx::BossRise, Sfx::UiSelect] {
            let [a, b] = [false, true].map(|on| {
                let (mut m, q) = mixer(on);
                m.controls().set_facing(1.0);
                q.push(SfxCmd { sfx, pan: -0.6, gain: 0.8, variant: 3 });
                render(&mut m, 4800)
            });
            assert!(a == b && a[0] > 0.0, "{sfx:?}");
        }
    }

    #[test]
    fn a_ringing_hit_stays_put_while_the_head_turns_past_it() {
        for turn in [0.0f32, 70.0, -70.0] {
            let (mut m, q) = mixer(true);
            m.controls().set_facing(3.0);
            q.push(SfxCmd { sfx: Sfx::HitPerfect, pan: 0.0, gain: 0.8, variant: Sfx::tuned_variant(72, 1) });
            let [l, r] = render(&mut m, 480);
            assert!((l / r - 1.0).abs() < 0.01, "starts ahead: {l} {r}");
            // Across the seam of the circle.
            m.controls().set_facing(wrap(3.0 + turn.to_radians()));
            render(&mut m, 960);
            let [l, r] = render(&mut m, 1920);
            assert!(l + r > 0.0);
            match turn {
                0.0 => assert!((l / r - 1.0).abs() < 0.01),
                // Turned to the right, it is on the left.
                t if t > 0.0 => assert!(l > 1.2 * r, "{l} {r}"),
                _ => assert!(r > 1.2 * l, "{l} {r}"),
            }
        }
    }

    /// Nine hits into eight voices: the stolen one fades as it stood.
    #[test]
    fn a_stolen_voice_leaves_no_click_and_no_place_behind() {
        let (mut m, q) = mixer(true);
        for i in 0..crate::mixer::SFX_VOICES as u32 {
            q.push(SfxCmd { sfx: Sfx::Stray, pan: 1.0, gain: 0.5, variant: i });
        }
        render(&mut m, 192);
        q.push(SfxCmd { sfx: Sfx::Obstacle(crate::synth::ObstacleCue::Left), pan: -1.0, gain: 1.0, variant: 0 });
        render(&mut m, 9600);
        // All quiet again, and the slots are clean for a panned sound.
        assert_eq!(render(&mut m, 4800), [0.0; 2]);
        for _ in 0..crate::mixer::SFX_VOICES {
            q.push(SfxCmd { sfx: Sfx::UiSelect, pan: -1.0, gain: 0.5, variant: 0 });
        }
        let [l, r] = render(&mut m, 2400);
        assert!(l > 0.0 && r < 1e-6 * l, "{l} {r}");
    }
}
