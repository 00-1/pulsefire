//! Original procedural songs. One seeded event schedule drives both the
//! music and every difficulty's chart, so targets always land on sounds.

use crate::mixer::FrameEvent;
use crate::rng::Rng;
use crate::synth::{midi_to_hz, Instr, Patch};
use pulsefire_core::chart::{Chart, Difficulty, Note, NoteKind};
use pulsefire_core::tempo::{TempoChange, TempoMap, PPQ};

const BEAT: u64 = PPQ as u64;
const BAR: u64 = 4 * BEAT;
const S16: u64 = BEAT / 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Minor,
    Dorian,
    Phrygian,
    Major,
    Mixolydian,
}

impl Scale {
    fn steps(self) -> [u8; 7] {
        match self {
            Scale::Minor => [0, 2, 3, 5, 7, 8, 10],
            Scale::Dorian => [0, 2, 3, 5, 7, 9, 10],
            Scale::Phrygian => [0, 1, 3, 5, 7, 8, 10],
            Scale::Major => [0, 2, 4, 5, 7, 9, 11],
            Scale::Mixolydian => [0, 2, 4, 5, 7, 9, 10],
        }
    }
    /// MIDI note for scale degree `d` (may be negative / beyond an octave).
    pub fn note(self, root: u8, d: i32) -> u8 {
        let o = d.div_euclid(7);
        let i = d.rem_euclid(7) as usize;
        (i32::from(root) + 12 * o + i32::from(self.steps()[i])).clamp(0, 127) as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Intro,
    Build,
    Drop,
    Break,
    Outro,
}

#[derive(Clone, Copy, Debug)]
pub struct SongSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub bpm_milli: u32,
    pub seed: u64,
    /// MIDI root of the bass register (e.g. 33 = A1).
    pub root: u8,
    pub scale: Scale,
    pub sections: &'static [(Section, u32)],
    /// (bar, bpm*1000) tempo changes after bar 0.
    pub tempo_changes: &'static [(u32, u32)],
}

use Section::*;
const SHORT: &[(Section, u32)] = &[(Intro, 4), (Build, 4), (Drop, 8), (Break, 4), (Drop, 8), (Outro, 2)];
const STANDARD: &[(Section, u32)] = &[(Intro, 4), (Build, 8), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 4)];
const LONG: &[(Section, u32)] =
    &[(Intro, 4), (Build, 8), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Break, 4), (Build, 4), (Drop, 16), (Outro, 4)];

/// The built-in setlist, in unlock order.
pub const CATALOGUE: [SongSpec; 6] = [
    SongSpec { id: "first-light", title: "First Light", bpm_milli: 100_000, seed: 11, root: 36, scale: Scale::Major, sections: SHORT, tempo_changes: &[] },
    SongSpec { id: "neon-drift", title: "Neon Drift", bpm_milli: 118_000, seed: 23, root: 33, scale: Scale::Minor, sections: STANDARD, tempo_changes: &[] },
    SongSpec { id: "glass-horizon", title: "Glass Horizon", bpm_milli: 124_000, seed: 37, root: 38, scale: Scale::Dorian, sections: STANDARD, tempo_changes: &[] },
    SongSpec { id: "pulse-engine", title: "Pulse Engine", bpm_milli: 132_000, seed: 41, root: 35, scale: Scale::Phrygian, sections: STANDARD, tempo_changes: &[] },
    SongSpec { id: "solar-wind", title: "Solar Wind", bpm_milli: 140_000, seed: 59, root: 31, scale: Scale::Mixolydian, sections: LONG, tempo_changes: &[] },
    SongSpec { id: "overclock", title: "Overclock", bpm_milli: 150_000, seed: 73, root: 34, scale: Scale::Minor, sections: LONG, tempo_changes: &[(40, 160_000), (60, 170_000)] },
];

pub fn find(id: &str) -> Option<SongSpec> {
    CATALOGUE.iter().copied().find(|s| s.id == id)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeqEvent {
    pub tick: u64,
    pub instr: Instr,
    pub note: u8,
    pub vel: f32,
    pub len: u64,
    pub section: Section,
}

#[derive(Clone, Debug)]
pub struct Song {
    pub spec: SongSpec,
    pub tempo: TempoMap,
    /// Sorted by tick.
    pub events: Vec<SeqEvent>,
    pub bars: u32,
    /// Section of each bar.
    pub bar_sections: Vec<Section>,
}

const PROGRESSIONS: [[i32; 4]; 6] = [[0, 5, 2, 6], [0, 3, 4, 3], [0, 6, 5, 6], [0, 5, 3, 4], [0, 2, 5, 4], [0, 4, 5, 3]];

impl Song {
    pub fn generate(spec: SongSpec) -> Song {
        let mut rng = Rng::new(spec.seed);
        let mut changes = vec![TempoChange { tick: 0, bpm_milli: spec.bpm_milli }];
        changes.extend(spec.tempo_changes.iter().map(|&(bar, bpm)| TempoChange { tick: u64::from(bar) * BAR, bpm_milli: bpm }));
        let tempo = TempoMap::new(&changes).expect("catalogue tempo map is valid");
        let prog = PROGRESSIONS[rng.below(PROGRESSIONS.len() as u32) as usize];

        let bar_sections: Vec<Section> = spec.sections.iter().flat_map(|&(s, n)| std::iter::repeat(s).take(n as usize)).collect();
        let bars = bar_sections.len() as u32;

        // Seeded patterns reused through the song so it has identity.
        let bass_mask: u16 = 0b0100_0100_0100_0100 | (rng.next_u64() as u16 & 0b0010_0001_0010_0000);
        let motif = Motif::new(&mut rng);
        let alt_motif = motif.vary(&mut rng);
        let hat_accent = rng.below(4) as u64;

        let mut ev = Vec::new();
        let mut push = |tick: u64, instr: Instr, note: u8, vel: f32, len: u64, section: Section| {
            ev.push(SeqEvent { tick, instr, note, vel, len, section });
        };
        let mut section_start = 0u32;
        for b in 0..bars {
            let sec = bar_sections[b as usize];
            if b > 0 && bar_sections[b as usize - 1] != sec {
                section_start = b;
            }
            let bar_in_sec = b - section_start;
            let sec_len = bar_sections[b as usize..].iter().take_while(|&&s| s == sec).count() as u32 + bar_in_sec;
            let last_bar_of_sec = bar_in_sec + 1 == sec_len;
            let t0 = u64::from(b) * BAR;
            let degree = prog[(b % 4) as usize];
            let chord = [degree, degree + 2, degree + 4];
            let fade = if sec == Outro { 1.0 - bar_in_sec as f32 / sec_len.max(1) as f32 * 0.7 } else { 1.0 };

            // Pad: whole-bar chord (not in Drop's second half to leave room).
            if sec != Drop || bar_in_sec % 2 == 0 {
                for &d in &chord {
                    push(t0, Instr::Pad, spec.scale.note(spec.root + 24, d), 0.8 * fade, if sec == Drop { 2 * BAR } else { BAR }, sec);
                }
            }
            match sec {
                Intro => {
                    push(t0, Instr::Kick, 0, 0.8, S16, sec);
                    if bar_in_sec >= 2 {
                        for i in 0..4 {
                            push(t0 + i * BEAT + BEAT / 2, Instr::Hat, 0, 0.5, S16, sec);
                        }
                    }
                }
                Build | Drop | Outro => {
                    for i in 0..4 {
                        push(t0 + i * BEAT, Instr::Kick, 0, if i == 0 { 1.0 } else { 0.9 } * fade, S16, sec);
                    }
                    if sec != Outro {
                        for i in 0..8u64 {
                            push(t0 + i * BEAT / 2, Instr::Hat, 0, if i % 2 == 1 { 0.7 } else { 0.35 }, S16, sec);
                        }
                    }
                    if sec == Drop {
                        for i in [1u64, 3] {
                            push(t0 + i * BEAT, Instr::Snare, 0, 0.95, S16, sec);
                        }
                        for i in 0..16u64 {
                            if i % 2 == 1 && (i / 2) % 4 == hat_accent {
                                push(t0 + i * S16, Instr::OpenHat, 0, 0.5, S16, sec);
                            }
                        }
                    }
                    if sec == Build {
                        if bar_in_sec >= sec_len / 2 {
                            push(t0 + 3 * BEAT, Instr::Snare, 0, 0.8, S16, sec);
                        }
                        if last_bar_of_sec {
                            // Snare roll into the drop.
                            for i in 0..8u64 {
                                push(t0 + 2 * BEAT + i * S16, Instr::Snare, 0, 0.4 + 0.07 * i as f32, S16, sec);
                            }
                        }
                    }
                    // Bass
                    let bass_root = spec.scale.note(spec.root, degree);
                    for i in 0..16u64 {
                        let on = if sec == Drop { bass_mask >> (15 - i) & 1 == 1 } else { i % 4 == 2 };
                        if on && sec != Outro {
                            let up = if sec == Drop && i == 14 { 12 } else { 0 };
                            push(t0 + i * S16, Instr::Bass, bass_root + up, 0.9, S16 + S16 / 2, sec);
                        }
                    }
                    if sec == Drop {
                        let m = if (bar_in_sec / 4) % 2 == 1 { &alt_motif } else { &motif };
                        m.emit(t0, bar_in_sec % 2, degree, |tick, d, len, vel| {
                            push(tick, Instr::Lead, spec.scale.note(spec.root + 36, d), vel, len, sec)
                        });
                    }
                }
                Break => {
                    // Half-time snare and an arpeggio over the chord.
                    push(t0 + 2 * BEAT, Instr::Snare, 0, 0.6, S16, sec);
                    for i in 0..8u64 {
                        let d = chord[(i as usize) % 3] + if i >= 4 { 7 } else { 0 };
                        push(t0 + i * BEAT / 2, Instr::Pluck, spec.scale.note(spec.root + 36, d), 0.8, BEAT / 2, sec);
                    }
                    if bar_in_sec % 2 == 1 {
                        motif.emit(t0, 0, degree, |tick, d, len, vel| {
                            if (tick - t0) % BEAT == 0 {
                                push(tick, Instr::Lead, spec.scale.note(spec.root + 36, d), vel * 0.8, len, sec)
                            }
                        });
                    }
                }
            }
        }
        // Final crash-like hit on the downbeat after the last bar.
        push(u64::from(bars) * BAR, Instr::Kick, 0, 1.0, S16, Outro);
        push(u64::from(bars) * BAR, Instr::OpenHat, 0, 0.8, S16, Outro);
        ev.sort_by_key(|e| e.tick);
        Song { spec, tempo, events: ev, bars, bar_sections }
    }

    pub fn end_tick(&self) -> u64 {
        u64::from(self.bars) * BAR + BAR
    }

    pub fn duration_secs(&self) -> f64 {
        self.tempo.tick_to_seconds(self.end_tick())
    }

    /// Compile to mixer events at `rate`. Allocates: call off the audio thread.
    pub fn compile(&self, rate: u32) -> Vec<FrameEvent> {
        let mut rng = Rng::new(self.spec.seed ^ 0xA5A5);
        self.events
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let pan = match e.instr {
                    Instr::Kick | Instr::Bass => 0.0,
                    Instr::Snare => 0.05,
                    Instr::Hat | Instr::OpenHat => 0.3,
                    Instr::Lead => -0.12,
                    Instr::Pad => if e.note % 2 == 0 { -0.4 } else { 0.4 },
                    Instr::Pluck => if i % 2 == 0 { -0.35 } else { 0.35 },
                };
                let start = self.tempo.tick_to_seconds(e.tick);
                let gate = (self.tempo.tick_to_seconds(e.tick + e.len) - start) as f32;
                FrameEvent {
                    frame: self.tempo.tick_to_frame(e.tick, rate),
                    patch: Patch::Instr(e.instr),
                    freq: midi_to_hz(f32::from(e.note)),
                    vel: e.vel,
                    gate,
                    pan,
                    var: rng.f32(),
                }
            })
            .collect()
    }

    /// Derive a chart for `diff` from the music.
    pub fn chart(&self, diff: Difficulty) -> Chart {
        let mut rng = Rng::new(self.spec.seed.wrapping_mul(31).wrapping_add(diff as u64));
        let (hand_gap, global_gap) = match diff {
            Difficulty::Easy => (BEAT, BEAT),
            Difficulty::Normal => (BEAT / 2, BEAT / 2),
            Difficulty::Hard => (BEAT / 2, S16),
            Difficulty::Expert => (S16, S16),
        };
        // (tick, kind, priority, pitch)
        let mut cands: Vec<(u64, NoteKind, u8, u8)> = Vec::new();
        for e in &self.events {
            let beat_pos = e.tick % BAR;
            let on_beat = e.tick % BEAT == 0;
            let k = match (diff, e.instr, e.section) {
                (Difficulty::Easy, Instr::Kick, Build | Drop) if beat_pos % (2 * BEAT) == 0 => Some((NoteKind::Any, 0)),
                (Difficulty::Easy, Instr::Pad, Intro | Break | Outro) => Some((NoteKind::Any, 1)),
                (Difficulty::Easy, _, _) => None,
                (_, Instr::Kick, Build | Drop | Outro) => Some((NoteKind::Left, 0)),
                (_, Instr::Kick, Intro) => Some((NoteKind::Left, 2)),
                (_, Instr::Snare, _) if diff >= Difficulty::Hard || on_beat => Some((NoteKind::Right, 0)),
                (Difficulty::Normal, Instr::Pluck, Break) if on_beat => Some((NoteKind::Any, 1)),
                (Difficulty::Normal, Instr::Lead, _) if on_beat => Some((NoteKind::Any, 2)),
                (Difficulty::Hard, Instr::Lead, _) if e.tick % (BEAT / 2) == 0 => Some((NoteKind::Any, 1)),
                (Difficulty::Hard, Instr::Pluck, Break) => Some((NoteKind::Any, 1)),
                (Difficulty::Expert, Instr::Lead | Instr::Pluck, _) => Some((NoteKind::Any, 1)),
                _ => None,
            };
            if let Some((kind, prio)) = k {
                // Pads are chords: one candidate per bar.
                if e.instr == Instr::Pad && cands.last().map_or(false, |c| c.0 == e.tick && c.2 == prio) {
                    continue;
                }
                cands.push((e.tick, kind, prio, e.note));
            }
        }
        cands.sort_by_key(|c| (c.0, c.2));

        let mut accepted: Vec<(u64, NoteKind, u8)> = Vec::new();
        let mut last_hand: [Option<u64>; 2] = [None, None];
        let mut last_any: Option<(u64, [bool; 2])> = None;
        let gap_ok = |last: Option<u64>, t: u64, gap: u64| last.map_or(true, |l| t >= l + gap);
        for (tick, kind, _, pitch) in cands {
            let hands = match kind {
                NoteKind::Left => [true, false],
                NoteKind::Right => [false, true],
                _ => [true, true],
            };
            let hand_free = (0..2).all(|h| !hands[h] || gap_ok(last_hand[h], tick, hand_gap));
            let global_free = match last_any {
                None => true,
                Some((t, used)) if t == tick => !(0..2).any(|h| hands[h] && used[h]),
                Some((t, _)) => tick >= t + global_gap,
            };
            if !(hand_free && global_free) {
                continue;
            }
            for h in 0..2 {
                if hands[h] {
                    last_hand[h] = Some(tick);
                }
            }
            last_any = Some(match last_any {
                Some((t, used)) if t == tick => (tick, [used[0] || hands[0], used[1] || hands[1]]),
                _ => (tick, hands),
            });
            accepted.push((tick, kind, pitch));
        }

        // Decoys on Hard/Expert drops, clear of real notes.
        if diff >= Difficulty::Hard {
            for b in 0..self.bars {
                if self.bar_sections[b as usize] != Drop || b % 2 == 1 || !rng.chance(0.4) {
                    continue;
                }
                let tick = u64::from(b) * BAR + BEAT * u64::from(rng.below(4)) + BEAT / 2 + S16;
                let clear = accepted.iter().all(|a| a.0.abs_diff(tick) >= BEAT / 2);
                if clear {
                    accepted.push((tick, NoteKind::Avoid, 0));
                }
            }
        }
        accepted.sort_by_key(|a| (a.0, kind_order(a.1)));

        // Placement: a slow seeded flow path; hands mirror around it; melody
        // pitch maps to height.
        let phase = rng.range(0.0, 6.28);
        let notes = accepted
            .iter()
            .enumerate()
            .map(|(i, &(tick, kind, pitch))| {
                let bar = tick as f32 / BAR as f32;
                let centre = 22.0 * (bar * 0.37 + phase).sin();
                let el_c = 6.0 + 6.0 * (bar * 0.23 + phase * 0.5).sin();
                let wobble = rng.range(-4.0, 4.0);
                let (az, el) = match kind {
                    NoteKind::Left => (centre - 20.0 + wobble, el_c + rng.range(-4.0, 4.0)),
                    NoteKind::Right => (centre + 20.0 + wobble, el_c + rng.range(-4.0, 4.0)),
                    NoteKind::Avoid => (centre + rng.range(-8.0, 8.0), el_c + 14.0),
                    NoteKind::Any if pitch > 0 && diff != Difficulty::Easy => {
                        let sweep = 16.0 * ((tick % (2 * BAR)) as f32 / (2 * BAR) as f32 * 6.283).sin();
                        (centre + sweep, (el_c + (f32::from(pitch) - 72.0) * 1.2).clamp(-12.0, 32.0))
                    }
                    NoteKind::Any => (centre + if i % 2 == 0 { -14.0 } else { 14.0 } + wobble, el_c),
                };
                Note { id: i as u32 + 1, tick, kind, az: round1(az.clamp(-70.0, 70.0)), el: round1(el.clamp(-20.0, 40.0)) }
            })
            .collect();
        Chart {
            id: self.spec.id.to_string(),
            title: self.spec.title.to_string(),
            artist: "Pulsefire procedural synth".to_string(),
            difficulty: diff,
            seed: self.spec.seed,
            tempo: self.tempo.clone(),
            notes,
        }
    }
}

fn round1(x: f32) -> f32 {
    (x * 10.0).round() / 10.0
}

fn kind_order(k: NoteKind) -> u8 {
    match k {
        NoteKind::Left => 0,
        NoteKind::Right => 1,
        NoteKind::Any => 2,
        NoteKind::Avoid => 3,
    }
}

/// A two-bar melodic rhythm + contour, emitted relative to the current chord.
#[derive(Clone, Debug)]
struct Motif {
    /// (16th step 0..32, scale-degree offset from chord root, length in 16ths)
    notes: Vec<(u8, i32, u8)>,
}

impl Motif {
    fn new(rng: &mut Rng) -> Motif {
        let mut notes = Vec::new();
        let mut step = 0u8;
        let mut deg = 2 * rng.below(3) as i32; // start on a chord tone
        while step < 30 {
            let len = [2u8, 2, 4, 1, 3, 2][rng.below(6) as usize];
            if rng.chance(0.82) {
                notes.push((step, deg, len.max(1)));
            }
            step += len;
            deg += [-2i32, -1, 1, 2, 0, 3, -3][rng.below(7) as usize];
            deg = deg.clamp(-2, 9);
        }
        Motif { notes }
    }
    fn vary(&self, rng: &mut Rng) -> Motif {
        let mut m = self.clone();
        for n in m.notes.iter_mut().filter(|n| n.0 >= 16) {
            n.1 = (n.1 + [-2i32, 2, 1][rng.below(3) as usize]).clamp(-2, 9);
        }
        m
    }
    /// Emit the half (`half` 0 or 1) of the motif that falls in this bar.
    fn emit(&self, t0: u64, half: u32, chord_root: i32, mut f: impl FnMut(u64, i32, u64, f32)) {
        let lo = (half * 16) as u8;
        for &(step, d, len) in self.notes.iter().filter(|n| n.0 >= lo && n.0 < lo + 16) {
            let vel = if step % 4 == 0 { 0.95 } else { 0.75 };
            f(t0 + u64::from(step - lo) * S16, chord_root + d, u64::from(len) * S16, vel);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::chart::Chart as C;

    #[test]
    fn catalogue_generates_valid_charts_for_every_difficulty() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            assert!(song.duration_secs() > 40.0 && song.duration_secs() < 300.0, "{} {}", spec.id, song.duration_secs());
            let mut prev = 0;
            for d in Difficulty::ALL {
                let c = song.chart(d);
                c.validate().unwrap_or_else(|e| panic!("{} {:?}: {e:?}", spec.id, d));
                let again = C::parse(&c.to_text()).unwrap();
                assert_eq!(again.hash(), c.hash());
                assert!(c.notes.len() > prev, "{} {:?} not denser than previous ({} <= {prev})", spec.id, d, c.notes.len());
                prev = c.notes.len();
            }
        }
    }

    #[test]
    fn generation_is_deterministic() {
        let a = Song::generate(CATALOGUE[2]);
        let b = Song::generate(CATALOGUE[2]);
        assert_eq!(a.events, b.events);
        assert_eq!(a.chart(Difficulty::Expert).hash(), b.chart(Difficulty::Expert).hash());
    }

    #[test]
    fn every_note_lands_on_a_sound() {
        let song = Song::generate(CATALOGUE[3]);
        let ticks: std::collections::HashSet<u64> = song.events.iter().map(|e| e.tick).collect();
        for d in Difficulty::ALL {
            for n in song.chart(d).notes.iter().filter(|n| n.kind != NoteKind::Avoid) {
                assert!(ticks.contains(&n.tick), "{d:?} note {} at {} has no sound", n.id, n.tick);
            }
        }
    }

    #[test]
    fn spacing_rules_hold() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let c = song.chart(Difficulty::Easy);
            for w in c.notes.windows(2) {
                assert!(w[1].tick - w[0].tick >= BEAT, "easy notes too close in {}", spec.id);
            }
            let c = song.chart(Difficulty::Normal);
            for w in c.notes.windows(2) {
                let same_tick_pair = w[0].tick == w[1].tick && w[0].kind != w[1].kind;
                assert!(same_tick_pair || w[1].tick - w[0].tick >= BEAT / 2, "normal spacing in {}", spec.id);
            }
        }
    }

    #[test]
    fn compiled_frames_follow_tempo_changes() {
        let song = Song::generate(find("overclock").unwrap());
        let ev = song.compile(48_000);
        assert!(ev.windows(2).all(|w| w[0].frame <= w[1].frame));
        let at_bar_40 = song.tempo.tick_to_frame(40 * BAR, 48_000);
        // Bar 40 starts at 40 bars of 150 BPM.
        assert_eq!(at_bar_40, 40 * 4 * 60 * 48_000 / 150);
    }
}
