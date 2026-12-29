//! A shot at a shielded enemy's shield (GAME_DESIGN §2) is still a stray,
//! but it rings off the steel: a pale spark ring on the shield and a firmer
//! buzz than a clean miss. The player learns why it did not count and where
//! the open side is. Feedback only: the judge and the score do not change.

use super::*;

/// Where the shield stands beside the judged point, as a share of the
/// target's size: to the side and a little nearer the player. The drawing
/// and the test for a struck shield share these.
pub(super) const SHIELD_X: f32 = 1.15;
pub(super) const SHIELD_Z: f32 = 0.35;
/// The spark ring, over the target's size, and how long it lasts.
const SPARK_SCALE: f32 = 1.3;
const SPARK_SECS: f32 = 0.16;
/// Bright steel, so it never reads as a hit's white flash or a hand colour.
pub(super) const SPARK: [f32; 3] = [0.55, 0.6, 0.72];
/// A struck shield is felt between a stray (0.20) and a hit.
pub(super) const CLANG_HAPTIC: (f32, u32) = (0.38, 14);

/// How far a struck shield tips back, and the most that quick strikes on
/// one shield add up to. It springs back as a grazed shell does.
pub(super) const SWING_RAD: f32 = 0.32;
const SWING_CAP_RAD: f32 = 0.5;
/// Strikes kept at once: two hands at the busiest shielded run.
pub(super) const MAX_CLANGS: usize = 8;

/// A shot that struck target `target`'s shield. It rocks from song frame
/// `f0` on [`Play::fight_clock`], so a pause holds the shield mid-swing
/// and a resume's count-in neither rocks it again nor lets it settle.
/// `t0`, the display time, only tells strikes already seen from those of
/// the frame being judged.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clang {
    pub target: usize,
    pub t0: f64,
    pub f0: i64,
}

impl Clang {
    /// Seconds since the strike at song clock `clock`.
    fn age(&self, clock: i64, rate: u32) -> f32 {
        (clock - self.f0) as f32 / rate as f32
    }

    /// Still swinging at song clock `clock`.
    pub(super) fn live(&self, clock: i64, rate: u32) -> bool {
        f64::from(self.age(clock, rate)) < KICK_SECS
    }
}

/// How far target `i`'s shield leans back at song clock `clock`.
pub(super) fn swing(clangs: &[Clang], i: usize, clock: i64, rate: u32) -> f32 {
    let lean: f32 = clangs.iter().filter(|c| c.target == i).map(|c| SWING_RAD * spring_release(c.age(clock, rate))).sum();
    lean.clamp(-SWING_CAP_RAD, SWING_CAP_RAD)
}

/// The shield standing at `c`, facing `face`, tipped back `lean` radians
/// about the foot of its slab: the top moves away from the player. Gives
/// the new centre and orientation. Drawing and the strike test share it.
pub(super) fn tipped(c: [f32; 3], face: Quat, size: f32, lean: f32) -> ([f32; 3], Quat) {
    if lean == 0.0 {
        return (c, face);
    }
    let half = enemies::SHIELD_BLOCKS[0].1[1] * 0.5 * size;
    let q = math::quat_mul(face, math::quat_axis_angle([1.0, 0.0, 0.0], -lean));
    let down = math::quat_rotate(face, [0.0, -half, 0.0]);
    let up = math::quat_rotate(q, [0.0, half, 0.0]);
    ([c[0] + down[0] + up[0], c[1] + down[1] + up[1], c[2] + down[2] + up[2]], q)
}

/// Centre of the shield on `side` of a target drawn at `p`, facing `face`.
pub(super) fn centre(p: [f32; 3], face: Quat, size: f32, side: Hand) -> [f32; 3] {
    let x = if side == Hand::Left { -SHIELD_X } else { SHIELD_X };
    let o = math::quat_rotate(face, [x * size, 0.0, SHIELD_Z * size]);
    [p[0] + o[0], p[1] + o[1], p[2] + o[2]]
}

/// First contact along the controller ray. In the shield's local frame
/// each block is axis aligned. Intersect the three intervals along the ray
/// so a graze on the steel's thickness or the wider rim counts too.
fn struck(ray: Ray, c: [f32; 3], face: Quat, size: f32) -> Option<f32> {
    let inverse = math::quat_conj(face);
    let start = math::quat_rotate(inverse, a(ray.origin - v(c)));
    let dir = math::quat_rotate(inverse, a(ray.dir));
    enemies::SHIELD_BLOCKS
        .into_iter()
        .filter_map(|(offset, extent)| {
            let mut enter = 0.0f32;
            let mut exit = f32::INFINITY;
            for k in 0..3 {
                let delta = offset[k] * size - start[k];
                let half = extent[k] * size * 0.5;
                if dir[k].abs() < 1e-7 {
                    if delta.abs() > half {
                        return None;
                    }
                    continue;
                }
                let a = (delta - half) / dir[k];
                let b = (delta + half) / dir[k];
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
            }
            (enter > 0.0 && enter <= exit).then_some(enter)
        })
        .min_by(f32::total_cmp)
}

impl Play {
    /// Frontmost shield crossed by this press, at its corrected song frame.
    fn shield_struck(&self, press: &Input, later: &[Outcome], t: f64) -> Option<([f32; 3], f32, usize)> {
        // A graze queues a kick before judgement. Test the steel where it
        // was before this display frame's shots pushed the shell away.
        // Strikes in this same frame have not tipped it yet either.
        let prior = &self.kicks[..self.kicks.partition_point(|k| k.t0 < t)];
        let rocked = &self.clangs[..self.clangs.partition_point(|c| c.t0 < t)];
        let live = self.live_scale(t);
        let ray = press.ray;
        // The whole poll has already been judged. The other hand may
        // have cleared a guard after this stray, advancing the judge's
        // first pending index. Look back only as far as an open window.
        let mut visible = self.judge.visible_range(press.frame);
        if !later.is_empty() {
            let earliest = press.frame - self.judge.windows.good;
            visible.start = self.judge.targets()[..visible.start].partition_point(|tg| tg.frame < earliest);
        }
        let (depth, size, i) = visible
            .filter_map(|i| {
                let tg = self.judge.targets()[i];
                let Form::Guard { side } = tg.form else { return None };
                if self.judge.state(i) != TargetState::Pending
                    && (press.frame < tg.frame - self.judge.lead_frames(&tg) || !later.iter().any(|o| o.note_id == Some(tg.id)))
                {
                    return None;
                }
                let TargetView { pos, size, .. } = self.target_view(&tg, press.frame, live, || Self::kick_offset(prior, i, self.fight_clock(press.frame), self.rate))?;
                let (c, face) = self.shield_pose(pos, size, side, rocked, i, self.fight_clock(press.frame));
                struck(ray, c, face, size).map(|depth| (depth, size, i))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        // Lift the ring slightly above the surface to avoid depth fighting.
        Some((a(ray.origin + ray.dir * depth - ray.dir.norm() * (0.01 * size)), size, i))
    }

    /// Where target `i`'s shield stands, drawn at `pos`, with `clangs`
    /// rocking it at song clock `clock`. Reduce motion keeps it still.
    pub(super) fn shield_pose(&self, pos: [f32; 3], size: f32, side: Hand, clangs: &[Clang], i: usize, clock: i64) -> ([f32; 3], Quat) {
        let face = self.face_head(pos);
        let lean = if self.view.reduce_motion { 0.0 } else { swing(clangs, i, clock, self.rate) };
        tipped(centre(pos, face, size, side), face, size, lean)
    }

    /// A stray clinks, dull. One that metal turned away clangs instead: a
    /// shield, or an armoured enemy's plates (`plate_ring.rs`). Past those it
    /// may still ring off the boss's armour.
    pub(super) fn stray_feedback(&mut self, press: &Input, outcome: usize, t: f64, damage: bool, cues: &mut Vec<Cue>) {
        let pan = if press.hand == Hand::Left { -0.5 } else { 0.5 };
        let (sfx, amplitude, ms) = if let Some((pos, size, target)) = self.shield_struck(press, &self.outcomes[outcome + 1..], t) {
            self.push_fx(Fx { kind: FxKind::Shock { radius: size * SPARK_SCALE, secs: SPARK_SECS }, pos, t0: t, colour: SPARK });
            if self.clangs.len() >= MAX_CLANGS {
                self.clangs.remove(0);
            }
            self.clangs.push(Clang { target, t0: t, f0: self.fight_clock(press.frame) });
            let (amplitude, ms) = CLANG_HAPTIC;
            (Sfx::Clang, amplitude, ms)
        } else if self.explain_stray(press, outcome, t, cues) {
            return;
        } else if let Some((amplitude, ms)) = self.ring_plates(press, outcome, t) {
            (Sfx::Clang, amplitude, ms)
        } else {
            // A stray into the boss rings off its armour (`Boss::stray`).
            if let Some(b) = &mut self.boss {
                b.stray(press.ray, press.frame, self.rate);
            }
            (Sfx::Stray, 0.20, 8)
        };
        cues.push(Cue::Sfx(SfxCmd { sfx, pan, gain: 0.5, variant: 0 }));
        cues.push(Cue::Haptic { hand: press.hand as usize, amplitude, ms: if damage { ms.max(32) } else { ms } });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn guard(shield: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nguard 960 1 any d2 shield={shield}\n");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    // Read the steel plate from the actual draw list. Boss armour uses
    // horizontal plates, so only the guard has these proportions.
    fn plate(p: &Play, frame: i64) -> Instance {
        let mut scene = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut scene);
        let mut plates = scene.lists[MeshId::Cube as usize]
            .iter()
            .filter(|g| g.color[3] == 0.55 && (g.scale[0] - 0.45 * g.scale[1]).abs() < 1e-5 && (g.scale[2] - 0.11 * g.scale[1]).abs() < 1e-5);
        let steel = *plates.next().expect("drawn guard");
        assert!(plates.next().is_none());
        steel
    }

    fn position(g: &Instance) -> Vec3 {
        v([g.pos[0], g.pos[1], g.pos[2]])
    }

    fn aim(pos: [f32; 3], at: Vec3) -> HandPose {
        HandPose { pos, rot: math::quat_look(a(at - v(pos))), valid: true }
    }

    #[test]
    fn each_stray_uses_its_own_controller_ray_in_play_and_watch() {
        let mut p = guard("R");
        let frame = p.judge.targets()[0].frame - p.judge.approach_frames() * 3 / 4;
        let c = position(&plate(&p, frame));
        // Far outside the timing window. From the left the true ray hits
        // steel but its strike-distance point appears left of the guard.
        // From the right the reverse happens. Queue in reverse hand order.
        let mut cues = Vec::new();
        p.queue_shot(frame, Hand::Right, aim([0.45, 1.6, -0.3], c - v([0.8, 0.0, 0.0])), 10.0);
        p.queue_shot(frame, Hand::Left, aim([-0.45, 1.3, -0.3], c), 10.0);
        p.update(frame, 10.0, &mut cues);
        assert_eq!((p.score.score, p.score.stray), (0, 2));
        assert!(cues.contains(&Cue::Haptic { hand: 0, amplitude: CLANG_HAPTIC.0, ms: CLANG_HAPTIC.1 }));
        assert!(cues.contains(&Cue::Haptic { hand: 1, amplitude: 0.38, ms: 35 }));
        let mut watch = guard("R");
        let mut next = 0;
        watch.watch(&p.replay.inputs, &mut next, frame, 10.0, &mut Vec::new());
        assert_eq!(watch.outcomes(), p.outcomes());
        for play in [&p, &watch] {
            assert!(play.fx.iter().any(|f| matches!(f.kind, FxKind::Advice("EARLY", _))));
            let spark = play.fx.iter().find(|f| f.colour == SPARK).unwrap();
            assert_eq!(spark.colour, SPARK);
            assert!((v(spark.pos) - c).len() < 0.08);
        }
    }

    #[test]
    fn a_second_hand_can_clear_the_guard_in_the_same_poll() {
        for shield_first in [true, false] {
            let mut p = guard("R");
            let tg = p.judge.targets()[0];
            let steel = position(&plate(&p, tg.frame));
            let spot = p.judge.position(&tg, tg.frame);
            // The judge resolves a tied pair left first. Once the diamond
            // is gone, a second shot passes through empty space.
            for hand in [Hand::Left, Hand::Right] {
                let at = if (hand == Hand::Left) == shield_first { steel } else { spot };
                p.queue_shot(tg.frame, hand, aim(HEAD, at), 10.0);
            }
            p.update(tg.frame, 10.0, &mut Vec::new());
            let mut watch = guard("R");
            let mut next = 0;
            watch.watch(&p.replay.inputs, &mut next, tg.frame, 10.0, &mut Vec::new());
            assert_eq!(p.outcomes(), watch.outcomes());
            for play in [&p, &watch] {
                assert_eq!((play.score.stray, play.score.perfect), (1, 1));
                assert_eq!(play.fx.iter().any(|f| f.colour == SPARK), shield_first);
            }
        }
    }

    #[test]
    fn reduced_motion_moves_the_boss_guard_buzz_with_the_plate() {
        let mut p = guard("L");
        let due = p.judge.targets()[0].frame;
        let frame = due - p.judge.approach_frames() * 4 / 5;
        let lane = position(&plate(&p, frame));
        p.boss = Boss::new(due, due + 1, 6);
        let thrown = position(&plate(&p, frame));
        p.view.reduce_motion = true;
        assert_eq!(position(&plate(&p, frame)), lane);
        let mut cues = Vec::new();
        for at in [thrown, lane] {
            p.queue_shot(frame, Hand::Left, aim([-0.3, 1.3, -0.4], at), 10.0);
        }
        p.update(frame, 10.0, &mut cues);
        assert_eq!(p.score.stray, 2);
        assert_eq!(p.clangs.len(), 1);
        assert!((v(p.fx[0].pos) - lane).len() < p.judge.radius);
        assert!(cues.contains(&Cue::Haptic { hand: 0, amplitude: CLANG_HAPTIC.0, ms: CLANG_HAPTIC.1 }));
    }

    #[test]
    fn boss_throw_and_fade_move_the_shield_and_scale_its_spark() {
        for fade in [false, true] {
            let mut p = guard("L");
            let tg = p.judge.targets()[0];
            let lead = p.judge.approach_frames();
            // Halfway out of the boss, or halfway through the FADE ramp.
            let frame = tg.frame - lead * if fade { 44 } else { 80 } / 100;
            let ordinary = plate(&p, frame);
            if fade {
                p.set_modifier(Modifier::Fade);
            } else {
                p.boss = Boss::new(tg.frame, tg.frame + 1, 6);
            }
            let actual = plate(&p, frame);
            let size = actual.scale[1] * 0.5;
            let scale = if fade { 0.5 } else { 1.0 };
            assert!((size - p.judge.radius * tg.radius_scale * scale).abs() < 1e-5);
            let hand = [-0.3, 1.3, -0.4];
            // Same hand and frame. The old location must give a plain miss.
            p.queue_shot(frame, Hand::Left, aim(hand, position(&ordinary)), 10.0);
            p.queue_shot(frame, Hand::Left, aim(hand, position(&actual)), 10.0);
            let mut cues = Vec::new();
            p.update(frame, 10.0, &mut cues);
            let pulses: Vec<_> = cues
                .iter()
                .filter_map(|c| match c {
                    Cue::Haptic { amplitude, ms, .. } => Some((*amplitude, *ms)),
                    _ => None,
                })
                .collect();
            assert_eq!(pulses, [(0.20, 8), CLANG_HAPTIC], "FADE {fade}");
            assert_eq!((p.score.stray, p.fx.len()), (2, 1));
            let spark = p.fx[0];
            let FxKind::Shock { radius, .. } = spark.kind else { panic!("expected a spark") };
            assert!((radius - size * SPARK_SCALE).abs() < 1e-5);
            assert!((v(spark.pos) - position(&actual)).len() < 0.25 * size);
        }
    }

    #[test]
    fn a_graze_sees_the_previous_kick_and_never_its_own() {
        for calm in [false, true] {
            let mut p = guard("R");
            p.view.reduce_motion = calm;
            p.set_modifier(Modifier::Fade);
            let frame = p.judge.targets()[0].frame - p.judge.approach_frames() * 44 / 100;
            let home = plate(&p, frame);
            p.kicks.push(Kick { target: 0, dir: [-1.0, 0.0, 0.0], t0: 9.995, f0: frame - i64::from(p.rate) / 200 });
            let steel = plate(&p, frame);
            assert_eq!(steel.pos == home.pos, calm);
            // Aim 2 cm inside each edge. Ignoring the previous kick misses
            // the inner one. Applying the new kicks misses the outer one.
            let x = steel.scale[0] * 0.5 - 0.02;
            for side in [-x, x] {
                let at = position(&steel) + v(math::quat_rotate(steel.rot, [side, 0.0, 0.0]));
                p.queue_shot(frame, Hand::Left, aim(HEAD, at), 10.0);
            }
            assert_eq!(p.kicks.len(), 3);
            let mut cues = Vec::new();
            p.update(frame, 10.0, &mut cues);
            assert_eq!(cues.iter().filter(|c| **c == Cue::Haptic { hand: 0, amplitude: CLANG_HAPTIC.0, ms: CLANG_HAPTIC.1 }).count(), 2);
            let mut scene = Scene::default();
            p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut scene);
            let sparks = &scene.lists[MeshId::Shock as usize];
            assert_eq!(sparks.iter().any(|s| s.color[..3] == SPARK), !calm);
        }
    }

    /// Shoot from the head at `x` target sizes to the side of the weak
    /// spot, on its beat. Returns the judgement, the cues and the sparks.
    fn shoot_at(p: &mut Play, x: f32) -> (Judgement, Vec<Cue>, usize) {
        let tg = p.judge.targets()[0];
        let frame = tg.frame;
        let at = a(p.judge.position(&tg, frame));
        let size = p.judge.radius * tg.radius_scale;
        let o = math::quat_rotate(p.face_head(at), [x * size, 0.0, 0.0]);
        let aim = [at[0] + o[0] - HEAD[0], at[1] + o[1] - HEAD[1], at[2] + o[2] - HEAD[2]];
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, 10.0, &mut cues);
        p.update(frame, 10.0, &mut cues);
        let sparks = p.fx.iter().filter(|f| matches!(f.kind, FxKind::Shock { .. }) && f.colour == SPARK).count();
        (p.outcomes()[0].judgement, cues, sparks)
    }

    /// The last buzz: the stray's, after the trigger's own.
    fn buzz(cues: &[Cue]) -> Option<f32> {
        cues.iter().rev().find_map(|c| match c {
            Cue::Haptic { amplitude, .. } => Some(*amplitude),
            _ => None,
        })
    }

    #[test]
    fn a_shot_at_the_shield_is_a_stray_that_rings_off_it() {
        for (shield, sign) in [("L", -1.0), ("R", 1.0)] {
            let (j, cues, sparks) = shoot_at(&mut guard(shield), sign * SHIELD_X);
            assert_eq!((j, sparks), (Judgement::Stray, 1), "shield {shield}");
            assert_eq!(buzz(&cues), Some(CLANG_HAPTIC.0));
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Clang)), "the shield rings");
        }
    }

    #[test]
    fn hidden_guards_give_only_the_plain_stray_cues() {
        for fade in [true, false] {
            let mut p = guard("R");
            if fade {
                p.set_modifier(Modifier::Fade);
            } else {
                p.fail_t = Some(10.0 - DISSOLVE_SECS - 0.1);
            }
            let (j, cues, sparks) = shoot_at(&mut p, SHIELD_X);
            assert_eq!((j, sparks, buzz(&cues)), (Judgement::Stray, 0, Some(0.20)));
        }
    }

    #[test]
    fn the_open_side_and_the_weak_spot_never_spark() {
        for (shield, sign) in [("L", -1.0), ("R", 1.0)] {
            // Wide on the open side: a plain stray.
            let (j, cues, sparks) = shoot_at(&mut guard(shield), -sign * SHIELD_X);
            assert_eq!((j, sparks, buzz(&cues)), (Judgement::Stray, 0, Some(0.20)), "shield {shield}");
            // The weak spot: a hit, no sparks.
            let (j, _, sparks) = shoot_at(&mut guard(shield), 0.0);
            assert_eq!((j, sparks), (Judgement::Perfect, 0));
        }
    }

    #[test]
    fn the_spark_sits_on_the_drawn_shield() {
        let p = guard("R");
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let size = p.judge.radius * tg.radius_scale;
        let face = p.face_head(at);
        let c = centre(at, face, size, Hand::Right);
        // Nearer the player than the weak spot, and to its right as seen.
        assert!(dot3([c[0] - at[0], c[1] - at[1], c[2] - at[2]], [HEAD[0] - at[0], 0.0, HEAD[2] - at[2]]) > 0.0);
        assert!(c[0] > at[0]);
        // Just past the slab's edge it is missed.
        let edge = |k: f32| math::quat_rotate(face, [(SHIELD_X + k * 0.45) * size, 0.0, SHIELD_Z * size]);
        let past = |k: f32| {
            let e = edge(k);
            struck(Ray { origin: v(HEAD), dir: v(at) + v(e) - v(HEAD) }, c, face, size)
        };
        assert!(past(0.9).is_some() && past(1.1).is_none());
    }

    #[test]
    fn tipping_keeps_the_foot_and_leans_the_top_away_from_the_player() {
        let p = guard("R");
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let size = p.judge.radius * tg.radius_scale;
        let face = p.face_head(at);
        let c = centre(at, face, size, Hand::Right);
        assert_eq!(tipped(c, face, size, 0.0), (c, face));
        let point = |(c, q): ([f32; 3], Quat), y: f32| v(c) + v(math::quat_rotate(q, [0.0, y * size, 0.0]));
        let to_head = |x: Vec3| (x - v(HEAD)).len();
        let still = (c, face);
        let rocked = tipped(c, face, size, SWING_RAD);
        assert!((point(rocked, -1.0) - point(still, -1.0)).len() < 1e-5, "the foot stays");
        let back = to_head(point(rocked, 1.0)) - to_head(point(still, 1.0));
        assert!(back > 0.5 * SWING_RAD * size, "the top leans away: {back}");
    }

    /// The slab's lean from upright, drawn at song frame `frame`, against
    /// the upright slab `home`.
    fn lean(p: &Play, frame: i64, home: &Instance) -> f32 {
        let steel = plate(p, frame);
        let up = v(math::quat_rotate(steel.rot, [0.0, 1.0, 0.0]));
        up.dot(v(math::quat_rotate(home.rot, [0.0, 1.0, 0.0]))).clamp(-1.0, 1.0).acos()
    }

    /// Strike target 0's shield at song frame `frame`, display time 10 s.
    fn strike(p: &mut Play, frame: i64) -> Instance {
        let home = plate(p, frame);
        p.queue_shot(frame, Hand::Right, aim(HEAD, position(&home)), 10.0);
        p.update(frame, 10.0, &mut Vec::new());
        assert_eq!(p.clangs.len(), 1);
        assert_eq!((p.clangs[0].target, p.clangs[0].f0), (0, frame), "it rocks from the strike's frame");
        home
    }

    #[test]
    fn a_struck_shield_rocks_back_and_settles() {
        let secs = |s: f64| (s * f64::from(RATE)) as i64;
        for calm in [false, true] {
            let mut p = guard("R");
            p.view.reduce_motion = calm;
            let tg = p.judge.targets()[0];
            let frame = tg.frame - p.judge.approach_frames() / 4;
            let home = strike(&mut p, frame);
            let first = lean(&p, frame, &home);
            if calm {
                assert!(first < 1e-4, "reduce motion keeps the shield still");
            } else {
                assert!((first - SWING_RAD).abs() < 0.02, "tips at once: {first}");
            }
            // The spring brings it home well before the strike is forgotten.
            assert!(lean(&p, frame + secs(KICK_SECS - 0.01), &home) < 0.03);
            p.update(frame + secs(KICK_SECS) - 1, 10.0 + KICK_SECS, &mut Vec::new());
            assert_eq!(p.clangs.len(), 1, "kept while it swings");
            p.update(frame + secs(KICK_SECS + 0.01), 10.0 + KICK_SECS + 0.01, &mut Vec::new());
            assert!(p.clangs.is_empty());
        }
    }

    #[test]
    fn a_pause_holds_the_swing_and_the_count_in_does_not_rock_it_again() {
        let secs = |s: f64| (s * f64::from(RATE)) as i64;
        let mut p = guard("R");
        let tg = p.judge.targets()[0];
        let lead = p.judge.approach_frames();
        let struck = tg.frame - lead / 4;
        let home = strike(&mut p, struck);
        // Paused mid-swing.
        let paused = struck + secs(0.01);
        p.update(paused, 10.01, &mut Vec::new());
        let held = lean(&p, paused, &home);
        assert!(held > 0.05 && held < SWING_RAD + 0.1, "mid-swing: {held}");
        p.update(paused, 40.0, &mut Vec::new());
        assert_eq!(p.clangs.len(), 1, "thirty seconds paused keep it");
        assert_eq!(lean(&p, paused, &home), held, "and hold it");
        // The count-in plays back up to the pause, from before the strike
        // (as far back as the guard is in view). The shield stays as the
        // pause left it, drawn and for the shots aimed at it.
        for back in [lead / 2, lead / 8, secs(0.001)] {
            let f = paused - back;
            let back = back as f64 / f64::from(RATE);
            p.update(f, 41.0, &mut Vec::new());
            assert_eq!(p.clangs.len(), 1, "{back} s back it is kept");
            let rocked = lean(&p, f, &home);
            assert!((rocked - held).abs() < 1e-5, "{back} s back it neither rocks again nor settles: {rocked}");
            // Just below the top of an upright shield: the steel the pause
            // holds tipped back has dropped below it, so the shot flies over.
            let mut upright = guard("R");
            let still = plate(&upright, f);
            let top = position(&still) + v(math::quat_rotate(still.rot, [0.0, still.scale[1] * 0.48, 0.0]));
            for (play, sparks) in [(&mut upright, 1), (&mut p, 0)] {
                let (before, strays) = (play.fx.len(), play.score.stray);
                play.queue_shot(f, Hand::Right, aim(HEAD, top), 41.0 + back);
                play.update(f, 41.0 + back, &mut Vec::new());
                assert_eq!((play.score.stray, play.fx.len()), (strays + 1, before + sparks), "{back} s back");
            }
        }
        // Past the pause it settles on, and is cleared in time.
        let on = lean(&p, paused + secs(0.1), &home);
        assert!((on - held).abs() > 0.01, "swinging on: {on}");
        p.update(struck + secs(KICK_SECS + 0.01), 42.2, &mut Vec::new());
        assert!(p.clangs.is_empty());
    }

    #[test]
    fn a_shot_past_the_shield_leaves_it_still() {
        let mut p = guard("R");
        shoot_at(&mut p, -SHIELD_X);
        assert!(p.clangs.is_empty());
        let mut p = guard("R");
        shoot_at(&mut p, SHIELD_X);
        assert_eq!(p.clangs.len(), 1);
        let clock = p.reached;
        assert!(swing(&p.clangs, 0, clock, RATE) > 0.0 && swing(&p.clangs, 1, clock, RATE) == 0.0);
    }

    #[test]
    fn a_stray_into_the_boss_rings_its_armour_in_play_and_watch() {
        let boss_plates = |p: &Play, frame: i64| {
            let mut scene = Scene::default();
            p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut scene);
            scene.lists[MeshId::Cube as usize].iter().filter(|g| g.color[3] == 0.5 && g.scale[0] > 2.0).map(|g| (g.pos, g.color)).collect::<Vec<_>>()
        };
        let mut p = guard("R");
        let due = p.judge.targets()[0].frame;
        let frame = due - p.judge.approach_frames() * 3 / 4;
        let up = frame - i64::from(RATE) / 2;
        p.boss = Boss::new(up, due + 1, 6);
        let still = boss_plates(&p, frame);
        assert_eq!(still.len(), 8);
        let mut cues = Vec::new();
        p.queue_shot(frame, Hand::Left, aim([-0.3, 1.3, -0.4], v(boss::CENTRE)), 10.0);
        p.update(frame, 10.0, &mut cues);
        assert_eq!((p.score.stray, p.score.score, p.clangs.len()), (1, 0, 0), "a stray as any other");
        assert!(cues.contains(&Cue::Haptic { hand: 0, amplitude: 0.20, ms: 8 }), "the stray buzz");
        let rung = boss_plates(&p, frame);
        assert_eq!(rung.len(), still.len());
        assert!(rung.iter().zip(&still).all(|(r, s)| r.0 != s.0 && r.1[..3].iter().sum::<f32>() > s.1[..3].iter().sum::<f32>()), "every plate shivers and brightens");
        // WATCH rings it the same from the recorded ray.
        let mut watch = guard("R");
        watch.boss = Boss::new(up, due + 1, 6);
        let mut next = 0;
        watch.watch(&p.replay.inputs, &mut next, frame, 10.0, &mut Vec::new());
        assert_eq!(boss_plates(&watch, frame), rung);
    }
}
