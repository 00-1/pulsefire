//! Stars, unlocks and folding a finished run into the profile
//! (GAME_DESIGN §7 "Progression and unlocks").

use crate::profile::{Profile, Record, TRACER_COLOURS};
use pulsefire_core::chart::Difficulty;
use pulsefire_core::score::{Grade, ScoreState};

/// What the front end needs to know about a song. The host builds this list
/// from the audio catalogue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongInfo {
    pub id: &'static str,
    pub title: &'static str,
    pub bpm: f32,
    pub secs: u32,
    pub unlock_stars: u32,
    pub tutorial: bool,
    /// Arena accent colour for the song card.
    pub accent: [f32; 3],
}

/// A finished (or failed) run, as handed to the front end by the host.
#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    pub song: usize,
    pub difficulty: Difficulty,
    pub chart_hash: u64,
    pub no_fail: bool,
    pub score: u64,
    pub acc_bp: u32,
    pub grade: Grade,
    pub full_combo: bool,
    pub perfect_run: bool,
    pub max_combo: u32,
    /// perfect, great, good, miss, mine hits, strays.
    pub counts: [u32; 6],
    /// Mean and standard deviation of hit error, ms (positive = late).
    pub timing_ms: Option<(f64, f64)>,
}

impl RunResult {
    pub fn from_score(song: usize, difficulty: Difficulty, chart_hash: u64, s: &ScoreState, rate: u32) -> RunResult {
        RunResult {
            song,
            difficulty,
            chart_hash,
            no_fail: s.no_fail,
            score: s.score,
            acc_bp: (s.accuracy() * 10_000.0).round().clamp(0.0, 10_000.0) as u32,
            grade: s.grade(),
            full_combo: s.full_combo(),
            perfect_run: s.perfect_run(),
            max_combo: s.max_combo,
            counts: [s.perfect, s.great, s.good, s.miss, s.mine_hit, s.stray],
            timing_ms: s.timing_stats_ms(rate),
        }
    }
    pub fn cleared(&self) -> bool {
        self.grade != Grade::F
    }
    /// Suggested input-offset change in ms, when the mean error is large
    /// enough to be worth correcting (|mean| > 12 ms over >= 16 hits).
    pub fn offset_hint(&self) -> Option<i32> {
        let hits = self.counts[0] + self.counts[1] + self.counts[2];
        let (mean, _) = self.timing_ms?;
        (hits >= 16 && mean.abs() > 12.0).then(|| mean.round() as i32)
    }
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

/// Expert opens once the song has a Hard clear (C or better, not No-Fail).
pub fn difficulty_unlocked(p: &Profile, s: &SongInfo, d: Difficulty) -> bool {
    if d != Difficulty::Expert {
        return true;
    }
    p.record(s.id, Difficulty::Hard).is_some_and(|r| r.grade >= Grade::C && !r.no_fail)
}

pub fn tracer_unlocked(p: &Profile, i: usize) -> bool {
    TRACER_COLOURS.get(i).is_some_and(|t| p.total_stars() >= t.2)
}

/// What changed when a result was recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub new_best: bool,
    pub stars_gained: u32,
    /// Indices of songs that became playable.
    pub songs_unlocked: Vec<usize>,
    pub expert_unlocked: bool,
    /// Indices into TRACER_COLOURS.
    pub tracers_unlocked: Vec<usize>,
}

/// Folds a run into the profile and reports new stars and unlocks.
pub fn record_result(p: &mut Profile, songs: &[SongInfo], r: &RunResult) -> Progress {
    let song = &songs[r.song];
    let before_stars = p.total_stars();
    let before_songs: Vec<bool> = songs.iter().map(|s| song_unlocked(p, s)).collect();
    let before_expert = difficulty_unlocked(p, song, Difficulty::Expert);
    let stars = stars_for(r.grade, r.no_fail);
    let fresh = Record {
        difficulty: r.difficulty,
        chart_hash: r.chart_hash,
        score: r.score,
        acc_bp: r.acc_bp,
        grade: r.grade,
        full_combo: r.full_combo,
        no_fail: r.no_fail,
        plays: 1,
        stars,
    };
    let mut new_best = false;
    match p.record_mut(song.id, r.difficulty) {
        None => {
            new_best = r.score > 0 || r.cleared();
            p.insert(song.id, fresh);
        }
        Some(old) => {
            old.plays = old.plays.saturating_add(1);
            // Stars and FC are monotonic: the best of every attempt counts.
            old.stars = old.stars.max(stars);
            old.full_combo |= r.full_combo && !r.no_fail;
            // A cleared run without No-Fail beats an NF best whatever its score.
            let better = (r.score > old.score && (!r.no_fail || old.no_fail)) || (old.no_fail && !r.no_fail && r.cleared());
            if better {
                new_best = true;
                old.chart_hash = r.chart_hash;
                old.score = r.score;
                old.acc_bp = r.acc_bp;
                old.grade = r.grade;
                old.no_fail = r.no_fail;
            }
        }
    }
    let after = p.total_stars();
    let songs_unlocked: Vec<usize> =
        songs.iter().enumerate().filter(|(i, s)| !before_songs[*i] && song_unlocked(p, s)).map(|(i, _)| i).collect();
    for &i in &songs_unlocked {
        if !p.seen_unlocks.iter().any(|x| x == songs[i].id) {
            p.seen_unlocks.push(songs[i].id.to_string());
        }
    }
    Progress {
        new_best,
        stars_gained: after - before_stars,
        songs_unlocked,
        expert_unlocked: !before_expert && difficulty_unlocked(p, song, Difficulty::Expert),
        tracers_unlocked: (0..TRACER_COLOURS.len())
            .filter(|&i| TRACER_COLOURS[i].2 > before_stars && TRACER_COLOURS[i].2 <= after)
            .collect(),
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
            score,
            acc_bp: 9_000,
            grade,
            full_combo: false,
            perfect_run: false,
            max_combo: 10,
            counts: [10, 5, 2, 1, 0, 0],
            timing_ms: Some((15.4, 20.0)),
        }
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
    fn offset_hint_needs_enough_hits_and_a_real_bias() {
        let mut r = run(0, Difficulty::Easy, Grade::B, 1, false);
        assert_eq!(r.offset_hint(), Some(15));
        r.timing_ms = Some((-8.0, 5.0));
        assert_eq!(r.offset_hint(), None);
        r.timing_ms = Some((-30.0, 5.0));
        r.counts = [3, 3, 3, 0, 0, 0];
        assert_eq!(r.offset_hint(), None);
    }
}
