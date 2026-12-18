//! Shot resolution against the chart, in song frames.
//!
//! Rules (docs/ARCHITECTURE.md "Resolution"):
//! * shots are processed in (frame, hand) order, before expiring notes;
//! * a shot may claim an unconsumed note whose hit time is within the Good
//!   window, whose kind accepts the hand, and whose target sphere (evaluated at
//!   the shot's frame) the aim ray intersects;
//! * among eligible notes the smallest |error| wins, ties broken by note id;
//! * each note is consumed once; avoid-targets only catch shots that matched
//!   no real note;
//! * notes expire `good + late_grace` frames after their hit time, so a shot
//!   reported late by a delayed input sync can still claim its note.

use crate::chart::{Chart, Difficulty, Hand, NoteKind};
use crate::geom::{ray_sphere, spherical, Ray, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Windows {
    pub perfect: i64,
    pub great: i64,
    pub good: i64,
    /// Extra frames before a note is declared missed (late input delivery).
    pub late_grace: i64,
}

impl Windows {
    pub fn from_ms(perfect: u32, great: u32, good: u32, grace: u32, rate: u32) -> Self {
        let f = |ms: u32| i64::from(ms) * i64::from(rate) / 1000;
        Windows { perfect: f(perfect), great: f(great), good: f(good), late_grace: f(grace) }
    }
    pub fn for_difficulty(d: Difficulty, rate: u32) -> Self {
        let (p, gr, go) = match d {
            Difficulty::Easy => (50, 100, 150),
            Difficulty::Normal => (45, 90, 130),
            Difficulty::Hard => (40, 80, 115),
            Difficulty::Expert => (35, 70, 100),
        };
        Self::from_ms(p, gr, go, 60, rate)
    }
    pub fn classify(&self, err: i64) -> Option<Judgement> {
        let a = err.abs();
        if a <= self.perfect {
            Some(Judgement::Perfect)
        } else if a <= self.great {
            Some(Judgement::Great)
        } else if a <= self.good {
            Some(Judgement::Good)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Judgement {
    Perfect,
    Great,
    Good,
    Miss,
    /// Shot an avoid-target.
    AvoidHit,
    /// Correctly let an avoid-target pass.
    AvoidPassed,
    /// Shot that claimed nothing.
    Stray,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    /// None for `Stray`.
    pub note_id: Option<u32>,
    pub judgement: Judgement,
    /// shot frame - note frame (positive = late). 0 for expiries/strays.
    pub error: i64,
    pub hand: Option<Hand>,
    /// Song frame at which the outcome happened.
    pub frame: i64,
    /// Where it happened (target position, or along the ray for strays).
    pub pos: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Corrected song frame of the trigger edge.
    pub frame: i64,
    pub hand: Hand,
    pub ray: Ray,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub id: u32,
    pub frame: i64,
    pub kind: NoteKind,
    /// Unit bearing from the player's head.
    pub bearing: Vec3,
    pub az: f32,
    pub el: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    Pending,
    Done(Judgement),
}

/// Geometry of the arena relative to the player.
#[derive(Clone, Copy, Debug)]
pub struct Arena {
    /// Player head centre in stage space.
    pub head: Vec3,
    /// Distance from the head at the hit time, metres.
    pub hit_dist: f32,
    /// Distance travelled during the approach, metres.
    pub travel: f32,
    /// Closest a target gets after its hit time.
    pub min_dist: f32,
}

impl Default for Arena {
    fn default() -> Self {
        Arena { head: Vec3 { x: 0.0, y: 1.6, z: 0.0 }, hit_dist: 7.0, travel: 24.0, min_dist: 2.0 }
    }
}

pub struct Judge {
    targets: Vec<Target>,
    state: Vec<TargetState>,
    /// All targets before this index are resolved.
    head: usize,
    pub windows: Windows,
    pub radius: f32,
    pub arena: Arena,
    approach: i64,
    rate: u32,
    shots: Vec<Shot>,
}

impl Judge {
    pub fn new(chart: &Chart, rate: u32, arena: Arena) -> Self {
        let d = chart.difficulty;
        let targets: Vec<Target> = chart
            .notes
            .iter()
            .map(|n| Target {
                id: n.id,
                frame: chart.tempo.tick_to_frame(n.tick, rate),
                kind: n.kind,
                bearing: (spherical(n.az, n.el, 1.0, 0.0)).norm(),
                az: n.az,
                el: n.el,
            })
            .collect();
        let n = targets.len();
        Judge {
            targets,
            state: vec![TargetState::Pending; n],
            head: 0,
            windows: Windows::for_difficulty(d, rate),
            radius: d.target_radius(),
            arena,
            approach: (f64::from(d.approach_secs()) * f64::from(rate)) as i64,
            rate,
            shots: Vec::with_capacity(16),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }
    pub fn state(&self, i: usize) -> TargetState {
        self.state[i]
    }
    pub fn approach_frames(&self) -> i64 {
        self.approach
    }
    pub fn finished(&self) -> bool {
        self.head >= self.targets.len()
    }
    /// Index range of targets that may be visible at `frame`.
    pub fn visible_range(&self, frame: i64) -> core::ops::Range<usize> {
        let end = self.head + self.targets[self.head..].partition_point(|t| t.frame - self.approach <= frame);
        self.head..end
    }

    /// Target centre at song frame `frame` (flies in along its bearing).
    pub fn position(&self, t: &Target, frame: i64) -> Vec3 {
        let a = &self.arena;
        let ahead = (t.frame - frame) as f32 / self.approach.max(1) as f32; // 1 at spawn, 0 at hit
        let dist = (a.hit_dist + a.travel * ahead).max(a.min_dist);
        a.head + t.bearing * dist
    }

    /// Resolve a batch of shots (e.g. all edges from one input sync), then
    /// expire anything overdue at `now`. Outcomes are appended to `out`.
    pub fn update(&mut self, shots: &[Shot], now: i64, out: &mut Vec<Outcome>) {
        self.shots.clear();
        self.shots.extend_from_slice(shots);
        self.shots.sort_by_key(|s| (s.frame, s.hand));
        for i in 0..self.shots.len() {
            let s = self.shots[i];
            out.push(self.resolve(s));
        }
        self.expire(now, out);
    }

    fn resolve(&mut self, s: Shot) -> Outcome {
        let w = self.windows;
        let mut best: Option<(i64, u32, usize)> = None;
        let mut avoid: Option<(f32, usize)> = None;
        for i in self.head..self.targets.len() {
            let t = self.targets[i];
            if t.frame - self.approach.max(w.good) > s.frame {
                break;
            }
            if self.state[i] != TargetState::Pending || !t.kind.accepts(s.hand) {
                continue;
            }
            let err = s.frame - t.frame;
            let Some(dist) = ray_sphere(s.ray, self.position(&t, s.frame), self.radius) else { continue };
            if t.kind == NoteKind::Avoid {
                // Visible and not yet past: shooting it is a penalty.
                if err >= -self.approach && err <= w.good && avoid.map_or(true, |(d, _)| dist < d) {
                    avoid = Some((dist, i));
                }
                continue;
            }
            if err.abs() > w.good {
                continue;
            }
            let key = (err.abs(), t.id, i);
            if best.map_or(true, |b| (key.0, key.1) < (b.0, b.1)) {
                best = Some(key);
            }
        }
        if let Some((_, _, i)) = best {
            let t = self.targets[i];
            let err = s.frame - t.frame;
            let j = w.classify(err).expect("within good window");
            self.state[i] = TargetState::Done(j);
            return Outcome { note_id: Some(t.id), judgement: j, error: err, hand: Some(s.hand), frame: s.frame, pos: self.position(&t, s.frame) };
        }
        if let Some((_, i)) = avoid {
            let t = self.targets[i];
            self.state[i] = TargetState::Done(Judgement::AvoidHit);
            return Outcome {
                note_id: Some(t.id),
                judgement: Judgement::AvoidHit,
                error: s.frame - t.frame,
                hand: Some(s.hand),
                frame: s.frame,
                pos: self.position(&t, s.frame),
            };
        }
        Outcome {
            note_id: None,
            judgement: Judgement::Stray,
            error: 0,
            hand: Some(s.hand),
            frame: s.frame,
            pos: s.ray.origin + s.ray.dir.norm() * self.arena.hit_dist,
        }
    }

    fn expire(&mut self, now: i64, out: &mut Vec<Outcome>) {
        let w = self.windows;
        let mut i = self.head;
        while i < self.targets.len() {
            let t = self.targets[i];
            if t.frame + w.good + w.late_grace >= now {
                break;
            }
            if self.state[i] == TargetState::Pending {
                let j = if t.kind == NoteKind::Avoid { Judgement::AvoidPassed } else { Judgement::Miss };
                self.state[i] = TargetState::Done(j);
                out.push(Outcome { note_id: Some(t.id), judgement: j, error: 0, hand: None, frame: now, pos: self.position(&t, now) });
            }
            i += 1;
        }
        // Advance past resolved prefix (shots can resolve notes out of order).
        while self.head < self.targets.len() && self.state[self.head] != TargetState::Pending {
            self.head += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Note;
    use crate::tempo::TempoMap;

    const RATE: u32 = 48_000;

    fn chart(notes: &[(u32, u64, NoteKind, f32)]) -> Chart {
        Chart {
            id: "t".into(),
            title: "t".into(),
            artist: String::new(),
            difficulty: Difficulty::Normal,
            seed: 0,
            tempo: TempoMap::constant(120_000), // 1 beat = 24000 frames
            notes: notes.iter().map(|&(id, tick, kind, az)| Note { id, tick, kind, az, el: 0.0 }).collect(),
        }
    }

    fn aim(j: &Judge, i: usize, frame: i64, hand: Hand) -> Shot {
        let t = j.targets()[i];
        let origin = j.arena.head;
        Shot { frame, hand, ray: Ray { origin, dir: j.position(&t, frame) - origin } }
    }

    #[test]
    fn timing_grades_and_signed_error() {
        let c = chart(&[(1, 480, NoteKind::Any, 0.0), (2, 960, NoteKind::Any, 30.0), (3, 1440, NoteKind::Any, -30.0)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let ms = |m: i64| m * 48;
        let shots = [aim(&j, 0, 24_000 + ms(10), Hand::Right), aim(&j, 1, 48_000 - ms(60), Hand::Left), aim(&j, 2, 72_000 + ms(120), Hand::Left)];
        j.update(&shots, 0, &mut out);
        let got: Vec<_> = out.iter().map(|o| (o.note_id, o.judgement, o.error)).collect();
        assert_eq!(got, vec![
            (Some(1), Judgement::Perfect, ms(10)),
            (Some(2), Judgement::Great, -ms(60)),
            (Some(3), Judgement::Good, ms(120)),
        ]);
        assert!(j.finished());
    }

    #[test]
    fn misses_expire_only_after_grace_and_late_shot_still_counts() {
        let c = chart(&[(1, 480, NoteKind::Any, 0.0), (2, 960, NoteKind::Any, 0.0)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let w = j.windows;
        // Input sync delayed: poll at a time past the Good window but within grace.
        let late = aim(&j, 0, 24_000 + w.good, Hand::Right);
        j.update(&[late], 24_000 + w.good + w.late_grace, &mut out);
        assert_eq!(out[0].judgement, Judgement::Good);
        out.clear();
        j.update(&[], 48_000 + w.good + w.late_grace, &mut out);
        assert!(out.is_empty(), "not expired at the boundary");
        j.update(&[], 48_000 + w.good + w.late_grace + 1, &mut out);
        assert_eq!(out[0].judgement, Judgement::Miss);
        assert_eq!(out[0].note_id, Some(2));
    }

    #[test]
    fn hand_colours_and_aim_are_enforced() {
        let c = chart(&[(1, 480, NoteKind::Left, 0.0)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let wrong_hand = aim(&j, 0, 24_000, Hand::Right);
        let mut wide = aim(&j, 0, 24_000, Hand::Left);
        wide.ray.dir = Vec3 { x: 1.0, y: 0.0, z: -1.0 };
        j.update(&[wrong_hand, wide], 0, &mut out);
        assert!(out.iter().all(|o| o.judgement == Judgement::Stray));
        out.clear();
        j.update(&[aim(&j, 0, 24_100, Hand::Left)], 0, &mut out);
        assert_eq!(out[0].judgement, Judgement::Perfect);
    }

    #[test]
    fn simultaneous_notes_two_hands_each_consumed_once() {
        // Two notes at the same tick, same bearing: two shots claim both, a third is stray.
        let c = chart(&[(5, 480, NoteKind::Any, 0.0), (4, 480, NoteKind::Any, 0.0)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let s = aim(&j, 0, 24_000, Hand::Right);
        let l = Shot { hand: Hand::Left, ..s };
        j.update(&[s, l, s], 0, &mut out);
        // Left processed first (same frame, hand order), lowest id wins ties.
        assert_eq!(out[0].hand, Some(Hand::Left));
        assert_eq!(out[0].note_id, Some(4));
        assert_eq!(out[1].note_id, Some(5));
        assert_eq!(out[2].judgement, Judgement::Stray);
    }

    #[test]
    fn closest_in_time_wins_among_overlapping() {
        // Two notes a sixteenth apart (6000 frames = 125 ms) on the same bearing.
        let c = chart(&[(1, 480, NoteKind::Any, 0.0), (2, 600, NoteKind::Any, 0.0)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        j.radius = 50.0; // make both geometrically eligible
        let mut out = Vec::new();
        j.update(&[aim(&j, 1, 24_000 + 4_000, Hand::Right)], 0, &mut out);
        assert_eq!(out[0].note_id, Some(2));
        assert_eq!(out[0].error, -2_000);
    }

    #[test]
    fn avoid_targets() {
        let c = chart(&[(1, 480, NoteKind::Avoid, 0.0), (2, 960, NoteKind::Avoid, 40.0)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        // Shooting an avoid target well before its time still counts against you.
        j.update(&[aim(&j, 0, 10_000, Hand::Right)], 10_000, &mut out);
        assert_eq!(out[0].judgement, Judgement::AvoidHit);
        j.update(&[], 200_000, &mut out);
        assert_eq!(out[1].judgement, Judgement::AvoidPassed);
        assert!(j.finished());
    }

    #[test]
    fn same_edge_scores_identically_regardless_of_poll_time() {
        // The architecture's first question: a delayed render/poll must not
        // change the judgement of a given edge.
        let c = chart(&[(1, 480, NoteKind::Any, 10.0)]);
        let mut results = Vec::new();
        for poll_delay in [0i64, 500, 2_000, 2_879] {
            let mut j = Judge::new(&c, RATE, Arena::default());
            let mut out = Vec::new();
            let s = aim(&j, 0, 24_000 + 900, Hand::Left);
            j.update(&[s], s.frame + poll_delay, &mut out);
            results.push((out[0].judgement, out[0].error));
        }
        assert!(results.windows(2).all(|w| w[0] == w[1]), "{results:?}");
    }
}
