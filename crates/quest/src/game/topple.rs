//! A shielded enemy that is shot through its weak spot drops its shield
//! (GAME_DESIGN §2). Before, the shield vanished with its owner. Now it
//! topples over its foot towards the outside of the field and shrinks
//! away, so the player sees the guard beaten as well as the hit. A guard
//! that gets away (a miss) leaves its shield behind instead: greyed, it
//! stays upright and drops straight down out of the field while its owner
//! flees. Feedback only: the judge and the score do not change.

use super::*;

/// How long a dropped shield stays in sight: it falls flat over the first
/// `FALL_SHARE` of it, then shrinks away.
pub(super) const TOPPLE_SECS: f32 = 0.5;
const FALL_SHARE: f32 = 0.6;
/// Shields falling at once: two hands at the busiest shielded run.
pub(super) const MAX_TOPPLES: usize = 8;
/// A left-behind shield falls as anything let go of does (m/s²).
const DROP_G: f32 = 9.8;

/// A shield let go of at song frame `f0`. It runs on the song clock
/// ([`Play::fight_clock`]), so a pause holds it mid-fall and a resume's
/// count-in does not drop it again.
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
    /// Beaten (a hit): it topples outwards. Otherwise its owner got away
    /// and it drops straight down.
    beaten: bool,
    f0: i64,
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
    /// Centre, orientation and remaining scale at song frame `clock`, or
    /// `None` once it has gone.
    pub(super) fn at(&self, clock: i64, rate: u32) -> Option<([f32; 3], Quat, f32)> {
        let age = (clock - self.f0) as f32 / rate as f32;
        let u = age / TOPPLE_SECS;
        if !(0.0..1.0).contains(&u) {
            return None;
        }
        let (pos, face) = if self.beaten {
            // Falls faster and faster until it lies flat, as a slab does.
            let fall = (u / FALL_SHARE).min(1.0);
            toppled(self.pos, self.face, self.size, self.out, std::f32::consts::FRAC_PI_2 * fall * fall)
        } else {
            // Upright and let go of: it drops, under no one's hand.
            let [x, y, z] = self.pos;
            ([x, y - 0.5 * DROP_G * age * age, z], self.face)
        };
        let k = ((u - FALL_SHARE) / (1.0 - FALL_SHARE)).max(0.0);
        Some((pos, face, 1.0 - k * k))
    }
}

pub(super) fn topple_scene(topples: &[Topple], clock: i64, rate: u32, scene: &mut Scene) {
    for s in topples {
        if let Some((pos, face, k)) = s.at(clock, rate) {
            let st = Stance { pos, face, size: s.size * k, body: s.trim, trim: s.trim, glow: 0.0, beat: None, id: 0 };
            enemies::shield(scene, &st, pos);
        }
    }
}

impl Play {
    /// A shielded target was decided: its shield, standing where it was
    /// drawn, starts to fall. A hit topples it outwards; a miss leaves it
    /// behind, greyed, to drop. Hidden targets (FADE) and Reduce Motion
    /// drop none.
    pub(super) fn topple_shield(&mut self, o: &Outcome, t: f64) {
        let beaten = match o.judgement {
            Judgement::Perfect | Judgement::Great | Judgement::Good => true,
            Judgement::Miss => false,
            _ => return,
        };
        if self.view.reduce_motion || o.part != Part::Note {
            return;
        }
        let targets = self.judge.targets();
        let Some(i) = targets.iter().position(|g| Some(g.id) == o.note_id && g.frame == o.target_frame) else { return };
        let tg = targets[i];
        let Form::Guard { side } = tg.form else { return };
        let Some(TargetView { pos, size, .. }) = self.target_view(&tg, o.frame, self.live_scale(t), || Self::kick_offset(&self.kicks, i, self.fight_clock(o.frame), self.rate)) else { return };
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
        let trim = enemies::trim(self.view.theme, s, kind_colour(tg.kind, &self.view.hands), &self.view.hands);
        let trim = scale3(if beaten { trim } else { escape::grey(trim) }, self.view.brightness);
        if self.topples.len() >= MAX_TOPPLES {
            self.topples.remove(0);
        }
        self.topples.push(Topple { pos: c, face, size, trim, out, beaten, f0: self.fight_clock(o.frame) });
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

    /// Song frames in `s` seconds.
    fn secs(s: f32) -> i64 {
        (s * RATE as f32) as i64
    }

    /// Where shield `s` is `age` seconds after it was let go of.
    fn after(s: &Topple, age: f32) -> Option<([f32; 3], Quat, f32)> {
        s.at(s.f0 + secs(age), RATE)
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
    fn a_hit_drops_the_shield_where_it_stood() {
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
        assert!(p.topples[0].beaten);
    }

    #[test]
    fn a_guard_that_gets_away_leaves_its_shield_to_drop_greyed() {
        for (cell, shield) in [("f2", "R"), ("b2", "L")] {
            let mut p = guard(cell, shield);
            let tg = p.judge.targets()[0];
            let last = tg.frame + p.judge.windows.good + p.judge.windows.late_grace;
            let standing = slabs(&p, last, 10.0);
            assert_eq!(standing.len(), 1);
            decide(&mut p, false, 10.0);
            assert_eq!((p.score.miss, p.topples.len(), p.fleeing.len()), (1, 1, 1), "{cell}: the owner flees, the shield stays");
            let s = p.topples[0];
            assert!(!s.beaten);
            // Its rims are greyed like its fleeing owner, not the live trim.
            let live = enemies::trim(p.view.theme, p.species(&tg), kind_colour(tg.kind, &p.view.hands), &p.view.hands);
            assert_eq!(s.trim, scale3(escape::grey(live), p.view.brightness));
            let left = slabs(&p, last + 1, 10.0);
            assert_eq!(left.len(), 1, "{cell}: drawn where it stood");
            let at = |g: &Instance| v([g.pos[0], g.pos[1], g.pos[2]]);
            assert!((at(&left[0]) - at(&standing[0])).len() <= KICK_M + 1e-3);
            // It drops straight down, faster and faster, and stays upright.
            let (p0, q0, k0) = after(&s, 0.0).unwrap();
            let (p1, q1, _) = after(&s, TOPPLE_SECS * 0.3).unwrap();
            let (p2, q2, k2) = after(&s, TOPPLE_SECS * 0.6).unwrap();
            assert_eq!((q0, q1, q2, k0, k2), (s.face, s.face, s.face, 1.0, 1.0));
            assert!(p1[0] == p0[0] && p1[2] == p0[2] && p2[0] == p0[0] && p2[2] == p0[2], "{cell}: straight down");
            assert!(p0[1] - p1[1] > 0.0 && p1[1] - p2[1] > 2.0 * (p0[1] - p1[1]), "{cell}: it speeds up");
            // Half its height down as it starts to shrink, a whole height
            // down near the end, and gone at the end.
            let height = enemies::SHIELD_BLOCKS[0].1[1] * s.size;
            assert!(p0[1] - p2[1] > 0.5 * height, "{cell}: {} m", p0[1] - p2[1]);
            let (p3, _, late) = after(&s, TOPPLE_SECS * 0.9).unwrap();
            assert!(p0[1] - p3[1] > height, "{cell}: {} m", p0[1] - p3[1]);
            assert!(late < 0.9 && late > 0.0);
            assert!(after(&s, TOPPLE_SECS).is_none());
        }
    }

    #[test]
    fn it_falls_flat_outwards_over_its_foot_then_shrinks_away() {
        // Shields on either side of either half of the field fall outwards.
        for (cell, shield, out) in [("f2", "R", 1.0), ("f2", "L", 1.0), ("b2", "L", -1.0), ("b2", "R", -1.0)] {
            let mut p = guard(cell, shield);
            decide(&mut p, true, 10.0);
            let s = p.topples[0];
            let (start, face0, k0) = after(&s, 0.0).unwrap();
            assert_eq!((face0, k0), (s.face, 1.0));
            let (flat, face, k) = after(&s, TOPPLE_SECS * FALL_SHARE).unwrap();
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
            let (_, _, late) = after(&s, TOPPLE_SECS * 0.9).unwrap();
            assert!(late < 0.9 && late > 0.0);
            assert!(after(&s, TOPPLE_SECS).is_none());
            p.update(s.f0 + secs(TOPPLE_SECS), 10.5, &mut Vec::new());
            assert!(p.topples.is_empty(), "cleared once gone");
        }
    }

    #[test]
    fn reduce_motion_fade_and_other_kinds_drop_nothing() {
        let mut calm = guard("f2", "R");
        calm.view.reduce_motion = true;
        decide(&mut calm, true, 10.0);
        let mut calm_miss = guard("f2", "R");
        calm_miss.view.reduce_motion = true;
        decide(&mut calm_miss, false, 10.0);
        let mut fade_miss = guard("f2", "R");
        fade_miss.set_modifier(Modifier::Fade);
        decide(&mut fade_miss, false, 10.0);
        for p in [&calm_miss, &fade_miss] {
            assert_eq!((p.score.miss, p.topples.len()), (1, 0));
        }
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
            let o = Outcome { note_id: Some(tg.id), judgement: Judgement::Great, error: 0, hand: Some(Hand::Left), frame: tg.frame + k as i64, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part: Part::Note, bullseye: false };
            p.topple_shield(&o, k as f64);
        }
        assert_eq!(p.topples.len(), MAX_TOPPLES);
        assert_eq!(p.topples[0].f0, tg.frame + 1);
    }

    /// A pause holds a falling shield with the targets, and the resume's
    /// count-in, back over the judged beat, does not drop it again.
    #[test]
    fn a_pause_holds_it_mid_fall_and_the_count_in_does_not_drop_it_again() {
        for shoot in [true, false] {
            let mut p = guard("f2", "R");
            decide(&mut p, shoot, 10.0);
            let f0 = p.topples[0].f0;
            let slab = |p: &Play, frame: i64, t: f64| {
                let s = slabs(p, frame, t);
                assert!(s.len() <= 1, "only the let-go shield: {}", s.len());
                s.first().map(|g| (v([g.pos[0], g.pos[1], g.pos[2]]), g.rot))
            };
            let start = slab(&p, f0, 10.0).expect("falling").0;
            let paused = f0 + secs(TOPPLE_SECS * 0.4);
            p.update(paused, 10.2, &mut Vec::new());
            let held = slab(&p, paused, 10.2).unwrap();
            assert!(held.0.y < start.y - 0.05, "shoot {shoot}: on its way down");
            assert_eq!(slab(&p, paused, 40.2), Some(held), "shoot {shoot}: thirty seconds paused hold it");
            for back in [secs(2.0), secs(1.0), secs(0.1)] {
                p.update(paused - back, 41.0, &mut Vec::new());
                assert_eq!(slab(&p, paused - back, 41.0), Some(held), "shoot {shoot}: {back} frames back it waits");
            }
            assert!(slab(&p, paused + secs(0.1), 42.0).unwrap().0.y < held.0.y, "shoot {shoot}: then it falls on");
            let gone = f0 + secs(TOPPLE_SECS);
            assert_eq!(slab(&p, gone, 42.2), None);
            p.update(gone, 42.2, &mut Vec::new());
            assert!(p.topples.is_empty());
        }
    }
}
