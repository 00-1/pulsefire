//! A slug in MIX (GAME_DESIGN §2 "Volleys", §7): the SLUG lesson sends its
//! slugs with nothing else to shoot, but in songs they fly while targets
//! keep coming. Once SLUG has been taught, the full MIX fires one from the
//! left just after its first wall, across the twin and while the right
//! hand's hold runs, so the free hand learns to take it (or the head to step
//! aside) between shots. A player whose SLUG ran out of tries gets it a beat
//! sooner, so it is in the air a beat longer.
//!
//! Its beats keep the rules a song's own slugs keep (`core/src/obstacle/slug.rs`):
//! fired a beat after the wall has passed and arriving four before the next,
//! 9 degrees from every target and hold in view, a moment with no target
//! due to spend the shot, and never on a twin or a hold's end. Two hands or
//! 1 HAND, standing or seated.

use pulsefire_core::obstacle::Obstacle;
use pulsefire_core::TempoMap;

use super::{BAR, BEAT};

/// Where it comes from, degrees: low on the left, away from every cell
/// MIX uses around it.
const FROM: (i8, i8) = (-28, 4);
/// Beat of the MIX it arrives on, and the beats it was fired on: as usual,
/// and after SLUG ran out.
const ARRIVES: u64 = 26;
const FIRED: u64 = 22;
const FIRED_SLOW: u64 = 21;

/// The MIX slug of the attempt starting at `start_bar`.
pub(super) fn slug(start_bar: u64, slug_ran_out: bool, tempo: &TempoMap, rate: u32, seated: bool) -> Obstacle {
    let fired = if slug_ran_out { FIRED_SLOW } else { FIRED };
    let tick = start_bar * BAR + ARRIVES * BEAT;
    Obstacle::slug(FROM.0, FROM.1, tick, (ARRIVES - fired) * BEAT, tempo, rate, seated)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::{ARRIVES, FIRED, FIRED_SLOW, FROM};
    use pulsefire_core::geom::spherical;
    use pulsefire_core::judge::{Arena, Judge, Role};

    const START: u64 = 57;
    const RATE: u32 = 48_000;

    /// The tutorial at its MIX, with the `failed` lessons out of tries.
    fn at_mix(dodge: bool, hand: Option<Hand>, failed: &[Stage]) -> Tutorial {
        let mut t = Tutorial::new(dodge);
        if let Some(h) = hand {
            t = t.one_handed(h);
        }
        while t.stage() != Stage::Mix {
            t.results.push(!failed.contains(&t.stage()));
            t.stage += 1;
        }
        t
    }

    fn slugs(list: &[Obstacle]) -> Vec<&Obstacle> {
        list.iter().filter(|o| o.is_slug()).collect()
    }

    #[test]
    fn mix_slug_keeps_a_songs_rules_whatever_ran_out() {
        let failures: [&[Stage]; 5] = [&[], &[Stage::Slug], &[Stage::Dodge], &[Stage::Holds, Stage::Twins, Stage::Slug], &[Stage::Bursts, Stage::Tough, Stage::Mines]];
        let tempo = TempoMap::constant(practice_spec().bpm_milli);
        let beat = |b: u64| tempo.tick_to_frame(START * BAR + b * BEAT, RATE);
        let one = beat(1) - beat(0);
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            for failed in failures {
                for seated in [false, true] {
                    let t = at_mix(true, hand, failed);
                    let chart = t.chart(START);
                    let list = t.obstacles(START, RATE, seated);
                    let tag = format!("{hand:?} {failed:?} seated={seated}");
                    assert!(list.windows(2).all(|w| w[0].frame < w[1].frame), "in order: {tag}");
                    let found = slugs(&list);
                    assert_eq!(found.len(), 1, "{tag}");
                    let s = found[0];
                    let ran_out = failed.contains(&Stage::Slug);
                    let fired = if ran_out { FIRED_SLOW } else { FIRED };
                    let ms = |m: i64| m * i64::from(RATE) / 1000;
                    assert_eq!(s.frame, chart.tempo.tick_to_frame(START * BAR + ARRIVES * BEAT, RATE));
                    assert!((s.fired(RATE) - beat(fired)).abs() <= 1, "{tag}");
                    // Normal's shortest flight, and longer once SLUG ran out.
                    assert!(s.frame - s.fired(RATE) >= ms(2_200), "{tag}");
                    // A beat after the wall before it, four before the next.
                    for w in list.iter().filter(|o| !o.is_slug()) {
                        assert!(w.frame <= s.fired(RATE) - one || w.frame >= s.frame + 4 * one, "{tag}");
                    }
                    let j = Judge::new(&chart, RATE, Arena { seated, ..Arena::default() });
                    let half = one / 2;
                    // Never on a twin or a hold's end.
                    assert!(!j.targets().iter().any(|x| matches!(x.role, Role::TwinHalf { .. }) && (x.frame - s.frame).abs() < half), "{tag}");
                    assert!(!j.holds().iter().any(|h| (h.end - s.frame).abs() < half), "{tag}");
                    // Clear of every target and hold in view, by 9 degrees.
                    let dir = spherical(f32::from(FROM.0), f32::from(FROM.1), 1.0, 0.0).norm();
                    let cos9 = 9f32.to_radians().cos();
                    for x in j.targets().iter().filter(|x| x.frame >= s.fired(RATE) - ms(150) && x.frame <= s.frame + ms(400)) {
                        assert!(x.bearing.dot(dir) < cos9 && x.from.dot(dir) < cos9, "{tag}: target {}", x.id);
                    }
                    for h in j.holds().iter().filter(|h| h.end >= s.fired(RATE) && h.start <= s.frame + ms(400)) {
                        for &(az, el) in &h.path {
                            assert!(spherical(az, el, 1.0, 0.0).norm().dot(dir) < cos9, "{tag}: hold {}", h.id);
                        }
                    }
                    // A moment after it is seen with nothing due within 0.2 s.
                    let due: Vec<i64> = j.targets().iter().filter(|x| x.kind != NoteKind::Mine).map(|x| x.frame).collect();
                    let free = (s.fired(RATE) + ms(250)..s.frame - ms(150)).step_by(ms(10) as usize).any(|f| due.iter().all(|&d| (d - f).abs() > ms(200)));
                    assert!(free, "{tag}");
                }
            }
        }
    }

    #[test]
    fn only_a_full_mix_after_the_slug_lesson_has_one() {
        // OBSTACLES off: no SLUG lesson, no slug.
        assert!(at_mix(false, None, &[]).obstacles(START, RATE, false).is_empty());
        // The first launch teaches no SLUG.
        let mut first = Tutorial::first(true);
        while first.stage() != Stage::Mix {
            first.results.push(true);
            first.stage += 1;
        }
        assert!(slugs(&first.obstacles(START, RATE, false)).is_empty());
        // The SLUG lesson keeps its own two.
        let mut t = Tutorial::new(true);
        while t.stage() != Stage::Slug {
            t.results.push(true);
            t.stage += 1;
        }
        assert_eq!(slugs(&t.obstacles(START, RATE, false)).len(), 2);
    }

    #[test]
    fn the_slug_changes_no_note_and_a_perfect_run_still_ends_mix() {
        let t = at_mix(true, None, &[]);
        let off = at_mix(false, None, &[]);
        let chart = t.chart(START);
        assert_eq!(chart.notes, off.chart(START).notes);
        let mut s = ScoreState::new(chart.difficulty, true);
        for o in Judge::new(&chart, RATE, Arena::default()).perfect_outcomes() {
            s.apply(&o);
        }
        assert_eq!(t.clone().finish(&s, 0.0), Verdict::Done);
    }
}
