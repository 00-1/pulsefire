//! Where the head rests between obstacles (GAME_DESIGN §2, Obstacles).
//!
//! Over a song a standing player drifts. Measured from the place at the
//! start, a lean towards the drift would need less movement and a lean away
//! more. Between obstacles small shifts start with a four-second time constant.
//! A sustained change of stance can also settle during a long approach.
//! The last second stays fixed. Drawing and judging use the same offset.

use pulsefire_core::geom::{v3, Vec3};
use pulsefire_core::obstacle::{Obstacle, VIEW_M};
use pulsefire_core::replay::{head_at, PoseSample};

use pulsefire_core::judge::{Input, InputKind};
use super::neck::Head;
use super::Play;

/// Seconds for the resting place to cover 63% of the way to the head.
pub(crate) const FOLLOW_SECS: f32 = 4.0;
/// A longer gap between tracked frames (a stall, lost tracking) counts as
/// this long, so the place never jumps.
const MAX_STEP_SECS: f64 = 0.1;

/// Keep just over two seconds of level head positions at 10 Hz. Together
/// with the final 1.1 s lock this protects a three-second early dodge.
#[derive(Clone, Copy, Debug, Default)]
struct Stance {
    samples: [Vec3; 22],
    elapsed: f32,
}

impl Stance {
    fn observe(&mut self, head: Vec3, dt: f32) {
        self.elapsed += dt;
        if self.elapsed >= 0.1 {
            self.elapsed -= 0.1;
            self.samples.rotate_left(1);
            self.samples[21] = head;
        }
    }

    /// Follow only the part of the displacement held throughout the window.
    /// A fresh duck on top of a lean or a change of height stays a duck.
    fn step(&self, at: &mut f32, axis: impl Fn(Vec3) -> f32, head: f32, dt: f32, visible: bool, settling: &mut bool) {
        let delta = head - *at;
        let held = self.samples.iter().fold(delta, |d, &s| {
            let diff = axis(s) - *at;
            if d > 0.0 { d.min(diff.max(0.0)) } else { d.max(diff.min(0.0)) }
        });
        // Preserve the old slow drift and its freeze for small movements.
        *settling = held.abs() >= if *settling { 0.002 } else { 0.08 };
        if *settling {
            *at += held * (1.0 - (-dt / 0.20).exp());
        } else if !visible && delta.abs() < 0.08 {
            *at += delta * (1.0 - (-dt / FOLLOW_SECS).exp());
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Rest {
    /// From the arena's head origin, metres. Forward is ignored.
    offset: Vec3,
    stance: Stance,
    settling: [bool; 2],
    low: f32,
    locked_until: Option<i64>,
    legacy: Vec3,
    watch_choice: Option<(i64, bool)>,
    last_t: Option<f64>,
    /// The tracked head relative to the arena's head origin.
    rel: Option<Head>,
}

impl Rest {
    pub(crate) fn offset(&self) -> Vec3 {
        if self.watch_choice.is_some_and(|(_, old)| old) { self.legacy } else { self.offset }
    }

    /// The head as `o` judges it (`Head::for_obstacle`), from its resting
    /// place, after the last `follow`; None while untracked.
    pub(crate) fn head(&self, o: Option<&Obstacle>) -> Option<Vec3> {
        self.rel.map(|r| r.moved(-self.offset()).for_obstacle(o))
    }

    fn track(&mut self, rel: Option<Head>, t: f64, visible: bool, locked: bool) {
        self.rel = rel;
        let Some(Head { level: rel, .. }) = rel else {
            self.last_t = None;
            self.stance.samples.fill(self.offset);
            self.stance.elapsed = 0.0;
            self.settling = [false; 2];
            self.low = 0.0;
            return;
        };
        let dt = self.last_t.map_or(0.0, |l| (t - l).clamp(0.0, MAX_STEP_SECS)) as f32;
        self.last_t = Some(t);
        if dt <= 0.0 {
            return;
        }
        self.low = if rel.y <= -0.35 { self.low + dt } else { 0.0 };
        self.stance.observe(rel, dt);
        if !locked {
            self.stance.step(&mut self.offset.x, |v| v.x, rel.x, dt, visible, &mut self.settling[0]);
            self.stance.step(&mut self.offset.y, |v| v.y, rel.y, dt, visible, &mut self.settling[1]);
        }
    }
}

impl Play {
    pub(crate) fn sitting(&self) -> bool {
        !self.judge.arena.seated && self.rest.low >= 4.0
    }

    pub(super) fn follow_head(&mut self, head: Option<Head>, t: f64, frame: i64) {
        let next = self.pending_obstacles().first().copied();
        let visible = next.is_some_and(|o| o.distance(frame, self.rate) <= VIEW_M);
        // Keep the lock through a pause rewind until this crossing is decided.
        let locked = next.is_some_and(|o| {
            self.rest.locked_until == Some(o.frame) || o.frame.saturating_sub(frame) <= i64::from(self.rate) * 11 / 10
        });
        self.rest.locked_until = next.filter(|_| locked).map(|o| o.frame);
        self.rest.track(head, t, visible, locked);
    }

    /// Old files have no stance version. Compare the recorded relative head
    /// with the raw pose at the same crossing to recognise the old freeze.
    /// Decide once at approach, never by moving the edge during judgement.
    pub(crate) fn watch_head(&mut self, frame: i64, track: &[PoseSample], inputs: &[Input]) {
        let origin = self.judge.arena.head;
        let rate = self.rate;
        let pose = |f| head_at(track, f, rate).map(|s| Head::new([s.pos.x, s.pos.y, s.pos.z], s.rot, origin));
        let head = pose(frame);
        let t = frame as f64 / f64::from(rate);
        let next = self.pending_obstacles().first().copied().filter(|o| o.distance(frame, rate) <= VIEW_M);
        if let Some(o) = next {
            if self.rest.watch_choice.map(|c| c.0) != Some(o.frame) {
                let old = inputs.iter().find(|i| i.kind == InputKind::Head && i.frame.abs_diff(o.frame) <= u64::from(rate) / 10)
                    .and_then(|i| Some(pose(i.frame)?.for_obstacle(Some(&o)) - (i.ray.origin - origin)))
                    .is_some_and(|offset| (offset - self.rest.legacy).len() < 0.002);
                self.rest.watch_choice = Some((o.frame, old));
            }
        } else {
            self.rest.watch_choice = None;
            if let (Some(h), Some(last)) = (head, self.rest.last_t) {
                let dt = (t - last).clamp(0.0, MAX_STEP_SECS) as f32;
                let delta = v3(h.level.x, h.level.y, 0.0) - self.rest.legacy;
                self.rest.legacy = self.rest.legacy + delta * (1.0 - (-dt / FOLLOW_SECS).exp());
            }
        }
        self.follow_head(head, t, frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rest: &mut Rest, rel: Vec3, from: f64, secs: f64, hold: bool) {
        let mut t = from;
        while t <= from + secs {
            rest.track(Some(Head { eye: rel, level: rel }), t, hold, hold);
            t += 1.0 / 90.0;
        }
    }

    #[test]
    fn follows_slow_drift_and_ignores_forward() {
        let mut r = Rest::default();
        run(&mut r, v3(0.1, -0.05, 0.3), 0.0, 20.0, false);
        let o = r.offset();
        assert!((o.x - 0.1).abs() < 0.002 && (o.y + 0.05).abs() < 0.002, "{o:?}");
        assert_eq!(o.z, 0.0);
    }

    #[test]
    fn a_one_second_lean_barely_moves_it() {
        let mut r = Rest::default();
        run(&mut r, v3(0.3, 0.0, 0.0), 0.0, 1.0, false);
        assert!(r.offset().x < 0.3 * 0.25, "{:?}", r.offset());
    }

    #[test]
    fn holds_still_while_locked() {
        let mut r = Rest::default();
        run(&mut r, v3(0.1, 0.0, 0.0), 0.0, 20.0, false);
        let before = r.offset();
        run(&mut r, v3(-0.3, -0.3, 0.0), 20.0, 5.0, true);
        assert_eq!(r.offset(), before);
    }

    #[test]
    fn the_head_is_measured_from_the_resting_place() {
        let mut r = Rest::default();
        assert_eq!(r.head(None), None);
        run(&mut r, v3(0.1, 0.0, 0.0), 0.0, 20.0, false);
        let h = v3(0.3, -0.1, 0.2);
        r.track(Some(Head { eye: h, level: h }), 20.1, true, true);
        let h = r.head(None).unwrap();
        assert!((h.x - (0.3 - r.offset().x)).abs() < 1e-6 && (h.y + 0.1 - r.offset().y).abs() < 1e-6, "{h:?}");
        r.track(None, 20.2, true, true);
        assert_eq!(r.head(None), None, "untracked");
    }

    #[test]
    fn a_stall_or_lost_tracking_cannot_make_it_jump() {
        let mut r = Rest::default();
        let (zero, out) = (Head { eye: Vec3::ZERO, level: Vec3::ZERO }, Head { eye: v3(0.4, 0.0, 0.0), level: v3(0.4, 0.0, 0.0) });
        r.track(Some(zero), 0.0, false, false);
        r.track(Some(out), 30.0, false, false);
        assert!(r.offset().x < 0.4 * 0.03, "{:?}", r.offset());
        r.track(None, 31.0, false, false);
        r.track(Some(out), 60.0, false, false);
        assert!(r.offset().x < 0.4 * 0.03, "first frame after tracking returns sets no step");
        // Time going back (a rewind) moves nothing.
        let o = r.offset();
        r.track(Some(out), 50.0, false, false);
        assert_eq!(r.offset(), o);
    }
}

#[cfg(test)]
mod watch_tests {
    use super::*;
    use crate::game::{HandPose, Play};
    use crate::math::QUAT_ID;
    use crate::obstacles;
    use pulsefire_audio::song::{find, Song};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::judge::Arena;
    use pulsefire_core::obstacle::{Level, Obstacle};
    use pulsefire_core::replay::Replay;

    const RATE: u32 = 48_000;

    /// A standing player who drifts up to 12 cm over the song and leans
    /// clear of every other wall and beam, at 90 Hz. Per obstacle: where the
    /// head rested and whether its edge was out, just before its beat.
    fn live(lean: impl Fn(usize) -> bool) -> (Replay, Vec<Obstacle>, Vec<(Vec3, bool)>) {
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        let mut p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
        p.set_no_fail(true);
        let list: Vec<Obstacle> = p.judge.obstacles().list().iter().copied().filter(|o| !o.is_slug()).collect();
        assert!(list.len() >= 4, "walls and beams to dodge: {}", list.len());
        let end = list.last().unwrap().frame + i64::from(RATE);
        let mut seen = vec![(Vec3::ZERO, false); list.len()];
        let mut cues = Vec::new();
        for i in 0.. {
            let f = i * i64::from(RATE) / 90;
            if f > end {
                break;
            }
            let t = f as f64 / f64::from(RATE);
            let sway = v3(0.12 * (t * 0.04).sin() as f32, 0.04 * (t * 0.03).sin() as f32, 0.0);
            let near = list.iter().position(|o| (o.frame - f).abs() < i64::from(RATE) * 6 / 10);
            let out = near.filter(|&k| lean(k)).map_or(Vec3::ZERO, |k| list[k].way_out());
            let head = HandPose { pos: crate::game::a(p.judge.arena.head + sway + out), rot: QUAT_ID, valid: true };
            p.head_input(f, f, Some(head.pos), t, &mut cues);
            p.update(f, t, &mut cues);
            p.record_pose(f, &[HandPose::default(); 2], &head);
            if let Some(k) = list.iter().position(|o| o.frame > f && o.frame - f <= i64::from(RATE) / 90 + 1) {
                seen[k] = (p.rest.offset(), obstacles::edge_out(&list[k], p.rest.head(Some(&list[k]))) > 0.0);
            }
        }
        (Replay::from_bytes(&p.replay.to_bytes()).unwrap(), list, seen)
    }

    #[test]
    fn watch_rests_the_head_where_it_rested_live() {
        let (saved, list, seen) = live(|k| k % 2 == 0);
        assert!(seen.iter().any(|s| s.0.len() > 0.05), "the head drifted: {seen:?}");
        assert!(seen.iter().enumerate().all(|(k, s)| s.1 == (k % 2 == 0)), "live edge out for the leans only: {seen:?}");
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        // Watched at 72 and 120 Hz, from the 50 Hz pose track.
        for hz in [72, 120] {
            let mut w = Play::with_arena(&chart, RATE, saved.arena());
            let (mut next, mut cues) = (0, Vec::new());
            let mut got = vec![None; list.len()];
            for i in 0.. {
                let f = i * i64::from(RATE) / hz;
                if f > list.last().unwrap().frame + i64::from(RATE) {
                    break;
                }
                w.watch(&saved.inputs, &mut next, f, f as f64 / f64::from(RATE), &mut cues);
                w.watch_head(f, &saved.poses, &saved.inputs);
                if let Some(k) = list.iter().position(|o| o.frame > f && o.frame - f <= i64::from(RATE) / hz + 1) {
                    got[k] = Some((w.rest.offset(), obstacles::edge_out(&list[k], w.rest.head(Some(&list[k]))) > 0.0));
                }
            }
            for (k, (s, g)) in seen.iter().zip(&got).enumerate() {
                let g = g.expect("watched up to the beat");
                assert!((g.0 - s.0).len() < 0.003, "{hz} Hz, obstacle {k}: rested at {:?}, live {:?}", g.0, s.0);
                assert_eq!(g.1, s.1, "{hz} Hz, obstacle {k}: the edge as it was live");
            }
            assert_eq!((w.score.obstacles_passed, w.score.obstacles_hit), (saved.play_back(&chart).unwrap().0.obstacles_passed, saved.play_back(&chart).unwrap().0.obstacles_hit));
        }
    }

    #[test]
    fn watch_without_a_head_track_keeps_the_start() {
        let (mut saved, list, _) = live(|_| true);
        saved.poses.clear();
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        let mut w = Play::with_arena(&chart, RATE, saved.arena());
        for f in (0..list[2].frame).step_by(RATE as usize / 90) {
            w.watch_head(f, &saved.poses, &saved.inputs);
        }
        assert_eq!((w.rest.offset(), w.rest.head(None)), (Vec3::ZERO, None));
    }

    #[test]
    fn early_ducks_and_leans_survive_a_change_of_stance() {
        use pulsefire_core::obstacle::Kind;
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        let mut seed = 71_u32;
        for hz in [72, 90, 120] {
            for kind in [Kind::Beam, Kind::WallLeft, Kind::WallRight] {
                for early in [false, true] {
                    let mut p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
                    let o = Obstacle { kind, frame: 10 * i64::from(RATE), speed: 2.0, clear: 0.18 };
                    p.set_obstacles(vec![o]);
                    let mut frozen = None;
                    let mut cues = Vec::new();
                    let mut t = 0.0;
                    p.set_no_fail(true);
                    while t <= 10.6 {
                        let f = (t * f64::from(RATE)) as i64;
                        let out = if early && t >= 7.0 { o.way_out() } else { Vec3::ZERO };
                        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                        let noise = seed as f32 / u32::MAX as f32 - 0.5;
                        let drift = v3(0.4, -0.5, 0.0) * (t as f32 / 2.0).min(1.0);
                        let pos = p.judge.arena.head + drift + out + v3(noise, -noise, 0.0) * 0.02;
                        p.head_input(f, f, Some(crate::game::a(pos)), t, &mut cues);
                        if (9.0..=10.02).contains(&t) {
                            assert_eq!(*frozen.get_or_insert(p.rest.offset()), p.rest.offset());
                        }
                        p.update(f, t, &mut cues);
                        t += (1.0 + f64::from(noise) * 0.4) / f64::from(hz);
                    }
                    assert_eq!(p.score.obstacles_passed, u32::from(early), "{hz} {kind:?}");
                    assert_eq!(p.score.obstacles_hit, u32::from(!early));
                }
            }
        }
    }

    #[test]
    fn watch_distinguishes_old_and_new_stances() {
        use pulsefire_core::obstacle::Kind;
        let chart = Song::generate(find("ember-relay").unwrap()).chart(Difficulty::Normal);
        let arena = Arena { obstacles: Level::Full, ..Arena::default() };
        let o = Obstacle { kind: Kind::Beam, frame: 6 * i64::from(RATE), speed: 3.0, clear: 0.18 };
        let mut live = Play::with_arena(&chart, RATE, arena);
        live.set_obstacles(vec![o]);
        let mut cues = Vec::new();
        for i in 0..=7 * 72 {
            let f = i * i64::from(RATE) / 72;
            let t = i as f64 / 72.0;
            let pos = crate::game::a(arena.head + v3(0.0, -0.5, 0.0));
            live.head_input(f, f, Some(pos), t, &mut cues);
            live.update(f, t, &mut cues);
            live.record_pose(f, &[HandPose::default(); 2], &HandPose { pos, rot: QUAT_ID, valid: true });
        }
        assert!(live.sitting());
        let mut saved = Replay::from_bytes(&live.replay.to_bytes()).unwrap();
        for old in [false, true] {
            if old {
                // The original rest was frozen from frame zero for this beam.
                for i in saved.inputs.iter_mut().filter(|i| i.kind == InputKind::Head) {
                    i.ray.origin.y = arena.head.y - 0.5;
                }
            }
            let mut w = Play::with_arena(&chart, RATE, arena);
            w.set_obstacles(vec![o]);
            let mut next = 0;
            for i in 0..=7 * 120 {
                let f = i * i64::from(RATE) / 120;
                w.watch(&saved.inputs, &mut next, f, i as f64 / 120.0, &mut cues);
                w.watch_head(f, &saved.poses, &saved.inputs);
                if i == 119 * 6 {
                    assert_eq!(!o.blocks(w.rest.head(Some(&o)).unwrap()), old);
                }
            }
            assert_eq!(w.score.obstacles_passed, u32::from(old));
            assert_eq!(w.score.obstacles_hit, u32::from(!old));
        }
    }

    #[test]
    fn staying_put_across_whole_runs() {
        use pulsefire_core::obstacle::Kind;
        use pulsefire_game::tutorial::{Stage, Tutorial};

        fn count(mut p: Play, shift: Vec3, counts: &mut [usize; 4]) {
            p.set_no_fail(true);
            let last = p.judge.obstacles().list().last().unwrap().frame;
            let mut cues = Vec::new();
            for i in 0.. {
                assert!(i < 72 * 600);
                let f = i * i64::from(RATE) / 72;
                let t = i as f64 / 72.0;
                let pos = p.judge.arena.head + shift * (t as f32 * 2.0).min(1.0);
                let before = p.dodge.current().copied().zip(p.dodge.tracked_clear());
                let index = p.dodge.next_index();
                p.head_input(f, f, Some(crate::game::a(pos)), t, &mut cues);
                if let Some((o, passed)) = before.filter(|(o, _)| !o.is_slug() && p.dodge.next_index() != index) {
                    assert!(!passed || t < 3.9, "stationary pass at {t}: {o:?}");
                    let k = if o.kind == Kind::Beam { 0 } else { 2 };
                    counts[k] += usize::from(passed);
                    counts[k + 1] += 1;
                }
                p.update(f, t, &mut cues);
                cues.clear();
                if f > last && p.finished() {
                    break;
                }
            }
        }

        let arena = Arena { obstacles: Level::Full, ..Arena::default() };
        let mut lesson = Tutorial::new(true);
        while lesson.stage() != Stage::Dodge {
            lesson.finish(&pulsefire_core::score::ScoreState::new(Difficulty::Easy, true), 0.0);
        }
        for d in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
            let mut counts = [0; 4];
            for spec in pulsefire_audio::song::CATALOGUE.into_iter().skip(1) {
                let chart = Song::generate(spec).chart(d);
                for x in [-0.4, 0.4] {
                    count(Play::with_arena(&chart, RATE, arena), v3(x, -0.5, 0.0), &mut counts);
                }
            }
            eprintln!("{d:?} {counts:?}");
            assert!(counts[1] > 0 && counts[3] > 0);
            assert!(counts[0] <= 2 && counts[2] <= 3);
        }
        let mut counts = [0; 4];
        for x in [-0.4, 0.4] {
            let mut p = Play::with_arena(&lesson.chart(0), RATE, Arena { obstacles: Level::Off, ..arena });
            p.set_obstacles(lesson.obstacles(0, RATE, false));
            count(p, v3(x, -0.5, 0.0), &mut counts);
        }
        assert_eq!(counts, [0, 2, 1, 4]);
    }
}
