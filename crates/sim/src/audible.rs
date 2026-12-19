//! Can a player hear their own shots in the busiest music? `mix` compares each
//! sound with a drop's usual level in four wide bands. This looks at every
//! beat of every drop with all the multiplier's layers on, at the moment a
//! cue would sound, in bands as narrow as the ear's. Hits ring in the song's
//! key, often on the lead's own note, so a wide band can hide the problem.

use crate::{per_song, RATE};
use pulsefire_audio::mixer::{FrameEvent, Mixer};
use pulsefire_audio::queue::SfxCmd;
use pulsefire_audio::song::{Section, Song};
use pulsefire_audio::synth::{ObstacleCue, Sfx};
use pulsefire_audio::SfxQueue;
use pulsefire_core::tempo::PPQ;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::Arc;

/// Points of the transform; a cue is heard over its first [`HEARD`] frames.
const N: usize = 4096;
const HEARD: usize = RATE as usize * 60 / 1000;
/// Edges of the ear's bands (ERB-rate steps of one), 200 Hz to 13 kHz.
const BANDS: usize = 30;
/// A sound this far under the music in its best band is taken as lost. A tone
/// in noise is heard from about -4 dB in its own band; music masks less evenly.
const LOST_DB: f64 = -4.0;
/// Most beats of a song's drops that may lose a cue, %.
const LOST_MAX: f64 = 10.0;

type Ears = [[f64; BANDS]; 2];

fn fft(re: &mut [f64; N], im: &mut [f64; N]) {
    let mut j = 0;
    for i in 1..N {
        let mut bit = N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= N {
        let (s, c) = (-std::f64::consts::TAU / len as f64).sin_cos();
        for start in (0..N).step_by(len) {
            let (mut wr, mut wi) = (1.0, 0.0);
            for k in start..start + len / 2 {
                let m = k + len / 2;
                let (tr, ti) = (re[m] * wr - im[m] * wi, re[m] * wi + im[m] * wr);
                (re[m], im[m]) = (re[k] - tr, im[k] - ti);
                (re[k], im[k]) = (re[k] + tr, im[k] + ti);
                (wr, wi) = (wr * c - wi * s, wr * s + wi * c);
            }
        }
        len *= 2;
    }
}

/// The ear's band a frequency falls in.
fn band(hz: f64) -> Option<usize> {
    let erb = |f: f64| 21.4 * (1.0 + 0.00437 * f).log10();
    let b = erb(hz) - erb(200.0);
    (b >= 0.0 && b < BANDS as f64).then_some(b as usize)
}

/// Energy in each band over the first [`HEARD`] frames of stereo `pcm`, per ear.
fn bands(pcm: &[f32]) -> Ears {
    // Both ears in one transform: left real, right imaginary.
    let (mut re, mut im) = ([0.0; N], [0.0; N]);
    for (i, fr) in pcm.chunks_exact(2).take(HEARD).enumerate() {
        // Flat at the onset, which carries the cue, with a soft end.
        let w = (0.5 + 0.5 * (std::f64::consts::PI * i as f64 / HEARD as f64).cos()).sqrt();
        (re[i], im[i]) = (f64::from(fr[0]) * w, f64::from(fr[1]) * w);
    }
    fft(&mut re, &mut im);
    let mut out = [[0.0; BANDS]; 2];
    for k in 1..N / 2 {
        let Some(b) = band(k as f64 * f64::from(RATE) / N as f64) else { continue };
        let (a, c) = (N - k, k);
        out[0][b] += ((re[c] + re[a]).powi(2) + (im[c] - im[a]).powi(2)) / 4.0;
        out[1][b] += ((im[c] + im[a]).powi(2) + (re[c] - re[a]).powi(2)) / 4.0;
    }
    out
}

/// How far the cue stands over the music in the band and ear where it does best, dB.
fn stands_out(cue: &Ears, music: &Ears) -> f64 {
    let ratio = cue.iter().flatten().zip(music.iter().flatten()).map(|(c, m)| c / (m + 1e-9)).fold(0.0, f64::max);
    10.0 * ratio.max(1e-9).log10()
}

const CUES: [&str; 8] = ["perfect", "great", "good", "shot", "lean left", "lean right", "duck", "slug"];

/// Cue `k` alone, ringing `note`, at the gains the game uses (`mix::FEEDBACK`).
fn cue(k: usize, note: u8) -> Ears {
    let queue = Arc::new(SfxQueue::new());
    let mut mixer = Mixer::new(RATE, queue.clone());
    let variant = Sfx::tuned_variant(note, 7);
    let hit = |sfx, gain, variant| {
        queue.push(SfxCmd { sfx, pan: 0.0, gain, variant });
    };
    match k {
        0 => hit(Sfx::HitPerfect, 0.7, variant),
        1 => hit(Sfx::HitGreat, 0.7, variant),
        2 => hit(Sfx::HitGood, 0.7 * 0.631, variant),
        3 => hit(Sfx::Shot, 0.55, Sfx::shot_variant(1, 0)),
        _ => {
            let way = [ObstacleCue::Left, ObstacleCue::Right, ObstacleCue::Duck, ObstacleCue::Slug][k - 4];
            mixer.load(Arc::from([FrameEvent::obstacle(0, way)]), 0);
            mixer.set_playing(true);
        }
    }
    let mut pcm = vec![0.0f32; 2 * HEARD];
    mixer.render(&mut pcm);
    bands(&pcm)
}

/// Appends the table; returns a message per song and cue lost too often.
pub fn append(report: &mut String) -> Vec<String> {
    let _ = writeln!(
        report,
        "\n## Cues in every drop at x8\n\nAt each eighth of every drop, with all layers on: how far a cue stands over the music in its best band (about as narrow as the ear's) during its first 60 ms, dB. Median over the drops, then the share of eighths where it is under {LOST_DB} dB (at most {LOST_MAX}%), with the worst bar. A model, not a listening test.\n\n| Song | {} |\n|---|{}",
        CUES.join(" | "),
        "---|".repeat(CUES.len())
    );
    let mut failures = Vec::new();
    for (spec, found) in per_song(|spec| {
        let song = Song::generate(spec);
        let notes = song.hit_notes(RATE);
        let events: Arc<[_]> = Arc::from(pulsefire_audio::heat::schedule(&song, RATE));
        let mut cues: HashMap<(usize, u8), Ears> = HashMap::new();
        // Per cue: (dB, bar) at each eighth.
        let mut found: [Vec<(f64, usize)>; CUES.len()] = Default::default();
        let at = |eighth: u64| song.tempo.tick_to_frame(eighth * PPQ as u64 / 2, RATE);
        let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        let mut next = None;
        for (bar, _) in song.bar_sections.iter().enumerate().filter(|(_, s)| **s == Section::Drop) {
            let from = at(bar as u64 * 8);
            if next != Some(from) {
                // A bar early, so echo, room and layers are there.
                let early = at((bar as u64).saturating_sub(1) * 8);
                mixer.load(events.clone(), early);
                mixer.set_delay(song.delay_secs());
                mixer.set_trim(spec.music_trim());
                mixer.controls().set_heat(pulsefire_audio::heat::LAYERS as u8);
                mixer.set_playing(true);
                let mut lead = vec![0.0f32; 2 * (from - early) as usize];
                lead.chunks_mut(2 * 480).for_each(|b| mixer.render(b));
            }
            let end = at(bar as u64 * 8 + 8);
            let mut pcm = vec![0.0f32; 2 * (end - from) as usize];
            pcm.chunks_mut(2 * 480).for_each(|b| mixer.render(b));
            for e in bar as u64 * 8..bar as u64 * 8 + 8 {
                let music = bands(&pcm[2 * (at(e) - from) as usize..]);
                let note = notes.at(at(e)).unwrap_or(81);
                for (k, found) in found.iter_mut().enumerate() {
                    let key = (k, if k < 3 { note } else { 0 });
                    let cue = cues.entry(key).or_insert_with(|| cue(k, note));
                    found.push((stands_out(cue, &music), bar));
                }
            }
            next = Some(end);
        }
        (spec, found)
    }) {
        let _ = write!(report, "| {} |", spec.title);
        for (name, mut found) in CUES.iter().zip(found) {
            found.sort_by(|a, b| a.0.total_cmp(&b.0));
            let lost = 100.0 * found.iter().filter(|f| f.0 < LOST_DB).count() as f64 / found.len().max(1) as f64;
            let (median, worst) = (found[found.len() / 2].0, found[0]);
            let _ = write!(report, " {median:+.0}, {lost:.0}% ({:+.0} in {}) |", worst.0, worst.1 + 1);
            if lost > LOST_MAX {
                failures.push(format!("{}: {name} is lost on {lost:.0}% of the eighths in its drops at x8, worst {:+.1} dB in bar {}", spec.id, worst.0, worst.1 + 1));
            }
        }
        report.push('\n');
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, amp: f64, ear: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; 2 * HEARD];
        for i in 0..HEARD {
            out[2 * i + ear] = (amp * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32;
        }
        out
    }

    #[test]
    fn a_tone_lands_in_its_band_and_ear() {
        for ear in 0..2 {
            let b = bands(&tone(1000.0, 0.5, ear));
            let total: f64 = b.iter().flatten().sum();
            assert!(b[ear][band(1000.0).unwrap()] > 0.8 * total);
            assert!(b[1 - ear].iter().sum::<f64>() < 1e-9 * total);
        }
    }

    #[test]
    fn a_neighbouring_band_does_not_hide_a_cue_but_its_own_does() {
        let cue = bands(&tone(1000.0, 0.1, 0));
        assert!(stands_out(&cue, &bands(&tone(4000.0, 0.5, 0))) > 10.0);
        let same = stands_out(&cue, &bands(&tone(1000.0, 0.2, 0)));
        assert!((same + 6.0).abs() < 0.1, "{same}");
    }
}
