//! The finish moment (GAME_DESIGN §8): once the last note of a cleared song
//! is judged, one or two words, light columns and drifting voxels fill the
//! song's tail before the results screen. Drawing and sound only: the run is
//! already fully judged. Everything is a function of display time, so 72, 90
//! and 120 Hz draw the same frames and nothing is allocated.

use pulsefire_core::score::ScoreState;
use pulsefire_game::ui::{ACCENT, GOLD};

use crate::finale_tone;
use crate::game::{self, Scene, View};
use crate::math::QUAT_ID;
use crate::mesh::MeshId;
use crate::scenery::beam;

/// Wait after the last judgement, so its own hit sound and flash come first.
const DELAY_SECS: f64 = 0.15;
/// Length of the whole effect. The results screen usually cuts its faded end.
pub const FINALE_SECS: f64 = 2.2;
/// Time between the accents (one for a clear, two for a full combo, three
/// for a perfect run).
const ACCENT_SECS: f64 = 0.24;
const COLUMNS: i32 = 4;
const SHARDS: u32 = 64;
/// Rings are thin strips of light this far away, behind the word: the solid
/// `MeshId::Ring` washed out the word and the score (CI screenshot).
const RING_DIST: f32 = 9.0;
const RING_SEGMENTS: u32 = 32;
const RING_HALF_W: f32 = 0.07;
/// The word stands just behind the strike shell, above eye level.
const WORD_DIST: f32 = 7.5;
const WORD_UP: f32 = 1.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Clear,
    FullCombo,
    AllPerfect,
}

impl Finish {
    pub fn of(s: &ScoreState) -> Finish {
        if s.perfect_run() {
            Finish::AllPerfect
        } else if s.full_combo() {
            Finish::FullCombo
        } else {
            Finish::Clear
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Finish::Clear => "CLEAR",
            Finish::FullCombo => "FULL COMBO",
            Finish::AllPerfect => "ALL PERFECT",
        }
    }

    fn accents(self) -> u32 {
        self as u32 + 1
    }

    fn colour(self) -> [f32; 3] {
        if self == Finish::Clear {
            ACCENT
        } else {
            GOLD
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Finale {
    pub finish: Finish,
    t0: f64,
    played: u32,
}

impl Finale {
    /// `t`: display-clock seconds at which the last note was judged.
    pub fn new(finish: Finish, t: f64) -> Finale {
        Finale { finish, t0: t + DELAY_SECS, played: 0 }
    }

    /// Skip stale sound and haptic cues after a pause or a stalled frame.
    /// Keep onsets within 50 ms of their ring, well below the 240 ms spacing.
    pub fn accent_due(&mut self, t: f64) -> bool {
        while self.played < self.finish.accents() {
            let late = t - (self.t0 + f64::from(self.played) * ACCENT_SECS);
            if late < 0.0 {
                break;
            }
            self.played += 1;
            if late <= 0.05 {
                return true;
            }
        }
        false
    }

    pub fn scene(&self, head: [f32; 3], t: f64, view: &View, scene: &mut Scene) {
        let age = (t - self.t0) as f32;
        if !(0.0..FINALE_SECS as f32).contains(&age) {
            return;
        }
        let c = self.finish.colour();
        let fade = ((FINALE_SECS as f32 - age) / 0.5).min(1.0);
        let calm = view.reduce_motion;
        let at = |yaw: f32, y: f32, d: f32| [head[0] + d * yaw.sin(), y, head[2] - d * yaw.cos()];

        // The word grows in over 0.15 s (no growth with reduce motion) and
        // shrinks out: it is solid, so dimming alone would leave it black.
        // Its light steps down through the fade (`finale_tone`) and it goes
        // once dark; the size still shrinks smoothly.
        let grow = if calm { 1.0 } else { (age / 0.15).min(1.0) } * (1.0 - (1.0 - fade) * (1.0 - fade));
        let word = at(0.0, head[1] + WORD_UP, WORD_DIST);
        let lit = finale_tone::light(0, 1.0, fade);
        if lit > 0.0 {
            game::text(scene, self.finish.word(), word, QUAT_ID, 0.058 * grow, [c[0] * lit, c[1] * lit, c[2] * lit, 1.0]);
        }

        // Light columns behind it, lighting outwards from the centre.
        // None in the centre, where the word stands. Each rises and fades
        // in tone steps, neighbours on a side switching at different moments.
        for k in (-COLUMNS..=COLUMNS).filter(|k| *k != 0) {
            let since = if calm { 1.0 } else { age - 0.06 * k.unsigned_abs() as f32 };
            let level = 0.35 * finale_tone::light(k.unsigned_abs(), since / 0.2, fade);
            let hue = view.hands[usize::from(k > 0)];
            let yaw = k as f32 * 0.24;
            beam(scene, head, at(yaw, 0.0, 9.5), at(yaw, 7.0, 9.5), 0.35, hue, level);
        }
        if calm {
            return;
        }

        // One ring per accent, opening around the word.
        for n in 0..self.finish.accents() {
            let k = (age - n as f32 * ACCENT_SECS as f32) / 0.8;
            if (0.0..1.0).contains(&k) {
                let r = 0.6 + 4.4 * (1.0 - (1.0 - k) * (1.0 - k));
                let p = |i: f32| {
                    let a = i / RING_SEGMENTS as f32 * std::f32::consts::TAU;
                    [head[0] + r * a.cos(), word[1] + r * a.sin(), head[2] - RING_DIST]
                };
                for i in 0..RING_SEGMENTS {
                    // Overlap hides the strips' soft ends. Neighbouring
                    // strips dim at different moments: a dithered ring.
                    beam(scene, head, p(i as f32 - 0.04), p(i as f32 + 1.04), RING_HALF_W, c, 0.8 * finale_tone::ring(i, k));
                }
            }
        }

        // Voxels thrown up in an arc in front, then falling.
        for i in 0..SHARDS {
            let r = |salt: u32| game::hash01(i.wrapping_mul(7919).wrapping_add(salt));
            let life = 1.2 + 0.8 * r(1);
            let k = age / life;
            if k >= 1.0 {
                continue;
            }
            let yaw = (r(2) - 0.5) * 1.9;
            let y = 0.6 + (4.0 + 2.5 * r(3)) * age - 2.6 * age * age;
            let s = (0.08 + 0.09 * r(4)) * (1.0 - k);
            let hue = match i % 3 {
                0 => c,
                1 => view.hands[0],
                _ => view.hands[1],
            };
            scene.push(MeshId::Cube, at(yaw, y, 6.5 + 2.5 * r(8)), [s; 3], QUAT_ID, [hue[0], hue[1], hue[2], 0.8]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::chart::Difficulty;

    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn drawn(finish: Finish, age: f64, view: &View) -> Scene {
        let mut s = Scene::default();
        Finale::new(finish, 10.0).scene(HEAD, 10.0 + DELAY_SECS + age, view, &mut s);
        s
    }

    #[test]
    fn accents_count_up_with_the_finish() {
        for (finish, n) in [(Finish::Clear, 1), (Finish::FullCombo, 2), (Finish::AllPerfect, 3)] {
            let mut f = Finale::new(finish, 0.0);
            let heard = (0..270).filter(|i| f.accent_due(f64::from(*i) / 90.0)).count();
            assert_eq!(heard, n, "{finish:?}");
        }
    }

    #[test]
    fn display_time_jumps_skip_stale_accents() {
        let mut f = Finale::new(Finish::AllPerfect, 0.0);
        let second = DELAY_SECS + ACCENT_SECS;
        assert!(f.accent_due(second + 0.01));
        assert!(!f.accent_due(second + 0.02));
        assert!(f.accent_due(second + ACCENT_SECS + 0.01));

        let mut paused = Finale::new(Finish::AllPerfect, 0.0);
        assert!(!paused.accent_due(3.0));
        assert!(!paused.accent_due(3.01));
    }

    #[test]
    fn finish_names_the_best_result() {
        let mut s = ScoreState::new(Difficulty::Normal, false);
        s.perfect = 3;
        assert_eq!(Finish::of(&s), Finish::AllPerfect);
        s.great = 1;
        assert_eq!(Finish::of(&s), Finish::FullCombo);
        s.miss = 1;
        assert_eq!(Finish::of(&s), Finish::Clear);
    }

    #[test]
    fn finale_draws_for_its_time_only_and_stays_in_budget() {
        let view = View::default();
        for finish in [Finish::Clear, Finish::FullCombo, Finish::AllPerfect] {
            assert!(drawn(finish, -0.01, &view).is_empty());
            assert!(drawn(finish, FINALE_SECS + 0.01, &view).is_empty());
            for i in 1..40 {
                let s = drawn(finish, f64::from(i) * 0.05, &view);
                assert!((10..350).contains(&s.len()), "{finish:?}: {} instances", s.len());
                assert!(s.lists.iter().flatten().all(|i| i.pos.iter().chain(&i.scale).chain(&i.color).all(|v| v.is_finite())));
            }
        }
    }

    #[test]
    fn word_columns_and_rings_light_and_fade_in_flat_dithered_steps() {
        let view = View::default();
        let flat = |v: f32| [0.25, 0.5, 0.75, 1.0].iter().any(|s| (v - s).abs() < 1e-5);
        let (mut checkered, mut word_tones, mut column_tones) = (false, Vec::new(), Vec::new());
        for i in 0..=220 {
            let s = drawn(Finish::AllPerfect, f64::from(i) * 0.01, &view);
            let mut ring = Vec::new();
            for b in &s.lists[MeshId::Beam as usize] {
                if b.scale[0] == RING_HALF_W {
                    assert!(flat(b.color[3] / 0.8), "ring strip at {}", b.color[3]);
                    ring.push(b.color[3]);
                } else {
                    assert!(flat(b.color[3] / 0.35), "column at {}", b.color[3]);
                    column_tones.push(b.color[3]);
                }
            }
            checkered |= ring.windows(2).any(|w| w[0] != w[1]);
            // The word is the only thing drawn in tiles.
            for c in &s.lists[MeshId::Tile as usize] {
                let l = c.color[0] / GOLD[0];
                assert!(flat(l), "word at {l}");
                word_tones.push(l);
            }
        }
        assert!(checkered, "neighbouring ring strips dim at different moments");
        for t in [0.25, 0.5, 0.75, 1.0] {
            assert!(word_tones.iter().any(|l| (l - t).abs() < 1e-5), "word holds {t} in the fade");
            assert!(column_tones.iter().any(|l| (l / 0.35 - t).abs() < 1e-5), "columns hold {t}");
        }
    }

    #[test]
    fn reduce_motion_keeps_the_word_still_without_rings_or_shards() {
        let calm = View { reduce_motion: true, ..View::default() };
        let (a, b) = (drawn(Finish::FullCombo, 0.05, &calm), drawn(Finish::FullCombo, 1.0, &calm));
        assert_eq!(a.lists[MeshId::Beam as usize].len(), 2 * COLUMNS as usize, "columns only");
        assert_eq!(a.lists[MeshId::Cube as usize], b.lists[MeshId::Cube as usize]);
    }
}
