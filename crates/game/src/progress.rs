//! Stars, unlocks and folding a finished run into the profile
//! (GAME_DESIGN §7 "Progression and unlocks").

use crate::aim::AimPlot;
use pulsefire_core::modifier::Modifier;
use pulsefire_core::rating::rate;
use crate::profile::{Key, Profile, Record, ARENAS, ARENA_MISSIONS, ARENA_PURE, BLASTERS, SHELLS, SHELL_ENDLESS, SHELL_ENDLESS_DROPS, SHELL_MISSIONS, TRACER_COLOURS, TRACER_MEDAL, TRACER_MEDAL_COUNT, TRACER_STREAKS, TRACER_TOUR};
use pulsefire_core::chart::{Chart, Difficulty, NoteKind, Shape};
use pulsefire_core::score::{Grade, ScoreState};

/// What the front end needs to know about a song. The host builds this list
/// from the audio catalogue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub bpm: f32,
    /// Fastest tempo: above `bpm` when the song speeds up.
    pub top_bpm: f32,
    pub secs: u32,
    pub unlock_stars: u32,
    pub tutorial: bool,
    /// Arena accent colour for the song card.
    pub accent: [f32; 3],
}

/// Early/late histogram on the results screen: `HIST_BINS` bins of
/// `HIST_BIN_MS`, centred on zero; the end bins also hold everything beyond.
pub const HIST_BINS: usize = 21;
pub const HIST_BIN_MS: f64 = 10.0;

/// Bin of a hit error in ms (negative = early).
pub fn hist_bin(ms: f64) -> usize {
    let half = (HIST_BINS / 2) as f64;
    ((ms / HIST_BIN_MS).round().clamp(-half, half) + half) as usize
}

/// Shootable notes and density of one chart, for the song cards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartStats {
    /// Shots the chart asks for: taps and hold heads 1, twins 2, bursts,
    /// armoured ones and splitters 1 + pips. Mines are not counted.
    pub notes: u32,
    /// Judged hits of a flawless run: like `notes`, but a twin once.
    pub hits: u32,
    pub mines: u32,
    /// Shootable notes per second between the first and last note.
    pub nps: f32,
    /// How hard it is, 1 to 10 or a little over (`rating::Rating::level`).
    pub level: u8,
}

impl ChartStats {
    pub fn of(chart: &Chart) -> ChartStats {
        let (mut notes, mut hits, mut mines, mut first, mut last) = (0u32, 0u32, 0u32, u64::MAX, 0u64);
        for n in &chart.notes {
            if n.kind == NoteKind::Mine {
                mines += 1;
            } else {
                let (shots, end) = match n.shape {
                    Shape::Twin { .. } => (2, n.tick),
                    Shape::Hold { .. } => (1, n.tick),
                    _ => (1 + u32::from(n.pips().0), n.end_tick()),
                };
                notes += shots;
                hits += if matches!(n.shape, Shape::Twin { .. }) { 1 } else { shots };
                first = first.min(n.tick);
                last = last.max(end);
            }
        }
        if notes == 0 {
            return ChartStats { notes, hits, mines, nps: 0.0, level: 0 };
        }
        let span = chart.tempo.tick_to_seconds(last) - chart.tempo.tick_to_seconds(first);
        // At least one second so a handful of notes does not read as a wall.
        let nps = f64::from(notes) / span.max(1.0);
        ChartStats { notes, hits, mines, nps: nps as f32, level: rate(chart).level() }
    }
}

/// A finished (or failed) run, as handed to the front end by the host.
#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    pub song: usize,
    pub difficulty: Difficulty,
    pub chart_hash: u64,
    pub no_fail: bool,
    /// Played with aim assist (flagged like No-Fail).
    pub assist: bool,
    pub score: u64,
    pub acc_bp: u32,
    pub grade: Grade,
    pub full_combo: bool,
    pub perfect_run: bool,
    pub max_combo: u32,
    /// perfect, great, good, miss, mine hits, strays.
    pub counts: [u32; 6],
    /// Walls and beams passed, and how many there were.
    pub obstacles: (u32, u32),
    /// Mean and standard deviation of hit error, ms (positive = late).
    pub timing_ms: Option<(f64, f64)>,
    /// Hits per [`hist_bin`] (early on the left), from judged hits.
    pub hist: [u16; HIST_BINS],
    /// Tempo in percent; below 100 is practice (no records).
    pub speed_pct: u32,
    pub modifier: Modifier,
    /// Accuracy per section of the song (`practice::sections`), in order;
    /// empty for runs that are not a whole song.
    pub sections: Vec<SectionAcc>,
    /// Where the shots landed against their targets.
    pub aim: AimPlot,
    /// The song's boss: `Some(true)` if it burst, `Some(false)` if it got
    /// away, None if the run never decided it.
    pub boss: Option<bool>,
    /// Notes shot through the middle, and notes hit.
    pub bullseyes: (u32, u32),
    /// Overdrive charges spent.
    pub overdrives: u32,
}

/// Accuracy in one section of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SectionAcc {
    pub acc_bp: u32,
    /// Judged parts; 0 = not reached, or nothing to hit.
    pub judged: u32,
}

/// Sections above this accuracy are not worth a practice button.
const WEAK_BELOW_BP: u32 = 9_500;
/// Fewer judged parts say nothing about a section.
const WEAK_MIN_JUDGED: u32 = 4;

impl RunResult {
    /// The section with the lowest accuracy, if one needs practice.
    pub fn weakest_section(&self) -> Option<usize> {
        let weak = self.sections.iter().enumerate().filter(|(_, s)| s.judged >= WEAK_MIN_JUDGED && s.acc_bp < WEAK_BELOW_BP);
        weak.min_by_key(|(_, s)| s.acc_bp).map(|(i, _)| i)
    }

    pub fn from_score(song: usize, difficulty: Difficulty, chart_hash: u64, s: &ScoreState, rate: u32) -> RunResult {
        RunResult {
            song,
            difficulty,
            chart_hash,
            no_fail: s.no_fail,
            assist: false,
            score: s.score,
            acc_bp: s.accuracy_bp(),
            grade: s.grade(),
            full_combo: s.full_combo(),
            perfect_run: s.perfect_run(),
            max_combo: s.max_combo,
            counts: [s.perfect, s.great, s.good, s.miss, s.mine_hit, s.stray],
            obstacles: (s.obstacles_passed, s.obstacles_passed + s.obstacles_hit),
            timing_ms: s.timing_stats_ms(rate),
            hist: histogram(s.hit_errors(), rate),
            speed_pct: 100,
            modifier: Modifier::None,
            sections: Vec::new(),
            aim: AimPlot::default(),
            boss: None,
            bullseyes: (s.bullseyes, s.notes_hit),
            overdrives: s.overdrives,
        }
    }
    pub fn cleared(&self) -> bool {
        self.grade != Grade::F
    }
    /// No-Fail or aim assist: at most one star, no FC, never opens Expert
    /// or replaces a plain record.
    pub fn flagged(&self) -> bool {
        self.no_fail || self.assist
    }
    /// Medal bits this run earns: a full-tempo clear with a modifier and
    /// without No-Fail or assist.
    pub fn medal_bits(&self) -> u8 {
        if self.cleared() && !self.flagged() && self.speed_pct == 100 { self.modifier.medal_bit() } else { 0 }
    }
    /// Suggested input-offset change in ms, when the mean error is large
    /// enough to be worth correcting (|mean| > 12 ms over >= 16 hits).
    pub fn offset_hint(&self) -> Option<i32> {
        let hits = self.counts[0] + self.counts[1] + self.counts[2];
        let (mean, _) = self.timing_ms?;
        (hits >= 16 && mean.abs() > 12.0).then(|| mean.round() as i32)
    }
}

/// Bin judged hit errors (frames at `rate`) into the results histogram.
pub fn histogram(errors: &[i32], rate: u32) -> [u16; HIST_BINS] {
    let mut h = [0u16; HIST_BINS];
    let k = 1000.0 / f64::from(rate.max(1));
    for &e in errors {
        let b = &mut h[hist_bin(f64::from(e) * k)];
        *b = b.saturating_add(1);
    }
    h
}

/// 1 for a clear, 2 for A, 3 for S or S+. No-Fail earns at most 1.
pub fn stars_for(grade: Grade, no_fail: bool) -> u8 {
    let s = match grade {
        Grade::F => 0,
        Grade::D | Grade::C | Grade::B => 1,
        Grade::A => 2,
        Grade::S | Grade::SPlus => 3,
    };
    if no_fail {
        s.min(1)
    } else {
        s
    }
}

pub fn song_unlocked(p: &Profile, s: &SongInfo) -> bool {
    p.total_stars() >= s.unlock_stars
}

/// Expert opens once the song has a Hard clear (C or better, not No-Fail
/// or assisted).
pub fn difficulty_unlocked(p: &Profile, s: &SongInfo, d: Difficulty) -> bool {
    if d != Difficulty::Expert {
        return true;
    }
    p.record(s.id, Difficulty::Hard).is_some_and(|r| r.grade >= Grade::C && !r.flagged())
}

pub fn tracer_unlocked(p: &Profile, i: usize) -> bool {
    if i == TRACER_MEDAL {
        return p.total_medals() >= TRACER_MEDAL_COUNT;
    }
    if i == TRACER_TOUR {
        return p.tour_cleared();
    }
    if let Some(&(_, days)) = TRACER_STREAKS.iter().find(|s| s.0 == i) {
        return p.daily.as_ref().is_some_and(|d| d.best >= days);
    }
    TRACER_COLOURS.get(i).is_some_and(|t| p.total_stars() >= t.2)
}

pub fn shell_unlocked(p: &Profile, i: usize) -> bool {
    if i == SHELL_ENDLESS {
        return p.endless_drops() >= SHELL_ENDLESS_DROPS;
    }
    if let Some((_, n)) = SHELL_MISSIONS.iter().find(|s| s.0 == i) {
        return p.total_missions() >= *n;
    }
    SHELLS.get(i).is_some_and(|s| p.total_stars() >= s.1)
}

/// Shell style index for drawing: the SHELL setting, or GEM while locked.
pub fn shell_for(p: &Profile) -> usize {
    let i = p.settings.get(Key::Shell) as usize;
    if shell_unlocked(p, i) {
        i
    } else {
        0
    }
}

pub fn blaster_unlocked(p: &Profile, i: usize) -> bool {
    BLASTERS.get(i).is_some_and(|b| p.total_stars() >= b.1)
}

/// Gun model to draw: the BLASTER setting, or PULSE while locked.
pub fn blaster_for(p: &Profile) -> usize {
    let i = p.settings.get(Key::Blaster) as usize;
    if blaster_unlocked(p, i) { i } else { 0 }
}

/// A full combo on any difficulty of `song_id` (the practice track counts
/// as its song).
pub fn song_fc(p: &Profile, song_id: &str) -> bool {
    let id = song_id.trim_end_matches("-practice");
    p.records.iter().any(|(s, r)| s == id && r.full_combo)
}

/// Arena choice `i` (index into ARENAS) can be selected: the star
/// milestones, the mission ones, and PURE once any song has a full combo.
pub fn arena_unlocked(p: &Profile, i: usize) -> bool {
    if let Some((_, n)) = ARENA_MISSIONS.iter().find(|a| a.0 == i) {
        return p.total_missions() >= *n;
    }
    match i {
        ARENA_PURE => p.records.iter().any(|(_, r)| r.full_combo),
        _ => ARENAS.get(i).is_some_and(|a| p.total_stars() >= a.1),
    }
}

/// (arena base, accent) for a run or menu on `song_id` from the ARENA
/// setting. Locked choices, and PURE on a song without a full combo, show
/// the song's own palette.
pub fn arena_for(p: &Profile, song_id: &str) -> ([f32; 3], [f32; 3]) {
    let i = p.settings.get(Key::Arena) as usize;
    let ok = arena_unlocked(p, i) && (i != ARENA_PURE || song_fc(p, song_id));
    crate::catalogue::arena_palette(if ok { i } else { 0 }, song_id)
}

/// What changed when a result was recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// Took the chart's crown from another player (`menu::players`).
    pub crown: bool,
    pub new_best: bool,
    /// Score against the best one before this run; None on a first run
    /// or when nothing was scored before.
    pub score_diff: Option<i128>,
    pub stars_gained: u32,
    /// Indices of songs that became playable.
    pub songs_unlocked: Vec<usize>,
    pub expert_unlocked: bool,
    /// Indices into TRACER_COLOURS.
    pub tracers_unlocked: Vec<usize>,
    /// Indices into SHELLS reached by star or mission milestones.
    pub shells_unlocked: Vec<usize>,
    /// Indices into BLASTERS reached by star milestones.
    pub blasters_unlocked: Vec<usize>,
    /// Indices into ARENAS reached by star or mission milestones.
    pub arenas_unlocked: Vec<usize>,
    /// First full combo on this song: its PURE palette is open.
    pub pure_unlocked: bool,
    /// First clear of this chart with this modifier.
    pub medal: Option<Modifier>,
    /// Missions met for the first time (`missions::goals` order).
    pub missions: u8,
    /// The run completed the day's DAILY: the streak, this day included.
    pub daily: Option<u32>,
}

/// Folds a run into the profile and reports new stars and unlocks.
pub fn record_result(p: &mut Profile, songs: &[SongInfo], r: &RunResult) -> Progress {
    let song = &songs[r.song];
    let before_stars = p.total_stars();
    let before_songs: Vec<bool> = songs.iter().map(|s| song_unlocked(p, s)).collect();
    let before_expert = difficulty_unlocked(p, song, Difficulty::Expert);
    let before_fc = song_fc(p, song.id);
    let before_medal_tracer = tracer_unlocked(p, TRACER_MEDAL);
    let stars = stars_for(r.grade, r.flagged());
    let fresh = Record {
        difficulty: r.difficulty,
        chart_hash: r.chart_hash,
        score: r.score,
        acc_bp: r.acc_bp,
        grade: r.grade,
        // An FC only counts without No-Fail or assist (as for later attempts).
        full_combo: r.full_combo && !r.flagged(),
        no_fail: r.no_fail,
        plays: 1,
        stars,
        assist: r.assist,
    };
    let mut new_best = false;
    let score_diff = p.record(song.id, r.difficulty).filter(|o| o.score > 0).map(|o| i128::from(r.score) - i128::from(o.score));
    match p.record_mut(song.id, r.difficulty) {
        None => {
            new_best = r.score > 0 || r.cleared();
            p.insert(song.id, fresh);
        }
        Some(old) => {
            old.plays = old.plays.saturating_add(1);
            // Stars and FC are monotonic: the best of every attempt counts.
            old.stars = old.stars.max(stars);
            old.full_combo |= r.full_combo && !r.flagged();
            // Within either class, finishing beats failing even on fewer points.
            // Across classes a flagged run cannot displace a plain record, and
            // a plain failure can only improve on another failure.
            let same_class = r.flagged() == old.flagged();
            let old_cleared = old.grade != Grade::F;
            let better = if same_class {
                (r.cleared(), r.score) > (old_cleared, old.score)
            } else {
                !r.flagged() && (r.cleared() || (!old_cleared && r.score > old.score))
            };
            // Between two clears, best grade and accuracy are kept
            // separately from best score (GAME_DESIGN §7), whichever run
            // scored more: a higher score at a lower grade (x8 streak of
            // Goods) must not lower the grade or re-lock Expert, and a
            // better grade at a lower score must still raise it. The same
            // holds between two flagged (NF or assisted) clears.
            let keep = r.cleared() && old_cleared && same_class;
            if better {
                new_best = true;
                old.chart_hash = r.chart_hash;
                old.score = r.score;
                old.no_fail = r.no_fail;
                old.assist = r.assist;
            }
            if keep {
                old.acc_bp = old.acc_bp.max(r.acc_bp);
                old.grade = old.grade.max(r.grade);
            } else if better {
                old.acc_bp = r.acc_bp;
                old.grade = r.grade;
            }
        }
    }
    let medal = (p.add_medals(song.id, r.difficulty, r.medal_bits()) != 0).then_some(r.modifier);
    let after = p.total_stars();
    let songs_unlocked: Vec<usize> =
        songs.iter().enumerate().filter(|(i, s)| !before_songs[*i] && song_unlocked(p, s)).map(|(i, _)| i).collect();
    for &i in &songs_unlocked {
        if !p.seen_unlocks.iter().any(|x| x == songs[i].id) {
            p.seen_unlocks.push(songs[i].id.to_string());
        }
    }
    Progress {
        daily: None,
        crown: false,
        new_best,
        score_diff,
        stars_gained: after - before_stars,
        songs_unlocked,
        expert_unlocked: !before_expert && difficulty_unlocked(p, song, Difficulty::Expert),
        tracers_unlocked: (0..TRACER_COLOURS.len())
            .filter(|&i| match i {
                TRACER_MEDAL => !before_medal_tracer && tracer_unlocked(p, i),
                _ => TRACER_COLOURS[i].2 > before_stars && TRACER_COLOURS[i].2 <= after,
            })
            .collect(),
        shells_unlocked: (0..SHELLS.len()).filter(|&i| SHELLS[i].1 > before_stars && SHELLS[i].1 <= after).collect(),
        blasters_unlocked: (0..BLASTERS.len()).filter(|&i| BLASTERS[i].1 > before_stars && BLASTERS[i].1 <= after).collect(),
        arenas_unlocked: (0..ARENAS.len())
            .filter(|&i| i != ARENA_PURE && ARENAS[i].1 > before_stars && ARENAS[i].1 <= after)
            .collect(),
        pure_unlocked: !before_fc && song_fc(p, song.id),
        medal,
        missions: 0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn songs() -> Vec<SongInfo> {
        let s = |id, title, bpm, unlock_stars, tutorial| SongInfo {
            id,
            title,
            bpm,
            top_bpm: bpm,
            secs: 150,
            unlock_stars,
            tutorial,
            accent: [0.3, 0.9, 1.0],
        };
        vec![
            s("first-light", "First Light", 90.0, 0, true),
            s("glasswork", "Glasswork", 100.0, 0, false),
            s("ember-relay", "Ember Relay", 112.0, 0, false),
            s("lantern-drift", "Lantern Drift", 96.0, 4, false),
            s("copper-circuit", "Copper Circuit", 132.0, 8, false),
        ]
    }

    pub fn run(song: usize, d: Difficulty, grade: Grade, score: u64, no_fail: bool) -> RunResult {
        RunResult {
            song,
            difficulty: d,
            chart_hash: 1,
            no_fail,
            assist: false,
            score,
            acc_bp: 9_000,
            grade,
            full_combo: false,
            perfect_run: false,
            max_combo: 10,
            counts: [10, 5, 2, 1, 0, 0],
            obstacles: (0, 0),
            timing_ms: Some((15.4, 20.0)),
            hist: [0; HIST_BINS],
            speed_pct: 100,
            modifier: Modifier::None,
            sections: Vec::new(),
            aim: AimPlot::default(),
            boss: None,
            bullseyes: (0, 0),
            overdrives: 0,
        }
    }

    #[test]
    fn legacy_bests_compare_exactly_across_the_signed_boundary() {
        let songs = songs();
        let d = Difficulty::Hard;
        let mut seed = 17u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            seed
        };
        for (old, score) in [(1 << 63, 1), (u64::MAX, 0), (1, u64::MAX), (0, 0)]
            .into_iter()
            .chain((0..128).map(|_| (next(), next())))
        {
            // v1 before the assist field. A damaged counter must not wrap.
            let text = format!("pulsefire-profile 1\nbest glasswork hard 7 {old} 9612 S 1 0 4294967295 3\n");
            let mut p = Profile::parse(&text).unwrap();
            let result = record_result(&mut p, &songs, &run(1, d, Grade::S, score, false));
            assert_eq!(result.score_diff, (old > 0).then_some(i128::from(score) - i128::from(old)));
            assert_eq!(result.new_best, score > old);
            let saved = Profile::parse(&p.to_text()).unwrap();
            let best = saved.record("glasswork", d).unwrap();
            assert_eq!((best.score, best.plays), (score.max(old), u32::MAX));
            assert_eq!(best.chart_hash, if score > old { 1 } else { 7 });
        }
    }

    #[test]
    fn exact_accuracy_reaches_results_records_stars_and_expert() {
        use pulsefire_core::geom::Vec3;
        use pulsefire_core::judge::{Judgement, Outcome, Part};
        let songs = songs();
        for (perfect, great, bp, grade, stars) in [
            (0, 3, 7_000, Grade::C, 1),
            (17, 31, 8_063, Grade::B, 1), // 8062.5 bp rounds up.
            (6, 3, 9_000, Grade::A, 2),
            (10, 2, 9_500, Grade::S, 3),
        ] {
            let mut p = Profile::default();
            let mut score = ScoreState::new(Difficulty::Hard, false);
            for i in 0..perfect + great {
                let judgement = if i < perfect { Judgement::Perfect } else { Judgement::Great };
                score.apply(&Outcome { note_id: Some(i), judgement, error: 0, hand: None, frame: 0, target_frame: 0, pos: Vec3::ZERO, part: Part::Note, bullseye: false });
            }
            let r = RunResult::from_score(1, Difficulty::Hard, 1, &score, 48_000);
            assert_eq!((r.acc_bp, r.grade), (bp, grade));
            let earned = record_result(&mut p, &songs, &r);
            assert_eq!(earned.stars_gained, stars);
            assert!(earned.expert_unlocked);
            let best = p.record(songs[1].id, Difficulty::Hard).unwrap();
            assert_eq!((best.acc_bp, best.grade), (bp, grade));
        }
    }

    #[test]
    fn the_weakest_section_has_enough_notes_and_needs_practice() {
        let of = |v: &[(u32, u32)]| RunResult { sections: v.iter().map(|&(acc_bp, judged)| SectionAcc { acc_bp, judged }).collect(), ..run(1, Difficulty::Normal, Grade::B, 1, false) }.weakest_section();
        assert_eq!(of(&[(9_000, 20), (7_000, 20), (2_000, 3), (0, 0)]), Some(1));
        assert_eq!(of(&[(7_000, 20), (7_000, 20)]), Some(0), "the first of equals");
        assert_eq!(of(&[(9_500, 20), (10_000, 20)]), None);
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn ten_medals_unlock_the_rose_tracer_once() {
        let (songs, mut p) = (songs(), Profile::default());
        p.add_medals("a", Difficulty::Easy, 7);
        p.add_medals("b", Difficulty::Easy, 7);
        // Bits from a newer build do not count.
        p.add_medals("c", Difficulty::Easy, 7 | 0x80);
        assert_eq!(p.total_medals(), 9);
        assert!(!tracer_unlocked(&p, TRACER_MEDAL));
        let r = RunResult { modifier: Modifier::Fade, ..run(1, Difficulty::Normal, Grade::C, 9_000, false) };
        assert!(record_result(&mut p, &songs, &r).tracers_unlocked.contains(&TRACER_MEDAL));
        assert!(tracer_unlocked(&p, TRACER_MEDAL));
        assert!(!record_result(&mut p, &songs, &r).tracers_unlocked.contains(&TRACER_MEDAL));
    }

    #[test]
    fn medals_need_a_plain_full_tempo_clear_and_are_kept_per_difficulty() {
        let songs = songs();
        let mut p = Profile::default();
        let fade = |g, nf| RunResult { modifier: Modifier::Fade, ..run(1, Difficulty::Normal, g, 1_000, nf) };
        assert_eq!(record_result(&mut p, &songs, &fade(Grade::F, false)).medal, None);
        assert_eq!(record_result(&mut p, &songs, &fade(Grade::C, true)).medal, None, "No-Fail");
        assert_eq!(RunResult { speed_pct: 75, ..fade(Grade::S, false) }.medal_bits(), 0);
        assert_eq!(RunResult { assist: true, ..fade(Grade::S, false) }.medal_bits(), 0);
        assert_eq!(record_result(&mut p, &songs, &fade(Grade::D, false)).medal, Some(Modifier::Fade));
        assert_eq!(record_result(&mut p, &songs, &fade(Grade::S, false)).medal, None, "only once");
        assert_eq!(p.medals("glasswork", Difficulty::Normal), Modifier::Fade.medal_bit());
        assert_eq!(p.medals("glasswork", Difficulty::Hard), 0);
        assert_eq!(record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::S, 9_000, false)).medal, None, "no modifier");
        assert_eq!(p.record("glasswork", Difficulty::Normal).unwrap().stars, 3, "modifier runs earn stars as usual");
    }

    /// The shipped setlist has no dead end: plain clears on Easy and Normal
    /// of what is open always open more, and one song too few does not.
    #[test]
    fn plain_clears_on_two_difficulties_open_every_song() {
        let songs = crate::catalogue::songs();
        let mut p = Profile::default();
        let mut opened = Vec::new();
        loop {
            let next = (0..songs.len()).find(|&i| {
                !songs[i].tutorial && song_unlocked(&p, &songs[i]) && p.record(songs[i].id, Difficulty::Normal).is_none()
            });
            let Some(i) = next else { break };
            for d in [Difficulty::Easy, Difficulty::Normal] {
                let out = record_result(&mut p, &songs, &run(i, d, Grade::B, 1_000, false));
                assert_eq!(out.stars_gained, 1);
                opened.extend(out.songs_unlocked);
            }
        }
        let shut: Vec<&str> = songs.iter().filter(|s| !song_unlocked(&p, s)).map(|s| s.id).collect();
        assert!(shut.is_empty(), "stuck at {} stars without {shut:?}", p.total_stars());
        // Each song arrives as its own event, in setlist order.
        assert!(opened.windows(2).all(|w| w[0] < w[1]), "{opened:?}");
        // One plain clear of each song is not enough for the last ones.
        assert!(songs.iter().filter(|s| !s.tutorial).count() < songs.iter().map(|s| s.unlock_stars as usize).max().unwrap());
    }

    #[test]
    fn stars_table() {
        assert_eq!(stars_for(Grade::F, false), 0);
        assert_eq!(stars_for(Grade::D, false), 1);
        assert_eq!(stars_for(Grade::A, false), 2);
        assert_eq!(stars_for(Grade::SPlus, false), 3);
        assert_eq!(stars_for(Grade::SPlus, true), 1);
    }

    #[test]
    fn stars_accumulate_unlock_songs_and_expert() {
        let songs = songs();
        let mut p = Profile::default();
        assert!(!song_unlocked(&p, &songs[3]));
        let a = record_result(&mut p, &songs, &run(1, Difficulty::Normal, Grade::A, 5_000, false));
        assert_eq!((a.stars_gained, a.new_best), (2, true));
        assert!(a.songs_unlocked.is_empty());
        // Worse run: plays counted, best kept, no stars lost.
        let b = record_result(&mut p, &songs, &run(1, Difficulty::Normal, Grade::C, 1_000, false));
        assert_eq!((b.stars_gained, b.new_best), (0, false));
        let r = p.record("glasswork", Difficulty::Normal).unwrap();
        assert_eq!((r.plays, r.score, r.stars, r.grade), (2, 5_000, 2, Grade::A));
        assert!(!difficulty_unlocked(&p, &songs[1], Difficulty::Expert));
        let c = record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::S, 9_000, false));
        assert_eq!(c.stars_gained, 3);
        assert_eq!(c.songs_unlocked, vec![3]);
        assert!(c.expert_unlocked);
        assert_eq!(c.tracers_unlocked, vec![1]);
        assert_eq!(p.seen_unlocks, vec!["lantern-drift".to_string()]);
    }

    #[test]
    fn flagged_bests_follow_the_winning_replay_across_reloads() {
        let songs = songs();
        let d = Difficulty::Hard;
        for score in [99, 100, 101] {
            for (nf, aa) in [(false, true), (true, false), (true, true)] {
                let mut p = Profile::default();
                let mut fail = run(2, d, Grade::F, 100, false);
                fail.assist = true;
                record_result(&mut p, &songs, &fail);
                let mut clear = run(2, d, Grade::B, score, nf);
                clear.assist = aa;
                clear.chart_hash = 2;
                // A later, higher-scoring failure cannot take back the replay.
                fail.score = 200;
                for (attempt, wins) in [(&clear, true), (&fail, false)] {
                    p = Profile::parse(&p.to_text()).unwrap();
                    assert_eq!(record_result(&mut p, &songs, attempt).new_best, wins);
                    let b = p.record(songs[2].id, d).unwrap();
                    assert_eq!((b.score, b.chart_hash, b.grade), (score, 2, Grade::B));
                    assert_eq!((b.no_fail, b.assist, b.stars), (nf, aa, 1));
                    assert!(!difficulty_unlocked(&p, &songs[2], Difficulty::Expert));
                }
            }
        }
    }

    #[test]
    fn flagged_clears_keep_best_grade_and_accuracy_apart_from_score() {
        let songs = songs();
        let mut p = Profile::default();
        let mut a = run(1, Difficulty::Normal, Grade::A, 800_000, true);
        a.acc_bp = 9_500;
        record_result(&mut p, &songs, &a);
        // A higher-scoring No-Fail clear at a lower grade: new best score, grade and accuracy stay.
        let mut c = run(1, Difficulty::Normal, Grade::C, 850_000, true);
        c.acc_bp = 8_000;
        assert!(record_result(&mut p, &songs, &c).new_best);
        let r = p.record("glasswork", Difficulty::Normal).unwrap();
        assert_eq!((r.score, r.grade, r.acc_bp), (850_000, Grade::A, 9_500));
        // A better grade at a lower score still raises it.
        let mut s = run(1, Difficulty::Normal, Grade::S, 700_000, true);
        s.acc_bp = 9_800;
        assert!(!record_result(&mut p, &songs, &s).new_best);
        let r = p.record("glasswork", Difficulty::Normal).unwrap();
        assert_eq!((r.score, r.grade, r.acc_bp), (850_000, Grade::S, 9_800));
    }

    #[test]
    fn a_failed_run_never_replaces_a_clear_and_a_clear_replaces_a_failed_best() {
        let songs = songs();
        let mut p = Profile::default();
        // Hard cleared at C opens Expert.
        assert!(record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::C, 450_000, false)).expert_unlocked);
        // A later attempt scores more before failing late: the clear stays, Expert stays open.
        let f = record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::F, 600_000, false));
        assert!(!f.new_best);
        let r = p.record("glasswork", Difficulty::Hard).unwrap();
        assert_eq!((r.score, r.grade, r.plays), (450_000, Grade::C, 2));
        assert!(difficulty_unlocked(&p, &songs[1], Difficulty::Expert));
        // A higher-scoring clear still replaces it.
        assert!(record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::B, 500_000, false)).new_best);
        // A higher score at a lower grade (a long streak of Goods) is the new
        // best score, but the best grade stays B and Expert stays open.
        assert!(record_result(&mut p, &songs, &run(1, Difficulty::Hard, Grade::D, 550_000, false)).new_best);
        let r = p.record("glasswork", Difficulty::Hard).unwrap();
        assert_eq!((r.score, r.grade), (550_000, Grade::B));
        assert!(difficulty_unlocked(&p, &songs[1], Difficulty::Expert), "a clear never re-locks Expert");
        // Mirror: a D clear with a big score, then a B clear that scores
        // less. The score stays, but the better grade counts and opens Expert.
        let mut p = Profile::default();
        assert!(!record_result(&mut p, &songs, &run(3, Difficulty::Hard, Grade::D, 900_000, false)).expert_unlocked);
        let b = record_result(&mut p, &songs, &run(3, Difficulty::Hard, Grade::B, 850_000, false));
        assert!(!b.new_best && b.expert_unlocked, "a better grade at a lower score opens Expert");
        let r = p.record(songs[3].id, Difficulty::Hard).unwrap();
        assert_eq!((r.score, r.grade), (900_000, Grade::B));

        // First attempt fails with a high score; a lower-scoring clear replaces it and opens Expert.
        let mut p = Profile::default();
        assert!(record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::F, 600_000, false)).new_best);
        assert!(!difficulty_unlocked(&p, &songs[2], Difficulty::Expert));
        let c = record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::C, 500_000, false));
        assert!(c.new_best && c.expert_unlocked);
        assert_eq!(p.record("ember-relay", Difficulty::Hard).unwrap().grade, Grade::C);
        // Among failed runs the higher score is the best.
        let mut p = Profile::default();
        record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::F, 100_000, false));
        assert!(record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::F, 200_000, false)).new_best);
        // An NF run never replaces a non-NF record, even a failed one.
        assert!(!record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::S, 900_000, true)).new_best);
    }

    #[test]
    fn no_fail_caps_stars_and_never_opens_expert() {
        let songs = songs();
        let mut p = Profile::default();
        let a = record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::S, 9_000, true));
        assert_eq!(a.stars_gained, 1);
        assert!(!difficulty_unlocked(&p, &songs[2], Difficulty::Expert));
        // A lower-scoring real clear replaces the NF best.
        let b = record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::B, 4_000, false));
        assert!(b.new_best && b.expert_unlocked);
        let r = p.record("ember-relay", Difficulty::Hard).unwrap();
        assert_eq!((r.score, r.no_fail, r.stars), (4_000, false, 1));
    }

    #[test]
    fn assist_is_flagged_like_no_fail() {
        let songs = songs();
        let mut p = Profile::default();
        let aa = |g, score| RunResult { assist: true, full_combo: true, ..run(2, Difficulty::Hard, g, score, false) };
        let a = record_result(&mut p, &songs, &aa(Grade::S, 9_000));
        assert_eq!(a.stars_gained, 1);
        assert!(!difficulty_unlocked(&p, &songs[2], Difficulty::Expert));
        let r = p.record("ember-relay", Difficulty::Hard).unwrap();
        assert!(r.assist && !r.full_combo && r.flagged());
        // A lower-scoring plain clear replaces it and opens Expert ...
        let b = record_result(&mut p, &songs, &run(2, Difficulty::Hard, Grade::B, 4_000, false));
        assert!(b.new_best && b.expert_unlocked);
        let r = p.record("ember-relay", Difficulty::Hard).unwrap();
        assert_eq!((r.score, r.assist, r.no_fail), (4_000, false, false));
        // ... and a higher-scoring assisted run never replaces it.
        assert!(!record_result(&mut p, &songs, &aa(Grade::S, 900_000)).new_best);
        assert_eq!(p.record("ember-relay", Difficulty::Hard).unwrap().score, 4_000);
    }

    #[test]
    fn a_failed_plain_run_never_replaces_an_assisted_or_no_fail_clear() {
        let songs = songs();
        for flag in ["assist", "no_fail"] {
            let mut p = Profile::default();
            let mut clear = run(2, Difficulty::Normal, Grade::A, 600_000, flag == "no_fail");
            clear.assist = flag == "assist";
            assert!(record_result(&mut p, &songs, &clear).new_best);
            // A plain attempt scores more, then fails late.
            assert!(!record_result(&mut p, &songs, &run(2, Difficulty::Normal, Grade::F, 650_000, false)).new_best, "{flag}");
            let r = p.record("ember-relay", Difficulty::Normal).unwrap();
            assert_eq!((r.score, r.grade, r.plays), (600_000, Grade::A, 2), "{flag}");
            assert!(r.flagged());
            // A plain clear still replaces it, whatever it scored.
            assert!(record_result(&mut p, &songs, &run(2, Difficulty::Normal, Grade::C, 300_000, false)).new_best, "{flag}");
        }
    }

    #[test]
    fn arena_palettes_unlock_at_star_milestones_and_pure_per_song_fc() {
        use crate::catalogue::arena_palette;
        let songs = songs();
        let mut p = Profile::default();
        p.settings.set(Key::Arena, 1);
        // Locked: DUSK shows the song's own palette.
        assert!(!arena_unlocked(&p, 1));
        assert_eq!(arena_for(&p, "glasswork"), arena_palette(0, "glasswork"));
        // Ten S runs (3 stars each): the 30th star opens DUSK.
        let mut runs = Vec::new();
        for s in 0..5 {
            for d in [Difficulty::Easy, Difficulty::Normal] {
                runs.push((s, d));
            }
        }
        let mut blasters = Vec::new();
        let mut gained = Vec::new();
        for (s, d) in runs {
            let prog = record_result(&mut p, &songs, &run(s, d, Grade::S, 9_000, false));
            gained.extend(prog.arenas_unlocked);
            blasters.extend(prog.blasters_unlocked);
        }
        assert_eq!(p.total_stars(), 30);
        assert_eq!(gained, vec![1]);
        assert_eq!((shell_unlocked(&p, 1), shell_unlocked(&p, 2)), (true, true), "15 and 25 stars passed on the way");
        p.settings.set(Key::Shell, 2);
        assert_eq!(shell_for(&p), 2);
        assert_eq!(shell_for(&Profile { settings: p.settings.clone(), ..Profile::default() }), 0, "locked at 0 stars");
        assert_eq!(blasters, vec![1], "at 12 stars, once");
        p.settings.set(Key::Blaster, 1);
        assert_eq!(blaster_for(&Profile::parse(&p.to_text()).unwrap()), 1, "worn again after a restart");
        p.settings.set(Key::Blaster, 5);
        assert_eq!(blaster_for(&p), 0, "130 stars away");
        assert!(arena_unlocked(&p, 1) && !arena_unlocked(&p, 2));
        assert_eq!(arena_for(&p, "glasswork"), arena_palette(1, "glasswork"));
        // PURE: a No-Fail FC opens nothing; a real FC opens it for that song only.
        assert!(!arena_unlocked(&p, ARENA_PURE));
        let mut nf = run(2, Difficulty::Hard, Grade::S, 9_000, true);
        nf.full_combo = true;
        assert!(!record_result(&mut p, &songs, &nf).pure_unlocked);
        assert!(!song_fc(&p, "ember-relay"));
        let mut fc = run(1, Difficulty::Hard, Grade::S, 9_000, false);
        fc.full_combo = true;
        assert!(record_result(&mut p, &songs, &fc).pure_unlocked);
        assert!(!record_result(&mut p, &songs, &fc).pure_unlocked, "only the first FC announces it");
        assert!(arena_unlocked(&p, ARENA_PURE));
        p.settings.set(Key::Arena, ARENA_PURE as i32);
        assert_eq!(arena_for(&p, "glasswork"), arena_palette(ARENA_PURE, "glasswork"));
        assert_eq!(arena_for(&p, "ember-relay"), arena_palette(0, "ember-relay"));
    }

    #[test]
    fn offset_hint_needs_enough_hits_and_a_real_bias() {
        let mut r = run(0, Difficulty::Easy, Grade::B, 1, false);
        assert_eq!(r.offset_hint(), Some(15));
        r.timing_ms = Some((-8.0, 5.0));
        assert_eq!(r.offset_hint(), None);
        r.timing_ms = Some((-30.0, 5.0));
        r.counts = [3, 3, 3, 0, 0, 0];
        assert_eq!(r.offset_hint(), None);
    }

    #[test]
    fn histogram_bins_hits_by_ten_ms_with_clamped_ends() {
        assert_eq!(hist_bin(0.0), HIST_BINS / 2);
        assert_eq!(hist_bin(4.9), HIST_BINS / 2);
        assert_eq!(hist_bin(5.1), HIST_BINS / 2 + 1);
        assert_eq!(hist_bin(-12.0), HIST_BINS / 2 - 1);
        assert_eq!(hist_bin(-500.0), 0);
        assert_eq!(hist_bin(500.0), HIST_BINS - 1);
        // 48 frames = 1 ms at 48 kHz.
        let h = histogram(&[0, 48 * 20, 48 * 21, -48 * 30, 48 * 130], 48_000);
        assert_eq!(h.iter().map(|&n| u32::from(n)).sum::<u32>(), 5);
        assert_eq!(h[HIST_BINS / 2], 1);
        assert_eq!(h[HIST_BINS / 2 + 2], 2);
        assert_eq!(h[HIST_BINS / 2 - 3], 1);
        assert_eq!(h[HIST_BINS - 1], 1);
    }

    #[test]
    fn run_result_histogram_counts_every_hit_but_not_ticks_or_misses() {
        use pulsefire_core::geom::v3;
        use pulsefire_core::judge::{Judgement, Outcome, Part};
        let rate = 48_000;
        let mut s = ScoreState::new(Difficulty::Normal, false);
        let o = |id: u32, judgement: Judgement, error_ms: i64, part: Part| Outcome {
            note_id: Some(id),
            judgement,
            error: error_ms * 48,
            hand: None,
            frame: i64::from(id) * 24_000,
            target_frame: i64::from(id) * 24_000 - error_ms * 48,
            pos: v3(0.0, 0.0, 0.0),
            part,
            bullseye: false,
        };
        s.apply(&o(1, Judgement::Perfect, -8, Part::Note));
        s.apply(&o(2, Judgement::Great, 41, Part::Note));
        s.apply(&o(3, Judgement::Perfect, 2, Part::Tick(1)));
        s.apply(&o(4, Judgement::Miss, 0, Part::Note));
        s.apply(&o(5, Judgement::Good, -90, Part::Pip(1)));
        let r = RunResult::from_score(0, Difficulty::Normal, 1, &s, rate);
        let total: u32 = r.hist.iter().map(|&n| u32::from(n)).sum();
        assert_eq!(total, 3, "{:?}", r.hist);
        assert_eq!(r.hist[hist_bin(-8.0)], 1);
        assert_eq!(r.hist[hist_bin(41.0)], 1);
        assert_eq!(r.hist[hist_bin(-90.0)], 1);
    }

    #[test]
    fn chart_stats_count_shots_and_density_for_every_song() {
        use pulsefire_audio::song::{Song, CATALOGUE};
        for spec in CATALOGUE.iter().filter(|s| !s.tutorial).take(2) {
            let song = Song::generate(*spec);
            let (mut last, mut level) = (0.0, 0);
            for d in Difficulty::ALL {
                let c = song.chart(d);
                let st = ChartStats::of(&c);
                let mines = c.notes.iter().filter(|n| n.kind == NoteKind::Mine).count() as u32;
                assert_eq!(st.mines, mines);
                assert!(st.notes + st.mines >= c.notes.len() as u32);
                assert!(st.nps > 0.3 && st.nps < 12.0, "{} {d:?}: {}", spec.id, st.nps);
                assert!(st.nps >= last, "{} {d:?}: density {} after {last}", spec.id, st.nps);
                last = st.nps;
                assert!((1..=10).contains(&st.level) && st.level > level, "{} {d:?}: level {} after {level}", spec.id, st.level);
                level = st.level;
            }
        }
    }
}
