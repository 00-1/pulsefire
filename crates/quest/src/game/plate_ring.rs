//! An off-beat shot into an armoured enemy's plates (GAME_DESIGN §2) is
//! still a stray, but it rings off the steel: a pale spark where it struck,
//! the firmer buzz of a struck shield, and the plates still on it flash
//! bright for a moment. Shooting again straight after a plate came off, or
//! while it is still far out, now says "steel, wait for its beat" instead of
//! a plain clink. Feedback only: the judge and the score do not change.
//!
//! The flash runs on the song clock ([`Play::fight_clock`]), as shed plates
//! and toppled shields do: a pause holds the steel as lit as it was, a
//! resume's count-in leaves it so, and it fades on once play passes the
//! pause point. WATCH shows it as it was played.

use super::deflect::{CLANG_HAPTIC, SPARK};
use super::*;

/// How long struck plates stay lit, and the spark's life.
pub(super) const RING_SECS: f32 = 0.16;
/// The spark ring, over the target's size: smaller than a shield's, as a
/// plate is struck on its face, not its rim.
const RING_SCALE: f32 = 1.0;
/// Steel glow of a worn plate, and of a plate just struck.
pub(super) const WORN: f32 = 0.55;
pub(super) const LIT: f32 = 1.0;
/// Strikes kept at once: two hands at the busiest armoured run.
pub(super) const MAX_RINGS: usize = 8;

/// A shot that rang off the plates of note `note` at song frame `f0`.
/// Keyed by the note, not the part, since every hit on an armoured one
/// draws the same body.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ring {
    note: u32,
    pub f0: i64,
}

impl Ring {
    /// How far through its flash this ring is at song clock `clock`, 0 at
    /// the strike and 1 as it goes out; `None` before or after.
    pub(super) fn age(&self, clock: i64, rate: u32) -> Option<f32> {
        let k = (clock - self.f0) as f32 / (RING_SECS * rate as f32);
        (0.0..=1.0).contains(&k).then_some(k)
    }
}

/// Steel glow of note `note`'s plates at song clock `clock`.
pub(super) fn steel(rings: &[Ring], note: u32, clock: i64, rate: u32) -> f32 {
    let lit = rings.iter().filter(|r| r.note == note).filter_map(|r| r.age(clock, rate)).map(|k| 1.0 - k).fold(0.0f32, f32::max);
    WORN + (LIT - WORN) * lit
}

impl Play {
    /// Where this stray first meets an armoured enemy that still wears
    /// plates, its drawn size and its note. `later` holds this poll's
    /// outcomes after the stray: the other hand may since have taken the
    /// plate it struck.
    fn plates_struck(&self, press: &Input, later: &[Outcome], t: f64) -> Option<([f32; 3], f32, u32)> {
        let prior = &self.kicks[..self.kicks.partition_point(|k| k.t0 < t)];
        let live = self.live_scale(t);
        let dir = math::normalize(a(press.ray.dir));
        let origin = a(press.ray.origin);
        let mut visible = self.judge.visible_range(press.frame);
        if !later.is_empty() {
            let earliest = press.frame - self.judge.windows.good;
            visible.start = self.judge.targets()[..visible.start].partition_point(|tg| tg.frame < earliest);
        }
        visible
            .filter_map(|i| {
                let tg = self.judge.targets()[i];
                let Form::Armour { left } = tg.form else { return None };
                let taken_since = later.iter().any(|o| o.note_id == Some(tg.id) && o.target_frame == tg.frame);
                if left == 0 || (self.judge.state(i) != TargetState::Pending && !taken_since) || (!taken_since && self.drawn_by_another(i, press.frame)) {
                    return None;
                }
                let TargetView { pos, size, .. } = self.target_view(&tg, press.frame, live, || Self::kick_offset(prior, i, self.fight_clock(press.frame), self.rate))?;
                let oc = [pos[0] - origin[0], pos[1] - origin[1], pos[2] - origin[2]];
                let along = dot3(oc, dir);
                let miss2 = dot3(oc, oc) - along * along;
                if along <= 0.0 || miss2 > size * size {
                    return None;
                }
                let depth = along - (size * size - miss2).sqrt();
                Some((depth, size, tg.id))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0))
            .map(|(depth, size, note)| {
                // Just in front of the steel, towards the player.
                let d = depth - 0.01 * size;
                ([origin[0] + dir[0] * d, origin[1] + dir[1] * d, origin[2] + dir[2] * d], size, note)
            })
    }

    /// Ring the plates this stray struck, if any. Gives the buzz to use.
    pub(super) fn ring_plates(&mut self, press: &Input, outcome: usize, t: f64) -> Option<(f32, u32)> {
        let (pos, size, note) = self.plates_struck(press, &self.outcomes[outcome + 1..], t)?;
        self.push_fx(Fx { kind: FxKind::Shock { radius: size * RING_SCALE, secs: RING_SECS }, pos, t0: t, colour: SPARK });
        if self.plate_rings.len() >= MAX_RINGS {
            self.plate_rings.remove(0);
        }
        self.plate_rings.push(Ring { note, f0: self.fight_clock(press.frame) });
        Some(CLANG_HAPTIC)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    /// An armoured one on beat 2 at 120 BPM that takes three hits, a beat apart.
    fn armour() -> Play {
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\narmour 960 1 any d2 n=2 step=480\n";
        Play::new(&Chart::parse(src).unwrap(), RATE, HEAD)
    }

    /// Shoot from the head at `frame`, `x` sizes to the side of where
    /// target `i` is drawn. Returns the judgement, the last buzz and the
    /// steel sparks.
    fn shoot(p: &mut Play, i: usize, frame: i64, x: f32) -> (Judgement, Option<f32>, usize) {
        let tg = p.judge.targets()[i];
        let at = a(p.judge.position(&tg, frame));
        let size = p.judge.radius * tg.radius_scale;
        let o = math::quat_rotate(p.face_head(at), [x * size, 0.0, 0.0]);
        let aim = [at[0] + o[0] - HEAD[0], at[1] + o[1] - HEAD[1], at[2] + o[2] - HEAD[2]];
        let mut cues = Vec::new();
        let t = frame as f64 / f64::from(RATE);
        p.shoot(frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
        p.update(frame, t, &mut cues);
        let buzz = cues.iter().rev().find_map(|c| match c {
            Cue::Haptic { amplitude, .. } => Some(*amplitude),
            _ => None,
        });
        let sparks = p.fx.iter().filter(|f| matches!(f.kind, FxKind::Shock { .. }) && f.colour == SPARK && (f.t0 - t).abs() < 1e-9).count();
        (p.outcomes().last().unwrap().judgement, buzz, sparks)
    }

    /// Glow of the drawn plates' steel (1.75 wide, 0.34 high, 0.2 deep).
    fn plate_glows(p: &Play, frame: i64) -> Vec<f32> {
        plate_glows_at(p, frame, frame as f64 / f64::from(RATE))
    }

    /// The same, drawn at display time `t`: a pause lets it run on.
    fn plate_glows_at(p: &Play, frame: i64, t: f64) -> Vec<f32> {
        let mut scene = Scene::default();
        p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut scene);
        scene.lists[MeshId::Cube as usize]
            .iter()
            .filter(|g| (g.scale[1] - 0.34 / 1.75 * g.scale[0]).abs() < 1e-5 && (g.scale[2] - 0.2 / 1.75 * g.scale[0]).abs() < 1e-5)
            .map(|g| g.color[3])
            .collect()
    }

    #[test]
    fn an_early_shot_into_the_plates_rings_off_them() {
        let mut p = armour();
        let head = p.judge.targets()[0].frame;
        // Half a beat early: far outside every window.
        let early = head - RATE as i64 / 4;
        assert_eq!(plate_glows(&p, early), vec![WORN; 2], "two plates, worn");
        let (j, buzz, sparks) = shoot(&mut p, 0, early, 0.0);
        assert_eq!((j, buzz, sparks), (Judgement::Stray, Some(CLANG_HAPTIC.0), 1));
        assert_eq!(p.judge.state(0), TargetState::Pending, "it wears nothing down");
        let lit = plate_glows(&p, early + 1);
        assert_eq!(lit.len(), 2);
        assert!(lit.iter().all(|&g| g > 0.95), "struck plates flash: {lit:?}");
        let half = early + (f64::from(RING_SECS) * 0.5 * f64::from(RATE)) as i64;
        assert!(plate_glows(&p, half).iter().all(|&g| g > WORN + 0.1 && g < LIT - 0.1), "fading");
        let after = early + (f64::from(RING_SECS) * f64::from(RATE)) as i64 + 10;
        assert_eq!(plate_glows(&p, after), vec![WORN; 2], "back to worn steel");
    }

    #[test]
    fn a_shot_straight_after_a_plate_comes_off_rings_the_rest() {
        let mut p = armour();
        let head = p.judge.targets()[0].frame;
        let (j, _, _) = shoot(&mut p, 0, head, 0.0);
        assert_eq!(j, Judgement::Perfect);
        // A quarter beat later the next hit is still half a beat away.
        let (j, buzz, sparks) = shoot(&mut p, 1, head + RATE as i64 / 8, 0.0);
        assert_eq!((j, buzz, sparks), (Judgement::Stray, Some(CLANG_HAPTIC.0), 1));
        // The plate just shed is still in the air, worn; the one left is lit.
        let g = plate_glows(&p, head + RATE as i64 / 8 + 1);
        assert_eq!(g.iter().filter(|&&x| x > 0.95).count(), 1, "{g:?}");
    }

    #[test]
    fn wide_shots_the_last_hit_and_hidden_armour_give_the_plain_stray() {
        // Wide of it.
        let mut p = armour();
        let head = p.judge.targets()[0].frame;
        assert_eq!(shoot(&mut p, 0, head - RATE as i64 / 4, 2.5), (Judgement::Stray, Some(0.20), 0));
        // No plates left: the last hit's body is bare.
        let mut p = armour();
        for i in 0..2 {
            let f = p.judge.targets()[i].frame;
            assert_eq!(shoot(&mut p, i, f, 0.0).0, Judgement::Perfect);
        }
        let last = p.judge.targets()[2].frame;
        assert_eq!(shoot(&mut p, 2, last - RATE as i64 / 8, 0.0), (Judgement::Stray, Some(0.20), 0));
        // Dissolving after a fail, or faded out.
        for fade in [true, false] {
            let mut p = armour();
            let near = head - RATE as i64 / 4;
            if fade {
                p.set_modifier(Modifier::Fade);
            } else {
                p.fail_t = Some(near as f64 / f64::from(RATE) - DISSOLVE_SECS - 0.1);
            }
            assert_eq!(shoot(&mut p, 0, near, 0.0), (Judgement::Stray, Some(0.20), 0), "fade {fade}");
        }
    }

    #[test]
    fn a_pause_holds_the_flash_and_the_count_in_does_not_flash_it_again() {
        let mut p = armour();
        let early = p.judge.targets()[0].frame - RATE as i64 / 4;
        shoot(&mut p, 0, early, 0.0);
        assert_eq!(p.plate_rings.len(), 1);
        assert_eq!(p.plate_rings[0].f0, early, "it starts on the strike's frame");
        let at = |p: &Play, frame: i64, t: f64| {
            let g = plate_glows_at(p, frame, t);
            assert_eq!(g.len(), 2, "two plates");
            g[0]
        };
        // Paused part way through the flash.
        let paused = early + (f64::from(RING_SECS) * 0.4 * f64::from(RATE)) as i64;
        let t = paused as f64 / f64::from(RATE);
        p.update(paused, t, &mut Vec::new());
        let held = at(&p, paused, t);
        assert!(held > WORN + 0.1 && held < LIT - 0.1, "part lit: {held}");
        assert_eq!(at(&p, paused, t + 30.0), held, "thirty seconds paused hold it");
        assert_eq!(p.plate_rings.len(), 1);
        // The count-in starts back before the strike and plays up to the pause.
        for back in [2.0, 1.0, 0.1, 0.01] {
            let f = paused - (back * f64::from(RATE)) as i64;
            p.update(f, t + 31.0, &mut Vec::new());
            assert_eq!(p.plate_rings.len(), 1, "{back} s back it is kept");
            // Further back the armour itself is not yet in view.
            let drawn = plate_glows_at(&p, f, t + 31.0);
            assert!(drawn.iter().all(|&g| g == held), "{back} s back it neither flashes again nor goes out: {drawn:?}");
        }
        assert_eq!(plate_glows(&p, paused - RATE as i64 / 100).len(), 2, "drawn just before the pause point");
        // Past the pause it fades on, and is gone and cleared in time.
        let on = at(&p, paused + RATE as i64 / 100, t + 32.0);
        assert!(on < held && on > WORN, "fading on: {on}");
        let gone = early + (f64::from(RING_SECS) * f64::from(RATE)) as i64 + 10;
        assert_eq!(at(&p, gone, t + 32.2), WORN);
        p.update(gone, t + 32.2, &mut Vec::new());
        assert!(p.plate_rings.is_empty());
    }

    #[test]
    fn a_hit_on_the_beat_never_rings() {
        let mut p = armour();
        let head = p.judge.targets()[0].frame;
        let (j, _, sparks) = shoot(&mut p, 0, head, 0.0);
        assert_eq!((j, sparks), (Judgement::Perfect, 0));
        assert!(p.plate_rings.is_empty());
    }

    #[test]
    fn rings_are_kept_per_note_and_capped() {
        let rings: Vec<Ring> = (0..3).map(|k| Ring { note: 7, f0: k * 2400 }).collect();
        assert_eq!(steel(&rings, 8, 4800, RATE), WORN, "another note stays worn");
        assert_eq!(steel(&rings, 7, 4800, RATE), LIT, "the newest strike is at full");
        assert_eq!(steel(&rings, 7, -48_000, RATE), WORN, "nothing before the first strike");
        let mut p = armour();
        let head = p.judge.targets()[0].frame;
        for k in 0..MAX_RINGS as i64 + 3 {
            shoot(&mut p, 0, head - RATE as i64 / 2 + k * 200, 0.0);
        }
        assert_eq!(p.plate_rings.len(), MAX_RINGS);
        assert_eq!(p.plate_rings.capacity(), MAX_RINGS, "never grows in play");
    }
}
