//! Score, combo, multiplier, life bar and grades.

use crate::judge::{Judgement, Outcome};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grade {
    F,
    D,
    C,
    B,
    A,
    S,
    /// Every real note Perfect and no avoid-targets shot.
    SS,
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
            Grade::SS => "SS",
        }
    }
}

pub const MAX_MULT: u32 = 4;
/// Combo needed per multiplier step.
pub const COMBO_STEP: u32 = 8;

fn base_points(j: Judgement) -> u32 {
    match j {
        Judgement::Perfect => 100,
        Judgement::Great => 70,
        Judgement::Good => 40,
        _ => 0,
    }
}

fn accuracy_weight(j: Judgement) -> Option<f64> {
    match j {
        Judgement::Perfect => Some(1.0),
        Judgement::Great => Some(0.7),
        Judgement::Good => Some(0.4),
        Judgement::Miss | Judgement::AvoidHit => Some(0.0),
        Judgement::AvoidPassed | Judgement::Stray => None,
    }
}

fn life_delta(j: Judgement) -> f32 {
    match j {
        Judgement::Perfect => 0.02,
        Judgement::Great => 0.015,
        Judgement::Good => 0.005,
        Judgement::Miss => -0.10,
        Judgement::AvoidHit => -0.12,
        Judgement::AvoidPassed => 0.0,
        Judgement::Stray => -0.01,
    }
}

#[derive(Clone, Debug)]
pub struct ScoreState {
    pub score: u64,
    pub combo: u32,
    pub max_combo: u32,
    pub perfect: u32,
    pub great: u32,
    pub good: u32,
    pub miss: u32,
    pub avoid_hit: u32,
    pub avoid_passed: u32,
    pub stray: u32,
    /// 0..=1. Reaching 0 fails the song unless `no_fail`.
    pub life: f32,
    pub no_fail: bool,
    pub failed: bool,
    acc_sum: f64,
    acc_n: u32,
    err_sum: i64,
    err_sq: i128,
    err_n: u32,
}

impl ScoreState {
    pub fn new(no_fail: bool) -> Self {
        ScoreState {
            score: 0,
            combo: 0,
            max_combo: 0,
            perfect: 0,
            great: 0,
            good: 0,
            miss: 0,
            avoid_hit: 0,
            avoid_passed: 0,
            stray: 0,
            life: 0.5,
            no_fail,
            failed: false,
            acc_sum: 0.0,
            acc_n: 0,
            err_sum: 0,
            err_sq: 0,
            err_n: 0,
        }
    }

    pub fn multiplier(&self) -> u32 {
        (1 + self.combo / COMBO_STEP).min(MAX_MULT)
    }

    pub fn apply(&mut self, o: &Outcome) {
        let j = o.judgement;
        match j {
            Judgement::Perfect => self.perfect += 1,
            Judgement::Great => self.great += 1,
            Judgement::Good => self.good += 1,
            Judgement::Miss => self.miss += 1,
            Judgement::AvoidHit => self.avoid_hit += 1,
            Judgement::AvoidPassed => self.avoid_passed += 1,
            Judgement::Stray => self.stray += 1,
        }
        if self.failed {
            return;
        }
        let pts = base_points(j);
        if pts > 0 {
            self.score += u64::from(pts * self.multiplier());
            self.combo += 1;
            self.max_combo = self.max_combo.max(self.combo);
            self.err_sum += o.error;
            self.err_sq += i128::from(o.error) * i128::from(o.error);
            self.err_n += 1;
        } else if matches!(j, Judgement::Miss | Judgement::AvoidHit) {
            self.combo = 0;
        }
        if let Some(w) = accuracy_weight(j) {
            self.acc_sum += w;
            self.acc_n += 1;
        }
        self.life = (self.life + life_delta(j)).clamp(0.0, 1.0);
        if self.life <= 0.0 && !self.no_fail {
            self.failed = true;
        }
    }

    /// 0..=1 over judged notes so far (1.0 before any note).
    pub fn accuracy(&self) -> f64 {
        if self.acc_n == 0 {
            1.0
        } else {
            self.acc_sum / f64::from(self.acc_n)
        }
    }

    pub fn grade(&self) -> Grade {
        if self.failed {
            return Grade::F;
        }
        let a = self.accuracy();
        if self.great + self.good + self.miss + self.avoid_hit == 0 && self.perfect > 0 {
            Grade::SS
        } else if a >= 0.95 {
            Grade::S
        } else if a >= 0.90 {
            Grade::A
        } else if a >= 0.80 {
            Grade::B
        } else if a >= 0.70 {
            Grade::C
        } else {
            Grade::D
        }
    }

    pub fn full_combo(&self) -> bool {
        self.miss + self.avoid_hit == 0 && !self.failed
    }

    /// Mean and standard deviation of hit timing error in ms (positive =
    /// late). Feeds the post-song "you are hitting early/late" offset hint.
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

/// Score for `n` consecutive Perfects (the chart's maximum).
pub fn max_score(n: u32) -> u64 {
    (0..n).map(|c| u64::from(100 * (1 + c / COMBO_STEP).min(MAX_MULT))).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Vec3;

    fn o(j: Judgement, error: i64) -> Outcome {
        Outcome { note_id: Some(0), judgement: j, error, hand: None, frame: 0, pos: Vec3::ZERO }
    }

    #[test]
    fn combo_multiplier_and_max() {
        let mut s = ScoreState::new(false);
        for _ in 0..40 {
            s.apply(&o(Judgement::Perfect, 0));
        }
        assert_eq!(s.score, max_score(40));
        assert_eq!(s.multiplier(), MAX_MULT);
        assert_eq!(s.grade(), Grade::SS);
        s.apply(&o(Judgement::Miss, 0));
        assert_eq!((s.combo, s.max_combo, s.multiplier()), (0, 40, 1));
        s.apply(&o(Judgement::Stray, 0));
        assert_eq!(s.combo, 0);
        assert!(s.grade() >= Grade::S);
        assert!(!s.full_combo());
    }

    #[test]
    fn failing_and_no_fail() {
        for no_fail in [false, true] {
            let mut s = ScoreState::new(no_fail);
            for _ in 0..6 {
                s.apply(&o(Judgement::Miss, 0));
            }
            assert_eq!(s.failed, !no_fail);
            assert_eq!(s.grade() == Grade::F, !no_fail);
        }
    }

    #[test]
    fn timing_stats() {
        let mut s = ScoreState::new(false);
        for e in [480, -480, 960, 0] {
            s.apply(&o(Judgement::Perfect, e));
        }
        let (mean, sd) = s.timing_stats_ms(48_000).unwrap();
        assert!((mean - 5.0).abs() < 1e-9);
        assert!((sd - 125f64.sqrt()).abs() < 1e-9);
    }
}
