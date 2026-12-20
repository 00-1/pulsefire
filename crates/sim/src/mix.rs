//! Objective mix pass: nobody has listened to the songs yet, so CI measures
//! what a mix engineer would check first.
//!
//! * Integrated loudness per song (ITU-R BS.1770-4 K-weighting and gating, at
//!   48 kHz), so songs can be level-matched by perceived loudness rather than
//!   RMS (RMS over-weights sub bass).
//! * Spectral balance in four bands, compared with the catalogue median.
//! * Stereo correlation (mono safety on the Quest speakers).
//! * Feedback audibility: each hit sound against the loudest 100 ms windows
//!   of every drop, per band (a sound pokes through if it beats the music in
//!   at least one band).

use super::{per_song, Mixer, SfxQueue, Song, CATALOGUE, RATE};
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::queue::SfxCmd;
use pulsefire_audio::song::{Section, MUSIC_LUFS};
use pulsefire_audio::synth::{Charge, Gunship, Instr, ObstacleCue, Patch, Sfx};
use pulsefire_core::knobs::{self, Knob};
use pulsefire_core::tempo::PPQ;
use std::f64::consts::PI;
use std::fmt::Write;
use std::sync::Arc;

/// Direct-form I biquad.
#[derive(Clone, Copy)]
pub(crate) struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 2]) -> Self {
        Biquad { b, a, x: [0.0; 2], y: [0.0; 2] }
    }

    /// RBJ cookbook low-pass, Q = 1/sqrt(2).
    pub(crate) fn lowpass(hz: f64) -> Self {
        let w = 2.0 * PI * hz / f64::from(RATE);
        let alpha = w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - c) / a0;
        Biquad::new([b1 / 2.0, b1, b1 / 2.0], [-2.0 * c / a0, (1.0 - alpha) / a0])
    }

    /// RBJ cookbook high-pass, Q = 1/sqrt(2).
    pub(crate) fn highpass(hz: f64) -> Self {
        let w = 2.0 * PI * hz / f64::from(RATE);
        let alpha = w.sin() / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let c = w.cos();
        let a0 = 1.0 + alpha;
        let b1 = (1.0 + c) / a0;
        Biquad::new([b1 / 2.0, -b1, b1 / 2.0], [-2.0 * c / a0, (1.0 - alpha) / a0])
    }

    #[inline]
    pub(crate) fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1] - self.a[0] * self.y[0] - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// BS.1770 K-weighting (pre-filter shelf + RLB high-pass), 48 kHz coefficients.
#[derive(Clone, Copy)]
pub(crate) struct KWeight([Biquad; 2]);

impl KWeight {
    pub(crate) fn new() -> Self {
        KWeight([
            Biquad::new([1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85], [-1.690_659_293_182_41, 0.732_480_774_215_85]),
            Biquad::new([1.0, -2.0, 1.0], [-1.990_047_454_833_98, 0.990_072_250_366_21]),
        ])
    }

    #[inline]
    pub(crate) fn run(&mut self, x: f64) -> f64 {
        let y = self.0[0].run(x);
        self.0[1].run(y)
    }
}

const BANDS: [&str; 4] = ["<150", "150-2k", "2k-6k", ">6k"];

/// Four bands, each a cascade of two Butterworth sections (12 dB/oct per
/// side). Bands overlap a little at the edges; only relative levels matter.
#[derive(Clone, Copy)]
struct Split([[Biquad; 2]; 4]);

impl Split {
    fn new() -> Self {
        Split([
            [Biquad::lowpass(150.0), Biquad::lowpass(150.0)],
            [Biquad::highpass(150.0), Biquad::lowpass(2000.0)],
            [Biquad::highpass(2000.0), Biquad::lowpass(6000.0)],
            [Biquad::highpass(6000.0), Biquad::highpass(6000.0)],
        ])
    }

    #[inline]
    fn run(&mut self, x: f64) -> [f64; 4] {
        std::array::from_fn(|i| {
            let [a, b] = &mut self.0[i];
            b.run(a.run(x))
        })
    }
}

/// Streaming meter over interleaved stereo.
pub(crate) struct Meter {
    k: [KWeight; 2],
    split: Split,
    /// K-weighted energy per 100 ms step (sum over both channels, mean per frame).
    steps: Vec<f64>,
    /// Band energy (of the mid signal) per `BAND_WIN` window.
    band_steps: Vec<[f64; 4]>,
    acc: f64,
    band_acc: [f64; 4],
    n: usize,
    band_n: usize,
    lr: [f64; 3],
}

const STEP: usize = RATE as usize / 10;
/// Band windows are 20 ms: about the length of a hit transient, so a short
/// click is not averaged away against sustained music.
const BAND_WIN: usize = RATE as usize / 50;

impl Meter {
    fn new() -> Self {
        Meter {
            k: [KWeight::new(); 2],
            split: Split::new(),
            steps: Vec::new(),
            band_steps: Vec::new(),
            acc: 0.0,
            band_acc: [0.0; 4],
            n: 0,
            band_n: 0,
            lr: [0.0; 3],
        }
    }

    fn add(&mut self, stereo: &[f32]) {
        for fr in stereo.chunks_exact(2) {
            let (l, r) = (f64::from(fr[0]), f64::from(fr[1]));
            let (kl, kr) = (self.k[0].run(l), self.k[1].run(r));
            self.acc += kl * kl + kr * kr;
            for (a, b) in self.band_acc.iter_mut().zip(self.split.run((l + r) * 0.5)) {
                *a += b * b;
            }
            self.lr[0] += l * l;
            self.lr[1] += r * r;
            self.lr[2] += l * r;
            self.n += 1;
            if self.n == STEP {
                self.steps.push(self.acc / STEP as f64);
                self.acc = 0.0;
                self.n = 0;
            }
            self.band_n += 1;
            if self.band_n == BAND_WIN {
                self.band_steps.push(self.band_acc.map(|e| e / BAND_WIN as f64));
                self.band_acc = [0.0; 4];
                self.band_n = 0;
            }
        }
    }

    /// Gated integrated loudness in LUFS (400 ms blocks, 75% overlap).
    fn integrated(&self) -> f64 {
        let blocks: Vec<f64> = self.steps.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        let lufs = |e: f64| -0.691 + 10.0 * e.log10();
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
        let abs: Vec<f64> = blocks.iter().copied().filter(|&e| lufs(e) > -70.0).collect();
        let rel = lufs(mean(&abs)) - 10.0;
        let gated: Vec<f64> = abs.into_iter().filter(|&e| lufs(e) > rel).collect();
        lufs(mean(&gated))
    }

    /// Band energies in dB relative to the summed band energy.
    fn balance(&self) -> [f64; 4] {
        let mut e = [0.0; 4];
        for s in &self.band_steps {
            for (a, b) in e.iter_mut().zip(s) {
                *a += b;
            }
        }
        let total: f64 = e.iter().sum();
        e.map(|x| 10.0 * (x / total).log10())
    }

    fn correlation(&self) -> f64 {
        self.lr[2] / (self.lr[0] * self.lr[1]).sqrt().max(1e-30)
    }

    /// 90th percentile of the 20 ms band energies, in dB.
    fn band_p90(&self) -> [f64; 4] {
        std::array::from_fn(|b| {
            let mut v: Vec<f64> = self.band_steps.iter().map(|s| s[b]).collect();
            v.sort_by(f64::total_cmp);
            10.0 * v.get(v.len() * 9 / 10).copied().unwrap_or(0.0).max(1e-30).log10()
        })
    }

    /// Band energies of the loudest 20 ms window (by summed band energy), in dB.
    fn band_peak_step(&self) -> [f64; 4] {
        let s = self.band_steps.iter().copied().max_by(|a, b| a.iter().sum::<f64>().total_cmp(&b.iter().sum::<f64>())).unwrap_or([0.0; 4]);
        s.map(|e| 10.0 * e.max(1e-30).log10())
    }
}

/// Feedback sounds at the gains the game uses (quest game.rs / app.rs; HIT
/// VOLUME at its 100% default). Keep in step with those call sites.
const FEEDBACK: [(&str, Sfx, f32); 22] = [
    ("perfect", Sfx::HitPerfect, 0.7),
    ("perfect pip", Sfx::HitPerfect, 0.5),
    ("bullseye", Sfx::Bullseye, 0.7),
    ("great", Sfx::HitGreat, 0.7),
    ("good", Sfx::HitGood, 0.7 * 0.631),
    ("shot", Sfx::Shot, 0.55),
    ("miss", Sfx::Miss, 0.35),
    ("hold tick", Sfx::HoldTick, 0.5),
    ("whoosh", Sfx::Whoosh, 0.6),
    ("boss rise", Sfx::BossRise, 0.6),
    ("gunship swoop", Sfx::Gunship(Gunship::Swoop), 0.6),
    ("gunship gather", Sfx::Gunship(Gunship::Gather), 0.45),
    ("gunship leave", Sfx::Gunship(Gunship::Leave), 0.35),
    ("gunship boom", Sfx::Gunship(Gunship::Boom), 1.0),
    ("boss sink", Sfx::BossSink, 0.9),
    ("slug pop", Sfx::SlugPop, 0.7),
    ("split", Sfx::Split, 0.5),
    ("clang", Sfx::Clang, 0.5),
    ("charge full", Sfx::Charge(Charge::Full), 0.7),
    ("charge spent", Sfx::Charge(Charge::Spent), 0.6),
    ("charge over", Sfx::Charge(Charge::Over), 0.6),
    ("charge refused", Sfx::Charge(Charge::Refused), 0.4),
];

/// Over the §8 limit until the owner has listened (pass F1).
const LOUD_FOR_NOW: [&str; 2] = ["perfect", "slug"];

/// Band levels of the loudest 20 ms and the sample peak (dBFS) of one sound.
fn feedback_bands(mut mixer: Mixer) -> ([f64; 4], f64) {
    // Long enough for the slowest one to swell.
    let mut buf = vec![0.0f32; 2 * STEP * 20];
    mixer.render(&mut buf);
    let mut m = Meter::new();
    m.add(&buf);
    (m.band_peak_step(), peak_db(&buf))
}

fn peak_db(buf: &[f32]) -> f64 {
    20.0 * f64::from(buf.iter().fold(0f32, |a, s| a.max(s.abs()))).max(1e-9).log10()
}

fn is_drum(e: &pulsefire_audio::mixer::FrameEvent) -> bool {
    matches!(e.patch, Patch::Instr(Instr::Kick | Instr::Snare | Instr::Clap | Instr::Hat | Instr::OpenHat))
}

fn is_kick(e: &pulsefire_audio::mixer::FrameEvent) -> bool {
    matches!(e.patch, Patch::Instr(Instr::Kick))
}

/// Sample peak (dBFS) of the thump under `sfx` alone, its knob all the way up.
fn thump_peak_db(sfx: Sfx, gain: f32, knob: Knob) -> f64 {
    let was = knobs::get(knob);
    let [without, with] = [0.0, knob.spec().hi].map(|level| {
        knobs::set(knob, level);
        let queue = Arc::new(SfxQueue::new());
        queue.push(SfxCmd { sfx, pan: 0.0, gain, variant: 7 });
        let mut buf = vec![0.0f32; 2 * STEP * 5];
        Mixer::new(RATE, queue).render(&mut buf);
        buf
    });
    knobs::set(knob, was);
    peak_db(&with.iter().zip(&without).map(|(a, b)| a - b).collect::<Vec<_>>())
}

/// Sample peak (dBFS) of the `keep` events alone over the song's drops, trim
/// applied.
fn drop_peak_db(spec: &pulsefire_audio::SongSpec, song: &Song, keep: fn(&FrameEvent) -> bool) -> f64 {
    let drums: Vec<_> = song.compile(RATE).into_iter().filter(keep).collect();
    let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
    mixer.load(Arc::from(drums), 0);
    mixer.set_delay(song.delay_secs());
    mixer.set_trim(spec.music_trim());
    mixer.set_playing(true);
    let mut buf = [0.0f32; 2 * 480];
    let (mut frame, mut bar, mut peak) = (0usize, 0, f64::NEG_INFINITY);
    for &(section, bars) in spec.sections {
        bar += bars;
        let tick = if bar == song.bars { song.end_tick() } else { u64::from(bar) * 4 * PPQ as u64 };
        let end = song.tempo.tick_to_frame(tick, RATE) as usize;
        while frame < end {
            let n = (end - frame).min(buf.len() / 2);
            mixer.render(&mut buf[..2 * n]);
            if section == Section::Drop {
                peak = peak.max(peak_db(&buf[..2 * n]));
            }
            frame += n;
        }
    }
    peak
}

/// Allowed distance of a trimmed song from `MUSIC_LUFS`.
const LEVEL_TOLERANCE_LU: f64 = 0.5;
/// Least a song's last drop rises over its first.
const LAST_DROP_LU: f64 = 0.7;
/// Least a song's first drop rises over the verses.
const FIRST_DROP_LU: f64 = 2.0;

/// Appends the report; returns one message per song whose trimmed level is
/// off target (the caller fails the run after writing the report).
pub fn append(report: &mut String) -> Vec<String> {
    let mut failures = Vec::new();
    let mut rows = Vec::new();
    // First and last drop of each song: loudness, and energy above 2 kHz.
    let mut lifts = String::new();
    // Music-only band p90 in drops, per song.
    let mut drops = Vec::new();
    for (spec, all, drop, drums, each, verse) in per_song(|spec| {
        let song = Song::generate(spec);
        let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        mixer.load(Arc::from(song.compile(RATE)), 0);
        mixer.set_delay(song.delay_secs());
        mixer.set_trim(spec.music_trim());
        mixer.set_playing(true);
        let mut all = Meter::new();
        let mut drop = Meter::new();
        let mut each: Vec<Meter> = Vec::new();
        let mut verse = Meter::new();
        let mut buf = [0.0f32; 2 * 480];
        let mut frame = 0usize;
        let mut bar = 0;
        for &(section, bars) in spec.sections {
            bar += bars;
            let tick = if bar == song.bars { song.end_tick() } else { u64::from(bar) * 4 * PPQ as u64 };
            let end = song.tempo.tick_to_frame(tick, RATE) as usize;
            if section == Section::Drop {
                each.push(Meter::new());
            }
            while frame < end {
                let n = (end - frame).min(buf.len() / 2);
                mixer.render(&mut buf[..2 * n]);
                all.add(&buf[..2 * n]);
                if section == Section::Verse {
                    verse.add(&buf[..2 * n]);
                }
                if section == Section::Drop {
                    drop.add(&buf[..2 * n]);
                    each.last_mut().expect("this drop's meter").add(&buf[..2 * n]);
                }
                frame += n;
            }
        }
        let drums = [drop_peak_db(&spec, &song, is_drum), drop_peak_db(&spec, &song, is_kick)];
        (spec, all, drop, drums, each, verse)
    }) {
        if let [first, .., last] = &each[..] {
            let bright = |m: &Meter| {
                let b = m.balance();
                10.0 * (10f64.powf(b[2] / 10.0) + 10f64.powf(b[3] / 10.0)).log10()
            };
            let louder = last.integrated() - first.integrated();
            let lands = if spec.tutorial { "-".into() } else { format!("{:+.1}", first.integrated() - verse.integrated()) };
            if !spec.tutorial && first.integrated() - verse.integrated() < FIRST_DROP_LU {
                failures.push(format!("{}: the first drop is only {lands} LU over the verses, not {FIRST_DROP_LU:+.1}", spec.id));
            }
            let _ = writeln!(lifts, "| {} | {lands} | +{} | {louder:+.1} | {:+.1} |", spec.title, spec.key_lift, bright(last) - bright(first));
            if !spec.tutorial && louder < LAST_DROP_LU {
                failures.push(format!("{}: the last drop is only {louder:+.2} LU over the first, not {LAST_DROP_LU:+.1}", spec.id));
            }
        }
        let lufs = all.integrated();
        if (lufs - MUSIC_LUFS).abs() > LEVEL_TOLERANCE_LU {
            failures.push(format!(
                "{}: {lufs:.2} LUFS with trim {:+.1} dB, target {MUSIC_LUFS}: set its MUSIC_TRIM_DB to {:+.1}",
                spec.id,
                spec.music_trim_db(),
                f64::from(spec.music_trim_db()) + MUSIC_LUFS - lufs
            ));
        }
        rows.push((spec.title, lufs, drop.integrated(), all.balance(), all.correlation()));
        drops.push((spec.title, drop.band_p90(), drums));
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let med_lufs = median(rows.iter().map(|r| r.1).collect());
    let med_bal: [f64; 4] = std::array::from_fn(|b| median(rows.iter().map(|r| r.3[b]).collect()));

    report.push_str("\n## How the drops land\n\nThe first over the verses, then the last over the first.\n\n| Song | First over verses, LU | Key, semitones | Loudness, LU | Share above 2 kHz, dB |\n|---|---|---|---|---|\n");
    report.push_str(&lifts);
    report.push_str("\n## Mix balance (music only, full music volume, per-song trim applied)\n\n");
    let _ = writeln!(report, "Integrated loudness per ITU-R BS.1770-4 (K-weighted, gated); target {MUSIC_LUFS} LUFS ± {LEVEL_TOLERANCE_LU} (CI fails outside). Bands: share of the mono signal's energy, dB. Flags: `level` off target; `band` a band more than 6 dB from the median balance; `mono` L/R correlation below 0.3.\n");
    let _ = writeln!(report, "| Song | Trim dB | LUFS | Drop LUFS | vs median LU | {} | Corr | Flags |", BANDS.map(|b| format!("{b} Hz")).join(" | "));
    report.push_str("|---|---|---|---|---|---|---|---|---|---|---|\n");
    for (title, lufs, drop, bal, corr) in &rows {
        let trim = CATALOGUE.iter().find(|s| s.title == *title).map_or(0.0, |s| s.music_trim_db());
        let mut flags = Vec::new();
        if (lufs - MUSIC_LUFS).abs() > LEVEL_TOLERANCE_LU {
            flags.push("level");
        }
        if bal.iter().zip(med_bal).any(|(a, m)| (a - m).abs() > 6.0) {
            flags.push("band");
        }
        if *corr < 0.3 {
            flags.push("mono");
        }
        let _ = writeln!(
            report,
            "| {title} | {trim:+.1} | {lufs:.1} | {drop:.1} | {:+.1} | {} | {corr:.2} | {} |",
            lufs - med_lufs,
            bal.map(|b| format!("{b:.1}")).join(" | "),
            flags.join(" ")
        );
    }

    report.push_str("\n## Feedback audibility over drops\n\nPer band: loudest 20 ms of the sound alone, minus the drop's 90th-percentile 20 ms band level (music and SFX at the same volume setting, trims applied). Hits land on beats, where the drums peak, hence the 90th percentile. `best` is the band where the sound stands out most. This is a coarse proxy: four wide bands, and a tonal hit stays audible well below a broadband masker's band level, so treat values far below 0 dB as at risk, not as proof of masking. The last column compares the sound's sample peak with the drums-only bus peak over the drops of the song with the quietest drums.\n\n");
    let _ = writeln!(report, "| Sound | gain | {} | worst song (best band) | peak vs drums dB (§8: ≤ −6) |", BANDS.map(|b| format!("{b} Hz dB")).join(" | "));
    report.push_str("|---|---|---|---|---|---|---|---|\n");
    // The same whoosh, overhead and at a beam's post: the variant tells them apart.
    let beam = [("whoosh overhead", Sfx::Whoosh, 0.6, Sfx::whoosh_variant(true, 7)), ("beam post", Sfx::Whoosh, 0.6, Sfx::post_variant(7))];
    let feedback = FEEDBACK.into_iter().map(|(name, sfx, gain)| (name, sfx, gain, 7)).chain(beam);
    let feedback = feedback.map(|(name, sfx, gain, variant)| {
        let queue = Arc::new(SfxQueue::new());
        queue.push(SfxCmd { sfx, pan: 0.0, gain, variant });
        (name, gain, Mixer::new(RATE, queue))
    });
    // Measure the actual scheduled stereo signal. The band meter folds it
    // to mono, while the peak check still sees the louder ear.
    let warnings = [("lean left", ObstacleCue::Left), ("lean right", ObstacleCue::Right), ("duck", ObstacleCue::Duck), ("slug", ObstacleCue::Slug)];
    // `var` tells a beam closing in from a wall (quest `obstacle_audio.rs`).
    let rush = |beam, vel| FrameEvent { patch: Patch::Sfx(Sfx::Rush), vel, var: Sfx::rush_var(beam, 0.0), ..FrameEvent::gunship(0, 0.0) };
    let warnings = warnings.map(|(name, cue)| (name, FrameEvent::obstacle(0, cue)));
    let warnings = warnings.into_iter().chain([("wall rush", rush(false, 0.7)), ("beam rush", rush(true, 0.8))]).map(|(name, event)| {
        let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        mixer.load(Arc::from([event]), 0);
        mixer.set_playing(true);
        (name, event.vel, mixer)
    });
    for (name, gain, mixer) in feedback.chain(warnings) {
        let (fb, peak) = feedback_bands(mixer);
        // GAME_DESIGN §8: the SFX bus peaks at least 6 dB below the drum bus.
        let (quiet_drums, drum_peak) = drops.iter().map(|d| (d.0, d.2[0])).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let under = peak - drum_peak;
        // Margin per band against the loudest song's drop in that band.
        let per_song: Vec<(&str, [f64; 4])> = drops.iter().map(|(t, d, _)| (*t, std::array::from_fn(|b| fb[b] - d[b]))).collect();
        let worst_band: [f64; 4] = std::array::from_fn(|b| per_song.iter().map(|s| s.1[b]).fold(f64::INFINITY, f64::min));
        let (worst_song, worst_best) = per_song
            .iter()
            .map(|(t, m)| (*t, m.iter().copied().fold(f64::NEG_INFINITY, f64::max)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        if under > -6.0 && !LOUD_FOR_NOW.contains(&name) {
            failures.push(format!("the {name} cue peaks {under:+.1} dB from the drums of {quiet_drums}, not -6"));
        }
        let _ = writeln!(
            report,
            "| {name} | {gain:.2} | {} | {worst_song} {worst_best:+.1} | {under:+.1} vs {quiet_drums}{} |",
            worst_band.map(|m| format!("{m:+.1}")).join(" | "),
            if under > -6.0 { " (over)" } else { "" }
        );
    }

    let (soft, kick) = drops.iter().map(|d| (d.0, d.2[1])).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let _ = writeln!(report, "\nThe low thump under a hit and a shot, knob all the way up, against the quietest kick ({soft}); CI fails above -6 dB:\n");
    for (name, sfx, gain, knob) in [("perfect", Sfx::HitPerfect, 1.0, Knob::HitThump), ("shot", Sfx::Shot, 1.0, Knob::ShotThump)] {
        let under = thump_peak_db(sfx, gain, knob) - kick;
        let _ = writeln!(report, "* {name}: {under:+.1} dB");
        if under > -6.0 {
            failures.push(format!("the {name}'s thump peaks {under:+.1} dB from the kick of {soft}, not -6"));
        }
    }
    failures
}

/// How much louder the full set of layers may make a song's first drop.
const LAYERS_MAX_LU: f64 = 2.5;
/// How much Overdrive may add to that.
const OVERDRIVE_MAX_LU: f64 = 1.5;
/// Each layer on its own against the plain song: quieter cannot be told from
/// the mix, louder covers it. A proxy: nobody has listened yet.
const LAYER_RANGE_LU: std::ops::RangeInclusive<f64> = -19.0..=-6.0;

/// How far the layers may raise the music where hits and obstacle warnings
/// stand out, 150 Hz to 2 kHz and 2 to 6 kHz: they take this much off the
/// margins in the audibility table, which is measured on the plain song. The
/// first band is where nearly every one of them stands out most.
const LAYERS_MAX_MASK_DB: [f64; 2] = [1.5, 3.0];

/// What the multiplier's layers (`pulsefire_audio::heat`) add over the first
/// 8 bars of the first drop. Returns a message per song outside the limits.
pub fn append_layers(report: &mut String) -> Vec<String> {
    let _ = writeln!(
        report,
        "\n## Layers of the multiplier\n\nFirst 8 bars of the first drop, against the plain song, LU. Overdrive's layer comes on top, at most {OVERDRIVE_MAX_LU:+.1} more than x8. Each layer alone (limits {} to {}), then the whole mix at x8 (at most {LAYERS_MAX_LU:+.1}). `Mask` is how much less a hit or warning stands out at x8 than in the table above, per band, dB (at most {LAYERS_MAX_MASK_DB:?}).\n",
        LAYER_RANGE_LU.start(),
        LAYER_RANGE_LU.end()
    );
    report.push_str("| Song | x2 layer | x4 layer | x8 layer | Mix at x8 | Mask 150-2k | Mask 2k-6k | Peak at x8, dBFS | Overdrive layer | Mix in Overdrive |\n|---|---|---|---|---|---|---|---|---|---|\n");
    let mut failures = Vec::new();
    for (spec, alone, mix, mask, peak, [over, over_mix]) in per_song(|spec| {
        let song = Song::generate(spec);
        let events: Arc<[_]> = Arc::from(pulsefire_audio::heat::schedule(&song, RATE));
        let bar = song.bar_sections.iter().position(|s| *s == Section::Drop).unwrap_or(0) as u64;
        let at = |b: u64| song.tempo.tick_to_frame(b * 4 * PPQ as u64, RATE);
        let measure = |pcm: &[f32]| {
            let mut m = Meter::new();
            m.add(pcm);
            (m.integrated(), m.band_p90())
        };
        let render = |heat: u8| {
            let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
            mixer.load(events.clone(), at(bar));
            mixer.set_delay(song.delay_secs());
            mixer.set_trim(spec.music_trim());
            mixer.controls().set_heat(heat);
            mixer.set_playing(true);
            let mut pcm = vec![0.0f32; 2 * (at(bar + 8) - at(bar)) as usize];
            pcm.chunks_mut(2 * 480).for_each(|b| mixer.render(b));
            pcm
        };
        let mut last = render(0);
        let (plain, plain_bands) = measure(&last);
        let alone = [1, 2, 3].map(|heat| {
            let next = render(heat);
            // What this layer changed (with the little the limiter took).
            last.iter_mut().zip(&next).for_each(|(a, b)| *a = b - *a);
            let d = measure(&last).0 - plain;
            last = next;
            d
        });
        let (full, bands) = measure(&last);
        let mut over = render(pulsefire_audio::heat::OVERDRIVE);
        let x8_peak = peak_db(&last);
        let over_mix = measure(&over).0 - plain;
        over.iter_mut().zip(&last).for_each(|(a, b)| *a -= b);
        let over = [measure(&over).0 - plain, over_mix];
        (spec, alone, full - plain, [1, 2].map(|b| bands[b] - plain_bands[b]), x8_peak, over)
    }) {
        let _ = writeln!(report, "| {} | {:+.1} | {:+.1} | {:+.1} | {mix:+.2} | {:+.1} | {:+.1} | {peak:.1} | {over:+.1} | {over_mix:+.2} |", spec.title, alone[0], alone[1], alone[2], mask[0], mask[1]);
        if over_mix > mix + OVERDRIVE_MAX_LU || !LAYER_RANGE_LU.contains(&over) {
            failures.push(format!("{}: Overdrive's layer at {over:+.1} LU, the mix at {over_mix:+.2}", spec.id));
        }
        if mix > LAYERS_MAX_LU || mask.iter().zip(LAYERS_MAX_MASK_DB).any(|(&m, max)| m > max) || alone.iter().any(|a| !LAYER_RANGE_LU.contains(a)) {
            failures.push(format!("{}: layers at {alone:.1?} LU, together {mix:+.2}, masking {mask:.1?} dB", spec.id));
        }
    }
    failures
}

/// Cost of the mixer over 20 s of a song's last drop, in 4 ms blocks, plain and
/// with every layer: (mean, 99th percentile) share of the block's time, %.
pub fn layers_cost(spec: pulsefire_audio::SongSpec) -> [[f64; 2]; 2] {
    let song = Song::generate(spec);
    let events: Arc<[_]> = Arc::from(pulsefire_audio::heat::schedule(&song, RATE));
    let end = song.bar_sections.iter().rposition(|s| *s == Section::Drop).unwrap_or(0) as u64 + 1;
    let from = song.tempo.tick_to_frame(end * 4 * PPQ as u64, RATE) - 20 * i64::from(RATE);
    [0, pulsefire_audio::heat::LAYERS as u8].map(|heat| {
        let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
        mixer.load(events.clone(), from);
        mixer.set_delay(song.delay_secs());
        mixer.controls().set_heat(heat);
        mixer.set_playing(true);
        let mut buf = [0.0f32; 2 * 192];
        let mut times: Vec<f64> = (0..5_000)
            .map(|_| {
                let t = std::time::Instant::now();
                mixer.render(&mut buf);
                t.elapsed().as_secs_f64() / 0.004 * 100.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        [times.iter().sum::<f64>() / times.len() as f64, times[times.len() * 99 / 100]]
    })
}

/// A song's first drop as a player hears it build: four bars each at x2, x4,
/// x8 and Overdrive, then the combo is lost for the last four. Interleaved stereo.
pub fn layers_demo(spec: pulsefire_audio::SongSpec) -> Vec<f32> {
    let song = Song::generate(spec);
    let bar = song.bar_sections.iter().position(|s| *s == Section::Drop).unwrap_or(0) as u64;
    let at = |b: u64| song.tempo.tick_to_frame(b * 4 * PPQ as u64, RATE);
    let mut mixer = Mixer::new(RATE, Arc::new(SfxQueue::new()));
    mixer.load(Arc::from(pulsefire_audio::heat::schedule(&song, RATE)), at(bar));
    mixer.set_delay(song.delay_secs());
    mixer.set_trim(spec.music_trim());
    mixer.set_playing(true);
    let mut out = Vec::new();
    for (part, heat) in (0u64..).zip([1, 2, 3, 4, 0]) {
        mixer.controls().set_heat(heat);
        let (from, to) = (at(bar + 4 * part), at(bar + 4 * part + 4));
        let mut pcm = vec![0.0f32; 2 * (to - from) as usize];
        pcm.chunks_mut(2 * 480).for_each(|b| mixer.render(b));
        out.extend(pcm);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, amp: f64, secs: f64) -> Vec<f32> {
        let n = (f64::from(RATE) * secs) as usize;
        (0..n).flat_map(|i| {
            let s = (amp * (2.0 * PI * hz * i as f64 / f64::from(RATE)).sin()) as f32;
            [s, s]
        })
        .collect()
    }

    #[test]
    fn full_scale_1k_sine_reads_about_minus_3_lufs_per_channel_pair() {
        // BS.1770: a 0 dBFS 997 Hz sine in one channel reads -3.01 LUFS;
        // in both channels the energy doubles, so about 0 LUFS.
        let mut m = Meter::new();
        m.add(&sine(997.0, 1.0, 5.0));
        assert!((m.integrated() - 0.0).abs() < 0.1, "{}", m.integrated());
        let mut q = Meter::new();
        q.add(&sine(997.0, 0.1, 5.0));
        assert!((q.integrated() + 20.0).abs() < 0.1, "{}", q.integrated());
        assert!((m.correlation() - 1.0).abs() < 1e-9);
    }

    #[test]
    fn bands_split_by_frequency() {
        for (hz, band) in [(60.0, 0), (700.0, 1), (3500.0, 2), (12000.0, 3)] {
            let mut m = Meter::new();
            m.add(&sine(hz, 0.5, 2.0));
            let bal = m.balance();
            let top = (0..4).max_by(|&a, &b| bal[a].total_cmp(&bal[b])).unwrap();
            assert_eq!(top, band, "{hz} Hz -> {bal:?}");
        }
    }

    #[test]
    fn gating_ignores_silence() {
        let mut m = Meter::new();
        // Edge blocks straddling the cut are gated in, as BS.1770 specifies.
        let mut x = sine(997.0, 0.1, 10.0);
        x.extend(std::iter::repeat(0.0).take(2 * RATE as usize * 10));
        m.add(&x);
        assert!((m.integrated() + 20.0).abs() < 0.15, "{}", m.integrated());
    }
}
