//! Shot resolution against the chart, in song frames.
//!
//! Rules (docs/ARCHITECTURE.md "Resolution"):
//! * shots are processed in (frame, hand) order, before expiring notes;
//! * a shot may claim an unconsumed note whose hit time is within the Good
//!   window, whose kind accepts the hand, and whose target sphere (evaluated at
//!   the shot's frame) the aim ray intersects;
//! * among eligible notes the smallest |error| wins, ties broken by note id;
//! * each note is consumed once; mines only catch shots that matched
//!   no real note;
//! * a note is missed once its Good window has closed. The miss is emitted
//!   either when a later edge is processed, or once `now` is `late_grace`
//!   past the window, whichever comes first. Assuming edges arrive in frame
//!   order with delay <= `late_grace`, outcomes are therefore emitted in
//!   event-time order (a shot at its edge frame, a miss at its window close)
//!   and any polling schedule gives the identical sequence, combo and score.
//!   Hits are never delayed; only miss reporting waits.

use crate::chart::{Chart, Difficulty, Hand, NoteKind};
use crate::geom::{ray_sphere, spherical, Ray, Vec3};

/// Allowance for late input delivery (delayed action sync), ms.
pub const LATE_GRACE_MS: u32 = 50;
/// Mines drift 15% slower than notes.
pub const MINE_SPEED: f32 = 0.85;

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
        // docs/GAME_DESIGN.md §3
        let (p, gr, go) = match d {
            Difficulty::Easy => (45, 85, 130),
            Difficulty::Normal => (38, 72, 110),
            Difficulty::Hard => (32, 60, 95),
            Difficulty::Expert => (26, 50, 80),
        };
        Self::from_ms(p, gr, go, LATE_GRACE_MS, rate)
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
    /// Shot a mine.
    MineHit,
    /// A mine dissolved unshot (counts toward nothing).
    MinePassed,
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

/// Geometry of the arena relative to the player (GAME_DESIGN §2).
#[derive(Clone, Copy, Debug)]
pub struct Arena {
    /// Player head centre in stage space.
    pub head: Vec3,
    /// Strike shell radius: distance of lock points from the head, metres.
    pub strike: f32,
    /// Spawn shell radius, metres.
    pub spawn: f32,
    /// Seated comfort mode compresses the lock-point grid.
    pub seated: bool,
}

impl Default for Arena {
    fn default() -> Self {
        Arena { head: Vec3 { x: 0.0, y: 1.6, z: 0.0 }, strike: 7.0, spawn: 24.0, seated: false }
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
            .map(|n| {
                let (az, el) = n.angles(arena.seated);
                Target {
                    id: n.id,
                    frame: chart.tempo.tick_to_frame(n.tick, rate),
                    kind: n.kind,
                    bearing: spherical(az, el, 1.0, 0.0).norm(),
                    az,
                    el,
                }
            })
            .collect();
        let n = targets.len();
        Judge {
            targets,
            state: vec![TargetState::Pending; n],
            head: 0,
            windows: chart.windows_ms.map_or(Windows::for_difficulty(d, rate), |(p, g, o)| Windows::from_ms(p, g, o, LATE_GRACE_MS, rate)),
            radius: chart.radius.unwrap_or(d.target_radius()),
            arena,
            approach: (f64::from(chart.lead.unwrap_or(d.approach_secs())) * f64::from(rate)) as i64,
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
    /// Frames before its note time at which a target spawns.
    pub fn lead_frames(&self, t: &Target) -> i64 {
        if t.kind == NoteKind::Mine {
            (self.approach as f32 / MINE_SPEED) as i64
        } else {
            self.approach
        }
    }

    /// Index range of targets that may be visible at `frame` (unresolved
    /// prefix trimmed; callers check `state` and `lead_frames`).
    pub fn visible_range(&self, frame: i64) -> core::ops::Range<usize> {
        let lead = (self.approach as f32 / MINE_SPEED) as i64;
        let end = self.head + self.targets[self.head..].partition_point(|t| t.frame - lead <= frame);
        self.head..end
    }

    /// Target centre at song frame `frame`: travels in a straight radial
    /// line from the spawn shell, reaching its lock point on the strike shell
    /// exactly at note time, then holds there.
    pub fn position(&self, t: &Target, frame: i64) -> Vec3 {
        let a = &self.arena;
        let ahead = ((t.frame - frame) as f32 / self.lead_frames(t).max(1) as f32).max(0.0); // 1 at spawn, 0 at note time
        let dist = a.strike + (a.spawn - a.strike) * ahead;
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
            // Notes whose window closed before this edge were missed first.
            self.expire(s.frame, out);
            let o = self.resolve(s);
            out.push(o);
        }
        // Without a later edge, wait `late_grace` for delayed deliveries.
        self.expire(now - self.windows.late_grace, out);
    }

    fn resolve(&mut self, s: Shot) -> Outcome {
        let w = self.windows;
        let mut best: Option<(i64, u32, usize)> = None;
        let mut mine: Option<(f32, usize)> = None;
        for i in self.head..self.targets.len() {
            let t = self.targets[i];
            if t.frame - self.lead_frames(&t).max(w.good) > s.frame {
                if t.kind != NoteKind::Mine && t.frame - (self.approach as f32 / MINE_SPEED) as i64 > s.frame {
                    break;
                }
                continue;
            }
            if self.state[i] != TargetState::Pending || !t.kind.accepts(s.hand) {
                continue;
            }
            let err = s.frame - t.frame;
            let Some(dist) = ray_sphere(s.ray, self.position(&t, s.frame), self.radius) else { continue };
            if t.kind == NoteKind::Mine {
                // Visible and not yet past: shooting it is a penalty.
                if err >= -self.lead_frames(&t) && err <= w.good && mine.map_or(true, |(d, _)| dist < d) {
                    mine = Some((dist, i));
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
        if let Some((_, i)) = mine {
            let t = self.targets[i];
            self.state[i] = TargetState::Done(Judgement::MineHit);
            return Outcome {
                note_id: Some(t.id),
                judgement: Judgement::MineHit,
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
            pos: s.ray.origin + s.ray.dir.norm() * self.arena.strike,
        }
    }

    /// Expire every pending note whose Good window closed before `limit`.
    /// Outcomes carry that closing frame (the miss's event time), not the
    /// poll time.
    fn expire(&mut self, limit: i64, out: &mut Vec<Outcome>) {
        let w = self.windows;
        let mut i = self.head;
        while i < self.targets.len() {
            let t = self.targets[i];
            let closed = t.frame + w.good;
            if closed >= limit {
                break;
            }
            if self.state[i] == TargetState::Pending {
                let j = if t.kind == NoteKind::Mine { Judgement::MinePassed } else { Judgement::Miss };
                self.state[i] = TargetState::Done(j);
                out.push(Outcome { note_id: Some(t.id), judgement: j, error: 0, hand: None, frame: closed, pos: self.position(&t, closed) });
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

    fn chart(notes: &[(u32, u64, NoteKind, u8)]) -> Chart {
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: Difficulty::Normal,
            seed: 0,
            tempo: TempoMap::constant(120_000), // 1 beat = 24000 frames
            lead: None,
            windows_ms: None,
            radius: None,
            notes: notes.iter().map(|&(id, tick, kind, col)| Note { id, tick, kind, col, row: 2.0 }).collect(),
        }
    }

    fn aim(j: &Judge, i: usize, frame: i64, hand: Hand) -> Shot {
        let t = j.targets()[i];
        let origin = j.arena.head;
        Shot { frame, hand, ray: Ray { origin, dir: j.position(&t, frame) - origin } }
    }

    #[test]
    fn timing_grades_and_signed_error() {
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 960, NoteKind::Any, 5), (3, 1440, NoteKind::Any, 1)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let ms = |m: i64| m * 48;
        // Normal: Perfect 38, Great 72, Good 110 ms.
        let shots = [aim(&j, 0, 24_000 + ms(10), Hand::Right), aim(&j, 1, 48_000 - ms(60), Hand::Left), aim(&j, 2, 72_000 + ms(100), Hand::Left)];
        j.update(&shots, 0, &mut out);
        let got: Vec<_> = out.iter().map(|o| (o.note_id, o.judgement, o.error)).collect();
        assert_eq!(got, vec![
            (Some(1), Judgement::Perfect, ms(10)),
            (Some(2), Judgement::Great, -ms(60)),
            (Some(3), Judgement::Good, ms(100)),
        ]);
        assert!(j.finished());
    }

    #[test]
    fn misses_expire_only_after_grace_and_late_shot_still_counts() {
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 960, NoteKind::Any, 3)]);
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
        let c = chart(&[(1, 480, NoteKind::Left, 3)]);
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
        let c = chart(&[(5, 480, NoteKind::Any, 3), (4, 480, NoteKind::Any, 3)]);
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
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 600, NoteKind::Any, 3)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        j.radius = 50.0; // make both geometrically eligible
        let mut out = Vec::new();
        j.update(&[aim(&j, 1, 24_000 + 3_500, Hand::Right)], 0, &mut out);
        assert_eq!(out[0].note_id, Some(2));
        assert_eq!(out[0].error, -2_500);
    }

    #[test]
    fn outcome_order_is_independent_of_polling() {
        // Note 1 is missed, note 2 is hit 50 ms late. One coarse poll spanning
        // both deadlines must give the same ordered outcomes as fine polls.
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 600, NoteKind::Any, 5)]);
        let run = |polls: &[i64]| {
            let mut j = Judge::new(&c, RATE, Arena::default());
            let shot = aim(&j, 1, 30_000 + 2_400, Hand::Left); // 50 ms late: Great
            let mut out = Vec::new();
            // Deliver the shot at the first poll at or after its frame + 40 ms.
            let mut sent = false;
            for &now in polls {
                let deliver = !sent && now >= shot.frame + 1_920;
                sent |= deliver;
                j.update(if deliver { std::slice::from_ref(&shot) } else { &[] }, now, &mut out);
            }
            out.iter().map(|o| (o.note_id, o.judgement, o.frame)).collect::<Vec<_>>()
        };
        let fine: Vec<i64> = (0..200).map(|i| i * 533).collect();
        let coarse = [0, 40_000, 100_000];
        let a = run(&fine);
        assert_eq!(a, run(&coarse));
        assert_eq!(a[0].1, Judgement::Miss, "{a:?}");
        assert_eq!(a[1].1, Judgement::Great);
    }

    #[test]
    fn mines() {
        let c = chart(&[(1, 480, NoteKind::Mine, 3), (2, 960, NoteKind::Mine, 6)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        // Shooting a mine well before its time still counts against you.
        j.update(&[aim(&j, 0, 10_000, Hand::Right)], 10_000, &mut out);
        assert_eq!(out[0].judgement, Judgement::MineHit);
        j.update(&[], 200_000, &mut out);
        assert_eq!(out[1].judgement, Judgement::MinePassed);
        assert!(j.finished());
    }

    #[test]
    fn same_edge_scores_identically_regardless_of_poll_time() {
        // The architecture's first question: a delayed render/poll must not
        // change the judgement of a given edge.
        let c = chart(&[(1, 480, NoteKind::Any, 4)]);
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
