//! The DODGE lesson's crossings (GAME_DESIGN §7, lesson 8): a wall each way,
//! then a beam (seated, a wall again). Its retry drills the crossing that was
//! hit, as the TOUGH retry eases what was missed. The host tells the lesson
//! each crossing as the judge decides it ([`super::Tutorial::crossed`]).
//!
//! The first kind hit opens and closes the retry. Between them comes the
//! second kind hit, or else the other way out (the other wall, or a wall
//! after a beam), so the head has to come back to the middle each time and
//! cannot pass by staying leaned. With nothing hit, or every kind hit, the
//! retry crosses as the lesson did.

use pulsefire_core::obstacle::Kind;

/// The kinds of crossing hit in one attempt, in the order they were first
/// hit, each once. Slugs do not count: they have their own lesson.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Hits {
    kinds: [Option<Kind>; 3],
}

impl Hits {
    pub(super) fn add(&mut self, kind: Kind) {
        if matches!(kind, Kind::Slug { .. }) || self.kinds.contains(&Some(kind)) {
            return;
        }
        if let Some(slot) = self.kinds.iter_mut().find(|k| k.is_none()) {
            *slot = Some(kind);
        }
    }
}

/// The lesson's crossings, one a bar: the retry's `drill` if it has one the
/// player can meet (seated has no beams).
pub(super) fn crossings(seated: bool, drill: Option<[Kind; 3]>) -> [Kind; 3] {
    match drill {
        Some(d) if !(seated && d.contains(&Kind::Beam)) => d,
        _ => [Kind::WallLeft, Kind::WallRight, if seated { Kind::WallLeft } else { Kind::Beam }],
    }
}

/// The retry's crossings after `hits`, or None to cross as taught.
pub(super) fn drill(hits: Hits) -> Option<[Kind; 3]> {
    match hits.kinds {
        [None, ..] | [Some(_), Some(_), Some(_)] => None,
        [Some(first), second, _] => {
            let other = match first {
                Kind::WallLeft => Kind::WallRight,
                _ => Kind::WallLeft,
            };
            Some([first, second.unwrap_or(other), first])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use pulsefire_core::geom::Ray;
    use pulsefire_core::judge::{Arena, Input, Judgement, Part, Shot};

    const L: Kind = Kind::WallLeft;
    const R: Kind = Kind::WallRight;
    const B: Kind = Kind::Beam;

    fn hits(kinds: &[Kind]) -> Hits {
        let mut h = Hits::default();
        for &k in kinds {
            h.add(k);
        }
        h
    }

    #[test]
    fn the_first_kind_hit_opens_and_closes_the_drill_with_a_way_back_between() {
        assert_eq!(drill(hits(&[])), None);
        assert_eq!(drill(hits(&[L])), Some([L, R, L]));
        assert_eq!(drill(hits(&[R])), Some([R, L, R]));
        assert_eq!(drill(hits(&[B])), Some([B, L, B]));
        assert_eq!(drill(hits(&[R, B])), Some([R, B, R]));
        assert_eq!(drill(hits(&[B, L])), Some([B, L, B]));
        // Hit twice or by a slug: counted once, slugs never.
        assert_eq!(drill(hits(&[R, R, Kind::Slug { az: 14, el: 12 }])), Some([R, L, R]));
        // Everything hit: the lesson again as it was.
        assert_eq!(drill(hits(&[L, R, B])), None);
        for d in [hits(&[L]), hits(&[R]), hits(&[B]), hits(&[L, B]), hits(&[R, L])].map(drill) {
            let d = d.unwrap();
            // Never the same way out twice in a row: no passing by staying put.
            assert!(d.windows(2).all(|w| w[0] != w[1]), "{d:?}");
        }
        // Seated never meets a beam, so a beam drill falls back to the walls.
        assert_eq!(crossings(true, Some([B, L, B])), [L, R, L]);
        assert_eq!(crossings(true, Some([R, L, R])), [R, L, R]);
        assert_eq!(crossings(false, None), [L, R, B]);
    }

    fn at_dodge(seated_hand: Option<Hand>) -> Tutorial {
        let mut t = Tutorial::new(true);
        if let Some(h) = seated_hand {
            t = t.one_handed(h);
        }
        t.stage = t.stages.iter().position(|&s| s == Stage::Dodge).unwrap();
        t
    }

    /// Plays the attempt at `bar`, every shot on time, the head staying in
    /// the way of the crossings whose index is in `stay`. Each decided
    /// crossing goes to the lesson as the app hands it over.
    fn play(t: &mut Tutorial, bar: u64, seated: bool, stay: &[usize]) -> ScoreState {
        let chart = t.chart(bar);
        chart.validate().unwrap();
        let arena = Arena { seated, ..Arena::default() };
        let mut judge = Judge::new(&chart, 48_000, arena);
        judge.set_obstacles(t.obstacles(bar, 48_000, seated));
        let list = judge.obstacles().list().to_vec();
        let mut inputs: Vec<Input> = list
            .iter()
            .enumerate()
            .map(|(i, o)| Input::head(o.frame, if stay.contains(&i) { arena.head } else { arena.head + o.way_out() }))
            .collect();
        for target in judge.targets() {
            let origin = arena.head + v3(0.2, -0.3, -0.3);
            let dir = judge.position(target, target.frame) - origin;
            inputs.push(Shot { frame: target.frame, hand: t.hand.unwrap_or(Hand::Right), ray: Ray { origin, dir } }.into());
        }
        Judge::sort_batch(&mut inputs);
        let mut out = Vec::new();
        judge.update_inputs(&inputs, judge.last_frame() + 48_000, &mut out);
        let mut score = ScoreState::new(chart.difficulty, true);
        for o in &out {
            score.apply(o);
            if o.part == Part::Obstacle {
                let kind = list.iter().find(|ob| ob.frame == o.target_frame).unwrap().kind;
                t.crossed(kind, o.judgement == Judgement::MineHit);
            }
        }
        assert_eq!(score.obstacles_hit as usize, stay.len());
        score
    }

    fn kinds(t: &Tutorial, bar: u64, seated: bool) -> Vec<Kind> {
        t.obstacles(bar, 48_000, seated).iter().map(|o| o.kind).collect()
    }

    #[test]
    fn a_retry_drills_the_crossing_that_was_hit() {
        for hand in [None, Some(Hand::Left), Some(Hand::Right)] {
            // Standing: the beam was not ducked.
            let mut t = at_dodge(hand);
            let s = play(&mut t, 32, false, &[2]);
            assert_eq!(t.finish(&s, 0.0), Verdict::Retry);
            assert_eq!(kinds(&t, 38, false), [B, L, B]);
            // Every crossing a bar apart on its downbeat, two beats from any shot.
            let shots: Vec<i64> = Judge::new(&t.chart(38), 48_000, Arena::default()).targets().iter().map(|t| t.frame).collect();
            for (o, bar) in t.obstacles(38, 48_000, false).iter().zip(39..) {
                assert_eq!(o.frame, bar as i64 * 128_000);
                assert!(shots.iter().all(|f| (f - o.frame).abs() >= 64_000));
            }
            // The left wall is hit in that retry: the next leans left to right.
            let s = play(&mut t, 38, false, &[1]);
            assert_eq!(t.finish(&s, 1.0), Verdict::Retry);
            assert_eq!(kinds(&t, 44, false), [L, R, L]);
            // A clean last try passes and the lesson moves on.
            let s = play(&mut t, 44, false, &[]);
            assert!(passed(Stage::Dodge, &s), "{s:?}");
            assert_eq!(t.finish(&s, 2.0), Verdict::Passed);
            assert_eq!(t.stage(), Stage::Slug);
            assert!(kinds(&t, 50, false).iter().all(|k| matches!(k, Kind::Slug { .. })), "the drill stays in DODGE");
        }
    }

    #[test]
    fn seated_a_hit_right_wall_opens_and_closes_the_retry() {
        let mut t = at_dodge(None);
        assert_eq!(kinds(&t, 32, true), [L, R, L]);
        let s = play(&mut t, 32, true, &[1]);
        assert_eq!(t.finish(&s, 0.0), Verdict::Retry);
        assert_eq!(kinds(&t, 38, true), [R, L, R]);
    }

    #[test]
    fn a_retry_with_nothing_hit_crosses_as_taught() {
        let mut t = at_dodge(None);
        // Every crossing passed, but too many shots missed.
        let mut s = play(&mut t, 32, false, &[]);
        s.miss = 3;
        assert_eq!(t.finish(&s, 0.0), Verdict::Retry);
        assert_eq!(kinds(&t, 38, false), [L, R, B]);
        // Every kind hit: the same.
        let s = play(&mut t, 38, false, &[0, 1, 2]);
        assert_eq!(t.finish(&s, 1.0), Verdict::Retry);
        assert_eq!(kinds(&t, 44, false), [L, R, B]);
    }

    #[test]
    fn crossings_outside_dodge_change_nothing() {
        let mut t = Tutorial::new(true);
        // A wall hit in PULSE (none come there, but the host may still say so).
        t.crossed(L, true);
        t.finish(&ScoreState::new(Difficulty::Easy, true), 0.0);
        (t.stage, t.tries) = (t.stages.iter().position(|&s| s == Stage::Dodge).unwrap(), 0);
        assert_eq!(kinds(&t, 32, false), [L, R, B]);
        // A hit in the first try is gone after the second.
        let s = play(&mut t, 32, false, &[0]);
        assert_eq!(t.finish(&s, 0.0), Verdict::Retry);
        assert_eq!(kinds(&t, 38, false), [L, R, L]);
        let mut s = play(&mut t, 38, false, &[]);
        s.miss = 3;
        assert_eq!(t.finish(&s, 1.0), Verdict::Retry);
        assert_eq!(kinds(&t, 44, false), [L, R, B]);
    }
}
