//! A shielded enemy that is shot through its weak spot drops its shield
//! (GAME_DESIGN §2). Before, the shield vanished with its owner. Now it
//! topples over its foot towards the outside of the field and shrinks
//! away, so the player sees the guard beaten as well as the hit. Feedback
//! only: the judge and the score do not change.

use super::*;

/// How long a dropped shield stays in sight: it falls flat over the first
/// `FALL_SHARE` of it, then shrinks away.
pub(super) const TOPPLE_SECS: f32 = 0.5;
const FALL_SHARE: f32 = 0.6;
/// Shields falling at once: two hands at the busiest shielded run.
pub(super) const MAX_TOPPLES: usize = 8;

/// A shield let go of at display time `t0`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Topple {
    /// Centre where it stood, and its facing then.
    pos: [f32; 3],
    face: Quat,
    size: f32,
    trim: [f32; 3],
    /// +1 falls to the player's right, −1 to the left: away from the
    /// middle of the field, so it never crosses targets still to come.
    out: f32,
    t0: f64,
}

/// The shield standing at `c`, facing `face`, turned `lean` radians over
/// the foot of its slab, its top going to side `out`. Gives the centre and
/// orientation.
fn toppled(c: [f32; 3], face: Quat, size: f32, out: f32, lean: f32) -> ([f32; 3], Quat) {
    let half = enemies::SHIELD_BLOCKS[0].1[1] * 0.5 * size;
    let q = math::quat_mul(face, math::quat_axis_angle([0.0, 0.0, 1.0], -out * lean));
    let down = math::quat_rotate(face, [0.0, -half, 0.0]);
    let up = math::quat_rotate(q, [0.0, half, 0.0]);
    ([c[0] + down[0] + up[0], c[1] + down[1] + up[1], c[2] + down[2] + up[2]], q)
}

impl Topple {
    /// Centre, orientation and remaining scale at display time `t`, or
    /// `None` once it has gone.
    pub(super) fn at(&self, t: f64) -> Option<([f32; 3], Quat, f32)> {
        let u = (t - self.t0) as f32 / TOPPLE_SECS;
        if !(0.0..1.0).contains(&u) {
            return None;
        }
        // Falls faster and faster until it lies flat, as a slab does.
        let fall = (u / FALL_SHARE).min(1.0);
        let lean = std::f32::consts::FRAC_PI_2 * fall * fall;
        let (pos, face) = toppled(self.pos, self.face, self.size, self.out, lean);
        let k = ((u - FALL_SHARE) / (1.0 - FALL_SHARE)).max(0.0);
        Some((pos, face, 1.0 - k * k))
    }
}

pub(super) fn topple_scene(topples: &[Topple], t: f64, scene: &mut Scene) {
    for s in topples {
        if let Some((pos, face, k)) = s.at(t) {
            let st = Stance { pos, face, size: s.size * k, body: s.trim, trim: s.trim, glow: 0.0, beat: None, id: 0 };
            enemies::shield(scene, &st, pos);
        }
    }
}

impl Play {
    /// A shielded target was hit: its shield, standing where it was drawn,
    /// starts to fall. Misses leave it to vanish with its owner. Hidden
    /// targets (FADE) and Reduce Motion drop none.
    pub(super) fn topple_shield(&mut self, o: &Outcome, t: f64) {
        if self.view.reduce_motion || o.part != Part::Note || !matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good) {
            return;
        }
        let targets = self.judge.targets();
        let Some(i) = targets.iter().position(|g| Some(g.id) == o.note_id && g.frame == o.target_frame) else { return };
        let tg = targets[i];
        let Form::Guard { side } = tg.form else { return };
        let Some(TargetView { pos, size, .. }) = self.target_view(&tg, o.frame, self.live_scale(t), || Self::kick_offset(&self.kicks, i, t)) else { return };
        let face = self.face_head(pos);
        let c = deflect::centre(pos, face, size, side);
        let head = self.judge.arena.head;
        let out = match c[0] - head.x {
            x if x > 1e-3 => 1.0,
            x if x < -1e-3 => -1.0,
            _ if side == Hand::Right => 1.0,
            _ => -1.0,
        };
        let s = self.species(&tg);
        let trim = scale3(enemies::trim(self.view.theme, s, kind_colour(tg.kind, &self.view.hands), &self.view.hands), self.view.brightness);
        if self.topples.len() >= MAX_TOPPLES {
            self.topples.remove(0);
        }
        self.topples.push(Topple { pos: c, face, size, trim, out, t0: t });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn guard(cell: &str, shield: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nguard 960 1 any {cell} shield={shield}\n");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    /// Shield slabs in the draw list, by their proportions.
    fn slabs(p: &Play, frame: i64, t: f64) -> Vec<Instance> {
        let mut scene = Scene::default();
        p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut scene);
        scene.lists[MeshId::Cube as usize]
            .iter()
            .filter(|g| g.color[..3] == enemies::STEEL && (g.scale[0] - 0.45 * g.scale[1]).abs() < 1e-5 && (g.scale[2] - 0.11 * g.scale[1]).abs() < 1e-5)
            .copied()
            .collect()
    }

    /// Shoot the guard's weak spot on its beat, or let it pass.
    fn decide(p: &mut Play, shoot: bool, t: f64) {
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let mut cues = Vec::new();
        if shoot {
            let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
            p.shoot(tg.frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
            p.update(tg.frame, t, &mut cues);
        } else {
            p.update(tg.frame + p.judge.windows.good + p.judge.windows.late_grace + 1, t, &mut cues);
        }
    }

    #[test]
    fn a_hit_drops_the_shield_where_it_stood_and_a_miss_does_not() {
        let mut p = guard("f2", "R");
        let due = p.judge.targets()[0].frame;
        let standing = slabs(&p, due, 10.0);
        assert_eq!(standing.len(), 1);
        decide(&mut p, true, 10.0);
        assert_eq!((p.score.perfect, p.topples.len()), (1, 1));
        let falling = slabs(&p, due + 1, 10.0);
        assert_eq!(falling.len(), 1, "the owner is gone, its shield is not");
        let at = |g: &Instance| v([g.pos[0], g.pos[1], g.pos[2]]);
        let d = at(&falling[0]) - at(&standing[0]);
        assert!(d.len() <= KICK_M + 1e-3, "it starts where it stood: {d:?}");
        let mut miss = guard("f2", "R");
        decide(&mut miss, false, 10.0);
        assert_eq!((miss.score.miss, miss.topples.len()), (1, 0));
    }

    #[test]
    fn it_falls_flat_outwards_over_its_foot_then_shrinks_away() {
        // Shields on either side of either half of the field fall outwards.
        for (cell, shield, out) in [("f2", "R", 1.0), ("f2", "L", 1.0), ("b2", "L", -1.0), ("b2", "R", -1.0)] {
            let mut p = guard(cell, shield);
            decide(&mut p, true, 10.0);
            let s = p.topples[0];
            let secs = f64::from(TOPPLE_SECS);
            let (start, face0, k0) = s.at(10.0).unwrap();
            assert_eq!((face0, k0), (s.face, 1.0));
            let (flat, face, k) = s.at(10.0 + secs * f64::from(FALL_SHARE)).unwrap();
            assert!((k - 1.0).abs() < 1e-6, "{cell} {shield}: full size until it lies flat");
            // Its long side now lies level, to the outside (turned with the
            // enemy to face the player) and lower.
            let along = math::quat_rotate(face, [0.0, 1.0, 0.0]);
            assert!(along[1].abs() < 1e-3 && along[0] * out > 0.8, "{cell} {shield}: flat and pointing out, {along:?}");
            assert!((flat[0] - start[0]) * out > 0.5 * s.size && flat[1] < start[1], "{cell} {shield}");
            // The foot stays put while it falls.
            let half = enemies::SHIELD_BLOCKS[0].1[1] * 0.5 * s.size;
            let foot = |c: [f32; 3], q: Quat| v(c) + v(math::quat_rotate(q, [0.0, -half, 0.0]));
            assert!((foot(flat, face) - foot(start, face0)).len() < 1e-4);
            let (_, _, late) = s.at(10.0 + secs * 0.9).unwrap();
            assert!(late < 0.9 && late > 0.0);
            assert!(s.at(10.0 + secs).is_none());
            p.update(p.judge.targets()[0].frame + 1, 10.0 + secs, &mut Vec::new());
            assert!(p.topples.is_empty(), "cleared once gone");
        }
    }

    #[test]
    fn reduce_motion_fade_and_other_kinds_drop_nothing() {
        let mut calm = guard("f2", "R");
        calm.view.reduce_motion = true;
        decide(&mut calm, true, 10.0);
        let mut fade = guard("f2", "R");
        fade.set_modifier(Modifier::Fade);
        decide(&mut fade, true, 10.0);
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\narmour 960 1 any f2 n=1 step=480\n";
        let mut armour = Play::new(&Chart::parse(src).unwrap(), RATE, HEAD);
        decide(&mut armour, true, 10.0);
        for p in [&calm, &fade, &armour] {
            assert_eq!(p.score.perfect, 1);
            assert!(p.topples.is_empty());
        }
    }

    #[test]
    fn the_oldest_shield_gives_way_at_the_cap() {
        let mut p = guard("f2", "R");
        let tg = p.judge.targets()[0];
        for k in 0..=MAX_TOPPLES {
            let o = Outcome { note_id: Some(tg.id), judgement: Judgement::Great, error: 0, hand: Some(Hand::Left), frame: tg.frame, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part: Part::Note, bullseye: false };
            p.topple_shield(&o, k as f64);
        }
        assert_eq!(p.topples.len(), MAX_TOPPLES);
        assert_eq!(p.topples[0].t0, 1.0);
    }
}
