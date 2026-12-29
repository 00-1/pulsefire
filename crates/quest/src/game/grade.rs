//! Keep rising judgement words off the next aim point. The same instances
//! go to both eyes. A conflict in either eye ends the word for both.

use super::popups::Label;
use super::{a, Cue, Form, Input, Kick, MAX_KICKS, NoteKind, Outcome, Sfx, SfxCmd, TargetState, TargetView, ring_scale, ray_sphere};
use super::{math, text, v, Fx, FxKind, Judgement, Play, Quat, Scene, Vec3, MARK_SECS, MAX_MARKS};
use pulsefire_core::geom::v3;
use pulsefire_game::font;

/// Eye displacement from the tracked midpoint, in any direction (metres).
const EYE: f32 = 0.04;

/// The four planes from the viewer through the edges of a word. Positive
/// signed distance from any one plane puts a point outside the word.
#[derive(Clone, Copy, Default)]
struct Footprint {
    planes: [Vec3; 4],
    forward: Vec3,
    depth: f32,
}

impl Footprint {
    fn new(centre: Vec3, face: Quat, word: &str, px: f32) -> Self {
        // Text is upright, yawed towards the arena centre. The player may
        // have moved, so the viewing ray need not be normal to the label.
        let right = v(math::quat_rotate(face, [1.0, 0.0, 0.0]));
        let up = v3(0.0, 1.0, 0.0);
        let forward = up.cross(right);
        let depth = centre.dot(forward);
        let side = |axis: Vec3, half: f32| (axis * depth - forward * (centre.dot(axis) + half)).norm();
        let w = 0.5 * px * font::text_width(word) as f32;
        let h = 0.5 * px * font::HEIGHT as f32;
        Self { planes: [side(right, w), side(-right, w), side(up, h), side(-up, h)], forward, depth }
    }

    fn covers(&self, target: Vec3, radius: f32) -> bool {
        if self.depth <= EYE {
            return true;
        }
        // On a ray from eye e through glyph g, a point p = (1-u)e + ug
        // can extend at most |1-u| * EYE beyond any plane. Bound |1-u|
        // by the depth gap / eye-to-word depth, including the whole sphere.
        let gap = (target.dot(self.forward) - self.depth).abs() + radius;
        let limit = radius + EYE * gap / (self.depth - EYE);
        self.planes.iter().all(|n| n.dot(target) <= limit)
    }
}

#[derive(Clone, Copy, Default)]
struct Mark {
    fx: usize,
    word: &'static str,
    /// What the hit was worth instead of a word.
    label: Option<Label>,
    centre: [f32; 3],
    face: Quat,
    px: f32,
    colour: [f32; 4],
    footprint: Footprint,
    blocked: bool,
}

impl Mark {
    fn text(&self) -> &str {
        self.label.as_ref().map_or(self.word, Label::as_str)
    }
}

/// A word's glyph pixel, metres.
const WORD_PX: f32 = 0.036;
/// Lowest edge of a label over the middle of the word below it.
const LABEL_UP: f32 = (0.5 * font::HEIGHT as f32 + 1.5) * WORD_PX;

/// At most MAX_MARKS live words and as many labels, enforced by Play::push_fx. Only visit
/// targets the renderer actually draws, including their spring offsets.
pub(super) struct Grades {
    viewer: Vec3,
    marks: [Mark; 2 * MAX_MARKS],
    len: usize,
}

impl Grades {
    pub(super) fn new(play: &Play, t: f64, viewer: Vec3) -> Self {
        let mut grades = Self { viewer, marks: [Mark::default(); 2 * MAX_MARKS], len: 0 };
        for (fx, f) in play.fx.iter().enumerate() {
            let (word, label) = match f.kind {
                FxKind::Mark(Judgement::Perfect) => ("PERFECT", None),
                FxKind::Mark(Judgement::Great) => ("GREAT", None),
                FxKind::Mark(Judgement::Good) => ("GOOD", None),
                FxKind::Mark(Judgement::MineHit) => ("MINE", None),
                FxKind::Mark(_) => ("MISS", None),
                FxKind::Advice(word, _) => (word, None),
                FxKind::Gain(g) => ("", Some(g)),
                _ => continue,
            };
            let k = ((t - f.t0).max(0.0) / MARK_SECS) as f32;
            if k >= 1.0 {
                continue;
            }
            // Solid tiles shrink as they dim so they never finish as black text.
            let full = match f.kind {
                FxKind::Advice(_, _) => 0.026,
                _ => label.map_or(WORD_PX, |g| g.px()),
            };
            let px = full * (1.0 - 0.85 * k * k);
            // Over the word of the same hit, or in its place.
            let worded = label.is_some() && play.fx.iter().any(|w| w.kind.word() && w.t0 == f.t0 && w.pos == f.pos);
            let up = if worded { LABEL_UP + 0.5 * font::HEIGHT as f32 * full } else { 0.0 };
            let label = label.map(|g| g.label());
            let rise = if play.view.reduce_motion { 0.0 } else { 0.35 * (1.0 - (1.0 - k) * (1.0 - k)) };
            let centre = [f.pos[0], f.pos[1] + play.judge.radius * 1.3 + up + rise, f.pos[2]];
            let face = play.face_head(f.pos);
            // Brightness in tone steps; size and rise stay smooth.
            let [r, g, b] = f.colour.map(|c| c * crate::mark_tone::shade(k));
            let mut mark = Mark { fx, word, label, centre, face, px, colour: [r, g, b, 1.0], ..Mark::default() };
            mark.footprint = Footprint::new(v(centre) - viewer, face, mark.text(), px);
            grades.marks[grades.len] = mark;
            grades.len += 1;
        }
        grades
    }

    pub(super) fn protect(&mut self, pos: [f32; 3], radius: f32) {
        let target = v(pos) - self.viewer;
        for m in &mut self.marks[..self.len] {
            m.blocked = m.blocked || m.footprint.covers(target, radius);
        }
    }

    pub(super) fn draw(&self, scene: &mut Scene) {
        for m in &self.marks[..self.len] {
            if !m.blocked {
                text(scene, m.text(), m.centre, m.face, m.px, m.colour);
            }
        }
    }

    /// Never let an old word pop back when its blocker is shot. Remove
    /// from the back so earlier effect indices remain valid.
    pub(super) fn retire(self, effects: &mut Vec<Fx>) {
        for m in self.marks[..self.len].iter().rev().filter(|m| m.blocked) {
            effects.remove(m.fx);
        }
    }
}

impl Play {
    // The judge has already advanced past expired targets. Include the
    // last delivery grace and undo later hits in this poll for display.
    pub(super) fn mistimed(&self, e: &Input, later: &[Outcome], t: f64) -> Option<(usize, TargetView, i64)> {
        let j = &self.judge;
        let w = j.windows;
        let first = j.targets().partition_point(|g| g.frame < e.frame - w.good - w.late_grace);
        let prior = &self.kicks[..self.kicks.partition_point(|k| k.t0 < t && k.f0 < e.frame)];
        (first..j.visible_range(e.frame).end).filter_map(|i| {
            let g = &j.targets()[i];
            let error = e.frame - g.frame;
            if g.kind == NoteKind::Mine || e.frame < g.arrive - j.lead_frames(g)
                || self.drawn_by_another(i, e.frame) {
                return None;
            }
            match j.state(i) {
                TargetState::Pending => {}
                TargetState::Done(Judgement::Miss) if error > w.good => {}
                _ if later.iter().any(|o| o.note_id == Some(g.id) && o.target_frame == g.frame
                    && o.hand.is_some_and(|h| g.kind.accepts(h))) => {}
                _ => return None,
            }
            let view = self.target_view(g, e.frame, self.live_scale(t),
                || Self::kick_offset(prior, i, self.fight_clock(e.frame), self.rate))?;
            let r = view.size * j.hit_radius(g) / (j.radius * g.radius_scale);
            let depth = ray_sphere(e.ray, v(view.pos), r)?;
            Some((depth, i, view, error))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i, view, error)| (i, view, error))
    }

    pub(super) fn explain_stray(&mut self, e: &Input, index: usize, t: f64, cues: &mut Vec<Cue>) -> bool {
        let Some((i, view, error)) = self.mistimed(e, &self.outcomes[index + 1..], t) else { return false };
        let g = self.judge.targets()[i];
        if matches!(g.form, Form::Armour { left: 1.. }) { self.dull_plates(g.id, e.frame); }
        let good = self.judge.windows.good;
        let word = if error < -good { "EARLY" } else if error > good { "LATE" }
            else if !g.kind.accepts(e.hand) { "WRONG HAND" } else { return false };
        // trace_shot already springs the nearest grazed shell. An assisted
        // shot or a nearer graze can leave this particular shell still.
        if !self.kicks.iter().any(|k| k.target == i && (k.t0 == t || k.f0 == e.frame)) {
            if self.kicks.len() >= MAX_KICKS { self.kicks.remove(0); }
            self.kicks.push(Kick { target: i, dir: a(e.ray.dir.norm()), t0: t, f0: self.fight_clock(e.frame) });
        }
        let head = self.judge.arena.head;
        let delta = v(view.pos) - head;
        let scale = self.judge.arena.strike / delta.len();
        let mut pos = a(head + delta * scale);
        // Leave room for the closing ring, including its outer band.
        pos[1] += 1.35 * ring_scale(view.size, view.to_hit) * scale;
        if word != "WRONG HAND" {
            self.last_err = Some((error as f32 * 1000.0 / self.rate as f32, t));
        }
        self.say(FxKind::Advice(word, error), pos, t, [0.52; 3]);
        cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Miss, pan: self.listener.pan(v(view.pos)), gain: 0.4, variant: 0 }));
        cues.push(Cue::Haptic { hand: e.hand as usize, amplitude: 0.38, ms: 35 });
        true
    }

    pub(super) fn say(&mut self, kind: FxKind, pos: [f32; 3], t: f64, colour: [f32; 3]) {
        if self.fx.iter().any(|f| f.kind.word() && t - f.t0 < 0.14) {
            if !matches!(kind, FxKind::Advice("LATE" | "WRONG HAND" | "BREAK" | "EARLY", _) | FxKind::Mark(Judgement::MineHit)) { return; }
            self.fx.retain(|f| !f.kind.word() || t - f.t0 >= 0.14);
        }
        self.push_fx(Fx { kind, pos, t0: t, colour });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{a, Chart, Hand, HandPose, MeshId, Modifier, PulseTrack, TargetState};
    use crate::math::QUAT_ID;

    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];
    const INK: [f32; 3] = [0.41, 0.72, 0.53];

    fn play(note: &str) -> Play {
        let chart = Chart::parse(&format!("pulsefire-chart 1\nsong test\ndifficulty hard\nseed 1\ntempo 0 120\n{note}\n")).unwrap();
        Play::new(&chart, 48_000, HEAD)
    }

    fn mark(pos: [f32; 3]) -> Fx {
        Fx { kind: FxKind::Mark(Judgement::Perfect), pos, t0: 0.0, colour: INK }
    }

    #[test]
    fn a_stray_has_a_reason_only_on_a_visible_target() {
        for (offset, hand, expected) in [
            (-1, Hand::Left, "EARLY"),
            (1, Hand::Left, "LATE"),
            (0, Hand::Right, "WRONG HAND"),
        ] {
            let mut p = play("tap 960 1 L d2");
            let g = p.judge.targets()[0];
            let error = offset * (p.judge.windows.good + 1);
            let frame = g.frame + error;
            let dir = p.judge.position(&g, frame) - v(HEAD);
            let pose = HandPose { pos: HEAD, rot: math::quat_look(a(dir)), valid: true };
            let mut cues = Vec::new();
            p.shoot(frame, hand, pose, 1.0, &mut cues);
            p.update(frame, 1.0, &mut cues);
            assert_eq!(p.outcomes().last().unwrap().judgement, Judgement::Stray);
            assert!(p.particles.is_empty());
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Miss)));
            if offset <= 0 {
                assert_eq!(p.judge.state(0), TargetState::Pending);
            }
            let mut scene = Scene::default();
            p.build_tracked_scene(frame, 1.0, 0.0, &PulseTrack::default(), true,
                &[HandPose::default(); 2], HEAD, &mut scene);
            assert!(p.fx.iter().any(|f| f.kind == FxKind::Advice(expected, error)));
        }
    }

    #[test]
    fn advice_survives_a_later_hit_in_the_same_poll() {
        let mut p = play("tap 960 1 R d2");
        let g = p.judge.targets()[0];
        let dir = p.judge.position(&g, g.frame) - v(HEAD);
        let pose = HandPose { pos: HEAD, rot: math::quat_look(a(dir)), valid: true };
        let mut cues = Vec::new();
        for hand in [Hand::Left, Hand::Right] {
            p.shoot(g.frame, hand, pose, 1.0, &mut cues);
        }
        p.update(g.frame, 1.0, &mut cues);
        assert_eq!(p.judge.state(0), TargetState::Done(Judgement::Perfect));
        assert!(p.fx.iter().any(|f| f.kind == FxKind::Advice("WRONG HAND", 0)));
    }


    #[test]
    fn a_word_edge_can_cover_a_target_in_just_one_eye() {
        let word = Footprint::new(v3(0.0, 0.0, -7.0), QUAT_ID, "PERFECT", 0.036);
        // At twice the depth, the outer edge is at 1.476 m from the
        // midpoint, but 1.508 m from the opposite eye in world coordinates.
        for sign in [-1.0, 1.0] {
            let target = v3(sign * 1.596, 0.0, -14.0);
            let r = 0.1;
            let outside = |eye: f32| target.x.abs() - (1.476 - eye * sign);
            assert!(outside(0.0) > r && outside(0.032 * sign) > r);
            assert!(outside(-0.032 * sign) < r);
            assert!(word.covers(target, r));
            assert!(!word.covers(v3(sign * 1.65, 0.0, -14.0), r));
        }
    }

    #[test]
    fn reduced_motion_keeps_mine_label_and_occlusion_at_the_same_height() {
        let mut p = play("tap 960 1 L d2");
        p.view.reduce_motion = true;
        p.push_fx(Fx { kind: FxKind::Mark(Judgement::MineHit), ..mark([0.0, 1.6, -7.0]) });
        let start = Grades::new(&p, 0.0, v(HEAD));
        let mut later = Grades::new(&p, MARK_SECS * 0.5, v(HEAD));
        assert_eq!(later.marks[0].word, "MINE");
        assert_eq!(later.marks[0].centre, start.marks[0].centre);
        later.protect(start.marks[0].centre, 0.2);
        assert!(later.marks[0].blocked);
    }

    #[test]
    fn words_dim_in_the_hold_ramp_while_they_shrink_smoothly() {
        use crate::hold_tone::TONES;
        let mut p = play("tap 960 1 L d2");
        p.push_fx(mark([0.0, 1.6, -7.0]));
        let mut shades = Vec::new();
        let mut last_px = f32::INFINITY;
        for s in 0..40 {
            let g = Grades::new(&p, MARK_SECS * s as f64 / 40.0, v(HEAD));
            let m = g.marks[0];
            assert!(m.px < last_px || s == 0, "size shrinks every step");
            last_px = m.px;
            let tone = m.colour[0] / INK[0];
            assert!(TONES.iter().any(|t| (t - tone).abs() < 1e-5), "{s}: tone {tone}");
            for c in 0..3 {
                assert!((m.colour[c] - INK[c] * tone).abs() < 1e-5, "hue kept");
            }
            if shades.last() != Some(&tone) {
                shades.push(tone);
            }
        }
        assert_eq!(shades, TONES.to_vec(), "full on the hit, one step a quarter");
        assert_eq!(Grades::new(&p, MARK_SECS, v(HEAD)).len, 0, "gone at the end");
    }

    #[test]
    fn a_lean_changes_the_sightline_to_a_distant_core() {
        let mut p = play("tap 960 1 L d2");
        p.push_fx(mark([0.0, 1.6, -7.0]));
        let target = [1.9, 1.6 + 2.0 * 1.3 * p.judge.radius, -14.0];
        let mut centre = Grades::new(&p, 0.0, v(HEAD));
        let mut lean = Grades::new(&p, 0.0, v3(-0.35, 1.6, 0.0));
        centre.protect(target, 0.2);
        lean.protect(target, 0.2);
        assert!(!centre.marks[0].blocked);
        assert!(lean.marks[0].blocked);
    }

    #[test]
    fn the_hold_cursor_catches_the_rising_word_after_a_clear_hit() {
        let mut p = play("hold 960 1 L b2 dur=480 path=b2>b3");
        let tg = p.judge.targets()[0];
        let dir = p.judge.position(&tg, tg.frame) - v(HEAD);
        let pose = HandPose { pos: HEAD, rot: math::quat_look(a(dir)), valid: true };
        let mut cues = Vec::new();
        p.shoot(tg.frame, Hand::Left, pose, 0.0, &mut cues);
        p.update(tg.frame, 0.0, &mut cues);
        assert_eq!(p.score.perfect, 1);
        assert_eq!(p.judge.active_hold(Hand::Left), Some(0));
        assert!(p.fx.iter().any(|f| f.kind == FxKind::Mark(Judgement::Perfect)));
        let mut scene = Scene::default();
        let mut draw = |ms: i64| {
            scene.clear();
            let t = ms as f64 * 0.001;
            p.build_tracked_scene(tg.frame + 48 * ms, t, t * 2.0, &PulseTrack::default(), true, &[pose; 2], HEAD, &mut scene);
            p.fx.iter().any(|f| matches!(f.kind, FxKind::Mark(_)))
        };
        assert!(draw(0), "a clear word still shows");
        assert!(!draw(250), "the cursor is crossing the grade");
        assert!(!draw(390), "the word stays gone when the cursor moves past");
        assert_eq!(p.judge.active_hold(Hand::Left), Some(0));
    }

    #[test]
    fn fade_keeps_the_mine_clear_even_without_a_timing_ring() {
        let mut p = play("mine 960 1 - g4");
        p.set_modifier(Modifier::Fade);
        p.view.reduce_motion = true;
        let mine = p.judge.targets()[0];
        let mut hit = a(p.judge.position(&mine, mine.frame));
        hit[1] -= p.judge.radius * 1.3;
        p.push_fx(mark(hit));
        p.build_tracked_scene(mine.frame, 0.0, 0.0, &PulseTrack::default(), true, &[HandPose::default(); 2], HEAD, &mut Scene::default());
        assert!(p.fx.is_empty());
        assert_eq!(p.judge.state(0), TargetState::Pending);
    }

    #[test]
    fn only_the_crossing_words_end_and_they_stay_gone() {
        // Two grades on the same bearing as a higher incoming Left.
        // The fresh word on the other side of the arena still fits.
        let mut p = play("tap 960 1 L b3");
        let tg = p.judge.targets()[0];
        let mut hit = a(p.judge.position(&tg, tg.frame));
        hit[1] -= p.judge.radius * 1.3;
        let clear = [-hit[0], hit[1], hit[2]];
        p.push_fx(mark(hit));
        p.push_fx(Fx { kind: FxKind::Shock { radius: 1.0, secs: 0.2 }, ..mark(hit) });
        p.push_fx(mark(clear));
        p.push_fx(Fx { kind: FxKind::Mark(Judgement::Miss), ..mark(hit) });

        let mut scene = Scene::default();
        let hands = [HandPose::default(); 2];
        let draw = |p: &mut Play, scene: &mut Scene| {
            scene.clear();
            p.build_tracked_scene(tg.frame - 4800, 0.0, 0.0, &PulseTrack::default(), true, &hands, HEAD, scene);
        };
        let words = |scene: &Scene| scene.lists[MeshId::Tile as usize].iter().filter(|i| i.color[..3] == INK).count();
        p.set_modifier(Modifier::Fade);
        draw(&mut p, &mut scene);
        let all = words(&scene);
        assert_eq!(p.fx.len(), 4, "a hidden target must not give its position away");
        p.set_modifier(Modifier::None);
        draw(&mut p, &mut scene);
        assert!(words(&scene) > 0 && words(&scene) < all);
        assert_eq!(p.fx.len(), 2);
        assert!(matches!(p.fx[0].kind, FxKind::Shock { .. }));
        assert_eq!(p.fx[1].pos, clear);
        assert_eq!(p.judge.state(0), TargetState::Pending);

        p.set_modifier(Modifier::Fade);
        draw(&mut p, &mut scene);
        assert!(words(&scene) > 0 && words(&scene) < all, "no old words return");
    }
}
