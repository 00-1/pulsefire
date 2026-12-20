//! Pictures for the store page (docs/store): covers, logo and candidates for
//! the five screenshots, drawn by the game's own renderer at Meta's sizes.
//! `tools/store_art.py` adds the icons, checks and packs them.
//!
//! The screenshots are frames of play as the bot meets them, from the
//! player's head, HUD and all. The covers are posed: the arena, the guns and
//! the enemies are the game's, put where the title leaves room.

use super::*;
use pulsefire::enemies::{self, Species, Stance};
use pulsefire::game::{self, PulseTrack, View};
use pulsefire::math::QUAT_ID;
use pulsefire::mesh::MeshId;
use pulsefire_audio::song::{Section, CATALOGUE};
use pulsefire_game::font;

const CLEAR_NOTHING: [f32; 4] = [0.0; 4];
/// Behind the letters.
const EDGE: [f32; 4] = [0.004, 0.008, 0.030, 1.0];
/// The songs on the page, one world each, and whether the boss is up.
const SHOTS: [(&str, bool); 5] = [("glasswork", true), ("ember-relay", true), ("static-bloom", false), ("night-courier", false), ("lantern-drift", true)];
/// The covers' world.
const COVER: &str = "glasswork";

struct Cover {
    name: &'static str,
    size: [u32; 2],
    lines: &'static [&'static str],
    /// Half the upright field of view, as a tangent.
    tan: f32,
    /// Share of the width the longest line takes, and the height of the
    /// title's middle, -1 to 1.
    wide: f32,
    title_y: f32,
    /// Height and distance of the great beast.
    beast_y: f32,
    beast_m: f32,
}

const ONE: &[&str] = &["PULSEFIRE"];
const TWO: &[&str] = &["PULSE", "FIRE"];
const COVERS: [Cover; 5] = [
    Cover { name: "hero", size: [3000, 900], lines: ONE, tan: 0.42, wide: 0.50, title_y: 0.40, beast_y: -0.28, beast_m: 17.0 },
    Cover { name: "cover-landscape", size: [2560, 1440], lines: ONE, tan: 0.62, wide: 0.78, title_y: 0.52, beast_y: -0.08, beast_m: 12.0 },
    Cover { name: "cover-square", size: [1440, 1440], lines: TWO, tan: 0.75, wide: 0.74, title_y: 0.48, beast_y: -0.16, beast_m: 10.0 },
    Cover { name: "cover-portrait", size: [1008, 1440], lines: TWO, tan: 0.85, wide: 0.80, title_y: 0.50, beast_y: -0.14, beast_m: 10.0 },
    Cover { name: "mini-landscape", size: [1080, 360], lines: ONE, tan: 0.42, wide: 0.66, title_y: 0.36, beast_y: -0.36, beast_m: 17.0 },
];

/// One flat picture: both layers are drawn from the same eye, and one is kept.
pub struct Lens {
    tan: [f32; 2],
    pitch: f32,
}

impl Lens {
    pub fn new([w, h]: [u32; 2], tan: f32, pitch_deg: f32) -> Lens {
        Lens { tan: [tan * w as f32 / h as f32, tan], pitch: pitch_deg.to_radians() }
    }
    pub fn views(&self, eye: [f32; 3]) -> [math::Mat4; 2] {
        let [x, y] = self.tan.map(f32::atan);
        let look = math::quat_axis_angle([1.0, 0.0, 0.0], self.pitch);
        [math::mul(&math::projection(-x, x, y, -y), &math::view(look, eye)); 2]
    }
    /// The point `dist` ahead that a level lens shows at (x, y), -1 to 1.
    fn at(&self, x: f32, y: f32, dist: f32) -> [f32; 3] {
        [HEAD[0] + x * self.tan[0] * dist, HEAD[1] + y * self.tan[1] * dist, HEAD[2] - dist]
    }
}

/// Draw `scene` at `size` into `<name>.png`; `cut` leaves out the background.
fn shoot(cam: &mut Camera, scene: &Scene, size: [u32; 2], lens: &Lens, path: &Path, cut: bool) {
    let pixels = (size[0] * size[1]) as usize;
    let save = |data: &[u8]| {
        let n = if cut { 4 } else { 3 };
        let mut raw = Vec::with_capacity(pixels * n + size[1] as usize);
        for row in data[..pixels * 4].chunks_exact(size[0] as usize * 4) {
            raw.push(0);
            for px in row.chunks_exact(4) {
                raw.extend_from_slice(&if cut { straight(px) } else { [px[0], px[1], px[2], 255] }[..n]);
            }
        }
        write_png(path, size, n as u32, &raw);
    };
    flat(cam, size, |cam| {
        cam.render(scene, &lens.views(HEAD), if cut { CLEAR_NOTHING } else { CLEAR }, Some(save));
    });
    println!("{}: {} instances", path.display(), scene.len());
}

/// A camera for flat pictures of `size`, for as long as `f` runs.
pub fn flat(cam: &mut Camera, size: [u32; 2], f: impl FnOnce(&mut Camera)) {
    let gpu = cam.gpu;
    let extent = vk::Extent2D { width: size[0], height: size[1] };
    let (image, mem) = unsafe { make_image(gpu, extent) };
    let targets = unsafe { cam.renderer.make_targets(&[image], &[], extent) }.expect("targets");
    f(&mut Camera { gpu, renderer: &mut *cam.renderer, targets: &targets, image, extent, blank: None, work: Vec::new() });
    drop(targets);
    unsafe {
        gpu.device.destroy_image(image, None);
        gpu.device.free_memory(mem, None);
    }
}

/// An edge pixel holds its colour times its cover, as light: PNG wants the
/// colour alone.
fn straight(px: &[u8]) -> [u8; 4] {
    let a = f32::from(px[3]) / 255.0;
    if a == 0.0 {
        return [0; 4];
    }
    let colour = |v: u8| {
        let s = f32::from(v) / 255.0;
        let l = if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) } / a;
        let s = if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.min(1.0).powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u8
    };
    [colour(px[0]), colour(px[1]), colour(px[2]), px[3]]
}

fn noise(n: u32) -> f32 {
    let x = n.wrapping_mul(0x9e37_79b9) ^ (n >> 3);
    ((x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d) >> 8) as f32 / (1u32 << 24) as f32
}

/// The name in the title's voxels, its middle at `mid`, pixels of `px` metres.
fn word(scene: &mut Scene, lines: &[&str], mid: [f32; 3], px: f32, hands: &[[f32; 3]; 2]) {
    let step = (font::HEIGHT + 2) as f32;
    let tall = step * lines.len() as f32 - 2.0;
    let mut nth = 0;
    for (l, line) in lines.iter().enumerate() {
        let wide = font::text_width(line) as f32;
        font::for_each_run(line, |x0, y, len| {
            for x in x0..x0 + len {
                // PULSE in the left hand's colour, FIRE in the right hand's.
                let c = hands[usize::from(nth + x / font::ADVANCE >= 5)];
                let tone = (1.0 - 0.06 * y as f32) * (0.88 + 0.06 * (noise(x * 8 + y + 977 * l as u32) * 3.0).floor());
                let at = [mid[0] + (x as f32 + 0.5 - wide * 0.5) * px, mid[1] + (tall * 0.5 - 0.5 - y as f32 - step * l as f32) * px, mid[2]];
                scene.push(MeshId::Cube, at, [px * 0.96, px * 0.96, px * 0.5], QUAT_ID, [c[0] * tone, c[1] * tone, c[2] * tone, 1.0]);
                // A dark edge, so that it reads on any ground.
                scene.push(MeshId::Cube, [at[0], at[1], at[2] - px * 0.45], [px * 1.5, px * 1.5, px * 0.3], QUAT_ID, EDGE);
            }
        });
        nth += line.len() as u32;
    }
}

/// A target just hit: white at the heart, its voxels on their way out.
fn burst(scene: &mut Scene, at: [f32; 3], size: f32, c: [f32; 3], seed: u32) {
    for k in 0..70 {
        let r = |n: u32| noise(seed * 997 + k * 7 + n) * 2.0 - 1.0;
        let d = math::normalize([r(0), r(1), r(2)]);
        let far = size * (0.35 + 1.5 * noise(seed * 31 + k));
        let hot = (1.3 - far / size).clamp(0.0, 1.0);
        let col = c.map(|v| v + (1.0 - v) * hot);
        let s = size * (0.10 + 0.16 * noise(seed + 5 * k));
        scene.push(MeshId::Cube, [0, 1, 2].map(|i| at[i] + d[i] * far), [s; 3], math::quat_axis_angle(d, 3.0 * r(3)), [col[0], col[1], col[2], 1.0]);
    }
}

/// The beat where the last drop starts, and the song's light show.
fn last_drop(id: &str) -> (f64, f64, PulseTrack) {
    let spec = find(id).expect("song");
    let song = Song::generate(spec);
    let n = spec.sections.iter().rposition(|s| s.0 == Section::Drop).expect("a drop");
    let beat = spec.sections[..n].iter().map(|s| f64::from(s.1) * 4.0).sum();
    (beat, song.chart(Difficulty::Hard).tempo.tick_to_seconds((beat * f64::from(pulsefire_core::tempo::PPQ)) as u64), PulseTrack::from_song(&song))
}

/// Land, guns, beast, two targets bursting under fire, and the name.
fn cover(cam: &mut Camera, out: &Path, id: &str, c: &Cover, size: [u32; 2], name: &str) {
    let lens = Lens::new(size, c.tan, 0.0);
    let view = View { blaster: 0, ..pulsefire::app::view_of(&Profile::default(), id) };
    let (beat, secs, pulses) = last_drop(id);
    let beat = beat + 0.06;
    let mut scene = Scene::default();
    // Clear of two lines, and of one on the wide covers.
    let low = if c.lines.len() > 1 || c.tan < 0.5 { 0.20 } else { 0.0 };
    let hits = [lens.at(-0.50, -0.10 - low, 6.0), lens.at(0.50, 0.04 - low, 6.0)];
    let guns = [0, 1].map(|h| {
        let side = h as f32 * 2.0 - 1.0;
        let pos = lens.at(side * 0.42, -0.86, 0.62);
        HandPose { pos, rot: math::quat_look([0, 1, 2].map(|i| hits[h][i] - pos[i])), valid: true }
    });
    game::menu_scene(&mut scene, HEAD, secs, Some((beat, Some(&pulses))), &guns, &view, false, [Some(secs - 0.02); 2]);
    let species = enemies::heavy(view.theme);
    let enemy = |scene: &mut Scene, s: Species, pos: [f32; 3], size: f32, body: [f32; 3], glow: f32, id: u32| {
        let face = math::quat_look([0, 1, 2].map(|i| pos[i] - HEAD[i]));
        enemies::draw(scene, s, &Stance { pos, face, size, body, trim: enemies::trim(view.theme, s, body, &view.hands), glow, beat: Some(beat), id });
    };
    let grand = enemies::trim(view.theme, species, [0.85, 0.75, 1.0], &view.hands);
    enemy(&mut scene, species, lens.at(0.0, c.beast_y, c.beast_m), c.beast_m * c.tan * 0.27, grand, 0.8, 0);
    for h in 0..2 {
        burst(&mut scene, hits[h], 0.42, view.hands[h], h as u32 + 3);
        game::tracer_scene(&mut scene, HEAD, guns[h].pos, hits[h], 0.1, view.hands[h], game::Shine { reward: 0.6, heat: 0.0 });
    }
    let widest = c.lines.iter().map(|l| font::text_width(l)).max().expect("a line") as f32;
    let dist = 5.0;
    word(&mut scene, c.lines, lens.at(0.0, c.title_y, dist), 2.0 * lens.tan[0] * dist * c.wide / widest, &view.hands);
    shoot(cam, &scene, size, &lens, &out.join(format!("{name}.png")), false);
}

/// Frames of one song played on Hard: in its first drop and before its boss,
/// just after a shot, so that the tracer is in the air.
fn play_through(id: &str, want: [bool; 2]) -> [Option<Scene>; 2] {
    let mut d = start_song(every_song_open(), id, Difficulty::Hard);
    let spec = find(id).expect("song");
    let tempo = Song::generate(spec).chart(Difficulty::Hard).tempo;
    let start = |n: usize| spec.sections[..n].iter().map(|s| f64::from(s.1) * 4.0).sum::<f64>();
    let drop = start(spec.sections.iter().position(|s| s.0 == Section::Drop).expect("a drop"));
    // It holds the last eight bars of the last drop. Two bars in, it is up.
    let n = spec.sections.iter().rposition(|s| s.0 == Section::Drop).expect("a drop");
    let gone = start(n + 1);
    let boss = gone - 4.0 * f64::from(spec.sections[n].1.min(8)) + 8.0;
    let (mut streak, mut since, mut best) = (0, usize::MAX, [(0, None::<Scene>), (0, None)]);
    for _ in 0..90 * 400 {
        d.bot_step();
        if d.screen() != Screen::Playing {
            break;
        }
        let Some((play, _, frame)) = d.app.running() else { continue };
        let beat = tempo.beat_at_seconds(frame as f64 / f64::from(RATE));
        since = if play.score.streak > streak { 0 } else { since.saturating_add(1) };
        streak = play.score.streak;
        let k = if (drop + 8.0..drop + 32.0).contains(&beat) { 0 } else if (boss..gone - 2.0).contains(&beat) { 1 } else { continue };
        // The fullest of those moments: most targets and pieces in the air.
        if want[k] && since == 2 && d.scene.len() > best[k].0 {
            let mut s = Scene::default();
            (s.lists, s.ground) = (d.scene.lists.clone(), d.scene.ground.clone());
            best[k] = (s.len(), Some(s));
        }
    }
    best.map(|b| b.1)
}

/// The page's pictures; STORE_ALL=1 adds every song's, to choose from.
pub fn pictures(cam: &mut Camera, out: &Path) {
    for c in &COVERS {
        cover(cam, out, COVER, c, c.size, c.name);
    }
    // The name alone on nothing, 10% free at the sides and 20% above and below.
    let size = [3840, 760];
    let lens = Lens::new(size, 0.12, 0.0);
    let mut scene = Scene::default();
    let px = 2.0 * lens.tan[0] * 4.0 * 0.8 / font::text_width(ONE[0]) as f32;
    word(&mut scene, ONE, lens.at(0.0, 0.0, 4.0), px, &View::default().hands);
    shoot(cam, &scene, size, &lens, &out.join("logo.png"), true);

    let all = std::env::var_os("STORE_ALL").is_some();
    let songs = pulsefire_game::catalogue::songs();
    // The tutorial has no difficulties to choose from.
    let plays: Vec<_> = CATALOGUE
        .iter()
        .filter(|s| songs.iter().any(|i| i.id == s.id && !i.tutorial))
        .map(|s| (s.id, [false, true].map(|boss| all || SHOTS.contains(&(s.id, boss)))))
        .filter(|(_, want)| want.contains(&true))
        .collect();
    const SIZE: [u32; 2] = [2560, 1440];
    let lens = Lens::new(SIZE, 0.72, -5.0);
    // Playing takes the time: a few songs at once, drawn one by one.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    for some in plays.chunks(threads) {
        let scenes: Vec<_> = std::thread::scope(|s| {
            let runs: Vec<_> = some.iter().map(|&(id, want)| s.spawn(move || play_through(id, want))).collect();
            runs.into_iter().map(|r| r.join().expect("a run")).collect()
        });
        for (&(id, want), scenes) in some.iter().zip(&scenes) {
            for (k, name) in ["drop", "boss"].iter().enumerate().filter(|(k, _)| want[*k]) {
                let scene = scenes[k].as_ref().unwrap_or_else(|| panic!("{id}: no {name} frame"));
                shoot(cam, scene, SIZE, &lens, &out.join(format!("shot-{id}-{name}.png")), false);
            }
            if all {
                cover(cam, out, id, &COVERS[1], [1280, 720], &format!("try-{id}"));
            }
        }
    }
}
