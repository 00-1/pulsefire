//! The arena light show (GAME_DESIGN §9): lighting that follows the song's
//! sections and the player's multiplier.
//!
//! * breaks and outros dim the sky, the beat sun and the grid;
//! * the four bars before a drop light the beat sun's bars from the bottom
//!   up, and the last beat goes dark;
//! * a drop opens with a wave across the valley and light beams; the
//!   multiplier lights one to four pairs of them, and the last drop is
//!   brighter.
//!
//! Every value is a closed form of the beat, so pausing, section loops and
//! any refresh rate show the same picture. Everything is additive, at least
//! `scenery::CLEAR_M` away (the floor wave runs under the targets) and clear
//! of the target field. Reduce motion turns the whole show off.

use pulsefire_audio::song::{Section, Song};

use crate::game::Scene;
use crate::mesh::MeshId;
use crate::scenery::beam;
use crate::wave_tone;

const BEATS_PER_BAR: f64 = 4.0;
const EYE: [f32; 3] = [0.0, 1.6, 0.0];

/// Lighting at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Show {
    /// Brightness of the sky, beat sun and grid (1 = as without a show).
    pub level: f32,
    /// Progress through the run-up to a drop, 0..=1 (0 elsewhere).
    pub gather: f32,
    /// Beats since the current drop began; None outside drops.
    pub drop: Option<f32>,
    /// Light beam strength: 0 outside drops, above 1 in the last drop.
    pub beams: f32,
}

impl Default for Show {
    /// No song structure (calibration, idle menus) and reduce motion.
    fn default() -> Show {
        Show { level: 1.0, gather: 0.0, drop: None, beams: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    start: f64,
    end: f64,
    section: Section,
}

/// A song's sections in beats. Built once per prepared song.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShowTrack {
    spans: Vec<Span>,
}

/// Resting brightness of a section.
fn rest(s: Section) -> f32 {
    match s {
        Section::Drop => 1.2,
        Section::Verse => 0.9,
        Section::Build => 0.8,
        Section::Intro => 0.7,
        Section::Break | Section::Outro => 0.5,
    }
}

/// Beats a section takes to settle to its brightness (a drop is at once).
const SETTLE: f64 = 4.0;
/// Beats before a drop in which the sun fills.
const RUN_UP: f64 = 16.0;
/// Brightness in the last beat before a drop.
const DARK: f32 = 0.25;
/// Beats the light beams take to fade out after a drop.
const BEAMS_OUT: f64 = 2.0;

impl ShowTrack {
    pub fn from_song(song: &Song) -> ShowTrack {
        ShowTrack::new(&song.bar_sections)
    }

    fn new(bars: &[Section]) -> ShowTrack {
        let mut spans: Vec<Span> = Vec::new();
        for (b, &section) in bars.iter().enumerate() {
            let start = b as f64 * BEATS_PER_BAR;
            let end = start + BEATS_PER_BAR;
            match spans.last_mut() {
                Some(s) if s.section == section => s.end = end,
                _ => spans.push(Span { start, end, section }),
            }
        }
        ShowTrack { spans }
    }

    /// Whether `beat` is in a drop.
    pub fn in_drop(&self, beat: f64) -> bool {
        self.spans.iter().any(|s| s.section == Section::Drop && (s.start..s.end).contains(&beat))
    }

    /// Lighting at `beat`. The count-in shows the first section, the tail
    /// after the song its last.
    pub fn at(&self, beat: f64) -> Show {
        let i = self.spans.partition_point(|s| s.start <= beat).saturating_sub(1);
        let Some(&s) = self.spans.get(i) else { return Show::default() };
        let (since, left) = (beat - s.start, s.end - beat);
        let prev = i.checked_sub(1).map(|p| self.spans[p].section);
        let next = self.spans.get(i + 1).map(|n| n.section);
        let last_drop = |i: usize| i > 0 && !self.spans[i + 1..].iter().any(|s| s.section == Section::Drop);
        let power = |i: usize| if last_drop(i) { 1.3 } else { 1.0 };

        let mut show = Show { level: rest(s.section), ..Show::default() };
        if s.section == Section::Drop {
            show.drop = Some(since.max(0.0) as f32);
            show.beams = power(i);
        } else {
            if let Some(p) = prev {
                let k = smooth(since / SETTLE);
                show.level = rest(p) + (show.level - rest(p)) * k;
                if p == Section::Drop {
                    show.beams = power(i - 1) * (1.0 - smooth(since / BEAMS_OUT));
                }
            }
            if next == Some(Section::Drop) {
                show.gather = (1.0 - left / RUN_UP.min(s.end - s.start)).clamp(0.0, 1.0) as f32;
            }
            // Dark over the last beat, so that the drop opens the lights.
            if next == Some(Section::Drop) && left < 1.5 {
                show.level += (DARK - show.level) * smooth((1.5 - left) / 0.5);
            }
        }
        show
    }
}

fn smooth(x: f64) -> f32 {
    let x = x.clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// Light beam pairs as (azimuth, elevation) of both ends, degrees, for the
/// right-hand side; the left mirrors it. In the order the multiplier lights
/// them. They rise beside the target field or hang above it.
const PAIRS: [[(f32, f32); 2]; 4] = [
    [(52.0, -2.0), (38.0, 58.0)],
    [(9.0, 33.0), (20.0, 72.0)],
    [(70.0, -2.0), (58.0, 58.0)],
    [(27.0, 33.0), (44.0, 70.0)],
];
/// Stacked spans of one beam, so that its ends fade instead of stopping.
const TAPER: [(f32, f32); 4] = [(0.0, 1.0), (0.08, 0.95), (0.18, 0.88), (0.30, 0.80)];
/// Distance of the beams from the eye, metres.
const BEAM_M: f32 = 32.0;
/// Swing of a beam's top, degrees each way, over 16 beats.
const SWING: f32 = 7.0;
/// Pairs lit by a multiplier of 1, 2, 4 and 8, on the 0..=1 scale of `heat`.
pub fn heat_for(multiplier: u32) -> f32 {
    multiplier.max(1).ilog2().min(3) as f32 / 3.0
}

fn point(az: f32, el: f32) -> [f32; 3] {
    let (az, el) = (az.to_radians(), el.to_radians());
    [BEAM_M * az.sin() * el.cos(), EYE[1] + BEAM_M * el.sin(), -BEAM_M * az.cos() * el.cos()]
}

/// A strip that ignores the distance fog, like the stars.
fn far_beam(scene: &mut Scene, a: [f32; 3], b: [f32; 3], half: f32, colour: [f32; 3], level: f32) {
    let list = MeshId::Beam as usize;
    let n = scene.lists[list].len();
    beam(scene, EYE, a, b, half, colour, level);
    if let Some(i) = scene.lists[list].get_mut(n) {
        i.scale[3] = 1.0;
    }
}

/// A thin circle of `SEG` strips; `at` maps an angle to a point and `level`
/// a strip's number to its light (`wave_tone`).
fn circle(scene: &mut Scene, at: impl Fn(f32) -> [f32; 3], half: f32, colour: [f32; 3], level: impl Fn(u32) -> f32) {
    const SEG: u32 = 32;
    // Overlap hides the strips' soft ends.
    let step = std::f32::consts::TAU / SEG as f32;
    for k in 0..SEG {
        let l = level(k);
        if l <= 0.01 {
            continue;
        }
        let a = k as f32 * step;
        far_beam(scene, at(a - 0.04 * step), at(a + 1.04 * step), half, colour, l);
    }
}

/// Centre and largest ring of the beat sun (`game::arena`).
const SUN: [f32; 3] = [0.0, 16.0, -48.0];
const SUN_R: f32 = 11.0;

/// The sun's bars: height of the middle over the centre and half thickness, in
/// radii. They thin out towards the horizon.
const SUN_BARS: [(f32, f32); 7] = [(0.82, 0.16), (0.50, 0.17), (0.18, 0.15), (-0.12, 0.13), (-0.39, 0.11), (-0.63, 0.09), (-0.84, 0.07)];

/// The beat sun: a low sun cut into bars of light. It stands behind the middle
/// lanes, so it has no outline that could pass for a timing ring.
pub fn sun(scene: &mut Scene, colour: [f32; 3], level: f32) {
    for bar in SUN_BARS {
        sun_bar(scene, bar, colour, level);
    }
}

/// Light the run-up to a drop adds to a bar of the sun.
const FILL: f32 = 0.2;

fn sun_bar(scene: &mut Scene, (y, half): (f32, f32), colour: [f32; 3], level: f32) {
    if level <= 0.002 {
        return;
    }
    let r = 0.8 * SUN_R;
    let w = r * (1.0 - y * y).sqrt();
    let at = |side: f32| [SUN[0] + side * w, SUN[1] + y * r, SUN[2]];
    far_beam(scene, at(-1.0), at(1.0), half * r, colour, level);
}

/// Draws `show`. `heat` 0..=1 is how many beam pairs the multiplier has lit,
/// `pulse` the accent flash and `gain` the arena's sky brightness.
///
/// `heat` goes past 1 up to [`OVERDRIVE`]: then the beams stand in every
/// section, brighter and turning gold.
pub fn draw(scene: &mut Scene, show: &Show, beat: f64, heat: f32, pulse: f32, colour: [f32; 3], gain: f32) {
    let zone = ((heat - 1.0) / (OVERDRIVE - 1.0)).clamp(0.0, 1.0);
    let beams = show.beams.max(ZONE_BEAMS * zone);
    if beams > 0.0 {
        let colour = [0, 1, 2].map(|i| colour[i] + (GOLD[i] - colour[i]) * ZONE_GOLD * zone);
        for (k, [foot, top]) in PAIRS.into_iter().enumerate() {
            let lit = (1.0 + 3.0 * heat - k as f32).clamp(0.0, 1.0);
            let level = lit * (1.0 + zone) * beams * (0.09 + 0.08 * pulse) * gain;
            if level <= 0.002 {
                continue;
            }
            let swing = SWING * ((beat / 16.0 + 0.25 * k as f64).fract() as f32 * std::f32::consts::TAU).sin();
            for side in [-1.0, 1.0] {
                let (a, b) = (point(side * foot.0, foot.1), point(side * (top.0 + swing), top.1));
                for (from, to) in TAPER {
                    let at = |u: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * u);
                    far_beam(scene, at(from), at(to), 0.9, colour, level / TAPER.len() as f32);
                }
            }
        }
    }
    if show.gather > 0.0 {
        // The sun fills with light bar by bar. No ring closes on it: that
        // would say "shoot now".
        let full = show.gather * SUN_BARS.len() as f32;
        for (k, bar) in SUN_BARS.into_iter().rev().enumerate() {
            let lit = (full - k as f32).clamp(0.0, 1.0);
            sun_bar(scene, bar, colour, lit * FILL * show.level.min(1.0) * gain);
        }
    }
    if let Some(since) = show.drop.filter(|&s| s < WAVE_BEATS) {
        let u = since / WAVE_BEATS;
        let r = 2.0 + 34.0 * u;
        circle(scene, |a| [r * a.cos(), crate::terrain::FLOOR + 2.0, r * a.sin()], 0.25 + 0.5 * u, colour, |k| 0.8 * gain * wave_tone::drop(k, u));
    }
}

/// The light while an Overdrive runs, on the scale of [`heat_for`].
pub const OVERDRIVE: f32 = 1.3;
/// Its gold, like the x4 tier: neither hand's colour nor a danger's.
pub const GOLD: [f32; 3] = [1.0, 0.78, 0.25];
/// How far the beams turn to it, and their least light where a section has none.
const ZONE_GOLD: f32 = 0.85;
const ZONE_BEAMS: f32 = 1.0;

/// A wave of light over the floor from the platform, `u` from 0 to 1: an
/// Overdrive has begun.
pub fn floor_wave(scene: &mut Scene, u: f32, level: f32) {
    // Just under the platform, so that it clears the land and is in view at once.
    let r = 3.0 + 37.0 * u;
    circle(scene, |a| [r * a.cos(), -0.4, r * a.sin()], 0.12 + 0.5 * u, GOLD, |k| level * wave_tone::overdrive(k, u));
}

/// Beats the floor wave runs for.
const WAVE_BEATS: f32 = 4.0;

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::CATALOGUE;
    use pulsefire_core::chart::cell_angles;
    use Section::*;

    fn track() -> ShowTrack {
        let bars = [(Intro, 4), (Build, 4), (Drop, 8), (Break, 4), (Drop, 8), (Outro, 4)];
        ShowTrack::new(&bars.iter().flat_map(|&(s, n)| vec![s; n]).collect::<Vec<_>>())
    }

    #[test]
    fn both_floor_waves_go_out_in_a_checker_of_flat_tone_steps() {
        // (draw a wave at u, its peak light, the old smooth fade)
        let drop_wave = |s: &mut Scene, u: f32| draw(s, &Show { drop: Some(u * WAVE_BEATS), ..Show::default() }, 0.0, 0.0, 0.0, [1.0; 3], 0.5);
        let gold_wave = |s: &mut Scene, u: f32| floor_wave(s, u, 0.8);
        let waves: [(&dyn Fn(&mut Scene, f32), f32, fn(f32) -> f32); 2] = [(&drop_wave, 0.4, |u| (1.0 - u) * (1.0 - u)), (&gold_wave, 0.8, |u| 1.0 - u)];
        for (wave, peak, old) in waves {
            let (mut checker, mut last) = (0, f32::MAX);
            for i in 0..1000 {
                let u = i as f32 / 1000.0;
                let mut s = Scene::default();
                wave(&mut s, u);
                let lit: Vec<f32> = s.lists[MeshId::Beam as usize].iter().map(|b| b.color[3] / peak).collect();
                let (lo, hi) = lit.iter().fold((f32::MAX, 0.0f32), |(lo, hi), &l| (lo.min(l), hi.max(l)));
                for l in &lit {
                    assert!([0.25, 0.5, 0.75, 1.0].iter().any(|t| (l - t).abs() < 1e-5), "{u}: {l} is a flat share");
                    assert!((l - old(u)).abs() <= 0.19 + 1e-5, "{u}: {l} near the old fade {}", old(u));
                }
                if lit.is_empty() {
                    assert!(old(u) < 0.19, "{u}: dark only near the end");
                    last = 0.0;
                    continue;
                }
                assert!(hi - lo <= 0.25 + 1e-5, "{u}: one tone apart");
                assert!(hi <= last, "{u}: never brightens");
                if hi != lo {
                    let dim = lit.iter().filter(|&&l| l == lo).count();
                    assert_eq!(dim, 16, "{u}: every other strip");
                }
                // Two tones side by side, or every other strip already dark.
                if hi != lo || lit.len() == 16 {
                    checker += 1;
                }
                last = hi;
            }
            assert!((300..700).contains(&checker), "a checker for about half the wave, not {checker}");
        }
    }

    #[test]
    fn an_overdrive_lights_every_section_in_gold() {
        let lights = |heat: f32, beams: f32| {
            let mut s = Scene::default();
            draw(&mut s, &Show { beams, ..Show::default() }, 40.0, heat, 0.0, [0.2, 0.4, 1.0], 1.0);
            let list = &s.lists[MeshId::Beam as usize];
            (list.len(), list.iter().map(|i| i.color[0] * i.color[3]).sum::<f32>())
        };
        assert_eq!(lights(1.0, 0.0).0, 0, "a verse at x8 stays dark");
        assert_eq!(lights(OVERDRIVE, 0.0).0, lights(1.0, 1.0).0);
        assert!(lights(OVERDRIVE, 1.0).1 > 2.0 * lights(1.0, 1.0).1, "warmer and brighter");
    }

    #[test]
    fn lighting_follows_the_sections() {
        let t = track();
        // Build at beats 16..32, drops at 32..64 and 80..112.
        assert_eq!(t.at(-4.0), t.at(0.0), "count-in");
        assert!(t.at(18.0).gather < t.at(30.0).gather);
        assert!(t.at(31.5).level < 0.3, "dark before the drop");
        // A verse leading into a drop gathers too; a build leading elsewhere does not.
        let t2 = ShowTrack::new(&[vec![Build; 4], vec![Verse; 8], vec![Drop; 4]].concat());
        assert_eq!((t2.at(15.0).gather, t2.at(30.0).gather), (0.0, 0.0));
        assert!(t2.at(40.0).gather > 0.4);
        let drop = t.at(32.0);
        assert_eq!((drop.drop, drop.beams, drop.gather), (Some(0.0), 1.0, 0.0));
        assert!(drop.level > 1.0);
        assert!(t.at(72.0).level < 0.6 && t.at(72.0).beams == 0.0, "calm break");
        assert!(t.at(80.0).beams > drop.beams, "the last drop is brighter");
        assert_eq!(t.at(500.0).level, rest(Outro), "after the song");
        assert_eq!(ShowTrack::default().at(3.0), Show::default());
        assert_eq!([31.9, 32.0, 63.9, 64.0, 100.0, 500.0].map(|b| t.in_drop(b)), [false, true, true, false, true, false]);
    }

    #[test]
    fn only_a_drop_changes_the_light_at_once() {
        for spec in CATALOGUE {
            let t = ShowTrack::from_song(&Song::generate(spec));
            let end = t.spans.last().unwrap().end;
            let mut beat = -4.0;
            while beat < end + 8.0 {
                let (a, b) = (t.at(beat), t.at(beat + 0.02));
                let opens = t.spans.iter().any(|s| s.section == Drop && s.start > beat && s.start <= beat + 0.021);
                assert!(opens || (a.level - b.level).abs() < 0.08, "{} beat {beat}: {a:?} {b:?}", spec.id);
                assert!((0.0..=1.3).contains(&b.level) && (0.0..=1.3).contains(&b.beams));
                beat += 0.02;
            }
        }
    }

    #[test]
    fn the_sun_fills_from_the_bottom_before_a_drop_and_no_ring_closes() {
        let t = track();
        let bars = |beat: f64| {
            let mut s = Scene::default();
            draw(&mut s, &Show { beams: 0.0, drop: None, ..t.at(beat) }, beat, 0.0, 0.0, [1.0; 3], 1.0);
            s.lists.iter().flatten().map(|i| (i.pos[1], i.color[3])).collect::<Vec<_>>()
        };
        let (mut lit, mut last) = (0, 0.0);
        for k in 0..15 {
            let beat = 16.0 + f64::from(k);
            let now = bars(beat);
            assert!(now.len() >= lit && now.len() <= SUN_BARS.len(), "beat {beat}: {} bars", now.len());
            assert!(now.windows(2).all(|w| w[0].0 < w[1].0), "beat {beat}: {now:?}");
            let light: f32 = now.iter().map(|b| b.1).sum();
            assert!(light >= last, "beat {beat}: {light} after {last}");
            (lit, last) = (now.len(), light);
        }
        assert_eq!(lit, SUN_BARS.len());
        assert!(bars(31.8).iter().map(|b| b.1).sum::<f32>() < 0.5 * last, "the last beat goes dark");
    }

    #[test]
    fn the_multiplier_lights_the_beams_pair_by_pair() {
        let show = track().at(40.0);
        let count = |m| {
            let mut s = Scene::default();
            draw(&mut s, &show, 40.0, heat_for(m), 0.0, [1.0; 3], 1.0);
            s.lists[MeshId::Beam as usize].len()
        };
        assert_eq!([1, 2, 4, 8].map(count), [2, 4, 6, 8].map(|n| n * TAPER.len()));
    }

    #[test]
    fn beams_stay_out_of_the_target_field() {
        // Corner cells, the Easy lean (6 degrees) and a target's own radius.
        let (az, el) = cell_angles(0.0, 4.0, false);
        let (wide, high) = (az.abs() + 6.0, el + 3.0);
        for beat in 0..64 {
            let mut s = Scene::default();
            let show = Show { beams: 1.3, ..Show::default() };
            draw(&mut s, &show, f64::from(beat), 1.0, 1.0, [1.0; 3], 1.0);
            for i in &s.lists[MeshId::Beam as usize] {
                for step in 0..=40 {
                    let z = (step as f32 / 40.0 - 0.5) * i.scale[2];
                    let o = crate::math::quat_rotate(i.rot, [0.0, 0.0, z]);
                    let p = [i.pos[0] + o[0], i.pos[1] + o[1] - EYE[1], i.pos[2] + o[2]];
                    let flat = p[0].hypot(p[2]);
                    assert!(flat.hypot(p[1]) > crate::scenery::CLEAR_M);
                    let (a, e) = (p[0].atan2(-p[2]).abs().to_degrees(), p[1].atan2(flat).to_degrees());
                    assert!(a > wide || e > high, "beat {beat}: beam at {a:.0}, {e:.0} degrees");
                }
            }
        }
    }

    #[test]
    fn a_frame_of_show_stays_small_and_finite() {
        let t = track();
        for b in 0..1200 {
            let beat = f64::from(b) * 0.1;
            let mut s = Scene::default();
            draw(&mut s, &t.at(beat), beat, 1.0, 1.0, [1.0, 0.4, 0.2], 1.0);
            assert!(s.len() <= 64, "beat {beat}: {}", s.len());
            assert!(s.lists.iter().flatten().all(|i| i.pos.iter().chain(&i.scale).chain(&i.rot).chain(&i.color).all(|v| v.is_finite())));
        }
    }
}
