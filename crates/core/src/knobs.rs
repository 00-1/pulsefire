//! The Feel Lab's knobs: values that only a person in the headset can set,
//! turned while the game runs (the LAB page, `debug.pulsefire.lab`).
//!
//! Only drawing, sound and vibration. Nothing that judges a shot may read
//! one, or replays would stop matching (`quest/tests/knobs.rs`).
//!
//! The defaults below are the game's values: nothing else repeats them.
//! `tools/headset_log.py --lab` turns a session's log into a patch of this
//! table, so keep one knob to a line and the word `default`.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// What a knob is called and how far it turns.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// In the log.
    pub name: &'static str,
    /// On the LAB page.
    pub label: &'static str,
    pub default: f32,
    pub lo: f32,
    pub hi: f32,
    pub step: f32,
}

macro_rules! knobs {
    ($($(#[$doc:meta])* $id:ident: $name:literal, $label:literal, default $default:literal, $lo:literal to $hi:literal by $step:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Knob { $($(#[$doc])* $id,)* }

        impl Knob {
            pub const ALL: &'static [Knob] = &[$(Knob::$id),*];
        }

        static SPECS: &[Spec] = &[$(Spec { name: $name, label: $label, default: $default, lo: $lo, hi: $hi, step: $step }),*];
        static VALUES: [AtomicU32; Knob::ALL.len()] = [$(AtomicU32::new(f32::to_bits($default))),*];
    };
}

knobs! {
    /// Seconds a Perfect's shards and ring hang before they move.
    HitStop: "HIT_STOP_SECS", "HIT STOP", default 0.03, 0.0 to 0.08 by 0.01;
    /// Width of a tracer's core, metres.
    TracerCore: "TRACER_CORE_M", "TRACER", default 0.006, 0.002 to 0.014 by 0.002;
    /// Seconds a hit whitens its tracer.
    TracerReward: "TRACER_REWARD_SECS", "TRACER HIT", default 0.04, 0.0 to 0.12 by 0.02;
    /// The white ring of a bullseye, in hit radii.
    BullseyeSpark: "BULLSEYE_SPARK", "BULLSEYE", default 0.7, 0.3 to 1.5 by 0.2;
    /// How far the drawn gun tips up at a shot, degrees.
    RecoilTip: "RECOIL_TIP_DEG", "RECOIL", default 7.0, 0.0 to 14.0 by 1.0;
    /// The timing ring appears this share of the approach before the hit.
    RingLead: "RING_LEAD", "RING", default 0.6, 0.4 to 1.0 by 0.1;
    /// Speed of the land in a song, over the music's.
    Ride: "RIDE_SCALE", "RIDE", default 1.0, 0.5 to 1.0 by 0.1;
    /// Beats of the ride per second in menus.
    MenuRide: "MENU_RIDE", "MENU RIDE", default 0.42, 0.0 to 0.84 by 0.14;
    /// Light of the sun at rest, and what a beat adds.
    SunRest: "SUN_REST", "SUN", default 0.05, 0.0 to 0.15 by 0.025;
    SunFlash: "SUN_FLASH", "SUN BEAT", default 0.08, 0.0 to 0.2 by 0.02;
    /// Strength of the heartbeat at low life.
    HeartBeat: "BEAT_AMPLITUDE", "HEARTBEAT", default 0.25, 0.0 to 0.5 by 0.05;
    /// Submission to motion of a controller, ms. A guess until it is measured.
    MotorMs: "MOTOR_MS", "MOTOR MS", default 10.0, 0.0 to 25.0 by 5.0;
    /// Perfects ring on the beat (1) or when they are judged (0).
    HitBody: "HIT_BODY", "BEAT HITS", default 1.0, 0.0 to 1.0 by 1.0;
    /// Level of the room against its sends.
    Room: "ROOM_WET", "ROOM", default 0.35, 0.0 to 0.7 by 0.05;
    /// How thin a build gets before its drop: the top of the high-pass.
    RiseCut: "RISE_CUT_HZ", "BUILD THIN", default 320.0, 120.0 to 620.0 by 100.0;
    /// Level of the pads.
    Pads: "PAD_LEVEL", "PADS", default 0.062, 0.022 to 0.102 by 0.01;
    /// The low thump under a hit, and the one under every shot.
    HitThump: "HIT_THUMP", "HIT THUMP", default 0.6, 0.0 to 1.0 by 0.2;
    ShotThump: "SHOT_THUMP", "SHOT THUMP", default 0.4, 0.0 to 1.0 by 0.2;
    /// How much of a hit goes to the room the song plays in.
    HitRoom: "HIT_ROOM", "HIT ROOM", default 0.1, 0.0 to 0.3 by 0.05;
    /// How far a tune note waits under the mix for the hit it belongs to, dB.
    /// Needs BEAT HITS.
    LeadDuck: "LEAD_DUCK_DB", "TUNE WAITS", default 0.0, 0.0 to 20.0 by 5.0;
}

/// The knob's value now. A plain load: cheap enough for a frame or a block.
#[inline]
pub fn get(k: Knob) -> f32 {
    f32::from_bits(VALUES[k as usize].load(Relaxed))
}

pub fn set(k: Knob, value: f32) {
    let s = k.spec();
    if value.is_finite() {
        VALUES[k as usize].store(value.clamp(s.lo, s.hi).to_bits(), Relaxed);
    }
}

impl Knob {
    pub fn spec(self) -> &'static Spec {
        &SPECS[self as usize]
    }

    /// `value` turned by `steps`. Steps count from the default, so turning
    /// back lands on it exactly.
    pub fn turned(self, value: f32, steps: i32) -> f32 {
        let s = self.spec();
        let n = ((value - s.default) / s.step).round() + steps as f32;
        // Without the round, 0.05 + 0.01 is written 0.060000002.
        (((s.default + n * s.step) * 10_000.0).round() / 10_000.0).clamp(s.lo, s.hi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_knob_starts_at_its_default_and_turns_to_both_ends_and_back() {
        for &k in Knob::ALL {
            let s = k.spec();
            assert_eq!(get(k), s.default, "{}", s.name);
            assert!(s.lo < s.hi && s.step > 0.0 && (s.lo..=s.hi).contains(&s.default), "{}", s.name);
            for (dir, end) in [(-1, s.lo), (1, s.hi)] {
                let (mut v, mut n) = (s.default, 0);
                while v != end {
                    let next = k.turned(v, dir);
                    assert!((next - v) * dir as f32 > 0.0, "{} sticks at {v}", s.name);
                    (v, n) = (next, n + 1);
                    assert!(n <= 20, "{}: too many steps to {end}", s.name);
                }
                assert_eq!(k.turned(v, dir), end);
                for _ in 0..n {
                    v = k.turned(v, -dir);
                }
                assert_eq!(v, s.default, "{}", s.name);
            }
        }
    }

    #[test]
    fn names_and_labels_differ() {
        for (i, a) in SPECS.iter().enumerate() {
            assert!(SPECS[..i].iter().all(|b| a.name != b.name && a.label != b.label), "{}", a.name);
        }
    }
}
