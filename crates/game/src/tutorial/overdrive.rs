//! The OVERDRIVE lesson (GAME_DESIGN §4 "Overdrive", §7 lessons). Songs fill
//! a charge only after 60 heads in a row and 32 more at x8, so a player can
//! meet a full charge long before anyone shows them the button. The lesson
//! hands them one: the gold blocks beat on both guns and the button's letter
//! floats over each (`quest/src/game/overdrive.rs`). Pressing A or X and
//! shooting on is the whole lesson. No words, no demo.
//!
//! A player whose last try still held the charge gets one more at the
//! start of MIX: the blocks beat and the letter floats there
//! too, and a press now pays double on the run's mixed targets. MIX notes,
//! judging and its always-pass rule stay the same.

use pulsefire_core::chart::{Chart, Difficulty, NoteKind};
use pulsefire_core::score::{multiplier_for, ScoreState, CHARGE_NOTES};

use super::{later_bits, Stage, BAR};

/// Pulses of one attempt as (beat, column, row). A bar with two shots to see
/// the letter and press, then three bars of shots that pay double. No cell
/// comes back within Easy's 1.8 s approach (under three beats at 90 BPM).
pub(super) const SHOTS: [(f32, u8, f32); 10] = [
    (0.0, 3, 2.0),
    (2.0, 3, 3.0),
    (4.0, 2, 2.0),
    (6.0, 4, 2.0),
    (8.0, 3, 2.0),
    (10.0, 2, 3.0),
    (12.0, 4, 3.0),
    (13.0, 3, 2.0),
    (14.0, 2, 2.0),
    (15.0, 4, 2.0),
];

/// Heads in a row that fill the first charge: x8, then [`CHARGE_NOTES`].
fn full_charge() -> usize {
    let x8 = (0..).find(|&c| multiplier_for(c) == 8).unwrap_or(60);
    (x8 + CHARGE_NOTES) as usize
}

/// A chart above Easy with enough heads to fill a charge asks for the lesson.
/// Easy keeps to the first lessons, and its players meet the beating blocks
/// and the letter on their own.
pub(super) fn needs(chart: &Chart) -> u8 {
    let heads = chart.notes.iter().filter(|n| n.kind != NoteKind::Mine).count();
    if chart.difficulty != Difficulty::Easy && heads >= full_charge() {
        later_bits([Stage::Overdrive])
    } else {
        0
    }
}

/// The charge was spent. The hits are judged as in any other lesson.
pub(super) fn passed(s: &ScoreState) -> bool {
    s.overdrives > 0
}

/// The retry after a charge that was kept: the first bar has nothing to
/// shoot, so the beating blocks and the floating letter are all there is
/// to look at. The three bars after it are the same as before.
pub(super) fn retry(chart: &mut Chart, start_bar: u64) {
    chart.notes.retain(|n| n.tick >= (start_bar + 1) * BAR);
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{full_charge, SHOTS};
    use pulsefire_audio::song::Song;
    use pulsefire_core::judge::{Arena, Judge};
    use pulsefire_core::score::CHARGE_NOTES;

    fn chart_of(diff: Difficulty, heads: usize) -> Chart {
        let mut c = stage_chart(Stage::Pulse, 0);
        let one = c.notes[0];
        c.notes = (0..heads).map(|k| Note { id: k as u32 + 1, tick: k as u64 * BEAT, ..one }).collect();
        c.difficulty = diff;
        c
    }

    #[test]
    fn a_chart_that_can_fill_a_charge_asks_for_the_lesson_above_easy() {
        let bit = later_bits([Stage::Overdrive]);
        assert_eq!(full_charge(), 92);
        assert_eq!(super::needs(&chart_of(Difficulty::Normal, 92)), bit);
        assert_eq!(super::needs(&chart_of(Difficulty::Normal, 91)), 0, "one short of a charge");
        assert_eq!(super::needs(&chart_of(Difficulty::Easy, 400)), 0, "Easy keeps to the first lessons");
        // Mines never fill it.
        let mut mined = chart_of(Difficulty::Hard, 92);
        mined.notes[0].kind = NoteKind::Mine;
        assert_eq!(super::needs(&mined), 0);
        // Every song's Normal can.
        for spec in CATALOGUE.into_iter().filter(|s| !s.tutorial) {
            assert_ne!(needs(&Song::generate(spec).chart(Difficulty::Normal)) & bit, 0, "{}", spec.id);
        }
    }

    /// A press of A or X at song frame `f`, as the judge gives it: to the
    /// end of the beat and four bars more.
    fn press_at(f: i64) -> pulsefire_core::judge::Outcome {
        use pulsefire_core::judge::{Judgement, Outcome, Part};
        Outcome { note_id: None, judgement: Judgement::MinePassed, error: 0, hand: Some(Hand::Left), frame: f, target_frame: f + 5 * 128_000, pos: v3(0.0, 0.0, 0.0), part: Part::Overdrive, bullseye: false }
    }

    /// Plays the lesson's chart perfectly, spending the charge at `press`
    /// (a song frame) or never.
    fn play(press: Option<i64>) -> ScoreState {
        let c = stage_chart(Stage::Overdrive, 2);
        let judge = Judge::new(&c, 48_000, Arena::default());
        let mut s = ScoreState::new(c.difficulty, true);
        s.charge = CHARGE_NOTES;
        let mut outs = judge.perfect_outcomes();
        if let Some(f) = press {
            let o = press_at(f);
            let at = outs.iter().position(|x| x.frame > f).unwrap_or(outs.len());
            outs.insert(at, o);
        }
        for o in &outs {
            s.apply(o);
        }
        s
    }

    #[test]
    fn spending_the_charge_passes_and_pays_double() {
        let bar = 128_000;
        let kept = play(None);
        assert!(!passed(Stage::Overdrive, &kept), "a perfect run that never presses is not enough");
        assert_eq!(kept.overdrives, 0);
        // Pressed in the first bar: the next three bars pay double.
        let spent = play(Some(2 * bar + bar / 2));
        assert!(passed(Stage::Overdrive, &spent));
        assert_eq!(spent.overdrives, 1);
        assert!(spent.score > kept.score, "{} vs {}", spent.score, kept.score);
        // Pressing is not a pass by itself.
        let mut idle = ScoreState::new(Difficulty::Easy, true);
        idle.overdrives = 1;
        assert!(!passed(Stage::Overdrive, &idle));
    }

    #[test]
    fn a_kept_charge_gives_a_bar_with_nothing_to_shoot_on_the_retry() {
        let mut t = Tutorial::new(true);
        t.stage = STAGES.iter().position(|&s| s == Stage::Overdrive).unwrap();
        let full = t.chart(2);
        // Every shot hit, the charge kept.
        assert_eq!(t.finish(&play(None), 0.0), Verdict::Retry);
        assert!(t.starts_charged(), "the retry hands over a fresh charge");
        let quiet = t.chart(7);
        quiet.validate().unwrap();
        assert_eq!(quiet.notes.first().map(|n| n.tick), Some(8 * BAR), "the first bar is empty");
        let later: Vec<_> = full.notes.iter().filter(|n| n.tick >= 3 * BAR).map(|n| (n.tick + 5 * BAR, n.col, n.row)).collect();
        assert_eq!(quiet.notes.iter().map(|n| (n.tick, n.col, n.row)).collect::<Vec<_>>(), later, "the other bars as before");
        // Pressed in the empty bar, every shot after it pays double.
        let mut s = ScoreState::new(Difficulty::Easy, true);
        s.charge = CHARGE_NOTES;
        let judge = Judge::new(&quiet, 48_000, Arena::default());
        let mut outs = judge.perfect_outcomes();
        outs.insert(0, press_at(7 * 128_000 + 64_000));
        for o in &outs {
            s.apply(o);
        }
        assert!(passed(Stage::Overdrive, &s));
        assert_eq!(t.finish(&s, 1.0), Verdict::Passed);
    }

    #[test]
    fn a_spent_charge_with_misses_retries_the_full_lesson() {
        let mut t = Tutorial::new(true);
        t.stage = STAGES.iter().position(|&s| s == Stage::Overdrive).unwrap();
        let full = t.chart(2);
        let mut s = play(Some(2 * 128_000 + 64_000));
        (s.perfect, s.miss) = (5, 5);
        assert_eq!(t.finish(&s, 0.0), Verdict::Retry);
        assert_eq!(t.chart(2).notes, full.notes);
    }

    /// The full tutorial up to MIX, every other lesson passed, OVERDRIVE
    /// ending on the `tries` given (its last one passing or running out).
    fn to_mix(hand: Option<Hand>, tries: &[ScoreState]) -> Tutorial {
        let mut t = Tutorial::new(true);
        if let Some(h) = hand {
            t = t.one_handed(h);
        }
        let mut tries = tries.iter();
        while t.stage() != Stage::Mix {
            if t.stage() == Stage::Overdrive {
                assert!(t.starts_charged());
                let v = t.finish(tries.next().expect("a try for each attempt"), 0.0);
                assert!(v != Verdict::Retry || t.stage() == Stage::Overdrive);
                continue;
            }
            let c = t.chart(1);
            let mut s = ScoreState::new(c.difficulty, true);
            for o in Judge::new(&c, 48_000, Arena::default()).perfect_outcomes() {
                s.apply(&o);
            }
            s.obstacles_passed = if t.stage() == Stage::Slug { 2 } else { 3 };
            assert_eq!(t.finish(&s, 0.0), Verdict::Passed, "{:?}", t.stage());
        }
        assert!(tries.next().is_none(), "every try was played");
        t
    }

    #[test]
    fn a_charge_kept_to_the_last_try_comes_back_in_the_mix() {
        let kept = play(None);
        let mut missed = play(Some(2 * 128_000 + 64_000));
        (missed.perfect, missed.miss) = (5, 5);
        let pressed = play(Some(2 * 128_000 + 64_000));
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            let clean = to_mix(hand, std::slice::from_ref(&pressed));
            assert!(!clean.starts_charged(), "{hand:?}: a passed lesson leaves MIX as it was");
            // Ran out, the last try never pressed: whatever the ones before did.
            for tries in [[kept.clone(), kept.clone(), kept.clone()], [missed.clone(), missed.clone(), kept.clone()]] {
                let t = to_mix(hand, &tries);
                assert!(t.starts_charged(), "{hand:?}");
                // The same run: notes, obstacles and the pass rule.
                assert_eq!(t.chart(9).notes, clean.chart(9).notes, "{hand:?}");
                assert_eq!(t.obstacles(9, 48_000, false), clean.obstacles(9, 48_000, false));
                let mut idle = ScoreState::new(Difficulty::Easy, true);
                idle.charge = CHARGE_NOTES;
                assert_eq!(t.clone().finish(&idle, 0.0), Verdict::Done);
            }
            // Ran out having pressed on the last try: the button is known.
            for tries in [[missed.clone(), missed.clone(), missed.clone()], [kept.clone(), kept.clone(), missed.clone()]] {
                assert!(!to_mix(hand, &tries).starts_charged(), "{hand:?}");
            }
            // A pass after a kept charge.
            assert!(!to_mix(hand, &[kept.clone(), pressed.clone()]).starts_charged(), "{hand:?}");
        }
        // The first launch has no OVERDRIVE and its MIX no charge.
        let mut first = Tutorial::first(true);
        let idle = ScoreState::new(Difficulty::Easy, true);
        while first.stage() != Stage::Mix {
            first.finish(&idle, 0.0);
        }
        assert!(!first.starts_charged());
    }

    #[test]
    fn a_press_in_the_mix_pays_double_on_its_targets() {
        let t = to_mix(None, &[play(None), play(None), play(None)]);
        let c = t.chart(9);
        let judge = Judge::new(&c, 48_000, Arena::default());
        let run = |press: Option<i64>| {
            let mut s = ScoreState::new(c.difficulty, true);
            s.charge = CHARGE_NOTES;
            let mut outs = judge.perfect_outcomes();
            if let Some(f) = press {
                outs.insert(0, press_at(f));
            }
            for o in &outs {
                s.apply(o);
            }
            s
        };
        // Pressed half a bar in, before the second shot.
        let (kept, spent) = (run(None), run(Some(9 * 128_000 + 64_000)));
        assert_eq!((kept.overdrives, spent.overdrives), (0, 1));
        assert!(spent.score > kept.score, "{} vs {}", spent.score, kept.score);
        assert_eq!(spent.perfect, kept.perfect);
    }

    #[test]
    fn only_the_overdrive_lesson_starts_charged_and_one_hand_keeps_it() {
        let mut t = Tutorial::new(true);
        assert!(!t.starts_charged());
        t.stage = STAGES.iter().position(|&s| s == Stage::Overdrive).unwrap();
        assert!(t.starts_charged());
        assert_eq!(t.stage().demo(), None, "the floating letter is the cue");
        let solo = Tutorial::warm_up(later_bits([Stage::Overdrive]), Some(Hand::Left)).unwrap();
        assert!(solo.starts_charged(), "either hand's button spends it");
        assert!(!Tutorial::first(true).stages.contains(&Stage::Overdrive));
        // It waits for a song with nothing else new, also for 1 HAND, whose
        // colours and twins never come.
        let busy = Tutorial::warm_up(later_bits([Stage::Twins, Stage::Overdrive]), None).unwrap();
        assert_eq!(busy.stages, [Stage::Twins]);
        let solo = Tutorial::warm_up(later_bits([Stage::Colours, Stage::Twins, Stage::Overdrive]), Some(Hand::Right)).unwrap();
        assert_eq!(solo.stages, [Stage::Overdrive]);
        // The same cell is never reused while its last target approaches.
        for (i, a) in SHOTS.iter().enumerate() {
            for b in &SHOTS[i + 1..] {
                assert!((a.1, a.2) != (b.1, b.2) || b.0 - a.0 >= 3.0, "{a:?} {b:?}");
            }
        }
    }
}
