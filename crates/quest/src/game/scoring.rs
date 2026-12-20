//! Credit each part on its chart beat, independently of when it resolved.
use super::{Outcome, Play};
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

    /// Include the failing event, then freeze section marks with the score.
    pub(super) fn score_part(&mut self, o: &Outcome) {
        if !self.score.failed && !self.sections.is_empty() {
            let i = self.sections.partition_point(|s| s.0 <= o.target_frame).min(self.sections.len() - 1);
            self.sections[i].1.record(o);
        }
        self.score.apply(o);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Cue, HandPose};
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

    fn hit(p: &mut Play, index: usize, ms: i64) -> Vec<Cue> {
        let target = p.judge.targets()[index];
        let hand = if target.kind == NoteKind::Left { Hand::Left } else { Hand::Right };
        let frame = target.frame + ms * 48;
        let pos = p.judge.position(&target, frame);
        let pose = HandPose { pos: [0.0, 1.6, 0.0], rot: math::quat_look([pos.x, pos.y - 1.6, pos.z]), valid: true };
        let t = frame as f64 / f64::from(RATE);
        p.queue_shot(frame, hand, pose, t);
        let mut cues = Vec::new();
        p.update(frame, t, &mut cues);
        cues
    }

    #[test]
    fn a_shot_without_a_tracked_origin_is_felt_but_never_judged() {
        let mut p = play("tap 960 1 R d2\ntap 1440 2 R d2\n");
        hit(&mut p, 0, 0);
        assert_eq!((p.score.perfect, p.score.combo), (1, 1));
        // Between the two targets, where any ray would be a stray.
        let frame = p.judge.targets()[1].frame - 12_000;
        let t = frame as f64 / f64::from(RATE);
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Right, HandPose { rot: math::QUAT_ID, ..HandPose::default() }, t, &mut cues);
        assert!(cues.iter().any(|c| matches!(c, Cue::Haptic { hand: 1, .. })) && cues.iter().any(|c| matches!(c, Cue::Sfx(_))));
        // The trigger stays down, then comes up.
        for (at, held) in [(frame, true), (frame + 960, true), (frame + 1_920, false)] {
            p.hold_input(at, at, [false, held], &[HandPose::default(); 2], [None; 2]);
            p.update(at, t, &mut cues);
        }
        assert_eq!((p.score.stray, p.score.combo), (0, 1));
        hit(&mut p, 1, 0);
        assert_eq!((p.score.perfect, p.score.combo), (2, 2));
    }

    #[test]
    fn failed_watch_reports_the_same_prefix_even_when_one_poll_drains_the_song() {
        use pulsefire_core::{modifier::Modifier, replay::Replay};
        let notes = "tap 480 1 R b2\ntap 960 2 R d2\ntap 1440 3 R f2\ntap 1920 4 R b2";
        let run = || {
            let mut p = play(notes);
            p.set_no_fail(false);
            p.set_modifier(Modifier::OneLife);
            p
        };
        let mut live = run();
        hit(&mut live, 0, 0);
        let mut expected = live.outcomes().to_vec();
        // The third shot expires the second target and hits the third in one batch.
        hit(&mut live, 2, 0);
        expected.extend_from_slice(live.outcomes());
        assert_eq!(expected.len(), 2);
        assert!(live.score.failed);
        hit(&mut live, 3, 0);
        assert!(live.outcomes().is_empty());
        let file = Replay::from_bytes(&live.replay.to_bytes()).unwrap();
        for step in [RATE / 72, RATE / 90, RATE / 120, RATE * 3] {
            let mut watch = run();
            let mut next = 0;
            let mut seen = Vec::new();
            let mut cues = Vec::new();
            for now in (0..=3 * RATE).step_by(step as usize) {
                watch.watch(&file.inputs, &mut next, i64::from(now), 0.0, &mut cues);
                seen.extend_from_slice(watch.outcomes());
            }
            assert_eq!(next, file.inputs.len());
            assert_eq!(seen, expected);
            assert_eq!(watch.section_accuracy(), live.section_accuracy());
            assert_eq!((watch.score.score, watch.score.perfect, watch.score.miss), (live.score.score, 1, 1));
        }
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
    fn both_halves_of_a_twin_play_the_melody_on_its_beat() {
        use pulsefire_audio::song::{Section, SeqEvent, Song, CATALOGUE};
        use pulsefire_audio::synth::{Impact, Instr, Sfx};
        use pulsefire_core::tempo::TempoMap;
        use std::sync::Arc;

        let song = Song {
            spec: CATALOGUE[0],
            tempo: TempoMap::constant(120_000),
            events: vec![SeqEvent { tick: 480, instr: Instr::Lead, note: 81, vel: 1.0, len: 120, section: Section::Verse, salience: 3, octave: 0 }],
            bars: 1,
            bar_sections: vec![Section::Verse],
            bar_chords: vec![[48, 52, 55]],
        };
        let notes = Arc::new(song.hit_notes(RATE));
        assert_eq!(notes.at(24_000), Some(81));
        assert_ne!(notes.at(24_000 + 40 * 48), Some(81));
        let mut p = play("twin 480 1 - b2,f2");
        p.tune(&notes);
        for (i, ms, sfx, impact) in [(0, -30, Sfx::HitGreat, Impact::TwinFirst), (1, 10, Sfx::HitPerfect, Impact::TwinPair)] {
            let cues = hit(&mut p, i, ms);
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(cmd) if cmd.sfx == sfx && cmd.variant == impact.variant(Sfx::tuned_variant(81, 1)))));
        }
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

    #[test]
    fn the_hit_that_brings_the_boss_half_way_staggers_it_with_a_pulse_in_both_hands() {
        let mut p = play("tap 1920 1 R d2\ntap 2160 2 L b2\ntap 2400 3 R f2\ntap 2640 4 L b2\ntap 2880 5 R d2\ntap 3120 6 L b2");
        p.set_boss([96_000, 192_000]);
        // Six targets, four hits to burst it: the second is half way.
        let reels = |cues: &[Cue]| (0..2).filter(|&h| cues.iter().any(|c| matches!(c, Cue::Haptic { hand, amplitude, ms: 60 } if *hand == h && *amplitude == crate::boss::STAGGER_BUZZ))).count();
        let felt: Vec<usize> = (0..6).map(|i| reels(&hit(&mut p, i, 0))).collect();
        assert_eq!(felt, [0, 2, 0, 0, 0, 0]);
        assert!(p.boss.unwrap().killed.is_some());
    }
}
