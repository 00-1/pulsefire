//! A splitter's two mites ride on its shoulders until its beat (GAME_DESIGN
//! §2), and the splitter draws them there. Once it is decided early (a hit
//! inside the early window, or a pause rewind back before the beat) each
//! mite is drawn on its own shoulder where the splitter was, so they never
//! vanish and then pop out of thin air on the beat. After the beat each
//! leaves from the shoulder it rode on, growing to its own size as it
//! crosses to its place: it never snaps into the splitter's middle first.

use super::*;
use pulsefire_core::judge::SHARD_FLIGHT;

/// Size of a seated mite, over its splitter's.
pub(super) const SEAT_SIZE: f32 = 0.5;

/// Where a splitter of `size` facing `face` carries a mite: on its left
/// (`x` = -1) or right (+1) shoulder, a little in front of it.
pub(super) fn seat(face: Quat, size: f32, x: f32) -> [f32; 3] {
    math::quat_rotate(face, [x * 0.95 * size, 0.45 * size, 0.35 * size])
}

impl Play {
    /// Target `i` is drawn by an earlier part of its note: an armoured
    /// one's next hit, or a mite still riding on its splitter.
    pub(super) fn drawn_by_another(&self, i: usize, frame: i64) -> bool {
        let t = self.judge.targets();
        let tg = t[i];
        match tg.form {
            Form::Armour { .. } => self.before(i).is_some(),
            Form::Shard { .. } => {
                // Parts of one note are seconds apart at most: few targets between.
                frame < tg.arrive && (0..i).rev().take_while(|&k| t[k].frame >= tg.arrive).any(|k| t[k].id == tg.id && t[k].form == Form::Splitter && self.judge.state(k) == TargetState::Pending)
            }
            _ => false,
        }
    }

    /// A mite `tg` drawn at `pos` with `size` on its own: until its
    /// splitter's beat it sits on that one's shoulder, then it leaves from
    /// there and grows to its own size on the judge's ease, both gone by
    /// the time it stops (before its window opens). The shoulder is the one
    /// on the side it crosses to. Drawing only: the judge never sees it.
    pub(super) fn off_seat(&self, tg: &Target, frame: i64, pos: [f32; 3], size: f32) -> ([f32; 3], f32) {
        let Form::Shard { first } = tg.form else { return (pos, size) };
        let flight = SHARD_FLIGHT * (tg.frame - tg.arrive).max(1) as f32;
        let k = 1.0 - ((frame - tg.arrive).max(0) as f32 / flight).min(1.0);
        let w = k * k;
        if w <= 0.0 {
            return (pos, size);
        }
        // The splitter's size, as this mite is seen (FADE, a fail dissolve).
        let whole = size / tg.radius_scale.max(1e-3);
        let face = self.face_head(pos);
        let right = math::quat_rotate(face, [1.0, 0.0, 0.0]);
        let way = a(tg.bearing - tg.from);
        let across = right[0] * way[0] + right[1] * way[1] + right[2] * way[2];
        let x = if across.abs() > 1e-4 { across.signum() } else if first { 1.0 } else { -1.0 };
        let o = seat(face, whole, x);
        ([pos[0] + o[0] * w, pos[1] + o[1] * w, pos[2] + o[2] * w], size + (SEAT_SIZE * whole - size) * w)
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

    /// The splitter's two shoulders at `frame`, left then right.
    fn shoulders(p: &Play, frame: i64) -> [[f32; 3]; 2] {
        let (at, size) = seen(p, 0, frame);
        let face = p.face_head(at);
        [-1.0, 1.0].map(|x| {
            let o = seat(face, size, x);
            [at[0] + o[0], at[1] + o[1], at[2] + o[2]]
        })
    }

    /// Bodies drawn within `r` of `at`.
    fn bodies_at(p: &Play, frame: i64, at: [f32; 3], r: f32) -> usize {
        let mut sc = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut sc);
        bodies(&sc).filter(|b| gap([b.pos[0], b.pos[1], b.pos[2]], at) < r).count()
    }

    #[test]
    fn each_mite_leaves_from_the_shoulder_it_rode_on_and_grows_as_it_crosses() {
        for calm in [false, true] {
            let mut p = splitter();
            p.view.reduce_motion = calm;
            let head = p.judge.targets()[0].frame;
            let whole = p.judge.radius;
            let seats = shoulders(&p, head - 1);
            // The splitter draws them there until its beat.
            for s in seats {
                assert_eq!(bodies_at(&p, head - 1, s, whole * 0.2), 1, "a mite on each shoulder (calm {calm})");
            }
            hit_head(&mut p, head);
            // Just after the beat each is drawn on a shoulder of its own, at the seated size.
            let (a1, s1) = seen(&p, 1, head + 1);
            let (a2, s2) = seen(&p, 2, head + 1);
            let on = |at: [f32; 3]| seats.iter().position(|&s| gap(s, at) < 0.01).expect("on a shoulder");
            let (k1, k2) = (on(a1), on(a2));
            assert_ne!(k1, k2, "one on each shoulder");
            for s in [s1, s2] {
                assert!((s - SEAT_SIZE * whole).abs() < 0.01 * whole, "seated size {s}");
            }
            // Each shoulder is on the side its mite crosses to.
            let at = seen(&p, 0, head - 1).0;
            let right = math::quat_rotate(p.face_head(at), [1.0, 0.0, 0.0]);
            for (i, k) in [(1, k1), (2, k2)] {
                let end = a(p.judge.position(&p.judge.targets()[i], p.judge.targets()[i].frame));
                let across: f32 = (0..3).map(|n| (end[n] - at[n]) * right[n]).sum();
                assert_eq!(across > 0.0, k == 1, "mite {i} goes to its shoulder's side");
            }
            // It moves smoothly: no jump between frames over the crossing.
            let shard = p.judge.targets()[1];
            let mut last = seen(&p, 1, head);
            for f in (head..shard.frame).step_by(48) {
                let now = seen(&p, 1, f);
                assert!(gap(now.0, last.0) < 0.05 && (now.1 - last.1).abs() < 0.01, "frame {f}: {last:?} to {now:?}");
                last = now;
            }
            // Gone before its window opens: drawn where it is judged, at its own size.
            let open = head + (SHARD_FLIGHT * (shard.frame - head) as f32).ceil() as i64 + 1;
            assert!(open < shard.frame - p.judge.windows.good, "stops before its window");
            let (pos, size) = seen(&p, 1, open);
            assert!(gap(pos, p.seen_at(&shard, open)) < 1e-4);
            assert!((size - whole * shard.radius_scale).abs() < 1e-4);
        }
    }

    #[test]
    fn an_early_hit_leaves_both_mites_on_their_shoulders_until_they_part() {
        let mut p = splitter();
        let head = p.judge.targets()[0].frame;
        // 25 ms early: inside the window, before the mites part.
        let shot = head - 1_200;
        hit_head(&mut p, shot);
        let r = p.judge.radius * 0.2;
        for f in [shot + 1, head - 400, head - 1] {
            assert!(!p.drawn_by_another(1, f) && !p.drawn_by_another(2, f), "frame {f}");
            let (a1, a2) = (seen(&p, 1, f).0, seen(&p, 2, f).0);
            assert!(gap(a1, a2) > p.judge.radius, "apart on two shoulders at frame {f}");
            assert_eq!((bodies_at(&p, f, a1, r), bodies_at(&p, f, a2, r)), (1, 1), "frame {f}");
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
            let whole = p.judge.radius;
            let on = seen(&p, 0, f).0;
            for i in [1, 2] {
                let (at, size) = seen(&p, i, f);
                assert!((gap(at, on) - 1.2275f32.sqrt() * whole).abs() < 0.01 * whole, "mite {i} on a shoulder (calm {calm})");
                assert!((size - SEAT_SIZE * whole).abs() < 1e-4);
                assert_eq!(bodies_at(&p, f, at, whole * 0.2), 1, "reduce motion {calm}");
            }
        }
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
