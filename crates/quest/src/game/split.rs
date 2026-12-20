//! A splitter's two mites ride on it until its beat (GAME_DESIGN §2), and
//! the splitter draws them on its shoulders. Once it is decided early (a hit
//! inside the early window, or a pause rewind back before the beat) each
//! mite draws itself on the shoulder it rode on, so they never vanish and
//! then pop out of thin air on the beat.
//!
//! While they ride, each mite sits on the shoulder it will fly out from,
//! and the first one to shoot is the larger: the player reads the order
//! and both sides before the hit. On the beat each leaves from that
//! shoulder at its riding size and eases to its own place and size on the
//! judge's own curve, so it never snaps into the splitter's middle first.

use super::*;
use pulsefire_core::judge::SHARD_FLIGHT;

/// Size of the mite shot first, and of the one shot after it, as shares of
/// the splitter's shell.
pub(super) const FIRST_MITE: f32 = 0.56;
pub(super) const SECOND_MITE: f32 = 0.4;
/// How far out on the shoulder a riding mite sits, as shares of the shell.
const SHOULDER_OUT: f32 = 0.95;
const SHOULDER_UP: f32 = 0.3;
const SHOULDER_FORWARD: f32 = 0.35;

impl Play {
    /// Target `i` is drawn by an earlier part of its note: an armoured
    /// one's next hit, or a mite still riding on its pending splitter.
    pub(super) fn drawn_by_another(&self, i: usize, frame: i64) -> bool {
        let tg = self.judge.targets()[i];
        match tg.form {
            Form::Armour { .. } => self.before(i).is_some(),
            Form::Shard { .. } => frame < tg.arrive && self.splitter_of(&tg).is_some_and(|k| self.judge.state(k) == TargetState::Pending),
            _ => false,
        }
    }

    /// The splitter mite `tg` rode on: the part of its note on the frame
    /// it arrives with (targets are sorted by frame).
    fn splitter_of(&self, tg: &Target) -> Option<usize> {
        let t = self.judge.targets();
        let from = t.partition_point(|s| s.frame < tg.arrive);
        (from..t.len()).take_while(|&k| t[k].frame == tg.arrive).find(|&k| t[k].id == tg.id && t[k].form == Form::Splitter)
    }

    /// Mite `tg`, drawn on its own at `pos` with `size`: until its
    /// splitter's beat it sits on that one's shoulder at its riding size,
    /// then leaves from there on the judge's ease, both gone by the time
    /// it stops (before its window opens). Drawing only: the judge never
    /// sees it.
    pub(super) fn off_seat(&self, tg: &Target, frame: i64, pos: [f32; 3], size: f32) -> ([f32; 3], f32) {
        let Form::Shard { first } = tg.form else { return (pos, size) };
        let flight = SHARD_FLIGHT * (tg.frame - tg.arrive).max(1) as f32;
        let k = 1.0 - ((frame - tg.arrive).max(0) as f32 / flight).min(1.0);
        let w = k * k;
        if w <= 0.0 {
            return (pos, size);
        }
        let Some(i) = self.splitter_of(tg) else { return (pos, size) };
        // The splitter's size as this mite is seen (FADE, a fail dissolve).
        let whole = size / tg.radius_scale.max(1e-3);
        let (o, seat) = self.shoulders(i, self.face_head(pos), whole)[usize::from(!first)];
        ([pos[0] + o[0] * w, pos[1] + o[1] * w, pos[2] + o[2] * w], size + (seat - size) * w)
    }

    /// Where splitter `i`'s riding mites sit, as offsets from its centre in
    /// the world, and their sizes: first the mite shot first. Each is on
    /// the side its flight leaves towards, read in the splitter's own frame
    /// `face`, so MIRROR and tilted pairs keep it true.
    pub(super) fn shoulders(&self, i: usize, face: Quat, size: f32) -> [([f32; 3], f32); 2] {
        let t = self.judge.targets();
        let right = math::quat_rotate(face, [1.0, 0.0, 0.0]);
        let up = math::quat_rotate(face, [0.0, 1.0, 0.0]);
        let head = t[i].bearing;
        // Parts of one note are seconds apart at most: few targets between.
        let lim = t[i].frame + 4 * i64::from(self.rate);
        let side = |first: bool, fallback: f32| -> [f32; 2] {
            let found = t[i + 1..].iter().take_while(|s| s.frame <= lim).find(|s| s.id == t[i].id && s.form == Form::Shard { first });
            let d = found.map_or([0.0; 3], |s| [s.bearing.x - head.x, s.bearing.y - head.y, s.bearing.z - head.z]);
            let xy = [dot3(d, right), dot3(d, up)];
            let len = (xy[0] * xy[0] + xy[1] * xy[1]).sqrt();
            if len > 1e-5 { [xy[0] / len, xy[1] / len] } else { [fallback, 0.0] }
        };
        let at = |xy: [f32; 2]| math::quat_rotate(face, [xy[0] * SHOULDER_OUT * size, (SHOULDER_UP + xy[1] * SHOULDER_OUT) * size, SHOULDER_FORWARD * size]);
        [(at(side(true, 1.0)), FIRST_MITE * size), (at(side(false, -1.0)), SECOND_MITE * size)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enemies::bodies;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    /// A splitter on beat 2 at 120 BPM (frame 48 000), mites an eighth apart.
    fn splitter() -> Play {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nsplit 960 1 any d2 step=240 dir=+1,+0\n";
        Play::new(&Chart::parse(src).unwrap(), RATE, HEAD)
    }

    /// Bodies drawn within half a shell of where target `i` is at `frame`.
    fn near(p: &Play, i: usize, frame: i64) -> usize {
        let at = a(p.judge.position(&p.judge.targets()[i], frame));
        let r = p.judge.radius * 0.5;
        let mut sc = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut sc);
        bodies(&sc).filter(|b| (0..3).map(|k| (b.pos[k] - at[k]).powi(2)).sum::<f32>().sqrt() < r).count()
    }

    fn hit_head(p: &mut Play, frame: i64) {
        let at = a(p.judge.position(&p.judge.targets()[0], frame));
        let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, 10.0, &mut cues);
        p.update(frame, 10.0, &mut cues);
        assert_ne!(p.judge.state(0), TargetState::Pending, "head decided");
        assert!(matches!(p.outcomes()[0].judgement, Judgement::Perfect | Judgement::Great), "{:?}", p.outcomes()[0].judgement);
    }

    #[test]
    fn a_flinch_does_not_move_the_riders_as_they_leave() {
        let mut p = splitter();
        let head = p.judge.targets()[0].frame;
        let at = a(p.judge.position(&p.judge.targets()[0], head));
        // Something beside it is hit just before its beat.
        p.startle([at[0] + 0.6, at[1], at[2]], startle::REACH, 10.0 - 0.04);
        let mites = |frame| {
            let mut sc = Scene::default();
            p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut sc);
            let r = p.judge.radius;
            let out = |p: &[f32; 4]| (0..3).map(|k| (p[k] - at[k]).powi(2)).sum::<f32>().sqrt() > 0.3 * r;
            let mut x: Vec<[f32; 4]> = bodies(&sc).map(|b| b.pos).filter(out).collect();
            x.sort_by(|a, b| a[0].total_cmp(&b[0]));
            x
        };
        let (rides, leaves) = (mites(head - 1), mites(head));
        assert_eq!((rides.len(), leaves.len()), (2, 2));
        for (a, b) in rides.iter().zip(&leaves) {
            for k in 0..3 {
                assert!((a[k] - b[k]).abs() < 1e-3, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn mites_ride_on_the_whole_splitter() {
        let p = splitter();
        let head = p.judge.targets()[0].frame;
        assert_eq!(p.judge.targets()[1].form, Form::Shard { first: true });
        for f in [head - 30_000, head - 1_000] {
            assert!(p.drawn_by_another(1, f) && p.drawn_by_another(2, f), "the splitter draws both");
        }
        assert!(!p.drawn_by_another(1, head + 1) && !p.drawn_by_another(2, head + 1), "parted on the beat");
    }

    /// Where target `i` is drawn at `frame`, and how big.
    fn seen(p: &Play, i: usize, frame: i64) -> ([f32; 3], f32) {
        let tg = p.judge.targets()[i];
        let TargetView { pos, size, .. } = p.target_view(&tg, frame, 1.0, || [0.0; 3]).unwrap();
        (pos, size)
    }

    fn gap(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
    }

    /// Where the splitter carries its mites at `frame`, and their sizes:
    /// first the mite shot first.
    fn seats(p: &Play, frame: i64) -> [([f32; 3], f32); 2] {
        let (at, size) = seen(p, 0, frame);
        p.shoulders(0, p.face_head(at), size).map(|(o, s)| ([at[0] + o[0], at[1] + o[1], at[2] + o[2]], s))
    }

    /// Bodies drawn within `r` of `at`.
    fn bodies_at(p: &Play, frame: i64, at: [f32; 3], r: f32) -> usize {
        let mut sc = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut sc);
        bodies(&sc).filter(|b| gap([b.pos[0], b.pos[1], b.pos[2]], at) < r).count()
    }

    #[test]
    fn each_mite_leaves_from_the_shoulder_it_rode_on_and_grows_as_it_crosses() {
        for dir in ["+1,+0", "-0.8,+0.6"] {
            for calm in [false, true] {
                let mut p = splitter_towards(dir);
                p.view.reduce_motion = calm;
                let head = p.judge.targets()[0].frame;
                let whole = p.judge.radius;
                let rode = seats(&p, head - 1);
                for (at, _) in rode {
                    assert_eq!(bodies_at(&p, head - 1, at, whole * 0.15), 1, "a mite on each shoulder ({dir}, calm {calm})");
                }
                // Not shot yet on its beat: the riders have left, and the
                // splitter draws no second copy of either.
                for (at, _) in rode {
                    assert_eq!(bodies_at(&p, head, at, whole * 0.15), 1, "one body per shoulder before the shot ({dir}, calm {calm})");
                }
                hit_head(&mut p, head);
                for i in [1, 2] {
                    let (seat, rider) = rode[i - 1];
                    // On the beat it is where it rode, at the size it rode at,
                    // and the splitter no longer draws a copy of it.
                    let (at, size) = seen(&p, i, head);
                    assert!(gap(at, seat) < 0.01 * whole, "mite {i} leaves its shoulder ({dir}, calm {calm})");
                    assert!((size - rider).abs() < 0.01 * whole, "riding size {size} {rider}");
                    assert_eq!(bodies_at(&p, head, seat, whole * 0.15), 1, "one body on shoulder {i}");
                    // It moves smoothly over the crossing: no jump between frames.
                    let shard = p.judge.targets()[i];
                    let mut last = seen(&p, i, head - 1);
                    for f in (head..shard.frame).step_by(48) {
                        let now = seen(&p, i, f);
                        assert!(gap(now.0, last.0) < 0.05 && (now.1 - last.1).abs() < 0.01, "mite {i} frame {f}: {last:?} to {now:?}");
                        last = now;
                    }
                    // Stopped before its window opens: drawn where it is judged, at its own size.
                    let stop = head + (SHARD_FLIGHT * (shard.frame - head) as f32).ceil() as i64 + 1;
                    assert!(stop < shard.frame - p.judge.windows.good, "stops before its window");
                    let (pos, size) = seen(&p, i, stop);
                    assert!(gap(pos, p.seen_at(&shard, stop)) < 1e-4, "mite {i} on its judged spot");
                    assert!((size - whole * shard.radius_scale).abs() < 1e-4);
                }
            }
        }
    }

    #[test]
    fn an_early_hit_leaves_both_mites_on_their_shoulders_until_they_part() {
        let mut p = splitter();
        let head = p.judge.targets()[0].frame;
        // 25 ms early: inside the window, before the mites part.
        let shot = head - 1_200;
        hit_head(&mut p, shot);
        let r = p.judge.radius * 0.15;
        for f in [shot + 1, head - 400, head - 1] {
            assert!(!p.drawn_by_another(1, f) && !p.drawn_by_another(2, f), "frame {f}");
            // Where the splitter would carry them, had it not been hit.
            let rode = seats(&p, f);
            for i in [1, 2] {
                let (at, size) = seen(&p, i, f);
                assert!(gap(at, rode[i - 1].0) < 0.01 && (size - rode[i - 1].1).abs() < 1e-4, "mite {i} stays on its shoulder at frame {f}");
                assert_eq!(bodies_at(&p, f, at, r), 1, "frame {f}");
            }
        }
        // After the beat they cross to their own sides.
        let apart = head + 4_800;
        assert_eq!((near(&p, 1, apart), near(&p, 2, apart)), (1, 1));
    }

    #[test]
    fn after_a_rewind_the_mites_fly_in_on_the_splitters_shoulders() {
        for calm in [false, true] {
            let mut p = splitter();
            p.view.reduce_motion = calm;
            let head = p.judge.targets()[0].frame;
            hit_head(&mut p, head);
            // A resume replays the beats before the pause as a count-in.
            let f = head - RATE as i64 / 2;
            let (lead, mite) = (p.judge.position(&p.judge.targets()[0], f), p.judge.position(&p.judge.targets()[1], f));
            assert!((lead - mite).len() < 1e-4, "the mite is on the splitter's path");
            assert!((mite - p.judge.arena.head).len() > p.judge.arena.strike + 1.0, "still on its way in");
            for (i, (seat, rider)) in [1, 2].into_iter().zip(seats(&p, f)) {
                let (at, size) = seen(&p, i, f);
                assert!(gap(at, seat) < 0.01 && (size - rider).abs() < 1e-4, "mite {i} on its shoulder (calm {calm})");
                assert_eq!(bodies_at(&p, f, at, p.judge.radius * 0.15), 1, "reduce motion {calm}");
            }
        }
    }

    /// A splitter on beat 2 whose first mite flies out along `dir`.
    fn splitter_towards(dir: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nsplit 960 1 any d2 step=240 dir={dir}\n");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    /// The riding mites drawn at `frame`, as (offset from the splitter, size).
    fn riding(p: &Play, frame: i64) -> Vec<([f32; 3], f32)> {
        let at = p.seen_at(&p.judge.targets()[0], frame);
        let mut sc = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut sc);
        sc.lists[crate::mesh::BASE_MESHES + Species::Mite as usize]
            .iter()
            .map(|b| ([b.pos[0] - at[0], b.pos[1] - at[1], b.pos[2] - at[2]], b.scale[2]))
            .filter(|(o, _)| dot3(*o, *o).sqrt() > 1e-3 && dot3(*o, *o).sqrt() < 2.0 * p.judge.radius)
            .collect()
    }

    #[test]
    fn riding_mites_sit_on_the_side_they_fly_to_and_the_first_is_larger() {
        for dir in ["+1,+0", "-1,+0", "+0.8,+0.6", "-0.8,-0.6", "+0.8,-0.6"] {
            for calm in [false, true] {
                let mut p = splitter_towards(dir);
                p.view.reduce_motion = calm;
                let t = p.judge.targets();
                let head = t[0].frame;
                let end = |k: usize| a(p.judge.position(&t[k], t[k].frame));
                let (centre, first, second) = (end(0), end(1), end(2));
                let away = |q: [f32; 3]| [q[0] - centre[0], q[1] - centre[1], q[2] - centre[2]];
                for f in [head - 30_000, head - 6_000, head - 1] {
                    let mut mites = riding(&p, f);
                    assert_eq!(mites.len(), 2, "two riding mites, dir {dir} frame {f}");
                    mites.sort_by(|x, y| y.1.total_cmp(&x.1));
                    let (big, small) = (mites[0], mites[1]);
                    assert!(big.1 > small.1 * 1.3, "the first to shoot is plainly larger: {big:?} {small:?}");
                    assert!(dot3(big.0, away(first)) > 0.0, "first mite on its flight's side, dir {dir}: {big:?}");
                    assert!(dot3(small.0, away(second)) > 0.0, "second mite on its flight's side, dir {dir}: {small:?}");
                    // A tilted pair: the mite flying up rides higher.
                    if dir.contains("0.6") {
                        assert_eq!(big.0[1] > small.0[1], first[1] > second[1], "dir {dir}");
                    }
                }
            }
        }
    }

    #[test]
    fn shoulders_fall_back_to_either_side_without_shards() {
        // A splitter whose mites are already gone: no flight to read.
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any d2\n";
        let p = Play::new(&Chart::parse(src).unwrap(), RATE, HEAD);
        let [(r, big), (l, small)] = p.shoulders(0, math::QUAT_ID, 1.0);
        assert!(r[0] > 0.5 && l[0] < -0.5 && big > small, "{r:?} {l:?}");
    }

    #[test]
    fn armour_is_one_body_until_its_last_hit() {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\narmour 960 1 any d2 n=2 step=240\n";
        let p = Play::new(&Chart::parse(src).unwrap(), RATE, HEAD);
        let head = p.judge.targets()[0].frame;
        assert!(!p.drawn_by_another(0, head));
        assert!(p.drawn_by_another(1, head) && p.drawn_by_another(2, head + 48_000), "after the beat too");
    }
}
