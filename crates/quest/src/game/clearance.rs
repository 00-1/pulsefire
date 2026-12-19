//! Distance now, verdict at the beat. The lattice fades at arm's length.
//! A short arrow beside the score stays visible through the head window.

use super::{MeshId, Scene, Vec3, QUAT_ID};
use pulsefire_core::obstacle::{Kind, Obstacle, Tracker};
use pulsefire_core::tempo::{TempoMap, PPQ};

const RESULT_SECS: f64 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Face {
    /// Number of thirds of the requested movement completed.
    Arrow(u8),
    Pass,
    Hit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guide {
    kind: Kind,
    face: Face,
}

#[derive(Default)]
pub(super) struct Clearance {
    // Cache the chart lookup once per obstacle, including practice loops.
    warning: Option<(i64, i64)>,
    pose: Option<(i64, Guide)>,
    result: Option<(i64, f64, Guide)>,
}

impl Clearance {
    pub(super) fn track(&mut self, tracker: &Tracker, tempo: &TempoMap, rate: u32, frame: i64, at: Option<Vec3>) {
        self.pose = None;
        let (Some(o), Some(at)) = (tracker.current(), at) else { return };
        // Contact is on a whole beat. Count back on the tempo map as
        // obstacle_audio does, even across a tempo change or a shuffle.
        let start = match self.warning {
            Some((contact, start)) if contact == o.frame => start,
            _ => {
                let beat = tempo.beat_at_seconds(o.frame as f64 / f64::from(rate)).round() as u64;
                let start = tempo.tick_to_frame(beat.saturating_sub(2) * u64::from(PPQ), rate);
                self.warning = Some((o.frame, start));
                start
            }
        };
        if frame < start {
            return;
        }
        // Once a pose counts, keep all three blocks lit through the
        // crossing even if the head returns or a pause rewinds the beat.
        let lit = if tracker.tracked_clear() == Some(true) || !o.blocks(at) {
            3
        } else {
            let along = at.dot(o.way_out().norm());
            (3.0 * along / o.clear).clamp(0.0, 2.0) as u8
        };
        self.pose = Some((frame, Guide { kind: o.kind, face: Face::Arrow(lit) }));
    }

    pub(super) fn finish(&mut self, o: Obstacle, hit: bool, tracked: bool, t: f64) {
        self.pose = None;
        // An untracked crossing is forgiven but teaches no movement.
        let face = if hit { Face::Hit } else { Face::Pass };
        self.result = tracked.then_some((o.frame, t, Guide { kind: o.kind, face }));
    }

    pub(super) fn guide(&self, frame: i64, t: f64) -> Option<Guide> {
        // Do not take an old pose through a clock gap or a verdict back
        // into the four-beat countdown on resume.
        if let Some((contact, at, result)) = self.result {
            if frame >= contact && (0.0..RESULT_SECS).contains(&(t - at)) {
                return Some(result);
            }
        }
        self.pose.filter(|(f, _)| *f == frame).map(|(_, guide)| guide)
    }
}

const INK: [f32; 4] = [0.008, 0.012, 0.028, 0.0];
const TIP: [f32; 4] = [1.0, 0.94, 0.86, 1.0];
const EMPTY: [f32; 4] = [0.25, 0.32, 0.45, 0.9];
const FILL: [f32; 4] = [0.40, 1.0, 0.74, 1.0];
const GOLD: [f32; 4] = [1.0, 0.78, 0.24, 1.0];
const RED: [f32; 4] = [1.0, 0.18, 0.23, 1.0];

impl Guide {
    pub(super) fn draw(self, scene: &mut Scene, [x, y, z]: [f32; 3], k: f32) {
        // Just outside the life bar, below LOOP and the pace digits.
        // One arrow on the open side. For a duck the pair points down
        // together so neither side looks like an escape.
        let px = 0.075 * k;
        for side in [-1.0, 1.0] {
            let (dx, dy) = match self.kind {
                Kind::WallLeft if side > 0.0 => (side, 0.0),
                Kind::WallRight if side < 0.0 => (side, 0.0),
                Kind::Beam => (0.0, -1.0),
                _ => continue,
            };
            let centre = [x + side * 1.23 * k, y - 0.56 * k, z];
            if !scene.sightlines.guide_fits(centre, 4.0 * px) {
                continue;
            }
            let mut tile = |x: f32, y: f32, width: f32, height: f32, colour| {
                let pos = [centre[0] + x * px, centre[1] + y * px, z + if colour == INK { 0.0 } else { 0.1 * px }];
                scene.push(MeshId::Tile, pos, [width * px, height * px, 1.0], QUAT_ID, colour);
            };
            // Clipped corners. The same dark backing stays put when the
            // arrow gives way to the tick or cross.
            tile(0.0, 0.0, 8.0, 6.0, INK);
            tile(0.0, 0.0, 6.0, 8.0, INK);
            let mut block = |x: f32, y: f32, c| tile(x, y, 1.18, 1.18, c);
            match self.face {
                Face::Arrow(lit) => {
                    for row in -2i32..=2 {
                        let (a, b) = (2.65 - row.abs() as f32, row as f32);
                        block(a * dx - b * dy, a * dy + b * dx, TIP);
                    }
                    for n in 0..3 {
                        let a = -2.95 + 1.45 * f32::from(n);
                        let (size, colour) = if n < lit { (1.12, FILL) } else { (0.62, EMPTY) };
                        tile(a * dx, a * dy, size, size, colour);
                    }
                }
                Face::Pass => {
                    for (x, y) in [(-3, 0), (-2, -1), (-1, -2), (0, -1), (1, 0), (2, 1), (3, 2)] {
                        block(x as f32 * 0.93, y as f32, GOLD);
                    }
                }
                Face::Hit => {
                    for i in -2..=2 {
                        block(i as f32, i as f32, RED);
                        if i != 0 {
                            block(i as f32, -i as f32, RED);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{a, Arena, Chart, HandPose, Play};
    use crate::{obstacle_audio, songbank::Prepared};
    use pulsefire_audio::song::find;
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::geom::v3;
    use pulsefire_core::obstacle::Level;

    const RATE: u32 = 48_000;

    fn crossing(kind: Kind, seated: bool) -> (Play, Obstacle) {
        let chart =
            Chart::parse("pulsefire-chart 1\nsong t\nseed 1\ndifficulty normal\ntempo 0 120\ntap 9600 1 any d2\n").unwrap();
        let mut p = Play::with_arena(&chart, RATE, Arena { seated, ..Arena::default() });
        let o = Obstacle::at(kind, 8 * u64::from(PPQ), &chart.tempo, RATE, seated);
        p.set_obstacles(vec![o]);
        (p, o)
    }

    fn sample(p: &mut Play, f: i64, delta: Option<Vec3>) -> Option<Face> {
        let t = f as f64 / f64::from(p.judge.rate());
        let mut cues = Vec::new();
        let head = p.judge.arena.head;
        p.head_input(f, f, delta.map(|d| a(head + d)), t, &mut cues);
        p.update(f, t, &mut cues);
        p.clearance.guide(f, t).map(|g| g.face)
    }

    #[test]
    fn the_first_arrow_frame_matches_the_sound_in_a_shuffle_and_across_a_tempo_change() {
        let rate = 44_100;
        for (id, speed) in [("second-wind", 75), ("moth-parade", 100)] {
            let song = Prepared::build_at(find(id).unwrap(), rate, speed);
            let chart = song.chart(Difficulty::Normal);
            for obstacles in [Level::Off, Level::Low, Level::Full] {
                let mut p = Play::with_arena(chart, rate, Arena { obstacles, ..Arena::default() });
                p.set_no_fail(true);
                if obstacles == Level::Off {
                    assert!(obstacle_audio::warnings(&song, &p).next().is_none());
                    assert_eq!(sample(&mut p, song.beat_frame(159, rate), Some(Vec3::ZERO)), None);
                    continue;
                }
                if id == "second-wind" {
                    // Warning on beat 159, new BPM on beat 160, contact on 161.
                    p.set_obstacles(vec![Obstacle::at(Kind::Beam, 161 * u64::from(PPQ), &song.tempo, rate, false)]);
                }
                // Slugs ask for a shot, not a move: no arrow.
                let walls = p.pending_obstacles().iter().copied().filter(|o| !o.is_slug()).collect();
                p.set_obstacles(walls);
                let warnings: Vec<_> = obstacle_audio::warnings(&song, &p).map(|e| e.frame).collect();
                assert!(!warnings.is_empty());
                for start in warnings {
                    let o = p.pending_obstacles()[0];
                    assert_eq!(sample(&mut p, start - 1, Some(Vec3::ZERO)), None);
                    assert_eq!(sample(&mut p, start, Some(Vec3::ZERO)), Some(Face::Arrow(0)));
                    assert_eq!(sample(&mut p, o.frame, Some(o.way_out())), Some(Face::Arrow(3)));
                    assert_eq!(sample(&mut p, o.frame + 5000, Some(Vec3::ZERO)), Some(Face::Pass));
                }
                assert!(p.pending_obstacles().is_empty());
            }
        }
    }

    #[test]
    fn a_drifted_rest_and_pause_rewind_keep_the_first_tracked_answer() {
        let (mut p, o) = crossing(Kind::WallLeft, false);
        let drift = o.way_out();
        let rest = p.judge.arena.head + drift;
        // Drift for 20 s, stopping before the obstacle comes into view.
        let mut cues = Vec::new();
        for i in 0..=200 {
            let f = o.frame - (250 - i) * 4800;
            p.head_input(f, f, Some(a(rest)), f as f64 / f64::from(RATE), &mut cues);
        }
        assert_eq!(sample(&mut p, o.frame - 4800, Some(drift)), Some(Face::Arrow(0)));
        assert_eq!(sample(&mut p, o.frame, Some(drift * 2.0)), Some(Face::Arrow(3)));
        assert!(p.clearance.guide(o.frame + 533, 4.01).is_none(), "no stale pose during a clock gap");
        p.replay.record_pause(o.frame);
        // Resume with the display 100 ms behind the trigger. The new
        // pose at the beat cannot replace the old one.
        let mut poll = |frame, t| {
            p.head_input(frame + 4800, frame, Some(a(rest)), t, &mut cues);
            p.update(frame + 4800, t, &mut cues);
            p.clearance.guide(frame, t).map(|g| g.face)
        };
        assert_eq!(poll(o.frame - 96000, 5.0), None);
        assert_eq!(poll(o.frame, 7.0), Some(Face::Arrow(3)));
        assert_eq!(poll(o.frame + 1200, 7.025), Some(Face::Pass));
        assert_eq!(poll(o.frame - 96000, 7.05), None);
        assert_eq!(p.score.obstacles_passed, 1);
    }

    #[test]
    fn movement_lights_only_the_requested_axis_and_last_block_needs_clearance() {
        use Kind::*;
        for (kind, seated, axis) in [
            (WallLeft, false, v3(1., 0., 0.)),
            (WallRight, false, v3(-1., 0., 0.)),
            (Beam, false, v3(0., -1., 0.)),
            (WallLeft, true, v3(1., 0., 0.)),
            (WallRight, true, v3(-1., 0., 0.)),
        ] {
            let (mut p, o) = crossing(kind, seated);
            let limit = if seated { 0.12 } else { 0.18 };
            let start = o.frame - i64::from(RATE);
            assert_eq!(sample(&mut p, start - 1, Some(Vec3::ZERO)), None);
            for (i, (part, lit)) in [(-1., 0), (0., 0), (0.5, 1), (0.99, 2), (1.01, 3), (1.8, 3), (0., 0)].into_iter().enumerate()
            {
                let at = axis * (limit * part) + v3(-axis.y, axis.x, 1.) * 0.3;
                assert_eq!(sample(&mut p, start + i as i64 * 533, Some(at)), Some(Face::Arrow(lit)));
            }
            assert_eq!(sample(&mut p, o.frame - 4800, None), None);
            // Full distance before the window, back in the middle at the beat.
            assert_eq!(sample(&mut p, o.frame, Some(Vec3::ZERO)), Some(Face::Arrow(0)));
            assert_eq!(sample(&mut p, o.frame + 961, Some(o.way_out())), Some(Face::Hit));
            assert_eq!(sample(&mut p, o.frame + 7200, Some(o.way_out())), Some(Face::Hit));
            assert_eq!(p.score.obstacles_hit, 1);
        }
    }

    #[test]
    fn last_legal_duck_gets_a_check_only_after_the_window_and_only_when_tracked() {
        for tracked in [false, true] {
            let (mut p, o) = crossing(Kind::Beam, false);
            let end = p.dodge.closes().unwrap();
            assert_eq!(sample(&mut p, o.frame, tracked.then_some(Vec3::ZERO)), tracked.then_some(Face::Arrow(0)));
            assert_eq!(sample(&mut p, end, tracked.then_some(o.way_out())), tracked.then_some(Face::Arrow(3)));
            assert_eq!(sample(&mut p, end + 1, None), tracked.then_some(Face::Pass));
            assert_eq!(sample(&mut p, end + 9600, None), tracked.then_some(Face::Pass));
            assert_eq!(p.score.obstacles_passed, 1);
            assert_eq!(sample(&mut p, end + 19200, None), None);
        }
    }

    #[test]
    fn the_score_plane_shows_a_pair_for_duck_and_one_arrow_on_the_open_side() {
        for (kind, side) in [(Kind::WallLeft, 1), (Kind::WallRight, -1), (Kind::Beam, 0)] {
            let (mut p, o) = crossing(kind, false);
            let f = o.frame - 480;
            sample(&mut p, f, Some(o.way_out()));
            let mut sc = Scene::default();
            for (calm, live) in [(false, true), (true, true), (true, false)] {
                sc.clear();
                p.view.reduce_motion = calm;
                p.build_scene_with(f, f as f64 / f64::from(RATE), 7.98, None, live, &[HandPose::default(); 2], &mut sc);
                let tips = sc.lists[MeshId::Tile as usize].iter().filter(|i| i.color == TIP).collect::<Vec<_>>();
                let count = if !live {
                    0
                } else if side == 0 {
                    2
                } else {
                    1
                };
                assert_eq!(tips.len(), 5 * count);
                for tip in tips.chunks_exact(5) {
                    let point = tip[2].pos;
                    if side == 0 {
                        assert!(point[1] < tip[0].pos[1]);
                    } else {
                        assert!(point[0] * side as f32 > tip[0].pos[0] * side as f32);
                        assert!(point[0] * side as f32 > 0.);
                    }
                }
                assert_eq!(sc.lists[MeshId::Tile as usize].iter().filter(|i| i.color == FILL).count(), 3 * count);
            }
        }
    }
}
