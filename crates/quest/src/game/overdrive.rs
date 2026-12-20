//! Overdrive: hits at x8 fill a charge, A or X spends it for four bars of
//! double points. The judge and the score decide it (`Part::Overdrive`);
//! here is the press, what is felt and what is drawn: blocks on each gun
//! that fill up, the button's letter once they are full, and a gold rim
//! round the platform that runs out with the time left.

use super::*;
use crate::platform::PLATFORM_M;
use crate::show::GOLD;
use pulsefire_audio::synth::Charge;
use pulsefire_core::score::CHARGE_NOTES;

/// Blocks in a full charge, along the outer side of each gun.
const BLOCKS: u32 = 6;
const BLOCK_M: f32 = 0.011;
/// Seconds the wave over the floor takes as the charge is spent.
const WAVE_SECS: f32 = 0.7;
/// Glyph pixel of the button's letter, and its height above the gun, metres.
const LETTER_PX: f32 = 0.005;
const LETTER_UP: f32 = 0.085;

impl Play {
    /// A or X went down at song frame `now`. False when there is
    /// nothing to spend, which a soft tick says, or while a resume counts
    /// back in.
    pub fn press_overdrive(&mut self, now: i64, cues: &mut Vec<Cue>) -> bool {
        let queued = self.pending.iter().any(|e| e.kind == InputKind::Overdrive);
        if !self.can_overdrive || queued || self.score.failed || now < self.judge.settled() {
            return false;
        }
        if !self.score.charged() {
            cues.push(self.charge_cue(Charge::Refused, 0.4));
            cues.extend((0..2).map(|hand| Cue::Haptic { hand, amplitude: 0.2, ms: 8 }));
            return false;
        }
        let ray = Ray { origin: Vec3::ZERO, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } };
        self.pending.push(Input { frame: now, hand: Hand::Left, kind: InputKind::Overdrive, ray });
        true
    }

    /// The charge is being spent at song frame `frame`.
    pub fn overdriven(&self, frame: i64) -> bool {
        !self.score.failed && self.score.overdrive.contains(&frame)
    }

    /// The charge has just filled up (`full`) or been spent.
    pub(super) fn overdrive_feels(&mut self, full: bool, cues: &mut Vec<Cue>) {
        cues.push(if full { self.charge_cue(Charge::Full, 0.7) } else { self.charge_cue(Charge::Spent, 0.6) });
        for hand in 0..2 {
            cues.push(if full { Cue::Accent { hand, amplitude: 0.5 } } else { Cue::Haptic { hand, amplitude: 0.9, ms: 60 } });
        }
    }

    fn charge_cue(&self, what: Charge, gain: f32) -> Cue {
        Cue::Sfx(SfxCmd { sfx: Sfx::Charge(what), pan: 0.0, gain, variant: self.milestone_key })
    }

    /// The last bar of double points has run out by song frame `now`. Told
    /// once, also when a resume winds back over it, and not after the song.
    pub(super) fn overdrive_ends(&mut self, now: i64, cues: &mut Vec<Cue>) {
        let end = self.score.overdrive.end;
        if self.score.overdrive.is_empty() || now < end || self.overdrive_told == end {
            return;
        }
        self.overdrive_told = end;
        if !self.score.failed && !self.judge.finished() {
            cues.push(self.charge_cue(Charge::Over, 0.6));
            cues.extend((0..2).map(|hand| Cue::Haptic { hand, amplitude: 0.35, ms: 20 }));
        }
    }

    pub(super) fn overdrive_scene(&self, frame: i64, beat: f64, hands: &[HandPose; 2], scene: &mut Scene) {
        if self.score.failed {
            return;
        }
        let span = &self.score.overdrive;
        let left = if span.contains(&frame) { (span.end - frame) as f32 / (span.end - span.start) as f32 } else { 0.0 };
        if left > 0.0 {
            rim(scene, left);
            // On the song's clock, so that a pause holds it.
            let u = (frame - span.start) as f32 / self.rate as f32 / WAVE_SECS;
            if u < 1.0 && !self.view.reduce_motion {
                show::floor_wave(scene, u, 0.8);
            }
        }
        // Spent blocks go out with the time left.
        let full = self.score.charged();
        let lit = if left > 0.0 { (left * BLOCKS as f32).ceil() as u32 } else { self.score.charge * BLOCKS / CHARGE_NOTES };
        if lit == 0 {
            return;
        }
        // Full, it beats with the song in flat tones, odd blocks a dither ahead.
        let beating = full && !self.view.reduce_motion;
        let level = |tap: u32| if beating { crate::charge_tone::level(tap, beat) } else { 0.9 };
        for (h, hp) in hands.iter().enumerate().filter(|(_, hp)| hp.valid) {
            let side = if h == 0 { -1.0 } else { 1.0 };
            let at = |local: [f32; 3]| {
                let o = math::quat_rotate(hp.rot, local);
                [hp.pos[0] + o[0], hp.pos[1] + o[1], hp.pos[2] + o[2]]
            };
            scene.in_hand(h, hp, |scene| {
                for k in 0..lit {
                    let z = 0.08 - (k as f32 + 0.5) * BLOCK_M * 1.4;
                    scene.push(MeshId::Cube, at([side * 0.034, 0.02, z]), [BLOCK_M; 3], hp.rot, [GOLD[0], GOLD[1], GOLD[2], level(k)]);
                }
                if full && self.can_overdrive {
                    let p = [hp.pos[0], hp.pos[1] + LETTER_UP, hp.pos[2]];
                    text(scene, if h == 0 { "X" } else { "A" }, p, self.face_head(p), LETTER_PX, [GOLD[0], GOLD[1], GOLD[2], level(0)]);
                }
            });
        }
    }
}

/// A gold edge just outside the platform's own, each side shrinking to its
/// middle as `left` goes from 1 to 0.
fn rim(scene: &mut Scene, left: f32) {
    let (p, w) = (PLATFORM_M + 0.06, 0.05);
    let len = 2.0 * p * left;
    for (at, size) in [([0.0, -p], [len, w]), ([0.0, p], [len, w]), ([-p, 0.0], [w, len]), ([p, 0.0], [w, len])] {
        scene.push(MeshId::Cube, [at[0], -0.02, at[1]], [size[0], 0.05, size[1]], QUAT_ID, [GOLD[0], GOLD[1], GOLD[2], 0.9]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::judge::OVERDRIVE_BEATS;
    use pulsefire_core::pace::PaceLine;

    const RATE: u32 = 48_000;
    const BEAT: i64 = 24_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn chart(n: u32) -> Chart {
        let mut notes = String::from("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n");
        for i in 1..=n {
            notes += &format!("tap {} {i} any d2\n", 480 * i);
        }
        Chart::parse(&notes).unwrap()
    }

    /// Hits targets `range` on time.
    fn hit(p: &mut Play, range: std::ops::Range<usize>, cues: &mut Vec<Cue>) {
        for i in range {
            let tg = p.judge.targets()[i];
            let pose = HandPose { pos: HEAD, rot: math::quat_look(a(p.judge.position(&tg, tg.frame) - v(HEAD))), valid: true };
            let t = tg.frame as f64 / f64::from(RATE);
            p.shoot(tg.frame, Hand::Right, pose, t, cues);
            p.update(tg.frame, t, cues);
        }
    }

    fn gold(p: &Play, frame: i64) -> usize {
        let mut s = Scene::default();
        let hand = HandPose { pos: [0.2, 1.2, -0.3], rot: QUAT_ID, valid: true };
        p.overdrive_scene(frame, 0.0, &[hand; 2], &mut s);
        s.len()
    }

    const FULL: usize = 60 + CHARGE_NOTES as usize;

    #[test]
    fn blocks_and_letters_move_with_a_latched_gun() {
        let (mut p, mut cues) = (Play::new(&chart(140), RATE, HEAD), Vec::new());
        hit(&mut p, 0..FULL, &mut cues);
        assert!(p.score.charged() && p.can_overdrive);
        let old = HandPose { pos: [0.2, 1.2, -0.3], rot: QUAT_ID, valid: true };
        let new = HandPose { pos: [0.25, 1.1, -0.3], ..old };
        let mut s = Scene::default();
        // The gun itself takes the first part.
        s.in_hand(1, &old, |_| ());
        p.overdrive_scene(0, 0.0, &[HandPose::default(), old], &mut s);
        let before = s.lists.clone();
        s.latch(1, &old, &new);
        let mut moved = 0;
        for (b, a) in before.iter().flatten().zip(s.lists.iter().flatten()) {
            assert!((a.pos[0] - b.pos[0] - 0.05).abs() < 1e-5 && (a.pos[1] - b.pos[1] + 0.1).abs() < 1e-5, "{b:?} {a:?}");
            moved += 1;
        }
        assert!(moved > BLOCKS as usize, "blocks and a letter, not {moved}");
    }

    #[test]
    fn the_world_turns_gold_while_it_runs_and_back_after() {
        let (mut p, mut cues) = (Play::new(&chart(140), RATE, HEAD), Vec::new());
        hit(&mut p, 0..FULL, &mut cues);
        let now = p.judge.targets()[FULL - 1].frame + 1_000;
        assert!(p.press_overdrive(now, &mut cues));
        let secs = |f: i64| f as f64 / f64::from(RATE);
        p.update(now, secs(now), &mut cues);
        let (start, end) = (p.score.overdrive.start, p.score.overdrive.end);
        assert_eq!(p.heat.to, show::OVERDRIVE);
        // The wave runs over the floor once, on the song's clock.
        let strips = |p: &Play, f: i64| {
            let mut s = Scene::default();
            p.overdrive_scene(f, 0.0, &[HandPose::default(); 2], &mut s);
            s.lists[MeshId::Beam as usize].len()
        };
        assert!(strips(&p, start + 4_800) > 0 && strips(&p, start + i64::from(RATE)) == 0);
        p.view.reduce_motion = true;
        assert_eq!(strips(&p, start + 4_800), 0);
        p.view.reduce_motion = false;
        hit(&mut p, FULL..FULL + OVERDRIVE_BEATS as usize + 2, &mut cues);
        p.update(end + 1, secs(end + 1), &mut cues);
        assert_eq!(p.heat.to, 1.0, "x8 again");
    }

    #[test]
    fn a_charge_doubles_four_bars_and_replays_to_the_same_score() {
        let chart = chart(140);
        let (mut p, mut cues) = (Play::new(&chart, RATE, HEAD), Vec::new());
        hit(&mut p, 0..FULL - 1, &mut cues);
        assert!(!p.press_overdrive(BEAT * FULL as i64, &mut cues), "not full yet");
        hit(&mut p, FULL - 1..FULL, &mut cues);
        assert!(p.score.charged());
        let now = p.judge.targets()[FULL - 1].frame + 1_000;
        assert!(p.press_overdrive(now, &mut cues) && !p.press_overdrive(now, &mut cues), "one press, one charge");
        let full = gold(&p, now);
        p.update(now, 0.0, &mut cues);
        assert!(p.overdriven(now) && !p.score.charged());
        assert_eq!(p.score.overdrive.end, BEAT * (FULL as i64 + 1 + OVERDRIVE_BEATS as i64), "ends on a beat");
        assert!(gold(&p, now) > 0 && full > 0);

        let before = p.score.score;
        hit(&mut p, FULL..FULL + 1, &mut cues);
        assert_eq!(p.score.score - before, 450 * 16);
        assert_eq!(p.score.charge, 0, "nothing fills while it runs");
        hit(&mut p, FULL + 1..140, &mut cues);
        let after = 140 - FULL as u32 - OVERDRIVE_BEATS as u32;
        assert_eq!(p.score.charge, after.min(CHARGE_NOTES));
        assert!(!p.overdriven(p.score.overdrive.end));
        p.update(p.judge.last_frame() + 48_000, 99.0, &mut cues);

        let bytes = Replay::encode(&p.replay.header, &p.replay.inputs, &p.replay.poses);
        let replay = Replay::from_bytes(&bytes).unwrap();
        assert_eq!(replay, p.replay);
        let (score, _) = replay.play_back(&chart).unwrap();
        assert_eq!((score.score, score.overdrives), (p.score.score, 1));
        assert_eq!(PaceLine::of(&replay, &chart).unwrap().total(), p.score.score);
        // The copy for older readers keeps the press too.
        assert_eq!(Replay::from_bytes(&p.replay.to_bytes()).unwrap().inputs, p.replay.inputs);

        // Watched at another frame rate, it is spent at the same place.
        let mut w = Play::for_watch(&chart, replay.header.clone(), true);
        let (mut next, mut frame) = (0, 0);
        while next < replay.inputs.len() || frame < p.judge.last_frame() + 48_000 {
            frame += 667;
            w.watch(&replay.inputs, &mut next, frame, frame as f64 / f64::from(RATE), &mut cues);
        }
        assert_eq!((w.score.score, w.score.overdrives), (p.score.score, 1));
    }

    #[test]
    fn a_press_leaves_the_late_window_of_the_other_hand_open() {
        let chart = chart(100);
        let score = |press: bool| {
            let (mut p, mut cues) = (Play::new(&chart, RATE, HEAD), Vec::new());
            hit(&mut p, 0..FULL, &mut cues);
            let tg = p.judge.targets()[FULL];
            let late = tg.frame + p.judge.windows.good;
            // The shot is made in time but delivered after the press.
            if press {
                assert!(p.press_overdrive(late + 500, &mut cues));
            }
            p.update(late + 500, 0.0, &mut cues);
            let pose = HandPose { pos: HEAD, rot: math::quat_look(a(p.judge.position(&tg, tg.frame) - v(HEAD))), valid: true };
            p.shoot(late, Hand::Right, pose, 0.0, &mut cues);
            p.update(late + 1_000, 0.0, &mut cues);
            (p.score.good, p.score.miss)
        };
        assert_eq!(score(true), score(false));
        assert_eq!(score(true), (1, 0));
    }

    #[test]
    fn a_full_charge_survives_a_miss_and_a_part_one_does_not() {
        let chart = chart(140);
        for (hits, kept) in [(FULL - 4, 0), (FULL, CHARGE_NOTES)] {
            let (mut p, mut cues) = (Play::new(&chart, RATE, HEAD), Vec::new());
            hit(&mut p, 0..hits, &mut cues);
            assert!(p.score.charge > 0);
            p.update(p.judge.targets()[hits].frame + 24_000 - 1_000, 0.0, &mut cues);
            assert_eq!((p.score.miss, p.score.multiplier(), p.score.charge), (1, 1, kept));
        }
    }

    #[test]
    fn a_run_from_before_overdrive_shows_no_charge() {
        use pulsefire_core::judge::OVERDRIVE_RULES;
        for (rules, charge) in [(OVERDRIVE_RULES - 1, 0), (OVERDRIVE_RULES, CHARGE_NOTES)] {
            let mut p = Play::with_arena(&chart(140), RATE, Arena { head: v(HEAD), rules, ..Arena::default() });
            hit(&mut p, 0..FULL, &mut Vec::new());
            assert_eq!((p.score.multiplier(), p.score.charge), (8, charge), "rules {rules}");
            assert_eq!(gold(&p, 0) > 0, charge > 0);
        }
    }

    #[test]
    fn it_is_told_once_when_full_and_once_when_spent() {
        let (mut p, mut cues) = (Play::new(&chart(140), RATE, HEAD), Vec::new());
        hit(&mut p, 0..FULL, &mut cues);
        let count = |cues: &[Cue], sfx| cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == sfx)).count();
        assert_eq!(count(&cues, Sfx::Charge(Charge::Full)), 1);
        cues.clear();
        let now = p.judge.targets()[FULL - 1].frame + 1_000;
        p.press_overdrive(now, &mut cues);
        p.update(now, 0.0, &mut cues);
        assert_eq!((cues.len(), count(&cues, Sfx::Charge(Charge::Spent))), (3, 1));
        // While it runs there is nothing to spend: a tick says so.
        cues.clear();
        assert!(!p.press_overdrive(now + 1_000, &mut cues));
        assert_eq!((cues.len(), count(&cues, Sfx::Charge(Charge::Refused))), (3, 1));
        // Its end is heard once, though a resume winds back over it.
        let end = p.score.overdrive.end;
        cues.clear();
        p.overdrive_ends(end - 1, &mut cues);
        assert!(cues.is_empty());
        for f in [end, end + 500, end - 2_000, end + 1_000] {
            p.overdrive_ends(f, &mut cues);
        }
        assert_eq!(count(&cues, Sfx::Charge(Charge::Over)), 1);
        // A watcher is never asked to press.
        let letters = |can| {
            let mut q = Play::new(&chart(140), RATE, HEAD);
            hit(&mut q, 0..FULL, &mut Vec::new());
            q.can_overdrive = can;
            gold(&q, 0)
        };
        assert!(letters(false) > 0 && letters(true) > letters(false));
    }

    /// A full charge beats in the flat lights of `charge_tone`: odd blocks a
    /// dither ahead of even ones and the letter, so the row shows two
    /// neighbouring tones for half the beat. Reduce Motion holds it steady.
    #[test]
    fn a_full_charge_beats_in_flat_dithered_tones() {
        let (mut p, mut cues) = (Play::new(&chart(140), RATE, HEAD), Vec::new());
        hit(&mut p, 0..FULL, &mut cues);
        assert!(p.score.charged() && p.can_overdrive);
        let hand = HandPose { pos: [0.2, 1.2, -0.3], rot: QUAT_ID, valid: true };
        let lights = |p: &Play, beat: f64| {
            let mut s = Scene::default();
            p.overdrive_scene(0, beat, &[hand; 2], &mut s);
            let gold: Vec<Instance> = s.lists.iter().flatten().filter(|i| i.color[..3] == GOLD).copied().collect();
            let blocks: Vec<f32> = gold.iter().filter(|i| i.scale[0] == BLOCK_M).map(|i| i.color[3]).collect();
            let letter: Vec<f32> = gold.iter().filter(|i| i.scale[0] != BLOCK_M).map(|i| i.color[3]).collect();
            assert_eq!(blocks.len(), 2 * BLOCKS as usize);
            assert!(!letter.is_empty());
            (blocks, letter)
        };
        let (mut seen, mut mixed) = (Vec::new(), 0);
        for ms in 0..1000 {
            let beat = 12.0 + f64::from(ms) / 1000.0;
            let (blocks, letter) = lights(&p, beat);
            for (k, l) in blocks.iter().enumerate() {
                assert_eq!(*l, crate::charge_tone::level(k as u32, beat), "block {k} at {beat}");
                assert!((l - (1.0 - 0.45 * (beat - 12.0) as f32)).abs() <= 0.12, "near the old sawtooth");
            }
            assert!(letter.iter().all(|l| *l == blocks[0]), "the letter goes with the even blocks");
            if blocks.iter().any(|l| *l != blocks[0]) {
                mixed += 1;
                assert!(blocks.chunks(2).all(|c| c[1] < c[0]), "odd blocks step first, as a checker");
            }
            if seen.last() != Some(&blocks[0]) {
                seen.push(blocks[0]);
            }
        }
        assert_eq!(seen, [1.0, 0.85, 0.7, 0.55], "each light once in a beat, in order");
        assert!(mixed > 400, "two tones side by side for half the beat, not {mixed} ms");
        p.view.reduce_motion = true;
        for beat in [0.0, 0.3, 0.9] {
            let (blocks, letter) = lights(&p, beat);
            assert!(blocks.iter().chain(&letter).all(|l| *l == 0.9), "Reduce Motion holds a steady light");
        }
    }
}
