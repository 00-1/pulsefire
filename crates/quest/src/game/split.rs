//! A splitter's two mites ride on it until its beat (GAME_DESIGN §2), and
//! the splitter draws them on its shoulders. Once it is decided early (a hit
//! inside the early window, or a pause rewind back before the beat) the
//! first mite is drawn on the splitter's own line for both of them, so they
//! never vanish and then pop out of thin air on the beat.
//!
//! While they ride, each mite sits on the shoulder it will fly out from,
//! and the first one to shoot is the larger: the player reads the order
//! and both sides before the hit.

use super::*;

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
    /// one's next hit, or a mite still riding on its splitter or with the
    /// other mite.
    pub(super) fn drawn_by_another(&self, i: usize, frame: i64) -> bool {
        let tg = self.judge.targets()[i];
        match tg.form {
            Form::Armour { .. } => self.before(i).is_some(),
            Form::Shard { .. } => frame < tg.arrive && self.before(i).is_some(),
            _ => false,
        }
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
    fn mites_ride_on_the_whole_splitter() {
        let p = splitter();
        let head = p.judge.targets()[0].frame;
        assert_eq!(p.judge.targets()[1].form, Form::Shard { first: true });
        for f in [head - 30_000, head - 1_000] {
            assert!(p.drawn_by_another(1, f) && p.drawn_by_another(2, f), "the splitter draws both");
        }
        assert!(!p.drawn_by_another(1, head + 1) && !p.drawn_by_another(2, head + 1), "parted on the beat");
    }

    #[test]
    fn an_early_hit_leaves_the_mites_in_sight_until_they_part() {
        let mut p = splitter();
        let head = p.judge.targets()[0].frame;
        // 25 ms early: inside the window, before the mites part.
        let shot = head - 1_200;
        hit_head(&mut p, shot);
        for f in [shot + 1, head - 400, head - 1] {
            assert!(!p.drawn_by_another(1, f) && p.drawn_by_another(2, f), "frame {f}");
            assert_eq!(near(&p, 1, f), 1, "one mite drawn for both at frame {f}");
        }
        // After the beat they cross to their own sides.
        let apart = head + 4_800;
        assert_eq!((near(&p, 1, apart), near(&p, 2, apart)), (1, 1));
    }

    #[test]
    fn after_a_rewind_the_mites_fly_in_on_the_splitters_line() {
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
            assert_eq!(near(&p, 1, f), 1, "reduce motion {calm}");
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
