//! The title's name, PULSEFIRE, as voxel letters standing in the valley
//! behind the first panels. They hop on the menu music's beat. A shot that
//! misses the panel flies: the letter it hits breaks with a note of the
//! song's scale and builds itself up again, so the first thing a player can
//! do is fire, hear a note and feel the hit.
//!
//! Closed-form in display time and beat, and no allocation, like `debris`.

use pulsefire_audio::song;
use pulsefire_audio::synth::Sfx;
use pulsefire_audio::SfxCmd;
use pulsefire_core::geom::v3;
use pulsefire_game::{font, Screen};

use crate::game::{self, hash01, Cue, HandPose, Listener, Scene, View};
use crate::math::QUAT_ID;
use crate::mesh::MeshId;
use crate::title_tone;

const WORD: &str = "PULSEFIRE";
const LETTERS: usize = WORD.len();
/// PULSE wears the left hand's colour and FIRE the right hand's.
const LEFT_LETTERS: usize = 5;
/// One pixel of the font, the letters' depth and their distance, in metres.
/// The gates of every biome pass around a field wider than the word.
const PX: f32 = 0.16;
const DEPTH: f32 = 0.34;
const DIST: f32 = 10.0;
/// From the menu panel's centre up to the bottom of the letters, clear of
/// the panel's top as seen from the player, with LARGE MENU too.
const UP: f32 = 1.95;
/// How far a letter hops on the beat, and how much later the next one does.
const HOP_M: f32 = 0.11;
const RIPPLE_BEATS: f64 = 0.035;
/// A broken letter's pieces fly for `FLY`. It starts to build up again after
/// `AWAY`, long enough to break all nine, and takes `BUILD`.
const FLY: f64 = 0.8;
const AWAY: f64 = 4.0;
const BUILD: f64 = 0.5;
/// After the last of the nine they all come back together, sooner.
const ALL_AWAY: f64 = 1.3;
const GRAVITY: f32 = 5.0;
const TRACER_SECS: f64 = 0.09;
/// A shot at nothing ends here.
const FAR_M: f32 = 24.0;
/// Steps of the song's scale from the first letter to the last: the third
/// and the seventh are left out, so any two sound well together.
const STEPS: [i32; LETTERS] = [0, 1, 2, 4, 5, 7, 8, 9, 11];

/// The screens the name stands behind.
pub fn shown(s: Screen) -> bool {
    matches!(s, Screen::Title | Screen::Welcome)
}

#[derive(Clone, Copy, Debug)]
struct Tracer {
    from: [f32; 3],
    to: [f32; 3],
    t0: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Title {
    /// When each letter was last hit, and when it starts to come back.
    hit: [f64; LETTERS],
    back: [f64; LETTERS],
    /// Each hand's latest shot.
    tracers: [Option<Tracer>; 2],
}

impl Default for Title {
    fn default() -> Title {
        Title { hit: [f64::NEG_INFINITY; LETTERS], back: [f64::NEG_INFINITY; LETTERS], tracers: [None; 2] }
    }
}

/// What a shot needs to know about the menu it is fired in.
pub(crate) struct Aim<'a> {
    pub(crate) listener: Listener,
    /// Height of the menu panel's centre.
    pub panel_y: f32,
    pub song: &'a str,
}

/// World position of the middle of pixel (x, y), y downwards.
fn pixel(panel_y: f32, x: f32, y: f32) -> [f32; 3] {
    let wide = font::text_width(WORD) as f32;
    [(x + 0.5 - wide * 0.5) * PX, panel_y + UP + (font::HEIGHT as f32 - 0.5 - y) * PX, -DIST]
}

/// The letter a ray meets, and where. The gaps count for the nearer letter.
fn aimed(from: [f32; 3], dir: [f32; 3], panel_y: f32) -> Option<(usize, [f32; 3])> {
    let s = (-DIST + DEPTH * 0.5 - from[2]) / dir[2];
    if !(s.is_finite() && s > 0.0 && dir[2] < 0.0) {
        return None;
    }
    let p = [0, 1, 2].map(|i| from[i] + dir[i] * s);
    let first = pixel(panel_y, 0.0, 0.0);
    let x = (p[0] - first[0]) / PX + 0.5;
    let y = (first[1] - p[1]) / PX + 0.5;
    if !(-1.0..font::HEIGHT as f32 + 1.0).contains(&y) {
        return None;
    }
    let i = ((x + 0.5) / font::ADVANCE as f32).floor();
    (0.0..LETTERS as f32).contains(&i).then_some((i as usize, p))
}

/// MIDI note of letter `i`, from the octave above middle C.
fn note(song: &str, i: usize) -> u8 {
    let (root, scale) = song::find(song).map_or((9, song::Scale::Minor), |s| (s.root % 12, s.scale));
    scale.note(60 + root, STEPS[i])
}

/// 0 to 1: up within a twelfth of a beat, then sinking until the next.
fn hop(beat: f64, i: usize) -> f32 {
    let f = (beat - i as f64 * RIPPLE_BEATS).rem_euclid(1.0) as f32;
    if f < 0.08 { f / 0.08 } else { (-5.0 * (f - 0.08)).exp() }
}

/// Where to aim for the middle of letter `i` (tests and pictures).
pub fn letter(panel_y: f32, i: usize) -> [f32; 3] {
    pixel(panel_y, (i as u32 * font::ADVANCE + 2) as f32, 3.0)
}

impl Title {
    fn standing(&self, i: usize, t: f64) -> bool {
        t >= self.back[i] + BUILD
    }

    /// A pull that pressed nothing. The click, and the note if a letter was
    /// hit, go out in this frame.
    pub(crate) fn fire(&mut self, hand: usize, gun: &HandPose, t: f64, aim: &Aim, cues: &mut Vec<Cue>) {
        let pan = |[x, y, z]: [f32; 3]| aim.listener.pan(v3(x, y, z));
        cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Shot, pan: pan(gun.pos), gain: 0.55, variant: Sfx::shot_variant(hand, 0) }));
        let dir = gun.forward();
        let target = aimed(gun.pos, dir, aim.panel_y).filter(|&(i, _)| self.standing(i, t));
        let to = target.map_or([0, 1, 2].map(|i| gun.pos[i] + dir[i] * FAR_M), |(_, p)| p);
        self.tracers[hand] = Some(Tracer { from: gun.pos, to, t0: t });
        let Some((i, p)) = target else {
            cues.push(Cue::Haptic { hand, amplitude: 0.3, ms: 10 });
            return;
        };
        (self.hit[i], self.back[i]) = (t, t + AWAY);
        cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::HitPerfect, pan: pan(p), gain: 0.7, variant: Sfx::tuned_variant(note(aim.song, i), i as u32) }));
        cues.push(Cue::Haptic { hand, amplitude: 0.9, ms: 25 });
        if self.back.iter().all(|&b| t < b) {
            self.back = [t + ALL_AWAY; LETTERS];
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, pan: 0.0, gain: 0.6, variant: SfxCmd::milestone_key(aim.song) }));
            cues.push(Cue::Haptic { hand: 1 - hand, amplitude: 0.7, ms: 40 });
        }
    }

    /// When each hand last fired.
    pub fn shots(&self) -> [Option<f64>; 2] {
        self.tracers.map(|s| s.map(|s| s.t0))
    }

    /// `beat`: the menu music's, if it can be heard.
    pub fn draw(&self, scene: &mut Scene, head: [f32; 3], t: f64, beat: Option<f64>, panel_y: f32, view: &View) {
        let calm = view.reduce_motion;
        font::for_each_run(WORD, |x0, y, len| {
            for x in x0..x0 + len {
                let i = (x / font::ADVANCE) as usize;
                let seed = x * 8 + y;
                let mut p = pixel(panel_y, x as f32, y as f32);
                // Lighter towards the top, uneven like the panel's stone.
                let hand = view.hands[usize::from(i >= LEFT_LETTERS)];
                let tone = (1.0 - 0.06 * y as f32) * (0.88 + 0.12 * (hash01(seed) * 3.0).floor() / 2.0) * view.brightness;
                let mut c = hand.map(|v| (v * tone).min(1.0));
                let mut size = [PX * 0.96, PX * 0.96, DEPTH];
                let mut glow = 0.5;
                if t < self.back[i] {
                    let age = t - self.hit[i];
                    if calm || !(0.0..FLY).contains(&age) {
                        continue;
                    }
                    let (a, k) = (age as f32, (age / FLY) as f32);
                    // Outwards from the letter's middle, and away from the player.
                    let mid = letter(panel_y, i);
                    let out = |axis: usize, n: u32| (p[axis] - mid[axis]) * 3.5 + (hash01(seed * 5 + n) - 0.5) * 2.0;
                    let v = [out(0, 1), out(1, 2) + 1.2, -2.5 * hash01(seed * 5 + 3)];
                    p = [p[0] + v[0] * a, p[1] + v[1] * a - 0.5 * GRAVITY * a * a, p[2] + v[2] * a];
                    size = [PX * 0.96 * (1.0 - k * k); 3];
                    // White on the hit, then four flat tones in a checker (`title_tone`).
                    let (white, tone) = (title_tone::flash(a), title_tone::piece(x, y, k));
                    c = c.map(|v| (v + (1.0 - v) * white) * tone);
                    glow = 1.0;
                } else {
                    let k = ((t - self.back[i]) / BUILD).clamp(0.0, 1.0) as f32;
                    if k < 1.0 && !calm {
                        // The bottom row lands first, each block from above.
                        let start = 0.5 * (font::HEIGHT - 1 - y) as f32 / font::HEIGHT as f32 + 0.1 * hash01(seed);
                        let fall = ((k - start) / 0.4).clamp(0.0, 1.0);
                        if fall == 0.0 {
                            continue;
                        }
                        p[1] += 0.8 * (1.0 - fall) * (1.0 - fall);
                        let tone = title_tone::build(x, y, fall);
                        c = c.map(|v| v * tone);
                    } else if let (Some(b), false) = (beat, calm) {
                        let h = hop(b, i);
                        p[1] += HOP_M * h;
                        glow += 0.4 * h;
                    }
                }
                scene.push(MeshId::Cube, p, size, QUAT_ID, [c[0], c[1], c[2], glow]);
            }
        });
        for (h, s) in self.tracers.iter().enumerate() {
            let Some(s) = s else { continue };
            let age = (t - s.t0) / TRACER_SECS;
            if (0.0..1.0).contains(&age) {
                game::tracer_scene(scene, head, s.from, s.to, age as f32, view.tracer.unwrap_or(view.hands[h]), game::Shine::default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math;

    const PANEL_Y: f32 = 1.35;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn aim(song: &str) -> Aim<'_> {
        Aim { listener: Listener::new(HEAD, QUAT_ID), panel_y: PANEL_Y, song }
    }
    fn gun_at(p: [f32; 3]) -> HandPose {
        let pos = [0.2, 1.3, -0.3];
        HandPose { pos, rot: math::quat_look([0, 1, 2].map(|i| p[i] - pos[i])), valid: true }
    }
    fn shoot(title: &mut Title, i: usize, t: f64, song: &str) -> Vec<Cue> {
        let mut cues = Vec::new();
        title.fire(1, &gun_at(letter(PANEL_Y, i)), t, &aim(song), &mut cues);
        cues
    }
    fn drawn(title: &Title, t: f64, beat: Option<f64>, calm: bool) -> Vec<game::Instance> {
        let mut sc = Scene::default();
        title.draw(&mut sc, HEAD, t, beat, PANEL_Y, &View { reduce_motion: calm, ..View::default() });
        assert_eq!(sc.over, 0);
        std::mem::take(&mut sc.lists[MeshId::Cube as usize])
    }
    fn pitch(cues: &[Cue]) -> Option<f32> {
        cues.iter().find_map(|c| match c {
            Cue::Sfx(s) if s.sfx == Sfx::HitPerfect => Some(Sfx::tuned_hz(s.variant)),
            _ => None,
        })
    }

    #[test]
    fn every_letter_has_its_own_note_and_comes_back() {
        for s in song::CATALOGUE.iter() {
            let mut title = Title::default();
            let whole = drawn(&title, 100.0, None, false).len();
            let mut last = 0.0;
            for i in 0..LETTERS {
                // Apart in time, so each is back before the next is hit.
                let t = 100.0 + 10.0 * i as f64;
                let hz = pitch(&shoot(&mut title, i, t, s.id)).expect("a note");
                assert!(hz > last && (250.0..2000.0).contains(&hz), "{} {i}: {hz}", s.id);
                last = hz;
                assert!(pitch(&shoot(&mut title, i, t + 1.0, s.id)).is_none(), "gone");
                assert!(drawn(&title, t + FLY + 0.5, None, false).len() < whole);
                assert_eq!(drawn(&title, t + AWAY + BUILD, None, false).len(), whole);
            }
        }
    }

    #[test]
    fn breaking_all_nine_brings_them_back_together() {
        let mut title = Title::default();
        for i in 0..LETTERS {
            let cues = shoot(&mut title, i, i as f64 * 0.4, "glasswork");
            let fanfare = cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Milestone));
            assert_eq!(fanfare, i == LETTERS - 1, "letter {i}");
        }
        let t = (LETTERS - 1) as f64 * 0.4;
        assert!((0..LETTERS).all(|i| !title.standing(i, t + 1.0) && title.standing(i, t + ALL_AWAY + BUILD)));
    }

    #[test]
    fn a_shot_past_the_word_only_clicks() {
        let mut title = Title::default();
        for p in [[0.0, 0.0, -10.0], [9.0, 3.5, -10.0], [0.0, 3.5, 10.0], [4.0, 1.3, -0.3]] {
            let mut cues = Vec::new();
            title.fire(0, &gun_at(p), 5.0, &aim("glasswork"), &mut cues);
            assert!(pitch(&cues).is_none() && cues.len() == 2, "{p:?}: {cues:?}");
        }
    }

    #[test]
    fn letters_stand_over_the_panel_and_hop_together_with_the_beat() {
        let title = Title::default();
        let still = drawn(&title, 1.0, None, false);
        let (w, d, drop) = (0.95 * 0.5, 2.3, 0.25);
        for (dist, drop) in [(d, drop), (d * 0.8, drop * 0.8)] {
            let panel_y = HEAD[1] - drop;
            let top = (w - drop) / dist;
            assert!((panel_y + UP - HEAD[1]) / DIST > top, "clear of a panel {dist} m away");
        }
        let hopped = drawn(&title, 1.0, Some(8.08), false);
        assert!((hopped[0].pos[1] - still[0].pos[1] - HOP_M).abs() < 1e-3);
        let calm = |t, b| drawn(&title, t, Some(b), true);
        assert_eq!(calm(1.0, 8.08), calm(7.0, 9.5), "REDUCE MOTION stands still");
    }

    #[test]
    fn reduced_motion_throws_no_pieces() {
        let mut title = Title::default();
        shoot(&mut title, 0, 1.0, "glasswork");
        let n = |t| drawn(&title, t, None, true).len();
        assert_eq!(n(1.2), n(3.0), "gone at once");
        assert!(n(1.2) < n(1.0 + AWAY + BUILD));
    }

    #[test]
    fn pieces_and_rebuilt_blocks_step_in_flat_dithered_tones() {
        let mut title = Title::default();
        let still = drawn(&title, 0.5, None, false);
        let peak = |c: [f32; 4]| c[0].max(c[1]).max(c[2]);
        shoot(&mut title, 0, 1.0, "glasswork");
        let (mut tones, mut checker) = (Vec::new(), false);
        for ms in 125..800 {
            let now = drawn(&title, 1.0 + ms as f64 / 1000.0, None, false);
            assert_eq!(now.len(), still.len(), "pieces fly in the word's order");
            let mut here = Vec::new();
            for (a, b) in now.iter().zip(&still).filter(|(a, b)| a.pos != b.pos) {
                let tone = peak(a.color) / peak(b.color);
                let flat = [1.0, 0.75, 0.5, 0.25].into_iter().find(|t| (tone - t).abs() < 1e-4);
                let tone = flat.unwrap_or_else(|| panic!("{ms} ms: {tone} is not a flat tone"));
                here.push(tone);
                if !tones.contains(&tone) {
                    tones.push(tone);
                }
            }
            assert!(!here.is_empty(), "{ms} ms");
            checker |= here.iter().any(|&t| t != here[0]);
        }
        assert_eq!(tones, [1.0, 0.75, 0.5, 0.25], "each tone, in order");
        assert!(checker, "neighbouring pieces step apart");
        // The letter drops back in dim and lands at its own colour.
        let darkest = still.iter().map(|i| peak(i.color)).fold(f32::MAX, f32::min);
        let mid = drawn(&title, 1.0 + AWAY + BUILD * 0.3, None, false);
        assert!(mid.iter().any(|i| peak(i.color) < darkest * 0.6), "dim while it falls");
        let back = drawn(&title, 1.0 + AWAY + BUILD, None, false);
        assert!(back.iter().zip(&still).all(|(a, b)| a.color == b.color), "its own colour once landed");
    }
}
