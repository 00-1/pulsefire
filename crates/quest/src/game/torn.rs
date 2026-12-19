//! A shot creature's moving parts come off whole (GAME_DESIGN §8). Before,
//! wings, rotors, tails and sails broke into the same voxels as the body.
//! Now they fly off as they were drawn at the hit, each out over its own
//! side, twirling over its outer edge, and fall and shrink away while the
//! body's voxels fly. A Perfect's hit-stop holds them a moment first. Same
//! meshes and colours as the living creature; nothing flies at the player.
//! Drawing only: the judge and the score do not change.

use super::*;

/// How long a torn limb stays in sight: within a hit's debris life.
pub(super) const TORN_SECS: f32 = 0.45;
/// Limbs in the air at once: two hands, each with a pair, twice over.
pub(super) const MAX_TORN: usize = 8;
/// Thrown out over its own side, up, and away from the player (m/s).
const OUT: f32 = 2.4;
const UP: f32 = 1.5;
/// Least speed away from the player. The fall adds this per unit of the
/// line of sight's rise, so a limb above the eye never drops back nearer.
const AWAY: f32 = 1.0;
const FALL_AWAY: f32 = 9.8 * TORN_SECS;
/// Twirl about the line of sight, over the outer edge (rad/s).
const SPIN: f32 = 11.0;
const GRAVITY: f32 = 9.8;

/// One limb that left its creature at display time `t0`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Torn {
    mesh: usize,
    inst: Instance,
    vel: [f32; 3],
    /// Unit line of sight through the creature: the twirl's axis.
    along: [f32; 3],
    /// Signed twirl rate.
    spin: f32,
    /// Hangs still this long first (a Perfect's hit-stop).
    hold: f32,
    t0: f64,
}

impl Torn {
    /// The limb as drawn at display time `t`, `None` once it has gone.
    pub(super) fn at(&self, t: f64) -> Option<Instance> {
        let age = (t - self.t0) as f32;
        if !(0.0..TORN_SECS).contains(&age) {
            return None;
        }
        let fly = (age - self.hold).max(0.0);
        let p = self.inst.pos;
        let pos = [p[0] + self.vel[0] * fly, p[1] + self.vel[1] * fly - 0.5 * GRAVITY * fly * fly, p[2] + self.vel[2] * fly, p[3]];
        let rot = math::quat_mul(math::quat_axis_angle(self.along, self.spin * fly), self.inst.rot);
        // Full size for the first 60%, then it shrinks away; its glow goes as it flies.
        let k = ((age / TORN_SECS - 0.6) / 0.4).max(0.0);
        let size = 1.0 - k * k;
        let s = self.inst.scale;
        let c = self.inst.color;
        Some(Instance { pos, scale: [s[0] * size, s[1] * size, s[2] * size, s[3]], rot, color: [c[0], c[1], c[2], c[3] * (1.0 - age / TORN_SECS)] })
    }
}

pub(super) fn torn_scene(torn: &[Torn], t: f64, scene: &mut Scene) {
    for l in torn {
        if let Some(i) = l.at(t) {
            scene.add(l.mesh, i);
        }
    }
}

/// Velocity of a limb on `side` of a creature facing `face`, seen along `along`.
fn throw(face: Quat, side: f32, along: [f32; 3]) -> [f32; 3] {
    let out = math::quat_rotate(face, [side * OUT, 0.0, 0.0]);
    let vel = [out[0], out[1] + UP, out[2]];
    let least = AWAY + FALL_AWAY * along[1].max(0.0);
    let add = (least - dot3(vel, along)).max(0.0);
    [0, 1, 2].map(|i| vel[i] + add * along[i])
}

impl Play {
    /// The last hit on `tg` broke it: the limbs it was drawn with come off.
    /// Plates still to shed, a guard behind its shield, mites and Reduce
    /// Motion keep theirs (they have none, or the body stays).
    pub(super) fn tear_limbs(&mut self, o: &Outcome, tg: &Target, hold: f32, t: f64) {
        if self.view.reduce_motion || matches!(tg.role, Role::Pip(_)) || !matches!(tg.form, Form::Plain | Form::Splitter | Form::Armour { left: 0 }) {
            return;
        }
        let targets = self.judge.targets();
        let Some(i) = targets.iter().position(|g| g.id == tg.id && g.frame == tg.frame && g.sub == tg.sub) else { return };
        let live = self.live_scale(t);
        let Some(TargetView { pos, size, to_hit, vis, .. }) = self.target_view(tg, o.frame, live, || Self::kick_offset(&self.kicks, i, t)) else { return };
        let s = self.species(tg);
        let body = kind_colour(tg.kind, &self.view.hands);
        let st = Stance {
            pos,
            face: self.face_head(pos),
            size,
            body: scale3(body, self.view.brightness),
            trim: scale3(enemies::trim(self.view.theme, s, body, &self.view.hands), self.view.brightness),
            glow: core_glow(to_hit) * live * vis,
            beat: Some(self.tempo.beat_at_seconds(o.frame as f64 / f64::from(self.rate))),
            id: tg.id,
        };
        let along = self.away(pos);
        for l in enemies::limbs(s, &st, Some(to_hit)).into_iter().flatten() {
            if self.torn.len() >= MAX_TORN {
                self.torn.remove(0);
            }
            let vel = throw(st.face, l.side, along);
            self.torn.push(Torn { mesh: l.mesh, inst: l.inst, vel, along, spin: -l.side * SPIN, hold, t0: t });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BASE_MESHES;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    /// A plain tap on its beat in song `theme`, at `cell`.
    fn tap(theme: u8, cell: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any {cell}\n");
        let mut p = Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD);
        p.view.theme = theme;
        p
    }

    /// Instances of limb meshes (not bodies) in the draw list.
    fn limb_instances(scene: &Scene) -> Vec<Instance> {
        scene.lists[BASE_MESHES + enemies::SPECIES..BASE_MESHES + enemies::ENEMY_MESHES].iter().flatten().copied().collect()
    }

    /// Shoot the tap dead on its beat from the head.
    fn shoot(p: &mut Play, t: f64) {
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let mut cues = Vec::new();
        let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
        p.shoot(tg.frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
        p.update(tg.frame, t, &mut cues);
    }

    /// The first song whose species for note 1 has a pair of limbs, and how many.
    fn limbed() -> (u8, usize) {
        let theme = (0..13u8).find(|&th| enemies::limbs(enemies::common(th, 1), &stance(), None).iter().all(Option::is_some)).expect("a biome with a winged common creature");
        (theme, 2)
    }

    fn stance() -> Stance {
        Stance { pos: [0.0, 1.6, -6.0], face: math::QUAT_ID, size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat: Some(0.0), id: 1 }
    }

    #[test]
    fn a_shot_creatures_limbs_come_off_where_they_were_and_fly_out_over_their_own_sides() {
        let (theme, n) = limbed();
        let mut p = tap(theme, "f2");
        let tg = p.judge.targets()[0];
        let frame = tg.frame;
        let t = 2.0;
        // As drawn just before the shot.
        let mut before = Scene::default();
        p.build_scene(frame, t, p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE)), &[HandPose::default(); 2], &mut before);
        let drawn = limb_instances(&before);
        assert_eq!(drawn.len(), n);
        shoot(&mut p, t);
        assert_eq!(p.torn.len(), n, "every limb comes off");
        let first: Vec<Instance> = p.torn.iter().map(|l| l.at(t).expect("there at the hit")).collect();
        for (l, d) in first.iter().zip(&drawn) {
            assert!((0..3).all(|k| (l.pos[k] - d.pos[k]).abs() < KICK_M + 0.02), "starts where it was drawn: {:?} {:?}", l.pos, d.pos);
            assert_eq!(l.pos[3], d.pos[3], "same trim");
        }
        // Each flies out over its own side of the creature.
        let centre = a(p.judge.position(&tg, frame));
        let right = math::quat_rotate(p.face_head(centre), [1.0, 0.0, 0.0]);
        let later = t + 0.2;
        for l in &p.torn {
            let (from, to) = (l.at(t).unwrap().pos, l.at(later).unwrap().pos);
            let side = dot3([0, 1, 2].map(|k| from[k] - centre[k]), right);
            let moved = dot3([0, 1, 2].map(|k| to[k] - from[k]), right);
            assert!(side * moved > 0.0 && moved.abs() > 0.2, "out over its side: {side} {moved}");
        }
        // The two of a pair twirl opposite ways.
        assert!(p.torn[0].spin * p.torn[1].spin < 0.0);
    }

    #[test]
    fn limbs_are_as_faint_as_the_creature_they_left() {
        let (theme, n) = limbed();
        let glow = |fade: bool| {
            let mut p = tap(theme, "f2");
            if fade {
                p.set_modifier(Modifier::Fade);
            }
            // Early, while FADE still shows some of it.
            let tg = p.judge.targets()[0];
            let early = Outcome { note_id: Some(tg.id), judgement: Judgement::Good, error: 0, hand: Some(Hand::Left), frame: tg.frame - p.judge.approach_frames() * 2 / 5, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part: Part::Note, bullseye: false };
            p.tear_limbs(&early, &tg, 0.0, 1.0);
            assert_eq!(p.torn.len(), n);
            let mut s = Scene::default();
            p.torn.iter().for_each(|l| s.add(l.mesh, l.at(1.0).unwrap()));
            limb_instances(&s)[0].color[3]
        };
        assert!(glow(true) < glow(false) * 0.9, "{} {}", glow(true), glow(false));
        // Gone with everything else once a failed run has dissolved.
        let mut p = tap(theme, "f2");
        shoot(&mut p, 1.0);
        p.fail_t = Some(1.05 - DISSOLVE_SECS);
        let mut s = Scene::default();
        p.build_scene(p.judge.targets()[0].frame, 1.1, 0.0, &[HandPose::default(); 2], &mut s);
        assert!(!p.torn.is_empty() && limb_instances(&s).is_empty());
    }

    #[test]
    fn torn_limbs_never_come_at_the_player_shrink_away_and_reduce_motion_keeps_them() {
        let (theme, n) = limbed();
        // High and low in the field, left and right.
        for cell in ["a1", "f1", "a3", "f3", "c2"] {
            let mut p = tap(theme, cell);
            shoot(&mut p, 1.0);
            assert_eq!(p.torn.len(), n, "{cell}");
            let head = HEAD;
            for l in &p.torn {
                let start = l.at(1.0).unwrap();
                let mut last = f32::MIN;
                for i in 0..45 {
                    let now = l.at(1.0 + f64::from(i) * 0.01).expect("still there");
                    let far = dot3([0, 1, 2].map(|k| now.pos[k] - head[k]), l.along);
                    assert!(far >= last - 1e-4, "{cell}: comes nearer at {i}");
                    last = far;
                    if i > 30 {
                        assert!(now.scale[0] < start.scale[0], "shrinks");
                    }
                }
                assert!(l.at(1.0 + f64::from(TORN_SECS)).is_none());
                assert!(TORN_SECS <= crate::debris::MAX_SECS);
            }
            // Drawn into the scene, then gone.
            let mut s = Scene::default();
            torn_scene(&p.torn, 1.1, &mut s);
            assert_eq!(limb_instances(&s).len(), n);
            let mut s = Scene::default();
            torn_scene(&p.torn, 1.0 + f64::from(TORN_SECS), &mut s);
            assert!(limb_instances(&s).is_empty());
        }
        let mut calm = tap(theme, "c2");
        calm.view.reduce_motion = true;
        shoot(&mut calm, 1.0);
        assert!(calm.torn.is_empty());
    }

    #[test]
    fn a_limbless_creature_tears_nothing_and_the_air_holds_at_most_max_torn() {
        let bare = (0..13u8).find(|&th| enemies::limbs(enemies::common(th, 1), &stance(), None).iter().all(Option::is_none)).expect("a biome with a limbless common creature");
        let mut p = tap(bare, "c2");
        shoot(&mut p, 1.0);
        assert!(p.torn.is_empty());
        // The oldest go first when the air is full.
        let (theme, _) = limbed();
        let mut p = tap(theme, "c2");
        let mut q = tap(theme, "c2");
        shoot(&mut q, 0.0);
        // Still in the air when the next creature breaks.
        p.torn = vec![Torn { t0: 0.9, ..q.torn[0] }; MAX_TORN];
        shoot(&mut p, 1.0);
        assert_eq!(p.torn.len(), MAX_TORN);
        assert_eq!(p.torn.iter().filter(|l| l.t0 == 1.0).count(), 2, "the newest pair in, the oldest out");
    }
}
