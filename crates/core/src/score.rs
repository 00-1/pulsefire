//! Score, combo, multiplier, health and grades (docs/GAME_DESIGN.md §4).

use crate::chart::Difficulty;
use crate::judge::{Judgement, Outcome, Part, GENTLE_NORMAL_RULES, OVERDRIVE_RULES};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grade {
    F,
    D,
    C,
    B,
    A,
    S,
    /// >= 98% accuracy and a full combo.
    SPlus,
}

impl Grade {
    pub fn label(self) -> &'static str {
        match self {
            Grade::F => "F",
            Grade::D => "D",
            Grade::C => "C",
            Grade::B => "B",
            Grade::A => "A",
            Grade::S => "S",
            Grade::SPlus => "S+",
        }
    }
}

/// Multiplier tier for a streak count: x1 0-9, x2 10-29, x4 30-59, x8 60+.
/// The streak counts consecutive successful notes (taps, heads, Twins)
/// since the last combo reset; pips and hold ticks do not advance it.
pub fn multiplier_for(combo: u32) -> u32 {
    match combo {
        0..=9 => 1,
        10..=29 => 2,
        30..=59 => 4,
        _ => 8,
    }
}

fn base_points(j: Judgement) -> u32 {
    match j {
        Judgement::Perfect => 300,
        Judgement::Great => 200,
        Judgement::Good => 100,
        _ => 0,
    }
}

/// Extra for a bullseye: half the hit's points again.
fn bullseye_points(o: &Outcome) -> u32 {
    if o.bullseye { base_points(o.judgement) / 2 } else { 0 }
}

/// Burst pip points (GAME_DESIGN §4).
fn pip_points(j: Judgement) -> u32 {
    match j {
        Judgement::Perfect => 100,
        Judgement::Great => 70,
        Judgement::Good => 35,
        _ => 0,
    }
}

/// Successful notes at x8 that fill the Overdrive charge.
pub const CHARGE_NOTES: u32 = 32;
/// What Overdrive multiplies points by, on top of the multiplier.
pub const OVERDRIVE: u32 = 2;

/// Points per held hold tick.
pub const TICK_POINTS: u32 = 20;
/// For getting past a wall or beam.
pub const OBSTACLE_POINTS: u32 = 100;
/// Pips and broken holds move health by this fraction of a note's delta.
pub const MINOR_HEALTH_SCALE: f32 = 0.5;

/// Exact accuracy for a run or one section. Each judged part contributes
/// 0..=100 hundredths. Even u32::MAX parts fit in the sum and bp conversion.
#[derive(Clone, Copy, Debug, Default)]
pub struct Accuracy {
    sum: u64,
    judged: u32,
}

impl Accuracy {
    pub fn record(&mut self, o: &Outcome) {
        use Judgement::*;
        self.sum += match o.part {
            Part::Note | Part::Pip(_) => match o.judgement {
                Perfect => 100,
                Great => 70,
                Good => 35,
                Miss | MineHit => 0,
                MinePassed | Stray => return,
            },
            Part::Tick(_) => if o.judgement == Perfect { 100 } else { 0 },
            Part::TwinHalf | Part::Break | Part::Obstacle | Part::Overdrive => return,
        };
        self.judged += 1;
    }

    pub fn judged(self) -> u32 {
        self.judged
    }

    /// Round once for results and records. An unplayed section has no mark.
    pub fn basis_points(self) -> u32 {
        let n = u64::from(self.judged);
        ((100 * self.sum + n / 2) / n.max(1)) as u32
    }

    fn at_least(self, percent: u64) -> bool {
        self.sum >= percent * u64::from(self.judged)
    }
}

/// Health change (0..100 scale) per judgement and difficulty. `harsh` is
/// Normal as it was before [`GENTLE_NORMAL_RULES`].
fn health_delta(d: Difficulty, j: Judgement, harsh: bool) -> f32 {
    use Difficulty::*;
    use Judgement::*;
    let row = match d {
        Easy => [2.0, 1.5, 0.5, -4.0, -6.0, 0.0],
        Normal if !harsh => [2.0, 1.5, 0.5, -4.0, -10.0, 0.0],
        Normal => [2.0, 1.5, 0.5, -6.0, -10.0, 0.0],
        Hard => [1.5, 1.0, 0.3, -8.0, -12.0, -1.0],
        Expert => [1.0, 0.7, 0.0, -10.0, -15.0, -1.0],
    };
    match j {
        Perfect => row[0],
        Great => row[1],
        Good => row[2],
        Miss => row[3],
        MineHit => row[4],
        Stray => row[5],
        MinePassed => 0.0,
    }
}

pub const HEALTH_MAX: f32 = 100.0;
pub const HEALTH_START: f32 = 60.0;
/// On Normal, where a player fresh from Easy meets more misses at once.
pub const HEALTH_START_NORMAL: f32 = 70.0;

/// The life a run on `d` starts with.
pub fn health_start(d: Difficulty) -> f32 {
    if d == Difficulty::Normal { HEALTH_START_NORMAL } else { HEALTH_START }
}

#[derive(Clone, Debug)]
pub struct ScoreState {
    pub difficulty: Difficulty,
    pub score: u64,
    pub combo: u32,
    pub max_combo: u32,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
    pub mine_hit: u32,
    pub mine_passed: u32,
    pub stray: u32,
    /// Notes hit at all, and those hit through the middle.
    pub notes_hit: u32,
    pub bullseyes: u32,
    pub ticks_held: u32,
    pub ticks_dropped: u32,
    pub holds_broken: u32,
    /// Walls and beams (`obstacle`).
    pub obstacles_hit: u32,
    pub obstacles_passed: u32,
    /// Consecutive successful notes since the last reset (drives the multiplier).
    pub streak: u32,
    /// Notes hit at x8 towards [`CHARGE_NOTES`]. A full charge survives a miss.
    pub charge: u32,
    /// Hits fill a charge. Off for runs from before it could be spent.
    pub charges: bool,
    /// Normal's life bar as it was before [`GENTLE_NORMAL_RULES`].
    harsh: bool,
    /// Targets in these frames pay [`OVERDRIVE`] times as much.
    pub overdrive: core::ops::Range<i64>,
    /// Times a charge was spent.
    pub overdrives: u32,
    /// 0..=100. Reaching 0 fails the song unless `no_fail` (then clamped at 1).
    pub health: f32,
    /// Most life the bar holds (ENDLESS lowers it late in a run).
    pub health_cap: f32,
    pub no_fail: bool,
    /// A newcomer's first song: where health would run out, the run becomes
    /// a No-Fail one (`no_fail` is set) and goes on. Points never depend on
    /// health, so its replay plays back the same as No-Fail from the start.
    pub spare: bool,
    /// 1 LIFE modifier: the first miss, mine hit or broken hold fails the
    /// run. No effect with `no_fail`.
    pub one_life: bool,
    pub failed: bool,
    accuracy: Accuracy,
    err_sum: i64,
    err_sq: i128,
    err_n: u32,
    /// Signed error in frames of every judged hit (not hold ticks), in
    /// judgement order, for the results early/late histogram.
    errors: Vec<i32>,
}

impl ScoreState {
    pub fn new(difficulty: Difficulty, no_fail: bool) -> Self {
        ScoreState {
            difficulty,
            score: 0,
            combo: 0,
            max_combo: 0,
            perfect: 0,
            great: 0,
            good: 0,
            miss: 0,
            mine_hit: 0,
            mine_passed: 0,
            stray: 0,
            notes_hit: 0,
            bullseyes: 0,
            ticks_held: 0,
            ticks_dropped: 0,
            holds_broken: 0,
            obstacles_hit: 0,
            obstacles_passed: 0,
            streak: 0,
            charge: 0,
            charges: true,
            harsh: false,
            overdrive: 0..0,
            overdrives: 0,
            health: health_start(difficulty),
            health_cap: HEALTH_MAX,
            no_fail,
            spare: false,
            one_life: false,
            failed: false,
            accuracy: Accuracy::default(),
            err_sum: 0,
            err_sq: 0,
            err_n: 0,
            errors: Vec::with_capacity(2048),
        }
    }

    /// As the judgement rules `rules` (`judge::RULES`) had it, so that older
    /// runs end and score where they did. Call it before the first outcome.
    pub fn under(mut self, rules: u16) -> Self {
        // No charge for runs that could not spend it.
        self.charges = rules >= OVERDRIVE_RULES;
        self.harsh = rules < GENTLE_NORMAL_RULES;
        if self.harsh {
            self.health = HEALTH_START;
        }
        self
    }

    pub fn multiplier(&self) -> u32 {
        multiplier_for(self.streak)
    }

    /// A full charge waits to be spent.
    pub fn charged(&self) -> bool {
        self.charge >= CHARGE_NOTES
    }

    /// What a target at song frame `frame` is multiplied by.
    pub fn factor_at(&self, frame: i64) -> u32 {
        self.multiplier() * if self.overdrive.contains(&frame) { OVERDRIVE } else { 1 }
    }

    /// Apply one outcome. Returns true if this outcome crossed into a new
    /// multiplier tier (for the milestone accent sound / visual).
    ///
    /// Nothing counts after the fatal hit. Live play goes on judging while
    /// the arena fades, and a replay stops there: both give the same totals.
    pub fn apply(&mut self, o: &Outcome) -> bool {
        if self.failed {
            return false;
        }
        let j = o.judgement;
        // (points, advances streak, health scale)
        let (pts, streak, health) = match o.part {
            Part::TwinHalf => return false,
            Part::Overdrive => {
                if self.charged() {
                    self.charge = 0;
                    self.overdrives += 1;
                    self.overdrive = o.frame..o.target_frame;
                }
                return false;
            }
            Part::Note => {
                match j {
                    Judgement::Perfect => self.perfect += 1,
                    Judgement::Great => self.great += 1,
                    Judgement::Good => self.good += 1,
                    Judgement::Miss => self.miss += 1,
                    Judgement::MineHit => self.mine_hit += 1,
                    Judgement::MinePassed => self.mine_passed += 1,
                    Judgement::Stray => self.stray += 1,
                }
                self.bullseyes += u32::from(o.bullseye);
                self.notes_hit += u32::from(base_points(j) > 0);
                (base_points(j) + bullseye_points(o), true, 1.0)
            }
            Part::Pip(_) => {
                match j {
                    Judgement::Perfect => self.perfect += 1,
                    Judgement::Great => self.great += 1,
                    Judgement::Good => self.good += 1,
                    _ => self.miss += 1,
                }
                (pip_points(j), false, MINOR_HEALTH_SCALE)
            }
            Part::Tick(_) => {
                let held = j == Judgement::Perfect;
                if held {
                    self.ticks_held += 1;
                } else {
                    self.ticks_dropped += 1;
                }
                // A dropped tick follows a break or head miss that already
                // reset the combo; it only costs accuracy.
                (if held { TICK_POINTS } else { 0 }, false, 0.0)
            }
            Part::Break => {
                self.holds_broken += 1;
                (0, false, MINOR_HEALTH_SCALE)
            }
            // Points at the current multiplier, but no combo: it is not a hit.
            Part::Obstacle => {
                if j == Judgement::MineHit {
                    self.obstacles_hit += 1;
                } else {
                    self.obstacles_passed += 1;
                    self.score += u64::from(OBSTACLE_POINTS * self.factor_at(o.target_frame));
                }
                (0, false, 1.0)
            }
        };
        let before = self.multiplier();
        let dropped_tick = matches!(o.part, Part::Tick(_)) && pts == 0;
        if pts > 0 {
            self.score += u64::from(pts * self.factor_at(o.target_frame));
            self.combo += 1;
            self.max_combo = self.max_combo.max(self.combo);
            if streak {
                // Filled at x8 only, and not while the last one runs.
                if self.charges && self.multiplier() == 8 && !self.charged() && !self.overdrive.contains(&o.target_frame) {
                    self.charge += 1;
                }
                self.streak += 1;
            }
            if !matches!(o.part, Part::Tick(_)) {
                self.err_sum += o.error;
                self.err_sq += i128::from(o.error) * i128::from(o.error);
                self.err_n += 1;
                self.errors.push(o.error.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32);
            }
        } else if matches!(j, Judgement::Miss | Judgement::MineHit) && !dropped_tick {
            self.combo = 0;
            self.streak = 0;
            if !self.charged() {
                self.charge = 0;
            }
        }
        self.accuracy.record(o);
        let floor = if self.no_fail { 1.0 } else { 0.0 };
        let delta = match o.part {
            Part::Break => health_delta(self.difficulty, Judgement::Miss, self.harsh),
            _ => health_delta(self.difficulty, j, self.harsh),
        } * health;
        self.health = (self.health + delta).clamp(floor, self.health_cap.max(1.0));
        // One life: nothing to wear down, so the bar stays full until it goes.
        if self.one_life && !self.no_fail {
            let lost = matches!(o.part, Part::Break) || (matches!(j, Judgement::Miss | Judgement::MineHit) && !dropped_tick);
            self.health = if lost { 0.0 } else { HEALTH_MAX };
        }
        if self.health <= 0.0 {
            if self.spare && !self.one_life {
                self.no_fail = true;
                self.health = 1.0;
            } else {
                self.failed = true;
            }
        }
        self.multiplier() > before
    }

    /// 0..=1 over judged notes so far (1.0 before any note).
    pub fn accuracy(&self) -> f64 {
        if self.accuracy.judged == 0 {
            1.0
        } else {
            self.accuracy.sum as f64 / (100.0 * f64::from(self.accuracy.judged))
        }
    }

    /// Accuracy so far as (sum of weights, judged parts).
    pub fn accuracy_parts(&self) -> (f64, u32) {
        (self.accuracy.sum as f64 / 100.0, self.accuracy.judged)
    }

    /// The same ratio as accuracy(), rounded to a hundredth of a percent.
    pub fn accuracy_bp(&self) -> u32 {
        if self.accuracy.judged == 0 { 10_000 } else { self.accuracy.basis_points() }
    }

    pub fn full_combo(&self) -> bool {
        self.miss + self.mine_hit + self.holds_broken + self.obstacles_hit == 0 && !self.failed
    }

    /// Every judged note Perfect.
    pub fn perfect_run(&self) -> bool {
        self.full_combo() && self.great + self.good == 0 && self.perfect > 0
    }

    pub fn grade(&self) -> Grade {
        if self.failed {
            return Grade::F;
        }
        let a = self.accuracy;
        if a.at_least(98) && self.full_combo() {
            Grade::SPlus
        } else if a.at_least(95) {
            Grade::S
        } else if a.at_least(90) {
            Grade::A
        } else if a.at_least(80) {
            Grade::B
        } else if a.at_least(70) {
            Grade::C
        } else {
            Grade::D
        }
    }

    /// Mean and standard deviation of hit timing error in ms (positive =
    /// late). Feeds the post-song "you are hitting early/late" offset hint.
    /// Signed error (frames, positive = late) of every judged hit, not ticks.
    pub fn hit_errors(&self) -> &[i32] {
        &self.errors
    }

    pub fn timing_stats_ms(&self, rate: u32) -> Option<(f64, f64)> {
        if self.err_n == 0 {
            return None;
        }
        let n = f64::from(self.err_n);
        let mean = self.err_sum as f64 / n;
        let var = (self.err_sq as f64 / n - mean * mean).max(0.0);
        let k = 1000.0 / f64::from(rate);
        Some((mean * k, var.sqrt() * k))
    }
}

/// Maximum score of a chart: every note Perfect and every tick held.
pub fn max_score_for(judge: &crate::judge::Judge, difficulty: Difficulty) -> u64 {
    let mut s = ScoreState::new(difficulty, true);
    for o in judge.perfect_outcomes() {
        s.apply(&o);
    }
    s.score
}

/// Score for `n` consecutive Perfects on taps, none of them a bullseye.
pub fn max_score(n: u32) -> u64 {
    (0..n).map(|c| u64::from(300 * multiplier_for(c))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Vec3;

    fn o(j: Judgement, error: i64) -> Outcome {
        Outcome { note_id: Some(0), judgement: j, error, hand: None, frame: 0, target_frame: -error, pos: Vec3::ZERO, part: Part::Note, bullseye: false }
    }

    fn p(part: Part, j: Judgement) -> Outcome {
        Outcome { part, ..o(j, 0) }
    }

    #[test]
    fn a_bullseye_pays_half_again_and_leaves_the_grade_alone() {
        for (j, points) in [(Judgement::Perfect, 450), (Judgement::Great, 300), (Judgement::Good, 150)] {
            let (mut plain, mut centred) = (ScoreState::new(Difficulty::Hard, false), ScoreState::new(Difficulty::Hard, false));
            plain.apply(&o(j, 0));
            centred.apply(&Outcome { bullseye: true, ..o(j, 0) });
            assert_eq!(centred.score, points);
            assert_eq!((plain.accuracy_bp(), plain.health, plain.streak), (centred.accuracy_bp(), centred.health, centred.streak));
            assert_eq!((centred.notes_hit, centred.bullseyes, plain.notes_hit, plain.bullseyes), (1, 1, 1, 0));
        }
    }

    #[test]
    fn exact_grade_cutoffs_include_the_boundary_in_either_order() {
        use Judgement::*;
        for (perfect, great, good, percent, grade, below) in [
            (0, 3, 0, 70, Grade::C, Grade::D),
            (1, 2, 0, 80, Grade::B, Grade::C),
            (6, 3, 0, 90, Grade::A, Grade::B),
            (10, 2, 0, 95, Grade::S, Grade::A),
            (77, 1, 2, 98, Grade::SPlus, Grade::S),
        ] {
            let mut hits = vec![Perfect; perfect];
            hits.extend(vec![Great; great]);
            hits.extend(vec![Good; good]);
            for _ in 0..2 {
                let mut s = ScoreState::new(Difficulty::Hard, false);
                for &hit in &hits {
                    s.apply(&o(hit, 0));
                }
                assert_eq!(s.grade(), grade, "{percent}%");
                assert_eq!(s.accuracy(), f64::from(percent) / 100.0);
                // One extra Great brings every boundary except C down one grade.
                s.apply(&p(Part::Pip(1), if percent == 70 { Good } else { Great }));
                assert_eq!(s.grade(), below, "below {percent}%");
                hits.reverse();
            }
        }
    }

    #[test]
    fn pips_ticks_and_breaks() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        for _ in 0..9 {
            s.apply(&o(Judgement::Perfect, 0));
        }
        // Pips and ticks add combo and points at the current tier but do not
        // advance the multiplier streak.
        s.apply(&p(Part::Pip(1), Judgement::Great));
        s.apply(&p(Part::Tick(1), Judgement::Perfect));
        assert_eq!((s.combo, s.streak, s.multiplier()), (11, 9, 1));
        assert_eq!(s.score, 9 * 300 + 70 + TICK_POINTS as u64);
        // A Twin half is feedback only.
        let before = s.clone();
        s.apply(&p(Part::TwinHalf, Judgement::Perfect));
        assert_eq!((s.score, s.combo, s.perfect), (before.score, before.combo, before.perfect));
        assert!(s.apply(&o(Judgement::Perfect, 0)), "10th note reaches x2");
        assert_eq!(s.multiplier(), 2);
        // Break: combo and streak reset, half a Miss of health, no FC; the
        // dropped ticks after it only cost accuracy.
        let h = s.health;
        s.apply(&p(Part::Break, Judgement::Miss));
        assert_eq!((s.combo, s.streak, s.holds_broken), (0, 0, 1));
        assert_eq!(s.health, h - 2.0);
        assert!(!s.full_combo());
        s.apply(&p(Part::Tick(2), Judgement::Miss));
        assert_eq!((s.ticks_held, s.ticks_dropped), (1, 1));
        assert_eq!(s.health, h - 2.0);
        // Accuracy: 10 notes + pip 0.7 + held tick 1 + dropped tick 0 over 13.
        assert!((s.accuracy() - 11.7 / 13.0).abs() < 1e-12, "{}", s.accuracy());
        // Pip miss resets combo and counts as a miss.
        s.apply(&o(Judgement::Perfect, 0));
        s.apply(&p(Part::Pip(2), Judgement::Miss));
        assert_eq!((s.combo, s.miss), (0, 1));
    }

    #[test]
    fn multiplier_tiers() {
        let tiers: Vec<u32> = [0, 9, 10, 29, 30, 59, 60, 500].iter().map(|&c| multiplier_for(c)).collect();
        assert_eq!(tiers, vec![1, 1, 2, 2, 4, 4, 8, 8]);
    }

    #[test]
    fn combo_multiplier_and_max() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        let mut milestones = 0;
        for _ in 0..70 {
            milestones += s.apply(&o(Judgement::Perfect, 0)) as u32;
        }
        assert_eq!(milestones, 3);
        assert_eq!(s.score, max_score(70));
        assert_eq!(s.multiplier(), 8);
        assert_eq!(s.grade(), Grade::SPlus);
        assert!(s.perfect_run());
        s.apply(&o(Judgement::Miss, 0));
        assert_eq!((s.combo, s.max_combo, s.multiplier()), (0, 70, 1));
        s.apply(&o(Judgement::Stray, 0));
        assert_eq!(s.combo, 0);
        assert_eq!(s.grade(), Grade::S, "98.6% but not FC");
        assert!(!s.full_combo());
    }

    #[test]
    fn mine_hit_costs_s_plus_even_at_98_percent_accuracy() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        for _ in 0..49 {
            s.apply(&o(Judgement::Perfect, 0));
        }
        s.apply(&o(Judgement::MinePassed, 0));
        assert_eq!(s.accuracy_parts(), (49.0, 49));
        assert_eq!(s.grade(), Grade::SPlus);

        // The next mine costs the full combo even though accuracy still meets the S+ cutoff.
        s.apply(&o(Judgement::MineHit, 0));
        assert_eq!(s.accuracy_parts(), (49.0, 50));
        assert!(!s.full_combo());
        assert_eq!(s.grade(), Grade::S);
    }

    #[test]
    fn nothing_counts_after_the_fatal_hit() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        s.one_life = true;
        s.apply(&o(Judgement::Perfect, 0));
        s.apply(&o(Judgement::Miss, 0));
        assert!(s.failed);
        // What live play still judges while the arena fades.
        for late in [o(Judgement::Perfect, 0), p(Part::Pip(1), Judgement::Great), p(Part::Tick(1), Judgement::Perfect), p(Part::Break, Judgement::Miss), p(Part::Obstacle, Judgement::MineHit)] {
            s.apply(&late);
        }
        assert_eq!((s.perfect, s.great, s.miss, s.ticks_held, s.holds_broken, s.obstacles_hit), (1, 0, 1, 0, 0, 0));
    }

    #[test]
    fn one_life_ends_on_the_first_mistake_only() {
        let run = |bad: Outcome| {
            let mut s = ScoreState::new(Difficulty::Expert, false);
            s.one_life = true;
            for good in [o(Judgement::Good, 0), o(Judgement::Stray, 0), o(Judgement::MinePassed, 0), p(Part::TwinHalf, Judgement::Perfect)] {
                s.apply(&good);
            }
            assert_eq!((s.failed, s.health), (false, HEALTH_MAX), "strays and weak hits are fine");
            s.apply(&bad);
            s.failed
        };
        assert!(run(o(Judgement::Miss, 0)) && run(o(Judgement::MineHit, 0)));
        assert!(run(p(Part::Break, Judgement::Miss)) && run(p(Part::Pip(1), Judgement::Miss)));
        // With No-Fail (section practice) it does nothing.
        let mut s = ScoreState::new(Difficulty::Normal, true);
        s.one_life = true;
        s.apply(&o(Judgement::Miss, 0));
        assert_eq!((s.failed, s.health), (false, HEALTH_START_NORMAL - 4.0));
    }

    /// A run recorded before Normal got gentler ends where it did then.
    #[test]
    fn older_normal_runs_keep_their_harsher_bar() {
        let misses = |d, rules| {
            let mut s = ScoreState::new(d, false).under(rules);
            (1..).find(|_| {
                s.apply(&o(Judgement::Miss, 0));
                s.failed
            })
        };
        assert_eq!(misses(Difficulty::Normal, GENTLE_NORMAL_RULES - 1), Some(10));
        assert_eq!(misses(Difficulty::Normal, GENTLE_NORMAL_RULES), Some(18));
        for d in [Difficulty::Easy, Difficulty::Hard, Difficulty::Expert] {
            assert_eq!(misses(d, GENTLE_NORMAL_RULES - 1), misses(d, GENTLE_NORMAL_RULES), "{d:?}");
        }
    }

    #[test]
    fn health_fail_and_no_fail() {
        for no_fail in [false, true] {
            let mut s = ScoreState::new(Difficulty::Normal, no_fail);
            for _ in 0..20 {
                s.apply(&o(Judgement::Miss, 0));
            }
            assert_eq!(s.failed, !no_fail);
            assert_eq!(s.grade() == Grade::F, !no_fail);
            if no_fail {
                assert_eq!(s.health, 1.0);
            }
        }
        let mut hard = ScoreState::new(Difficulty::Hard, false);
        hard.apply(&o(Judgement::Stray, 0));
        assert_eq!(hard.health, HEALTH_START - 1.0);
        let mut easy = ScoreState::new(Difficulty::Easy, false);
        easy.apply(&o(Judgement::Stray, 0));
        assert_eq!(easy.health, HEALTH_START);
    }

    /// A spared run goes on as No-Fail from where it would have failed, and
    /// scores what No-Fail would have from the start. A run that never gets
    /// there keeps no mark of it. 1 LIFE is never spared.
    #[test]
    fn a_spared_run_becomes_no_fail_where_it_would_have_failed() {
        let outcomes = |misses| (0..misses).map(|_| o(Judgement::Miss, 0)).chain((0..30).map(|_| o(Judgement::Perfect, 0))).collect::<Vec<_>>();
        for (misses, spent) in [(3, false), (40, true)] {
            let mut spared = ScoreState::new(Difficulty::Easy, false);
            spared.spare = true;
            let mut free = ScoreState::new(Difficulty::Easy, true);
            for x in outcomes(misses) {
                spared.apply(&x);
                free.apply(&x);
            }
            assert_eq!((spared.failed, spared.no_fail), (false, spent), "{misses} misses");
            assert_eq!((spared.score, spared.max_combo, spared.accuracy_bp(), spared.grade()), (free.score, free.max_combo, free.accuracy_bp(), free.grade()));
            assert_eq!(spared.health.to_bits(), free.health.to_bits());
        }
        let mut one = ScoreState::new(Difficulty::Easy, false);
        (one.spare, one.one_life) = (true, true);
        one.apply(&o(Judgement::Miss, 0));
        assert!(one.failed && !one.no_fail);
    }

    #[test]
    fn timing_stats() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        for e in [480, -480, 960, 0] {
            s.apply(&o(Judgement::Perfect, e));
        }
        let (mean, sd) = s.timing_stats_ms(48_000).unwrap();
        assert!((mean - 5.0).abs() < 1e-9);
        assert!((sd - 125f64.sqrt()).abs() < 1e-9);
    }
}
