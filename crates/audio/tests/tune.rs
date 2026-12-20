//! LAB: TUNE WAITS. A note of the tune that belongs to a target is faint until
//! the target is hit. Alone in its process and in one test, because knobs are
//! shared by everything in one.

use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_audio::synth::{midi_to_hz, Instr, Patch, Sfx};
use pulsefire_audio::{Mixer, SfxCmd, SfxQueue};
use pulsefire_core::chart::{Difficulty, NoteKind};
use pulsefire_core::knobs::{self, Knob};
use std::sync::Arc;

const RATE: u32 = 48_000;
const AT: i64 = 4_800;
const BLOCK: usize = 192;

/// What becomes of the target under the note.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    None,
    /// A hand on it, and the shot comes.
    Hit,
    /// No hand on it.
    Missed,
    /// No hand on it at the beat, hit 40 ms after.
    Late,
    /// A hand on it that never fires.
    Rested,
    /// The hand leaves it once the song's note has started, before its own.
    Left,
    /// No hand on it, but one on a second target of the same beat.
    Second,
    /// Shot before the beat, no Perfect.
    EarlyGreat,
    /// No hand on it, and TUNE WAITS is turned off 40 ms after the beat.
    SwitchedOff,
}

/// The song bus alone (effects at volume 0) around one lead note.
fn play(target: Target, hit_note: u8) -> Vec<f32> {
    let mut m = Mixer::new(RATE, Arc::new(SfxQueue::new()));
    let c = m.controls();
    c.set_sfx_volume(0.0);
    let note = FrameEvent { frame: AT, patch: Patch::Instr(Instr::Lead), freq: midi_to_hz(69.0), vel: 0.8, gate: 0.3, pan: 0.0, var: 0.0, layer: 0 };
    m.load(Arc::from([note]), 0);
    m.set_playing(true);
    let cmd = SfxCmd { sfx: Sfx::HitPerfect, pan: 0.0, gain: 0.0, variant: Sfx::tuned_variant(hit_note, 7) };
    let slot = (target != Target::None).then(|| c.bodies().publish(AT, cmd, matches!(target, Target::Hit | Target::Rested | Target::Left)).unwrap());
    if target == Target::Second {
        c.bodies().publish(AT, cmd, true).unwrap();
    }
    let mut out = vec![0.0; 2 * 24_000];
    for (i, b) in out.chunks_mut(2 * BLOCK).enumerate() {
        let now = (i * BLOCK) as i64;
        let reached = |at: i64| now <= at && at < now + BLOCK as i64;
        if let Some(s) = slot {
            match target {
                Target::EarlyGreat if reached(AT - 960) => {
                    c.bodies().earn(AT);
                    c.bodies().cancel(s);
                }
                Target::Hit if reached(AT + 480) => {
                    c.bodies().earn(AT);
                    assert!(c.bodies().confirm(s));
                }
                Target::Late if reached(AT + 1_920) => {
                    c.bodies().earn(AT);
                    c.bodies().cancel(s);
                }
                Target::SwitchedOff if reached(AT + 1_920) => knobs::set(Knob::LeadDuck, 0.0),
                // A note on a callback's edge starts in the one before.
                Target::Left if reached(AT) => c.bodies().arm(s, false),
                Target::Rested | Target::Missed | Target::Left if reached(AT + 2_400) => {
                    c.bodies().cancel(s);
                }
                _ => {}
            }
        }
        m.render(b);
    }
    out.chunks(2).map(|f| f[0]).collect()
}

/// Energy in `from..to` after the beat, over `full`'s, dB.
fn under(x: &[f32], full: &[f32], from: usize, to: usize) -> f32 {
    let energy = |x: &[f32]| x[AT as usize + from..AT as usize + to].iter().map(|v| v * v).sum::<f32>();
    10.0 * (energy(x) / energy(full)).log10()
}

#[test]
fn the_tune_waits_for_its_hits_and_every_target_finds_its_note() {
    let full = play(Target::None, 81);
    let all = [Target::Hit, Target::Missed, Target::Late, Target::Rested, Target::Left, Target::Second, Target::EarlyGreat];
    for t in all {
        assert!(play(t, 81) == full, "{t:?}: off, the song must not change");
    }

    knobs::set(Knob::LeadDuck, 10.0);
    assert!(play(Target::None, 81) == full, "no target, no wait");
    assert!(play(Target::Missed, 83) == full, "another note than the hit's is not its tune");
    for t in [Target::Hit, Target::Second, Target::EarlyGreat] {
        assert!(play(t, 81) == full, "{t:?}: in full from its first sample");
    }
    let missed = play(Target::Missed, 81);
    assert!((under(&missed, &full, 0, 14_000) + 10.0).abs() < 0.1, "{}", under(&missed, &full, 0, 14_000));
    let late = play(Target::Late, 81);
    assert!((under(&late, &full, 0, 1_700) + 10.0).abs() < 0.1);
    // Open within 25 ms of the hit, but for the echo of its faint start.
    assert!(under(&late, &full, 3_200, 14_000) > -0.5, "{}", under(&late, &full, 3_200, 14_000));
    let off = play(Target::SwitchedOff, 81);
    knobs::set(Knob::LeadDuck, 10.0);
    assert!(under(&off, &full, 0, 1_700) < -9.0 && under(&off, &full, 3_200, 14_000) > -0.5, "turned off, nothing waits");
    let rested = play(Target::Rested, 81);
    assert!(under(&rested, &full, 0, 1_700) > -0.01);
    assert!(under(&rested, &full, 4_000, 14_000) < -8.0, "{}", under(&rested, &full, 4_000, 14_000));
    let left = play(Target::Left, 81);
    assert!(under(&left, &full, 1_400, 14_000) < -8.0, "{}", under(&left, &full, 1_400, 14_000));
    // Opening and closing must not click: no step beyond the note's own.
    let step = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(step(&late) <= 1.05 * step(&full) && step(&rested) <= 1.05 * step(&full) && step(&left) <= 1.05 * step(&full));
    knobs::set(Knob::LeadDuck, 0.0);

    // In the real songs a target on the lead finds that note on its very frame.
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        let (notes, events) = (song.hit_notes(RATE), song.compile(RATE));
        for d in Difficulty::ALL {
            let (mut on, mut found) = (0, 0);
            for n in song.chart(d).notes.iter().filter(|n| n.kind != NoteKind::Mine) {
                let at = song.tempo.tick_to_frame(n.tick, RATE);
                if !song.events.iter().any(|e| e.tick == n.tick && e.instr == spec.lead) {
                    continue;
                }
                on += 1;
                let hz = midi_to_hz(f32::from(notes.at(at).unwrap()));
                let same = |e: &&FrameEvent| e.patch == Patch::Instr(spec.lead) && { let o = (e.freq / hz).log2(); (o - o.round()).abs() < 0.04 };
                let first = events.partition_point(|e| e.frame < at);
                found += usize::from(events[first..].iter().take_while(|e| e.frame == at).any(|e| same(&e)));
            }
            assert!(on > 10 && found == on, "{} {}: {found} of {on}", spec.id, d.name());
        }
    }
}
