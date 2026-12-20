//! How well targets, mines and slugs stand out from the land and sky behind
//! them, in every song. Each is measured as the player sees it on its way
//! in: the same moment is drawn with and without it, and the part that
//! changed is compared with what it covers.
use super::*;
use legible::luma;
use pulsefire::game::{PulseTrack, View};
use pulsefire_core::chart::Chart;
use pulsefire_core::judge::Arena;
use pulsefire_core::obstacle::Level;

/// Seconds before its beat at which a target counts: later it is being shot,
/// earlier nobody has to pick it out yet.
const LOOK_SECS: std::ops::Range<f32> = 0.1..0.8;
/// Moments per song, as percent of its notes. Verses, breaks and drops.
const MOMENTS: [usize; 8] = [4, 16, 28, 40, 52, 64, 78, 92];
/// Mines are too few for those moments to meet them in every song, so up to
/// this many are looked at on their own, `MINE_LOOK` seconds away.
const MINES: usize = 8;
const MINE_LOOK: f64 = 0.4;

/// Least contrast that nine in ten must have: target, mine, slug. WCAG asks
/// 3 of shapes. Targets and mines may fall a little short, as they also have
/// their ring and colour, or their X. On 2026-12-19 the lowest were 2.5
/// (Moth Parade), 2.6 (Salt Radio) and 3.9 (Moth Parade).
const FLOORS: [f32; 3] = [2.3, 2.3, 3.0];

/// Least distance in colour from the land that nine in ten mines must have.
/// Lowest are the violet arenas, Undertow and Night Courier, at 0.03.
const MINE_COLOUR: f32 = 0.02;

/// What one thing adds to an eye's picture.
struct Seen {
    /// WCAG contrast of its brightest fifth, or its darkest if that is more.
    ratio: f32,
    /// Distance in hue and lightness of its average colour (OKLab; 0.02 is
    /// the least anyone can tell side by side).
    colour: f32,
    /// Side of the picture's square that shows it: middle and half width.
    at: [usize; 3],
}

pub(super) fn stand_out(cam: &mut Camera, out: &Path) {
    let mut faint = Vec::new();
    for spec in pulsefire_audio::song::CATALOGUE {
        let view = pulsefire::app::view_of(&Profile::default(), spec.id);
        faint.extend(measure(cam, out, spec, &[("", view)]));
    }
    assert!(faint.is_empty(), "hard to see against its arena: {faint:?}");
}

/// The same in the hand colours for colour-blind players.
pub(super) fn hands(cam: &mut Camera, out: &Path) {
    use pulsefire_game::profile::HAND_COLOURS;
    let looks = |_: &str, stock: View| HAND_COLOURS.iter().skip(1).map(|&(name, l, r)| (name, View { hands: [l, r], ..stock })).collect();
    in_looks(cam, out, looks);
}

/// The same in every arena a player can choose.
pub(super) fn palettes(cam: &mut Camera, out: &Path) {
    use pulsefire::app::in_arena;
    use pulsefire_game::{catalogue::arena_palette, profile::ARENAS};
    let looks = |id: &str, stock: View| ARENAS.iter().enumerate().skip(1).map(|(i, &(name, _))| (name, in_arena(stock, arena_palette(i, id), id))).collect();
    in_looks(cam, out, looks);
}

fn in_looks(cam: &mut Camera, out: &Path, looks: impl Fn(&str, View) -> Vec<(&'static str, View)>) {
    let mut faint = Vec::new();
    for spec in pulsefire_audio::song::CATALOGUE {
        let stock = pulsefire::app::view_of(&Profile::default(), spec.id);
        faint.extend(measure(cam, out, spec, &looks(spec.id, stock)));
    }
    assert!(faint.is_empty(), "hard to see in these colours: {faint:?}");
}

/// What is under its floor in `spec`'s song, in each of `views` by name.
fn measure(cam: &mut Camera, out: &Path, spec: pulsefire_audio::song::SongSpec, views: &[(&str, View)]) -> Vec<String> {
    let temp = std::env::temp_dir().join("targets.png");
    let mut faint = Vec::new();
    let song = Song::generate(spec);
    let pulses = PulseTrack::from_song(&song);
    let chart = song.chart(Difficulty::Hard);
    for &(look_name, view) in views {
        let start = |chart: &Chart, obstacles: Level| {
            let mut play = Play::with_arena(chart, RATE, Arena { obstacles, ..Arena::default() });
            play.view = view;
            play
        };
        let mut draw = |play: &Play, frame: i64| {
            let t = frame as f64 / f64::from(RATE);
            let mut scene = Scene::default();
            play.build_scene_with(frame, t, chart.tempo.beat_at_seconds(t), Some(&pulses), false, &[HandPose::default(); 2], &mut scene);
            let mut rgba = Vec::new();
            cam.draw(&scene, Some(&temp), |p| rgba.extend_from_slice(p));
            rgba
        };
        // Only what comes after the moment, so that nothing counts as missed.
        let after = |tick: u64| {
            let mut c = chart.clone();
            c.notes.retain(|n| n.tick > tick);
            c
        };
        let mut seen: [Vec<Seen>; 3] = Default::default();
        let mut worst: [Option<(f32, Vec<u8>)>; 3] = Default::default();
        let keep = |worst: &mut Option<(f32, Vec<u8>)>, s: &Seen, rgba: &[u8], eye: usize| {
            if worst.as_ref().is_none_or(|w| s.ratio < w.0) {
                *worst = Some((s.ratio, crop(rgba, eye, s.at)));
            }
        };
        let mut moments: Vec<(u64, i64, bool)> = MOMENTS.iter().map(|percent| {
            let tick = chart.notes[chart.notes.len() * percent / 100].tick;
            (tick, chart.tempo.tick_to_frame(tick, RATE), false)
        }).collect();
        let mines: Vec<u64> = chart.notes.iter().filter(|n| n.kind == NoteKind::Mine).map(|n| n.tick).collect();
        moments.extend(mines.iter().step_by(mines.len().div_ceil(MINES).max(1)).map(|&tick| {
            (tick - 1, chart.tempo.tick_to_frame(tick, RATE) - (MINE_LOOK * f64::from(RATE)) as i64, true)
        }));
        for (tick, frame, only_mines) in moments {
            let play = start(&after(tick), Level::Off);
            let with = draw(&play, frame);
            let without = draw(&start(&after(u64::MAX), Level::Off), frame);
            for i in play.judge.visible_range(frame) {
                let tg = play.judge.targets()[i];
                let left = (tg.frame - frame) as f32 / RATE as f32;
                let mine = tg.kind == NoteKind::Mine;
                if !LOOK_SECS.contains(&left) || only_mines && !mine {
                    continue;
                }
                let kind = usize::from(mine);
                for eye in 0..2 {
                    // A mine is its thorns as much as its shell.
                    let reach = play.judge.radius * tg.radius_scale * [1.0, 1.5][kind];
                    let Some(s) = look(&with, &without, eye, play.seen_at(&tg, frame), reach) else { continue };
                    keep(&mut worst[kind], &s, &with, eye);
                    seen[kind].push(s);
                }
            }
        }
        // Slugs half way in, against the same moment without them.
        let slugs: Vec<_> = start(&chart, Level::Full)
            .judge.obstacles().list().iter().filter(|o| o.is_slug()).copied().collect();
        for o in slugs.iter().step_by(slugs.len().div_ceil(6).max(1)) {
            let frame = (o.frame + o.fired(RATE)) / 2;
            let Some(at) = o.slug_at(frame, RATE) else { continue };
            // The notes before it have been shot, so they do not cover it.
            let [with, without] = [Level::Full, Level::Off].map(|obstacles| {
                let mut play = start(&chart, obstacles);
                let shots = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine && t.frame < frame).count();
                render_frame(&mut play, shots);
                play.update(frame, frame as f64 / f64::from(RATE), &mut Vec::new());
                draw(&play, frame)
            });
            let at = [HEAD[0] + at.x, HEAD[1] + at.y, HEAD[2] + at.z];
            for eye in 0..2 {
                if let Some(s) = look(&with, &without, eye, at, 0.25) {
                    keep(&mut worst[2], &s, &with, eye);
                    seen[2].push(s);
                }
            }
        }
        for (((name, floor), seen), worst) in ["target", "mine", "slug"].into_iter().zip(FLOORS).zip(seen).zip(worst) {
            if seen.is_empty() {
                continue;
            }
            let part = |of: fn(&Seen) -> f32, div: usize| {
                let mut v: Vec<f32> = seen.iter().map(of).collect();
                v.sort_unstable_by(f32::total_cmp);
                v[v.len() / div]
            };
            let low = part(|s| s.ratio, 10);
            println!("stand-out {} {look_name} {name}: {} seen, contrast p10 {low:.1} median {:.1}, colour p10 {:.2} median {:.2}",
                spec.id, seen.len(), part(|s| s.ratio, 2), part(|s| s.colour, 10), part(|s| s.colour, 2));
            let hue = part(|s| s.colour, 10);
            if name == "mine" && hue < MINE_COLOUR {
                faint.push(format!("{} {look_name} mine colour {hue:.3}", spec.id));
            }
            if low < floor {
                faint.push(format!("{} {look_name} {name} {low:.1}", spec.id));
            }
            if let Some((_, rgba)) = worst.filter(|_| low < 3.0) {
                write_stereo_png(&out.join(format!("faintest-{name}-{}{}.png", spec.id, look_name.to_lowercase().replace('/', "-"))), &rgba, EYE);
            }
        }
    }
    faint
}

/// The pixels that the thing of `radius` metres at `at` changes, against
/// what they show without it. None if it is out of view or hidden.
fn look(with: &[u8], without: &[u8], eye: usize, at: [f32; 3], radius: f32) -> Option<Seen> {
    let size = EYE as usize;
    let place = |p: [f32; 3]| {
        let [x, y, _, w] = math::transform(&eyes()[eye], p);
        (w > 0.0).then(|| [(x / w * 0.5 + 0.5) * EYE as f32, (y / w * 0.5 + 0.5) * EYE as f32])
    };
    let [cx, cy] = place(at)?;
    let r = (place([at[0], at[1] + radius, at[2]])?[1] - cy).abs().max(2.0);
    if cx < r || cy < r || cx + r >= EYE as f32 || cy + r >= EYE as f32 {
        return None;
    }
    let (mut new, mut old) = (Vec::new(), Vec::new());
    for y in (cy - r) as usize..=(cy + r) as usize {
        for x in (cx - r) as usize..=(cx + r) as usize {
            if (x as f32 - cx).powi(2) + (y as f32 - cy).powi(2) > r * r {
                continue;
            }
            let i = (eye * size * size + y * size + x) * 4;
            let (a, b) = (&with[i..i + 3], &without[i..i + 3]);
            old.push([b[0], b[1], b[2]]);
            if (0..3).any(|k| a[k].abs_diff(b[k]) > 12) {
                new.push([a[0], a[1], a[2]]);
            }
        }
    }
    if new.len() < 8 {
        return None;
    }
    let mut lit: Vec<f32> = new.iter().map(|p| luma(p)).collect();
    lit.sort_unstable_by(f32::total_cmp);
    let behind = old.iter().map(|p| luma(p)).sum::<f32>() / old.len() as f32 + 0.05;
    let (dark, bright) = (lit[lit.len() / 10] + 0.05, lit[lit.len() * 9 / 10] + 0.05);
    let [a, b] = [lab(&new), lab(&old)];
    Some(Seen {
        ratio: (bright / behind).max(behind / dark),
        colour: (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt(),
        at: [cx as usize, cy as usize, (r * 6.0) as usize],
    })
}

/// Average colour in OKLab.
fn lab(pixels: &[[u8; 3]]) -> [f32; 3] {
    let mut rgb = [0.0f32; 3];
    for p in pixels {
        for k in 0..3 {
            rgb[k] += (f32::from(p[k]) / 255.0).powf(2.2) / pixels.len() as f32;
        }
    }
    let [r, g, b] = rgb;
    let l = (0.4122 * r + 0.5363 * g + 0.0815 * b).cbrt();
    let m = (0.2119 * r + 0.6807 * g + 0.1074 * b).cbrt();
    let s = (0.0883 * r + 0.2817 * g + 0.6300 * b).cbrt();
    [0.2105 * l + 0.7936 * m - 0.0041 * s, 1.9780 * l - 2.4286 * m + 0.4506 * s, 0.0259 * l + 0.7828 * m - 0.8087 * s]
}

/// The surroundings of a thing, enlarged to a whole eye, beside the whole view.
fn crop(rgba: &[u8], eye: usize, [cx, cy, half]: [usize; 3]) -> Vec<u8> {
    let size = EYE as usize;
    let half = half.clamp(24, size / 2);
    let (x0, y0) = (cx.clamp(half, size - half) - half, cy.clamp(half, size - half) - half);
    let layer = &rgba[eye * size * size * 4..][..size * size * 4];
    let mut out = layer.to_vec();
    for y in 0..size {
        for x in 0..size {
            let i = ((y0 + y * 2 * half / size) * size + x0 + x * 2 * half / size) * 4;
            out.extend_from_slice(&layer[i..i + 4]);
        }
    }
    out
}
