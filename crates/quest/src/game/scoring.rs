//! Credit each part on its chart beat, independently of when it resolved.
use super::{Outcome, Part, Play};
use pulsefire_core::score::Accuracy;
use pulsefire_game::progress::SectionAcc;

impl Play {
    /// A practice pass cannot receive further input after the wrap.
    /// Drain actual queued poses and releases before expiring anything
    /// still pending, including when the final polls had no presses.
    pub(crate) fn finish_section(&mut self, end: i64, releases: [Option<i64>; 2], t: f64, cues: &mut Vec<super::Cue>) {
        let w = self.judge.windows;
        let settle = end + w.good + 2 * w.late_grace + 1;
        self.hold_input(settle, settle, self.was_held, &[super::HandPose::default(); 2], releases);
        self.head_input(settle, settle, None, t, cues);
        self.continue_update(settle, t, cues);
    }

    /// Keep accuracy apart for the sections that end at song frames `ends`.
    pub fn set_sections(&mut self, ends: impl Iterator<Item = i64>) {
        self.sections = ends.map(|end| (end, Accuracy::default())).collect();
    }

    pub fn section_accuracy(&self) -> Vec<SectionAcc> {
        self.sections.iter().map(|&(_, a)| SectionAcc { acc_bp: a.basis_points(), judged: a.judged() }).collect()
    }

    /// Expiries carry the closing frame and zero error. A Twin carries
    /// the second shot's frame but either half's error, or zero on a
    /// gap miss. Both halves have the same due frame. Later plates and
    /// shards share an id with the head but have their own sub-index.
    fn due_frame(&self, o: &Outcome) -> i64 {
        let sub = match o.part {
            Part::Note => 0,
            Part::Pip(k) => k,
            _ => return o.frame, // Hold ticks already have their scheduled frame.
        };
        let Some(id) = o.note_id else { return o.frame };
        let targets = self.judge.targets();
        let w = self.judge.windows.good;
        let start = targets.partition_point(|g| g.frame < o.frame - w);
        targets[start..]
            .iter()
            .take_while(|g| g.frame <= o.frame + w)
            .find(|g| g.id == id && g.sub == sub)
            .map_or(o.frame - o.error, |g| g.frame)
    }

    /// Returns the frame to use for the boss's count too. Include the
    /// failing event in both totals and ignore everything after it.
    pub(super) fn score_part(&mut self, o: &Outcome) -> i64 {
        let due = if self.sections.is_empty() && self.boss.is_none() { o.frame } else { self.due_frame(o) };
        if !self.score.failed && !self.sections.is_empty() {
            let i = self.sections.partition_point(|s| s.0 <= due).min(self.sections.len() - 1);
            self.sections[i].1.record(o);
        }
        self.score.apply(o);
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::HandPose;
    use crate::math;
    use pulsefire_core::chart::{Chart, Hand, NoteKind};
    use pulsefire_game::progress::RunResult;

    const RATE: u32 = 48_000;

    fn play(notes: &str) -> Play {
        let chart =
            Chart::parse(&format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n{notes}")).unwrap();
        let mut p = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        p.set_sections([96_000, 192_000].into_iter());
        p
    }

    fn hit(p: &mut Play, index: usize, ms: i64) {
        let target = p.judge.targets()[index];
        let hand = if target.kind == NoteKind::Left { Hand::Left } else { Hand::Right };
        let frame = target.frame + ms * 48;
        let pos = p.judge.position(&target, frame);
        let pose = HandPose { pos: [0.0, 1.6, 0.0], rot: math::quat_look([pos.x, pos.y - 1.6, pos.z]), valid: true };
        let t = frame as f64 / f64::from(RATE);
        p.queue_shot(frame, hand, pose, t);
        p.update(frame, t, &mut Vec::new());
    }

    #[test]
    fn a_late_expiry_recommends_the_section_containing_the_missed_shard() {
        let mut p = play(
            "armour 480 1 R b2 n=1 step=240\nsplit 1584 2 L d2 step=120 dir=+1,0\n\
                          mine 1920 3 - a3\ntap 2160 4 R d2\ntap 2640 5 L b2\ntap 3120 6 R f2\ntap 3600 7 L b2",
        );
        // The last shard is due at 1.90 s but the miss arrives at 2.01 s.
        for i in (0..4).chain(6..10) {
            hit(&mut p, i, 0);
        }
        let mut r = RunResult::from_score(0, p.score.difficulty, 1, &p.score, RATE);
        r.sections = p.section_accuracy();
        assert_eq!(r.sections, [SectionAcc { acc_bp: 8_000, judged: 5 }, SectionAcc { acc_bp: 10_000, judged: 4 }]);
        assert_eq!(r.weakest_section(), Some(0));
    }

    #[test]
    fn the_worse_twins_error_does_not_move_the_pair_into_the_next_bar() {
        let mut p = play("twin 1900 1 - b2,f2");
        hit(&mut p, 0, -30);
        hit(&mut p, 1, 10);
        assert_eq!(p.score.hit_errors(), [-30 * 48]);
        assert_eq!(p.section_accuracy(), [SectionAcc { acc_bp: 10_000, judged: 1 }, SectionAcc::default()]);
    }

    #[test]
    fn a_twin_outside_the_gap_still_counts_as_a_boss_decision() {
        let mut p = play(
            "twin 1920 1 - b2,f2\ntap 2160 2 R d2\ntap 2400 3 L b2\n\
                          tap 2640 4 R f2\ntap 2880 5 L b2\ntap 3120 6 R d2",
        );
        p.set_boss([96_000, 192_000]);
        hit(&mut p, 0, -40);
        hit(&mut p, 1, 40);
        for i in 2..7 {
            assert_eq!(p.boss.unwrap().killed, None);
            hit(&mut p, i, 0);
        }
        assert_eq!((p.score.miss, p.score.perfect), (1, 5));
        assert_eq!(p.section_accuracy()[1], SectionAcc { acc_bp: 8_333, judged: 6 });
        assert!(p.boss.unwrap().killed.is_some());
    }
}
