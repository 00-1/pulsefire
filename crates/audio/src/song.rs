//! Original procedural songs. One seeded event schedule drives both the
//! music and every difficulty's chart, so targets always land on sounds.

use crate::mixer::FrameEvent;
use crate::rng::Rng;
use crate::synth::{midi_to_hz, Instr, Patch};
use pulsefire_core::chart::{Chart, Difficulty, Note, NoteKind, Shape, HOLD_TICK, MAX_PATH};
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
    Verse,
    Drop,
    Break,
    Outro,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Groove {
    /// Four-on-the-floor kick, backbeat snare.
    Straight,
    /// Snare on beat 3 only, kick on 1 and the "and" of 2.
    HalfTime,
    /// Syncopated kick pattern.
    Broken,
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
    pub lead: Instr,
    /// Backbeat voice: `Snare` or `Clap`.
    pub snare: Instr,
    /// Bass voice: `Bass` or `Reese`.
    pub bass: Instr,
    /// 16th-note arpeggio layer in drops.
    pub arps: bool,
    pub groove: Groove,
    /// 16th-note hats in drops.
    pub hats16: bool,
    /// Stars required to unlock (GAME_DESIGN §7).
    pub unlock_stars: u32,
    /// Tutorial song (shorter, gentler).
    pub tutorial: bool,
}

use Section::*;
const TUTORIAL: &[(Section, u32)] = &[(Intro, 4), (Build, 4), (Drop, 8), (Break, 4), (Drop, 8), (Outro, 4)];
const T60: &[(Section, u32)] = &[(Intro, 4), (Build, 4), (Verse, 8), (Drop, 16), (Break, 8), (Build, 4), (Drop, 12), (Outro, 4)];
const T72: &[(Section, u32)] = &[(Intro, 8), (Build, 8), (Verse, 8), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 4)];
const T84: &[(Section, u32)] = &[(Intro, 8), (Build, 8), (Verse, 16), (Drop, 16), (Break, 8), (Build, 4), (Drop, 16), (Outro, 8)];

const fn spec(
    id: &'static str,
    title: &'static str,
    bpm: u32,
    n: u64,
    root: u8,
    scale: Scale,
    sections: &'static [(Section, u32)],
    voices: (Instr, Instr, Instr, bool),
    groove: Groove,
    hats16: bool,
    unlock_stars: u32,
) -> SongSpec {
    let (lead, snare, bass, arps) = voices;
    SongSpec {
        id,
        title,
        bpm_milli: bpm * 1000,
        seed: 0x5EED_0000 + n,
        root,
        scale,
        sections,
        tempo_changes: &[],
        lead,
        snare,
        bass,
        arps,
        groove,
        hats16,
        unlock_stars,
        tutorial: n == 0,
    }
}

/// Integrated loudness every song's music is trimmed to (BS.1770, LUFS) at
/// full music volume. Leaves feedback sounds room above the drops (the sim
/// `mix` report measures both; at the default 80% music volume the music
/// plays about 2 dB lower).
pub const MUSIC_LUFS: f64 = -15.0;

/// Per-song music trim in dB that brings each song to [`MUSIC_LUFS`],
/// measured offline by the sim (`crates/sim/src/mix.rs`), which fails CI if
/// a song drifts more than 0.5 LU from the target. Re-measure after changing
/// a generator or voice: the sim prints the trim each song needs.
const MUSIC_TRIM_DB: [(&str, f32); 8] = [
    ("first-light", 0.7),
    ("glasswork", -1.7),
    ("ember-relay", -1.5),
    ("static-bloom", -2.1),
    ("lantern-drift", -0.9),
    ("copper-circuit", -1.1),
    ("undertow", -1.8),
    ("parallax-engine", -2.2),
];

impl SongSpec {
    /// Music trim in dB (0 for a song without a measured trim).
    pub fn music_trim_db(&self) -> f32 {
        MUSIC_TRIM_DB.iter().find(|(id, _)| *id == self.id).map_or(0.0, |t| t.1)
    }

    /// Linear music gain for [`Self::music_trim_db`].
    pub fn music_trim(&self) -> f32 {
        10f32.powf(self.music_trim_db() / 20.0)
    }
}

/// The built-in setlist (GAME_DESIGN §6), tutorial first, then unlock order.
pub const CATALOGUE: [SongSpec; 8] = [
    // (lead, backbeat, bass, arps)
    spec("first-light", "First Light", 90, 0, 36, Scale::Major, TUTORIAL, (Instr::Pluck, Instr::Clap, Instr::Bass, false), Groove::Straight, false, 0),
    spec("glasswork", "Glasswork", 100, 1, 38, Scale::Minor, T60, (Instr::Bell, Instr::Snare, Instr::Bass, true), Groove::Straight, false, 0),
    spec("ember-relay", "Ember Relay", 112, 2, 33, Scale::Minor, T72, (Instr::Pulse, Instr::Snare, Instr::Bass, false), Groove::Straight, false, 0),
    spec("static-bloom", "Static Bloom", 120, 3, 41, Scale::Major, T72, (Instr::Pulse, Instr::Clap, Instr::Bass, true), Groove::Straight, true, 0),
    spec("lantern-drift", "Lantern Drift", 96, 4, 39, Scale::Major, T60, (Instr::Bell, Instr::Clap, Instr::Reese, false), Groove::HalfTime, false, 4),
    spec("copper-circuit", "Copper Circuit", 132, 5, 31, Scale::Dorian, T84, (Instr::Bell, Instr::Clap, Instr::Bass, false), Groove::Straight, true, 8),
    spec("undertow", "Undertow", 145, 6, 37, Scale::Minor, T84, (Instr::Lead, Instr::Snare, Instr::Reese, false), Groove::Broken, false, 13),
    spec("parallax-engine", "Parallax Engine", 160, 7, 35, Scale::Phrygian, T84, (Instr::Lead, Instr::Snare, Instr::Bass, true), Groove::Straight, true, 19),
];

/// Metronome clicks for calibration (`pulsefire_core::calibration`): one
/// every `period` frames from `first`, accenting every `accent_every`th.
pub fn click_track(first: i64, period: i64, count: usize, accent_every: usize) -> Vec<FrameEvent> {
    (0..count)
        .map(|i| FrameEvent {
            frame: first + i as i64 * period,
            patch: Patch::Sfx(crate::synth::Sfx::Metronome),
            freq: 0.0,
            vel: 0.9,
            gate: 0.0,
            pan: 0.0,
            var: if accent_every > 0 && i % accent_every == 0 { 1.0 } else { 0.0 },
        })
        .collect()
}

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
    /// Charting salience 0..=3 (GAME_DESIGN §5): 3 bar/half-bar downbeat
    /// kicks and chord changes, 2 backbeats and accented lead, 1 other kicks,
    /// off-beat bass and lead, 0 hats and ghosts.
    pub salience: u8,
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
    /// Root, third and fifth of each bar's chord (MIDI, bass register).
    pub bar_chords: Vec<[u8; 3]>,
}

/// The note each moment of a song answers a hit with (GAME_DESIGN §1 "every
/// hit adds a note", §8): the melody note on that tick if there is one, else
/// a tone of the bar's chord. Built with the song, off the frame thread.
#[derive(Clone, Debug, Default)]
pub struct HitNotes {
    /// (song frame, MIDI note), one per melodic tick, by frame.
    melody: Vec<(i64, u8)>,
    /// (song frame, MIDI note) per eighth: root, fifth, third, fifth.
    chords: Vec<(i64, u8)>,
    /// Frames a lookup may be off by (5 ms).
    slack: i64,
}

impl HitNotes {
    /// Hits ring in this register (MIDI), above the bass and the pads.
    pub const RANGE: std::ops::RangeInclusive<u8> = 70..=86;

    fn fold(mut n: u8) -> u8 {
        while n < *Self::RANGE.start() {
            n += 12;
        }
        while n > *Self::RANGE.end() {
            n -= 12;
        }
        n
    }

    /// MIDI note for a target due at song `frame`; None before the song.
    pub fn at(&self, frame: i64) -> Option<u8> {
        let i = self.melody.partition_point(|m| m.0 < frame - self.slack);
        if let Some(m) = self.melody.get(i).filter(|m| m.0 <= frame + self.slack) {
            return Some(m.1);
        }
        let j = self.chords.partition_point(|c| c.0 <= frame + self.slack);
        self.chords.get(j.checked_sub(1)?).map(|c| c.1)
    }
}

const PROGRESSIONS: [[i32; 4]; 6] = [[0, 5, 2, 6], [0, 3, 4, 3], [0, 6, 5, 6], [0, 5, 3, 4], [0, 2, 5, 4], [0, 4, 5, 3]];

/// Kick steps (16ths) per groove.
fn kick_steps(g: Groove, variant: u32) -> &'static [u64] {
    match (g, variant % 2) {
        (Groove::Straight, _) => &[0, 4, 8, 12],
        (Groove::HalfTime, _) => &[0, 6, 10],
        (Groove::Broken, 0) => &[0, 6, 10, 14],
        (Groove::Broken, _) => &[0, 3, 8, 11],
    }
}

fn snare_steps(g: Groove) -> &'static [u64] {
    match g {
        Groove::HalfTime => &[8],
        _ => &[4, 12],
    }
}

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
        let bass_mask: u16 = 0b0010_0010_0010_0010 | (rng.next_u64() as u16 & 0b0001_0100_0001_0001);
        let motif = Motif::new(&mut rng);
        let alt_motif = motif.vary(&mut rng);
        let open_hat_beat = rng.below(4) as u64;
        let lead = spec.lead;
        let lead_root = spec.root + 36;
        let snare = spec.snare;
        let bass = spec.bass;
        let arp_voice = if lead == Instr::Pulse { Instr::Pulse } else { Instr::Pluck };

        let mut ev = Vec::new();
        let mut push = |tick: u64, instr: Instr, note: u8, vel: f32, len: u64, section: Section, salience: u8| {
            ev.push(SeqEvent { tick, instr, note, vel, len, section, salience });
        };
        let mut section_start = 0u32;
        let mut bar_chords = Vec::with_capacity(bars as usize + 1);
        for b in 0..bars {
            let sec = bar_sections[b as usize];
            if b > 0 && bar_sections[b as usize - 1] != sec {
                section_start = b;
            }
            let bar_in_sec = b - section_start;
            let sec_len = bar_sections[b as usize..].iter().take_while(|&&s| s == sec).count() as u32 + bar_in_sec;
            let last_bar_of_sec = bar_in_sec + 1 == sec_len;
            let phrase_start = bar_in_sec % 4 == 0;
            let t0 = u64::from(b) * BAR;
            let degree = prog[(b % 4) as usize];
            let chord = [degree, degree + 2, degree + 4];
            bar_chords.push(chord.map(|d| spec.scale.note(spec.root, d)));
            let fade = if sec == Outro { 1.0 - bar_in_sec as f32 / sec_len.max(1) as f32 * 0.7 } else { 1.0 };
            let pad_sal = if matches!(sec, Intro | Break | Outro) { 3 } else { 0 };

            // Pad: whole-bar chord (two bars in drops to leave room).
            if !matches!(sec, Drop | Verse) || bar_in_sec % 2 == 0 {
                let len = if matches!(sec, Drop | Verse) { 2 * BAR } else { BAR };
                for (i, &d) in chord.iter().enumerate() {
                    push(t0, Instr::Pad, spec.scale.note(spec.root + 24, d), 0.8 * fade, len, sec, if i == 0 { pad_sal } else { 0 });
                }
            }
            let drums = !matches!(sec, Intro | Break);
            if sec == Intro {
                push(t0, Instr::Kick, 0, 0.8, S16, sec, if phrase_start { 3 } else { 1 });
                if bar_in_sec >= 2 {
                    for i in 0..4 {
                        push(t0 + i * BEAT + BEAT / 2, Instr::Hat, 0, 0.5, S16, sec, 0);
                    }
                }
            }
            if drums {
                for &st in kick_steps(spec.groove, b / 2) {
                    let sal = if st == 0 || st == 8 { 3 } else { 1 };
                    push(t0 + st * S16, Instr::Kick, 0, if st == 0 { 1.0 } else { 0.9 } * fade, S16, sec, sal);
                }
                if sec != Outro {
                    let sixteenths = sec == Drop && spec.hats16;
                    let step = if sixteenths { S16 } else { BEAT / 2 };
                    let n = BAR / step;
                    for i in 0..n {
                        let accent = (i * step) % BEAT == BEAT / 2;
                        push(t0 + i * step, Instr::Hat, 0, if accent { 0.7 } else { 0.35 }, S16, sec, 0);
                    }
                }
                if matches!(sec, Drop | Verse) {
                    for &st in snare_steps(spec.groove) {
                        push(t0 + st * S16, snare, 0, 0.95, S16, sec, 2);
                    }
                    if sec == Drop {
                        push(t0 + open_hat_beat * BEAT + BEAT / 2, Instr::OpenHat, 0, 0.5, S16, sec, 0);
                    }
                }
                if sec == Build && bar_in_sec + 2 == sec_len.max(2) {
                    push(t0, Instr::Riser, 0, 0.9, 2 * BAR, sec, 0);
                }
                if sec == Drop && bar_in_sec == 0 {
                    push(t0, Instr::SubDrop, 0, 1.0, BAR, sec, 0);
                }
                if sec == Build {
                    if bar_in_sec >= sec_len / 2 {
                        push(t0 + 3 * BEAT, Instr::Snare, 0, 0.8, S16, sec, 2);
                    }
                    if last_bar_of_sec {
                        // Snare roll into the drop (8ths salient, 16ths ghosts).
                        for i in 0..8u64 {
                            push(t0 + 2 * BEAT + i * S16, Instr::Snare, 0, 0.4 + 0.07 * i as f32, S16, sec, if i % 2 == 0 { 1 } else { 0 });
                        }
                    }
                }
                // Bass
                let bass_root = spec.scale.note(spec.root, degree);
                if sec != Outro {
                    for i in 0..16u64 {
                        let on = if sec == Drop { bass_mask >> (15 - i) & 1 == 1 } else { i % 4 == 2 };
                        if on {
                            let up = if sec == Drop && i == 14 { 12 } else { 0 };
                            let sal = if i % 4 == 2 { 1 } else { 0 };
                            push(t0 + i * S16, bass, bass_root + up, 0.9, S16 + S16 / 2, sec, sal);
                        }
                    }
                }
                if sec == Drop {
                    let m = if (bar_in_sec / 4) % 2 == 1 { &alt_motif } else { &motif };
                    m.emit(t0, bar_in_sec % 2, degree, |tick, d, len, vel| {
                        let sal = if vel > 0.9 || tick % (BEAT / 2) == 0 { 2 } else { 1 };
                        push(tick, lead, spec.scale.note(lead_root, d), vel, len, sec, sal)
                    });
                    if spec.arps && bar_in_sec >= 4 {
                        for i in 0..16u64 {
                            let d = chord[(i % 3) as usize] + 7 * ((i / 3) % 2) as i32;
                            let sal = if i % 2 == 0 { 1 } else { 0 };
                            push(t0 + i * S16, arp_voice, spec.scale.note(spec.root + 36, d), if i % 4 == 0 { 0.6 } else { 0.42 }, S16, sec, sal);
                        }
                    }
                }
                if sec == Verse && bar_in_sec % 2 == 1 {
                    for i in [0u64, 3, 6] {
                        let d = chord[(i as usize / 3) % 3] + 7;
                        push(t0 + i * S16 * 2, Instr::Pluck, spec.scale.note(spec.root + 36, d), 0.7, BEAT / 2, sec, if i == 0 { 1 } else { 0 });
                    }
                }
            }
            if sec == Break {
                // Half-time snare and an arpeggio over the chord.
                push(t0 + 2 * BEAT, snare, 0, 0.6, S16, sec, 2);
                for i in 0..8u64 {
                    let d = chord[(i as usize) % 3] + if i >= 4 { 7 } else { 0 };
                    let sal = if i % 2 == 0 { 2 } else { 1 };
                    push(t0 + i * BEAT / 2, Instr::Pluck, spec.scale.note(spec.root + 36, d), 0.8, BEAT / 2, sec, sal);
                }
                if bar_in_sec % 2 == 1 {
                    motif.emit(t0, 0, degree, |tick, d, len, vel| {
                        if (tick - t0) % BEAT == 0 {
                            push(tick, lead, spec.scale.note(lead_root, d), vel * 0.8, len, sec, 2)
                        }
                    });
                }
            }
        }
        // Final hit on the downbeat after the last bar.
        bar_chords.push([0, 2, 4].map(|d| spec.scale.note(spec.root, d)));
        push(u64::from(bars) * BAR, Instr::Kick, 0, 1.0, S16, Outro, 3);
        push(u64::from(bars) * BAR, Instr::OpenHat, 0, 0.8, S16, Outro, 0);
        ev.sort_by_key(|e| e.tick);
        Song { spec, tempo, events: ev, bars, bar_sections, bar_chords }
    }

    pub fn end_tick(&self) -> u64 {
        u64::from(self.bars) * BAR + BAR
    }

    pub fn duration_secs(&self) -> f64 {
        self.tempo.tick_to_seconds(self.end_tick())
    }

    /// Delay time for the mixer's echo send: a dotted eighth at the
    /// opening tempo.
    pub fn delay_secs(&self) -> f32 {
        (0.75 * 60_000.0 / self.spec.bpm_milli as f64) as f32
    }

    /// Pitches for the hit sounds at `rate` (allocates).
    pub fn hit_notes(&self, rate: u32) -> HitNotes {
        let mut melody: Vec<(i64, u8)> = Vec::new();
        let mut best = (u64::MAX, 0u8, 0.0f32);
        for e in &self.events {
            // The lead over arps and plucks, then the loudest.
            let rank = match e.instr {
                i if i == self.spec.lead => 2,
                Instr::Lead | Instr::Bell | Instr::Pulse | Instr::Pluck => 1,
                _ => continue,
            };
            let hit = (self.tempo.tick_to_frame(e.tick, rate), HitNotes::fold(e.note));
            if e.tick != best.0 {
                best = (e.tick, rank, e.vel);
                melody.push(hit);
            } else if (rank, e.vel) > (best.1, best.2) {
                best = (e.tick, rank, e.vel);
                *melody.last_mut().expect("a note on this tick") = hit;
            }
        }
        let chords = self
            .bar_chords
            .iter()
            .enumerate()
            .flat_map(|(b, c)| [c[0], c[2], c[1], c[2], c[0], c[2], c[1], c[2]].into_iter().enumerate().map(move |(i, n)| (b as u64 * BAR + i as u64 * BEAT / 2, n)))
            .map(|(t, n)| (self.tempo.tick_to_frame(t, rate), HitNotes::fold(n)))
            .collect();
        HitNotes { melody, chords, slack: i64::from(rate) / 200 }
    }

    /// Compile to mixer events at `rate`. Allocates: call off the audio thread.
    pub fn compile(&self, rate: u32) -> Vec<FrameEvent> {
        let mut rng = Rng::new(self.spec.seed ^ 0xA5A5);
        self.events
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let pan = match e.instr {
                    Instr::Kick | Instr::Bass | Instr::Reese | Instr::Riser | Instr::SubDrop => 0.0,
                    Instr::Snare => 0.05,
                    Instr::Clap => 0.1,
                    Instr::Hat | Instr::OpenHat => 0.3,
                    Instr::Lead | Instr::Bell | Instr::Pulse => -0.12,
                    Instr::Pad => {
                        if e.note % 2 == 0 {
                            -0.4
                        } else {
                            0.4
                        }
                    }
                    Instr::Pluck => {
                        if i % 2 == 0 {
                            -0.35
                        } else {
                            0.35
                        }
                    }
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

    /// The auto-charter (GAME_DESIGN §5): a deterministic function of the
    /// song seed and difficulty that thins the one event schedule.
    pub fn chart(&self, diff: Difficulty) -> Chart {
        let rules = Rules::for_difficulty(diff);
        let seed = self.spec.seed ^ ((diff as u64 + 1) << 40);

        // 1-2. Events at or above the threshold, one per tick (highest
        // salience, then instrument priority).
        let mut by_tick: Vec<&SeqEvent> = Vec::new();
        for e in self.events.iter().filter(|e| e.salience >= rules.salience && e.tick < self.end_tick() && chartable(e.instr)) {
            match by_tick.last_mut() {
                Some(last) if last.tick == e.tick => {
                    if (e.salience, instr_priority(e.instr)) > (last.salience, instr_priority(last.instr)) {
                        *last = e;
                    }
                }
                _ => by_tick.push(e),
            }
        }

        // Hand colouring is decided per event before thinning so the same
        // event keeps its colour whatever survives around it.
        let mut prev_lead = 0u8;
        let cands: Vec<Cand> = by_tick
            .iter()
            .map(|e| {
                let natural = match e.instr {
                    Instr::Kick | Instr::Bass | Instr::Reese => NoteKind::Left,
                    Instr::Snare | Instr::Clap => NoteKind::Right,
                    Instr::Lead | Instr::Bell | Instr::Pulse => {
                        let up = e.note >= prev_lead;
                        prev_lead = e.note;
                        if up {
                            NoteKind::Right
                        } else {
                            NoteKind::Left
                        }
                    }
                    _ => {
                        if (e.tick / (BEAT / 2)) % 2 == 0 {
                            NoteKind::Left
                        } else {
                            NoteKind::Right
                        }
                    }
                };
                let coloured = unit(hash3(seed, e.tick, 1)) < rules.coloured;
                Cand { tick: e.tick, secs: self.tempo.tick_to_seconds(e.tick), ev: **e, kind: if coloured { natural } else { NoteKind::Any } }
            })
            .collect();

        // 3. Spacing and density caps; keep higher salience, then earlier.
        let mut order: Vec<usize> = (0..cands.len()).collect();
        order.sort_by_key(|&i| (std::cmp::Reverse(cands[i].ev.salience), cands[i].tick));
        let mut accepted: std::collections::BTreeMap<u64, usize> = std::collections::BTreeMap::new();
        for i in order {
            let c = &cands[i];
            let g = rules.hand_gap.max(rules.any_gap);
            let near = accepted.range(c.tick.saturating_sub(g)..=c.tick + g);
            let mut ok = true;
            for (&t, &j) in near {
                let d = t.abs_diff(c.tick);
                if d < rules.any_gap || (d < rules.hand_gap && c.kind != NoteKind::Any && cands[j].kind == c.kind) {
                    ok = false;
                    break;
                }
            }
            if ok {
                // Notes in any 2 s window containing this one.
                let mut times: Vec<f64> = accepted
                    .range(..)
                    .map(|(_, &j)| cands[j].secs)
                    .filter(|s| (s - c.secs).abs() < 2.0)
                    .collect();
                times.push(c.secs);
                times.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let mut lo = 0;
                for hi in 0..times.len() {
                    while times[hi] - times[lo] >= 2.0 {
                        lo += 1;
                    }
                    if times[lo] <= c.secs && c.secs <= times[hi] && hi - lo + 1 > rules.per_2s {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                accepted.insert(c.tick, i);
            }
        }

        // 4. Lanes. Kick low, snare centre, lead high following pitch,
        // bass wide; hands keep to their side; a slow phrase drift adds flow.
        let lead_pitches: Vec<u8> = self.events.iter().filter(|e| matches!(e.instr, Instr::Lead | Instr::Bell | Instr::Pulse | Instr::Pluck)).map(|e| e.note).collect();
        let (pmin, pmax) = (lead_pitches.iter().copied().min().unwrap_or(60), lead_pitches.iter().copied().max().unwrap_or(72));
        let mut notes: Vec<Note> = Vec::new();
        let mut srcs: Vec<SeqEvent> = Vec::new();
        let mut last_cell: [Option<(f32, f32)>; 3] = [None; 3];
        for (&tick, &i) in &accepted {
            let c = &cands[i];
            let phrase = (tick / (2 * BAR)) as u32;
            let drift = [0i32, 1, 0, -1][(phrase % 4) as usize];
            let r = hash3(seed, tick, 2);
            let base_col: i32 = match c.ev.instr {
                Instr::Kick => [1, 2, 1, 2][((tick / BEAT) % 4) as usize],
                Instr::Snare | Instr::Clap => 3 + [0, 1, -1][(r % 3) as usize],
                Instr::Bass | Instr::Reese => if r % 2 == 0 { 0 } else { 6 },
                Instr::Lead | Instr::Bell | Instr::Pluck | Instr::Pulse => 1 + ((tick / S16) % 5) as i32,
                _ => 1 + (r % 5) as i32,
            };
            let mut col = base_col + drift;
            col = match c.kind {
                NoteKind::Left => col.clamp(0, 2),
                NoteKind::Right => (if col < 4 { 6 - col } else { col }).clamp(4, 6),
                _ => col.clamp(1, 5),
            };
            let row: f32 = match c.ev.instr {
                Instr::Kick => 1.0 + 0.5 * (r % 2) as f32,
                Instr::Snare | Instr::Clap => 2.0 + 0.5 * (r % 2) as f32,
                Instr::Lead | Instr::Bell | Instr::Pluck | Instr::Pulse => {
                    let k = if pmax > pmin { f32::from(c.ev.note.saturating_sub(pmin)) / f32::from(pmax - pmin) } else { 0.5 };
                    (2.5 + (k * 3.0).round() * 0.5).min(4.0)
                }
                Instr::Bass | Instr::Reese => 1.5,
                Instr::Pad => 2.5,
                _ => 3.0,
            };
            let row = if diff == Difficulty::Easy { row.clamp(1.5, 3.0) } else { row };
            // Max angular jump between consecutive same-hand notes.
            let slot = match c.kind {
                NoteKind::Left => 0,
                NoteKind::Right => 1,
                _ => 2,
            };
            let (mut col_f, mut row_f) = (col as f32, row);
            if let Some((pc, pr)) = last_cell[slot] {
                let (dy, dp) = ((col_f - pc) * 12.0, (row_f - pr) * 12.0);
                let dist = (dy * dy + dp * dp).sqrt();
                if dist > rules.max_jump {
                    let k = rules.max_jump / dist;
                    col_f = (pc + (col_f - pc) * k).round();
                    row_f = ((pr + (row_f - pr) * k) * 2.0).floor() / 2.0;
                }
            }
            last_cell[slot] = Some((col_f, row_f));
            notes.push(Note::tap(0, tick, c.kind, col_f.clamp(0.0, 6.0) as u8, row_f.clamp(1.0, 4.0)));
            srcs.push(c.ev);
        }

        // 5. Shapes: sustains -> holds, even runs -> bursts, salient
        // downbeats with both hands free -> twins.
        let mut notes = self.shape_pass(diff, seed, &rules, notes, &srcs);

        // 6. Mines on rests away from surrounding notes.
        let mut mines: Vec<Note> = Vec::new();
        if rules.mine_chance > 0.0 {
            for b in 0..self.bars {
                if !matches!(self.bar_sections[b as usize], Drop | Verse) || unit(hash3(seed, u64::from(b), 3)) >= rules.mine_chance {
                    continue;
                }
                // The off-beat 16th in this bar farthest from any note.
                let t0 = u64::from(b) * BAR;
                let lo = notes.partition_point(|n| n.tick + BAR < t0);
                let near = &notes[lo..];
                let clearance = |t: u64| near.iter().take_while(|n| n.tick <= t + BAR).map(|n| n.tick.abs_diff(t)).min().unwrap_or(u64::MAX);
                let tick = (0..16u64)
                    .map(|i| t0 + i * S16)
                    .filter(|t| t % BEAT != 0)
                    .max_by_key(|&t| (clearance(t).min(BEAT), hash3(seed, t, 4)))
                    .unwrap_or(t0 + BEAT / 2);
                if clearance(tick) >= BEAT / 4 && !mines.iter().any(|n| n.tick.abs_diff(tick) < BAR) {
                    let h = hash3(seed, tick, 5);
                    mines.push(Note::tap(0, tick, NoteKind::Mine, 1 + (h % 5) as u8, 2.0 + (h / 5 % 3) as f32 * 0.5));
                }
            }
        }
        notes.extend(mines);
        notes.sort_by_key(|n| (n.tick, kind_order(n.kind)));
        for (i, n) in notes.iter_mut().enumerate() {
            n.id = i as u32 + 1;
        }
        Chart {
            song: self.spec.id.to_string(),
            title: self.spec.title.to_string(),
            difficulty: diff,
            seed: self.spec.seed,
            tempo: self.tempo.clone(),
            lead: None,
            windows_ms: None,
            radius: None,
            notes,
        }
    }

    /// Turn suitable taps into holds, bursts and twins. Every shape is kept
    /// physically playable: a hold's hand has no coloured notes from its
    /// head until half a beat after its end, holds never overlap, and
    /// bursts and twins stay clear of hold windows.
    fn shape_pass(&self, diff: Difficulty, seed: u64, rules: &Rules, mut notes: Vec<Note>, srcs: &[SeqEvent]) -> Vec<Note> {
        let sr = ShapeRules::for_difficulty(diff);
        // Holds.
        let mut holds: Vec<(u64, u64)> = Vec::new();
        for i in 0..notes.len() {
            if holds.len() >= sr.max_holds {
                break;
            }
            let (ev, tick) = (srcs[i], notes[i].tick);
            if !matches!(ev.instr, Instr::Pad | Instr::Lead | Instr::Bell | Instr::Pulse) || ev.len < BEAT || unit(hash3(seed, tick, 6)) >= sr.hold_chance {
                continue;
            }
            let room = self.end_tick().saturating_sub(tick + BEAT);
            let dur = ev.len.min(2 * BAR).min(room) / HOLD_TICK * HOLD_TICK;
            let end = tick + dur;
            if dur < BEAT || holds.last().map_or(false, |&(_, e)| e + BEAT / 2 >= tick) {
                continue;
            }
            let busy = |k: NoteKind| notes.iter().any(|n| n.tick > tick && n.tick <= end + BEAT / 2 && n.kind == k);
            let kind = match (notes[i].kind, busy(NoteKind::Left), busy(NoteKind::Right)) {
                (_, true, true) | (NoteKind::Left, true, _) | (NoteKind::Right, _, true) => continue,
                (NoteKind::Any, true, false) => NoteKind::Right,
                (NoteKind::Any, false, true) => NoteKind::Left,
                (k, _, _) => k,
            };
            // The free hand plays everything inside the window alone.
            let solo_gap = rules.hand_gap.max(BEAT / 4);
            let inside: Vec<u64> = notes.iter().filter(|n| n.tick > tick && n.tick <= end + BEAT / 2).map(|n| n.tick).collect();
            if inside.windows(2).any(|w| w[1] - w[0] < solo_gap) {
                continue;
            }
            if kind != notes[i].kind && notes[..i].iter().rev().find(|n| n.kind == kind).map_or(false, |n| tick - n.tick < rules.hand_gap) {
                continue;
            }
            let mut path = [(0.0, 0.0); MAX_PATH];
            let (col, row) = (f32::from(notes[i].col), notes[i].row);
            path[0] = (col, row);
            let h = hash3(seed, tick, 7);
            let len = if diff == Difficulty::Easy || h % 3 == 0 {
                1
            } else {
                let dc = [-2.0, -1.0, 1.0, 2.0][(h >> 8) as usize % 4];
                let dr = [0.0, 0.5, -0.5][(h >> 16) as usize % 3];
                path[1] = ((col + dc).clamp(0.0, 6.0), (row + dr).clamp(1.0, 4.0));
                // Too fast to track at this difficulty: shorten the sweep
                // (whole columns, half rows; the chart format has no fractional
                // columns) keeping its direction, else hold still.
                let secs = (self.tempo.tick_to_seconds(end) - self.tempo.tick_to_seconds(tick)) as f32;
                let budget = sr.max_hold_dps * secs;
                let sweep = cell_sweep_deg(path[0], path[1]);
                if sweep > budget {
                    let k = budget / sweep;
                    path[1] = (col + ((path[1].0 - col) * k).trunc(), row + ((path[1].1 - row) * k * 2.0).trunc() / 2.0);
                }
                if path[1] == path[0] {
                    // A still hold: unused path points stay zero (as parsed).
                    path[1] = (0.0, 0.0);
                    1
                } else {
                    2
                }
            };
            notes[i].kind = kind;
            notes[i].shape = Shape::Hold { dur, path, len };
            holds.push((tick, end));
        }
        let in_hold = |t: u64| holds.iter().any(|&(a, e)| t + BEAT / 2 >= a && t <= e + BEAT / 2);

        // Bursts: runs of evenly spaced taps.
        let mut out: Vec<Note> = Vec::with_capacity(notes.len());
        let mut i = 0;
        while i < notes.len() {
            let n0 = notes[i];
            let plain = |n: &Note| n.shape == Shape::Tap && n.kind != NoteKind::Mine && !in_hold(n.tick);
            if sr.max_pips >= 2 && i + 1 < notes.len() && plain(&n0) {
                let step = notes[i + 1].tick - n0.tick;
                let mut j = i + 1;
                while j < notes.len() && j - i <= usize::from(sr.max_pips) && notes[j].tick - notes[j - 1].tick == step && plain(&notes[j]) {
                    j += 1;
                }
                let pips = j - i - 1;
                if sr.steps.contains(&step) && pips >= 2 && unit(hash3(seed, n0.tick, 8)) < sr.burst_chance {
                    let run = &notes[i..j];
                    let kind = if run.iter().all(|n| n.kind == n0.kind) { n0.kind } else { NoteKind::Any };
                    // Sweep half a column per pip towards (and past) the centre.
                    let span = 0.5 * pips as f32;
                    let (dir, col) = if n0.col <= 3 { (0.5, f32::from(n0.col).min(6.0 - span)) } else { (-0.5, f32::from(n0.col).max(span)) };
                    let mut b = Note::tap(0, n0.tick, kind, col.floor() as u8, n0.row);
                    if dir < 0.0 {
                        b.col = col.ceil() as u8;
                    }
                    b.shape = Shape::Burst { n: pips as u8, step, dir: (dir, 0.0) };
                    out.push(b);
                    i = j;
                    continue;
                }
            }
            out.push(n0);
            i += 1;
        }

        // Twins on bar downbeats with both hands free around them.
        let mut twins = 0;
        for i in 0..out.len() {
            let t = out[i].tick;
            let clear = (i == 0 || out[i - 1].end_tick() + BEAT / 2 <= t) && out.get(i + 1).map_or(true, |n| n.tick >= t + BEAT / 2);
            if twins < sr.max_twins
                && out[i].shape == Shape::Tap
                && out[i].kind != NoteKind::Mine
                && t % BAR == 0
                && clear
                && !in_hold(t)
                && unit(hash3(seed, t, 9)) < sr.twin_chance
            {
                let k = 1 + (hash3(seed, t, 10) % u64::from(sr.twin_spread)) as u8;
                out[i].kind = NoteKind::Any;
                out[i].col = 3 - k;
                out[i].shape = Shape::Twin { col2: 3 + k, row2: out[i].row };
                twins += 1;
            }
        }
        out
    }

    /// GAME_DESIGN §5: authored charts must name this song and seed.
    pub fn check_chart(&self, c: &Chart) -> Result<(), &'static str> {
        if c.song != self.spec.id {
            return Err("chart song id does not match");
        }
        if c.seed != self.spec.seed {
            return Err("chart seed does not match");
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug)]
struct Cand {
    tick: u64,
    secs: f64,
    ev: SeqEvent,
    kind: NoteKind,
}

/// Per-difficulty charting rules (GAME_DESIGN §5 table).
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    pub salience: u8,
    pub hand_gap: u64,
    pub any_gap: u64,
    /// Max notes in any 2-second window (2x the notes/sec cap).
    pub per_2s: usize,
    pub coloured: f32,
    pub max_jump: f32,
    pub mine_chance: f32,
}

impl Rules {
    pub fn for_difficulty(d: Difficulty) -> Rules {
        match d {
            Difficulty::Easy => Rules { salience: 3, hand_gap: BEAT, any_gap: BEAT / 2, per_2s: 4, coloured: 0.0, max_jump: 24.0, mine_chance: 0.0 },
            Difficulty::Normal => Rules { salience: 2, hand_gap: BEAT / 2, any_gap: BEAT / 4, per_2s: 7, coloured: 0.3, max_jump: 36.0, mine_chance: 0.0 },
            Difficulty::Hard => Rules { salience: 1, hand_gap: BEAT / 4, any_gap: BEAT / 8, per_2s: 11, coloured: 0.6, max_jump: 60.0, mine_chance: 0.15 },
            Difficulty::Expert => Rules { salience: 0, hand_gap: BEAT / 8, any_gap: BEAT / 16, per_2s: 16, coloured: 0.8, max_jump: 72.0, mine_chance: 0.35 },
        }
    }
}

/// Per-difficulty shape limits (GAME_DESIGN §5 table).
#[derive(Clone, Copy, Debug)]
pub struct ShapeRules {
    pub max_holds: usize,
    pub hold_chance: f32,
    /// Most pips per burst (0 = no bursts).
    pub max_pips: u8,
    /// Allowed burst spacings in ticks.
    pub steps: &'static [u64],
    pub burst_chance: f32,
    pub max_twins: usize,
    pub twin_chance: f32,
    /// Twin halves sit 1..=spread columns either side of centre.
    pub twin_spread: u8,
    /// Fastest a moving hold's cursor may sweep, degrees per second (on the
    /// standing grid, 12 degrees per cell), so it stays trackable: a hand
    /// trailing it by `TUBE_RADIUS / speed` leaves the tube. Hard is 32
    /// (3.9 m/s on the 7 m shell): at 40, Glasswork and Lantern Drift Hard
    /// had 4.7-4.8 m/s holds, faster than any Expert chart, and the bot
    /// gate's slow reactor (200 ms onset, 60 ms trail) broke one of them.
    pub max_hold_dps: f32,
}

/// Degrees between two standing-grid cells (12 per column and per row).
pub fn cell_sweep_deg(a: (f32, f32), b: (f32, f32)) -> f32 {
    12.0 * ((b.0 - a.0).hypot(b.1 - a.1))
}

impl ShapeRules {
    pub fn for_difficulty(d: Difficulty) -> ShapeRules {
        match d {
            Difficulty::Easy => ShapeRules { max_holds: 4, hold_chance: 0.6, max_pips: 0, steps: &[], burst_chance: 0.0, max_twins: 0, twin_chance: 0.0, twin_spread: 1, max_hold_dps: 0.0 },
            Difficulty::Normal => ShapeRules { max_holds: 8, hold_chance: 0.5, max_pips: 3, steps: &[BEAT / 2], burst_chance: 0.5, max_twins: 4, twin_chance: 0.4, twin_spread: 2, max_hold_dps: 24.0 },
            Difficulty::Hard => ShapeRules { max_holds: 10, hold_chance: 0.5, max_pips: 5, steps: &[S16, BEAT / 2], burst_chance: 0.5, max_twins: 8, twin_chance: 0.5, twin_spread: 3, max_hold_dps: 32.0 },
            Difficulty::Expert => ShapeRules { max_holds: 12, hold_chance: 0.5, max_pips: 8, steps: &[S16, BEAT / 2], burst_chance: 0.6, max_twins: 12, twin_chance: 0.5, twin_spread: 3, max_hold_dps: 56.0 },
        }
    }
}

fn instr_priority(i: Instr) -> u8 {
    match i {
        Instr::Kick => 7,
        Instr::Snare | Instr::Clap => 6,
        Instr::Lead | Instr::Bell | Instr::Pulse => 5,
        Instr::Bass | Instr::Reese => 4,
        Instr::Pluck => 3,
        Instr::Pad => 2,
        Instr::OpenHat => 1,
        Instr::Hat | Instr::Riser | Instr::SubDrop => 0,
    }
}

/// Transition effects are never charted.
fn chartable(i: Instr) -> bool {
    !matches!(i, Instr::Riser | Instr::SubDrop)
}

fn kind_order(k: NoteKind) -> u8 {
    match k {
        NoteKind::Left => 0,
        NoteKind::Right => 1,
        NoteKind::Any => 2,
        NoteKind::Mine => 3,
    }
}

/// Order-independent integer hash (SplitMix64 finaliser).
fn hash3(seed: u64, a: u64, b: u64) -> u64 {
    let mut z = seed ^ a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xD1B5_4A32_D192_ED03);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn unit(h: u64) -> f32 {
    (h >> 40) as f32 / (1u64 << 24) as f32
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
    fn every_song_has_a_measured_music_trim() {
        for spec in CATALOGUE {
            assert!(MUSIC_TRIM_DB.iter().any(|(id, _)| *id == spec.id), "{} has no trim (run the sim)", spec.id);
            assert!(spec.music_trim_db().abs() <= 6.0, "{}", spec.id);
        }
        assert_eq!(MUSIC_TRIM_DB.len(), CATALOGUE.len());
    }

    #[test]
    fn catalogue_lengths_match_design() {
        for spec in CATALOGUE {
            let d = Song::generate(spec).duration_secs();
            let (lo, hi) = if spec.tutorial { (60.0, 100.0) } else { (120.0, 170.0) };
            assert!(d >= lo && d <= hi, "{} lasts {d:.1}s", spec.id);
        }
    }

    #[test]
    fn catalogue_generates_valid_charts_for_every_difficulty() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let mut prev = 0;
            for d in Difficulty::ALL {
                let c = song.chart(d);
                c.validate().unwrap_or_else(|e| panic!("{} {:?}: {e:?}", spec.id, d));
                let again = C::parse(&c.to_text()).unwrap();
                assert_eq!(again.hash(), c.hash());
                assert_eq!(again.notes, c.notes);
                song.check_chart(&again).unwrap();
                let judged = judged_count(&c);
                assert!(judged > prev, "{} {:?} not denser than previous ({judged} <= {prev})", spec.id, d);
                prev = judged;
            }
        }
    }

    /// Notes the player is judged on: burst pips count, a Twin counts once.
    fn judged_count(c: &Chart) -> usize {
        c.notes
            .iter()
            .map(|n| match n.shape {
                Shape::Burst { n, .. } => 1 + usize::from(n),
                _ => 1,
            })
            .sum()
    }

    #[test]
    fn shapes_follow_difficulty_rules_and_stay_playable() {
        let mut totals = [[0usize; 3]; 4]; // [holds, bursts, twins] per difficulty
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let ticks: std::collections::HashSet<u64> = song.events.iter().map(|e| e.tick).collect();
            for d in Difficulty::ALL {
                let sr = ShapeRules::for_difficulty(d);
                let c = song.chart(d);
                let mut holds = Vec::new();
                for n in &c.notes {
                    match n.shape {
                        Shape::Hold { dur, path, len } => {
                            totals[d as usize][0] += 1;
                            let secs = song.tempo.tick_to_seconds(n.tick + dur) - song.tempo.tick_to_seconds(n.tick);
                            let sweep: f32 = path[..usize::from(len)].windows(2).map(|w| cell_sweep_deg(w[0], w[1])).sum();
                            assert!(f64::from(sweep) <= f64::from(sr.max_hold_dps) * secs + 1e-3, "{} {d:?}: hold {} sweeps {sweep} deg in {secs} s", spec.id, n.id);
                            assert!(dur >= BEAT && dur % HOLD_TICK == 0);
                            holds.push((n.tick, n.tick + dur, n.kind));
                        }
                        Shape::Burst { n: pips, step, .. } => {
                            totals[d as usize][1] += 1;
                            assert!(pips <= sr.max_pips && sr.steps.contains(&step), "{} {d:?}", spec.id);
                            for k in 1..=u64::from(pips) {
                                assert!(ticks.contains(&(n.tick + k * step)), "{} {d:?}: pip without a sound", spec.id);
                            }
                        }
                        Shape::Twin { .. } => {
                            totals[d as usize][2] += 1;
                            assert_eq!(n.tick % BAR, 0);
                        }
                        Shape::Tap => {}
                    }
                }
                assert!(holds.len() <= sr.max_holds, "{} {d:?}", spec.id);
                for w in holds.windows(2) {
                    assert!(w[1].0 > w[0].1 + BEAT / 2, "{} {d:?}: overlapping holds", spec.id);
                }
                for &(a, e, k) in &holds {
                    for n in c.notes.iter().filter(|n| n.tick > a && n.tick <= e + BEAT / 2) {
                        assert!(k == NoteKind::Any || n.kind != k, "{} {d:?}: note {} needs the holding hand", spec.id, n.id);
                        assert!(matches!(n.shape, Shape::Tap), "{} {d:?}: shape {} inside a hold", spec.id, n.id);
                        if k == NoteKind::Any {
                            assert!(!matches!(n.kind, NoteKind::Left | NoteKind::Right), "{} {d:?}: coloured note in an any-hand hold", spec.id);
                        }
                    }
                }
            }
        }
        // Easy: only a few holds. Harder difficulties use every shape.
        assert!(totals[0][0] > 0 && totals[0][1] == 0 && totals[0][2] == 0, "{totals:?}");
        for d in 1..4 {
            assert!(totals[d].iter().all(|&n| n > 0), "{totals:?}");
        }
    }

    #[test]
    fn generation_is_deterministic() {
        let a = Song::generate(CATALOGUE[2]);
        let b = Song::generate(CATALOGUE[2]);
        assert_eq!(a.events, b.events);
        assert_eq!(a.chart(Difficulty::Expert).to_text(), b.chart(Difficulty::Expert).to_text());
    }

    #[test]
    fn every_note_lands_on_a_sound() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let ticks: std::collections::HashSet<u64> = song.events.iter().map(|e| e.tick).collect();
            for d in Difficulty::ALL {
                for n in song.chart(d).notes.iter().filter(|n| n.kind != NoteKind::Mine) {
                    assert!(ticks.contains(&n.tick), "{} {d:?} note {} at {} has no sound", spec.id, n.id, n.tick);
                }
            }
        }
    }

    #[test]
    fn spacing_density_and_colour_rules_hold() {
        let mut total_mines = [0usize; 4];
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let r = Rules::for_difficulty(d);
                let c = song.chart(d);
                let real: Vec<&Note> = c.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
                for w in real.windows(2) {
                    assert!(w[1].tick - w[0].tick >= r.any_gap, "{} {d:?}: any-hand gap at {}", spec.id, w[1].tick);
                }
                for kind in [NoteKind::Left, NoteKind::Right] {
                    let same: Vec<u64> = real.iter().filter(|n| n.kind == kind).map(|n| n.tick).collect();
                    assert!(same.windows(2).all(|w| w[1] - w[0] >= r.hand_gap), "{} {d:?}: same-hand gap", spec.id);
                }
                let secs: Vec<f64> = real.iter().map(|n| c.tempo.tick_to_seconds(n.tick)).collect();
                let mut lo = 0;
                for hi in 0..secs.len() {
                    while secs[hi] - secs[lo] >= 2.0 {
                        lo += 1;
                    }
                    assert!(hi - lo + 1 <= r.per_2s, "{} {d:?}: density at {:.2}s", spec.id, secs[hi]);
                }
                // Share over plain taps: twins and mixed bursts are hand-neutral by design.
                let taps: Vec<&&Note> = real.iter().filter(|n| n.shape == Shape::Tap).collect();
                let coloured = taps.iter().filter(|n| n.kind != NoteKind::Any).count() as f32 / taps.len() as f32;
                assert!((coloured - r.coloured).abs() < 0.2, "{} {d:?}: coloured share {coloured}", spec.id);
                let mines = c.notes.len() - real.len();
                if r.mine_chance == 0.0 {
                    assert_eq!(mines, 0, "{} {d:?}", spec.id);
                } else {
                    total_mines[d as usize] += mines;
                }
            }
        }
        assert!(total_mines[2] > 0 && total_mines[3] > total_mines[2], "mines: {total_mines:?}");
    }

    #[test]
    fn hits_ring_in_the_songs_key_and_follow_its_melody() {
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            let notes = song.hit_notes(48_000);
            let scale: Vec<u8> = (0..7).map(|d| spec.scale.note(spec.root, d) % 12).collect();
            let mut on_melody = 0;
            for d in Difficulty::ALL {
                for n in song.chart(d).notes {
                    let hit = notes.at(song.tempo.tick_to_frame(n.tick, 48_000)).expect("a pitch for every note");
                    assert!(HitNotes::RANGE.contains(&hit) && scale.contains(&(hit % 12)), "{} {d:?} tick {}: {hit}", spec.id, n.tick);
                    let mut lead = song.events.iter().filter(|e| e.tick == n.tick && e.instr == spec.lead).peekable();
                    if lead.peek().is_some() {
                        assert!(lead.any(|e| e.note % 12 == hit % 12), "{} tick {}: not the lead's note", spec.id, n.tick);
                        on_melody += 1;
                    }
                }
            }
            assert!(on_melody > 50, "{}: {on_melody} targets on the lead", spec.id);
            assert_eq!(notes.at(-48_000), None, "{}: nothing before the song", spec.id);
        }
    }

    #[test]
    fn click_track_matches_calibration_session() {
        let s = pulsefire_core::calibration::TapSession::audio(48_000, 9_600);
        let clicks = click_track(9_600, s.period_frames(), pulsefire_core::calibration::TAP_CLICKS, 4);
        assert!(clicks.iter().map(|c| c.frame).eq(s.stimuli()));
        assert_eq!(clicks.iter().filter(|c| c.var > 0.5).count(), 6);
    }

    #[test]
    fn compiled_frames_are_ordered_and_exact() {
        let song = Song::generate(find("parallax-engine").unwrap());
        let ev = song.compile(48_000);
        assert!(ev.windows(2).all(|w| w[0].frame <= w[1].frame));
        // Bar 40 at 160 BPM: 40 * 4 * 60 / 160 s.
        assert_eq!(song.tempo.tick_to_frame(40 * BAR, 48_000), 40 * 4 * 60 * 48_000 / 160);
    }
}
