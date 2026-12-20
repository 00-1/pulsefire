//! The room behind the hits (LAB: HIT ROOM). A file of its own, as it turns
//! a knob that every mixer of the process reads.

use pulsefire_audio::synth::Sfx;
use pulsefire_audio::{Mixer, SfxCmd, SfxQueue};
use pulsefire_core::knobs::{self, Knob};
use std::sync::Arc;

const RATE: u32 = 48_000;

/// Two seconds of `sfx` on a mixer that plays no song, in blocks of `block`.
fn render(sfx: Sfx, block: usize) -> Vec<f32> {
    let queue = Arc::new(SfxQueue::new());
    let mut mixer = Mixer::new(RATE, queue.clone());
    assert!(queue.push(SfxCmd { sfx, pan: 0.0, gain: 0.7, variant: Sfx::tuned_variant(76, 7) }));
    let mut out = vec![0.0; 4 * RATE as usize];
    out.chunks_mut(2 * block).for_each(|b| mixer.render(b));
    out
}

/// RMS from `from` to `to` milliseconds, dBFS.
fn level(x: &[f32], from: usize, to: usize) -> f32 {
    let x = &x[96 * from..96 * to];
    10.0 * (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).max(1e-20).log10()
}

#[test]
fn a_hit_rings_faintly_in_the_room_and_nothing_else_does() {
    let was = knobs::get(Knob::HitRoom);
    for sfx in [Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood] {
        let wet = render(sfx, 192);
        let (hit, tail) = (level(&wet, 0, 60), level(&wet, 200, 400));
        assert!((-60.0..-25.0).contains(&(tail - hit)), "{sfx:?}: {hit} dB, then {tail} dB");
        assert!(wet[96 * 1_500..].iter().all(|&x| x == 0.0), "{sfx:?} never ends");
        for block in [96, 480, 1_000] {
            let other = render(sfx, block);
            assert!(wet.iter().zip(&other).all(|(a, b)| (a - b).abs() < 1e-6), "{sfx:?} in blocks of {block}");
        }
    }
    for sfx in [Sfx::Shot, Sfx::Miss, Sfx::Bullseye] {
        assert!(render(sfx, 192)[96 * 200..].iter().all(|&x| x == 0.0), "{sfx:?}");
    }
    knobs::set(Knob::HitRoom, 0.0);
    let dry = render(Sfx::HitPerfect, 192);
    assert!(dry[96 * 200..].iter().all(|&x| x == 0.0), "off is off");
    knobs::set(Knob::HitRoom, was);
}
