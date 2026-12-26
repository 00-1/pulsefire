//! What the GPU pays for each biome, counted on the CPU so CI can hold it:
//! draw calls, triangles submitted, and fill (fragments shaded per eye
//! pixel). The arena is drawn as the menus and songs draw it
//! ([`ambient_scene`]), in plain land and in a drop's, at points spread over
//! the whole 96 m loop, and run through the renderer's own draw list
//! (`ride_cull`) and a small rasteriser with the renderer's pass order:
//! solid meshes, flat cards, the land, the sky where nothing covers it, then
//! the additive glow (depth tested, not written).
//!
//! Fill counts a fragment where the depth test passes in submission order,
//! as early-Z would. It is an estimate: the headset's binning and LRZ can do
//! better, and the sky and glow shaders cost more per fragment than the land.
//! Compare biomes with it, and before and after a change; for milliseconds
//! use the headset's `perf` lines.
//!
//! [`songs`] measures the same in play: each biome's song on Expert with
//! obstacles, every target shot on its beat, so creatures, bursts, tracers,
//! show beams and gunships all draw. Its worst frame is the drop's peak.

use crate::{
    game::{ambient_scene, HandPose, Instance, Scene},
    math::{self, Mat4},
    mesh::{is_glow, MeshId, MeshSet, Vertex},
    ride_cull::{self, Stereo},
    terrain::{PIECES, THEMES},
};

/// Pixels per eye, each way. Fill is a share of these, so the size only
/// sets the estimate's grain.
const SIDE: usize = 96;
/// About the Quest 3's left eye (tangent angles, radians); the right one is
/// its mirror.
const FOV: [f32; 4] = [-0.96, 0.77, 0.78, -0.89];
const HEAD: [f32; 3] = [0.0, 1.6, 0.0];
const IPD: f32 = 0.064;
/// Views per biome and kind of land: one every 1.5 m of the 96 m loop
/// would be wasteful; these land on every piece at many offsets.
const VIEWS: usize = 24;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    /// Vulkan draws.
    pub draws: usize,
    /// Triangles submitted, both eyes share them (multiview).
    pub triangles: usize,
    /// Fragments shaded per eye pixel, by part.
    pub land: f32,
    pub solid: f32,
    pub sky: f32,
    pub glow: f32,
    /// Share of pixels the land is the first to cover: `land` over this is
    /// how often each of its pixels is shaded.
    pub land_cover: f32,
}

impl Cost {
    pub fn fill(&self) -> f32 {
        self.land + self.solid + self.sky + self.glow
    }

    fn max(self, o: Cost) -> Cost {
        Cost {
            draws: self.draws.max(o.draws),
            triangles: self.triangles.max(o.triangles),
            land: self.land.max(o.land),
            solid: self.solid.max(o.solid),
            sky: self.sky.max(o.sky),
            glow: self.glow.max(o.glow),
            land_cover: self.land_cover.max(o.land_cover),
        }
    }
}

fn eyes() -> [Mat4; 2] {
    let [l, r, u, d] = FOV;
    [(-1.0, math::projection(l, r, u, d)), (1.0, math::projection(-r, -l, u, d))].map(|(side, p)| {
        math::mul(&p, &math::view(math::QUAT_ID, [HEAD[0] + side * IPD / 2.0, HEAD[1], HEAD[2]]))
    })
}

/// A depth and a fill count for one eye.
struct Target {
    /// 1/w of the nearest fragment so far (reverse-Z: larger is nearer); 0 is clear.
    depth: Vec<f32>,
}

impl Target {
    fn new() -> Self {
        Target { depth: vec![0.0; SIDE * SIDE] }
    }

    /// Fragments of one triangle in clip space that pass the depth test.
    fn triangle(&mut self, clip: [[f32; 4]; 3], write: bool) -> usize {
        // Clip against w > NEAR (the near plane); x and y by the screen box.
        const W: f32 = math::NEAR;
        let mut poly = [[0.0f32; 4]; 4];
        let mut n = 0;
        for i in 0..3 {
            let (a, b) = (clip[i], clip[(i + 1) % 3]);
            if a[3] >= W {
                poly[n] = a;
                n += 1;
            }
            if (a[3] >= W) != (b[3] >= W) {
                let t = (W - a[3]) / (b[3] - a[3]);
                poly[n] = std::array::from_fn(|k| a[k] + t * (b[k] - a[k]));
                n += 1;
            }
        }
        if n < 3 {
            return 0;
        }
        let s = SIDE as f32;
        let screen = poly.map(|c| [(c[0] / c[3] * 0.5 + 0.5) * s, (c[1] / c[3] * 0.5 + 0.5) * s, 1.0 / c[3]]);
        (1..n - 1).map(|i| self.raster([screen[0], screen[i], screen[i + 1]], write)).sum()
    }

    fn raster(&mut self, p: [[f32; 3]; 3], write: bool) -> usize {
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area.abs() < 1e-9 {
            return 0;
        }
        let lo = |k: usize| p.iter().map(|v| v[k]).fold(f32::INFINITY, f32::min).floor().max(0.0) as usize;
        let hi = |k: usize| (p.iter().map(|v| v[k]).fold(f32::NEG_INFINITY, f32::max).ceil().max(0.0) as usize).min(SIDE);
        let edge = |a: [f32; 3], b: [f32; 3], x: f32, y: f32| ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) / area;
        let mut shaded = 0;
        for y in lo(1)..hi(1) {
            let fy = y as f32 + 0.5;
            for x in lo(0)..hi(0) {
                let fx = x as f32 + 0.5;
                let (w0, w1, w2) = (edge(p[1], p[2], fx, fy), edge(p[2], p[0], fx, fy), edge(p[0], p[1], fx, fy));
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
                let at = &mut self.depth[y * SIDE + x];
                if z >= *at {
                    shaded += 1;
                    if write {
                        *at = z;
                    }
                }
            }
        }
        shaded
    }
}

/// Faces turned away from an eye are culled (both meshes and land wind
/// counter-clockwise from outside, so the normal says the same).
fn facing(pos: [f32; 3], nrm: [f32; 3], eye: [f32; 3]) -> bool {
    (0..3).map(|i| nrm[i] * (eye[i] - pos[i])).sum::<f32>() > 0.0
}

fn eye_at(side: f32) -> [f32; 3] {
    [HEAD[0] + side * IPD / 2.0, HEAD[1], HEAD[2]]
}

/// Draws one frame's scene in both eyes; returns its cost.
fn measure(scene: &Scene, meshes: &MeshSet, boxes: &[ride_cull::Bounds], blocks: &[ride_cull::Partition]) -> Cost {
    let views = eyes();
    let mut targets = [Target::new(), Target::new()];
    let mut cost = Cost::default();
    let pixels = (2 * SIDE * SIDE) as f32;
    let draw = |targets: &mut [Target; 2], corners: &[Vertex], place: &dyn Fn([f32; 3]) -> [f32; 3], turn: &dyn Fn([f32; 3]) -> [f32; 3], cull: bool, write: bool| -> usize {
        let mut n = 0;
        for tri in corners.chunks_exact(3) {
            let world = [0, 1, 2].map(|j| place(tri[j].pos));
            for (e, (target, view)) in targets.iter_mut().zip(&views).enumerate() {
                if cull && !facing(world[0], turn(tri[0].nrm), eye_at(if e == 0 { -1.0 } else { 1.0 })) {
                    continue;
                }
                n += target.triangle(world.map(|p| math::transform(view, p)), write);
            }
        }
        n
    };
    let sky = MeshId::Sky as usize;
    let card = MeshId::Tile as usize;
    // Solid meshes, then the cards: the renderer's order.
    let solids = (0..scene.lists.len()).filter(|&m| m != sky && m != card && !is_glow(m)).chain([card]);
    for m in solids {
        let (first, count) = meshes.ranges[m];
        let corners = &meshes.vertices[first as usize..(first + count) as usize];
        for inst in &scene.lists[m] {
            let place = |p: [f32; 3]| at(inst, p);
            let turn = |n: [f32; 3]| math::quat_rotate(inst.rot, n);
            cost.solid += draw(&mut targets, corners, &place, &turn, m != card, true) as f32;
        }
    }
    // The land, through the renderer's culled draw list.
    let stereo = Stereo::new(&views);
    let mut ride = Vec::new();
    let mut extra = ride_cull::EXTRA;
    for (at, g) in scene.ground.iter().enumerate() {
        let i = usize::from(g.piece);
        if stereo.visible(boxes, g) {
            stereo.append(&mut ride, &mut extra, at as u32, g, meshes.ground[i], blocks.get(i));
        }
    }
    let covered = |targets: &[Target; 2]| targets.iter().map(|t| t.depth.iter().filter(|&&z| z > 0.0).count()).sum::<usize>();
    let before = covered(&targets);
    for d in &ride {
        for k in 0..d.instances {
            let g = &scene.ground[(d.at + k) as usize];
            let (sin, cos) = g.inst.color[3].sin_cos();
            let roll = move |p: [f32; 3]| [cos * p[0] - sin * p[1], sin * p[0] + cos * p[1], p[2]];
            let place = |p: [f32; 3]| {
                let r = roll(p);
                [r[0] + g.inst.pos[0], r[1] + g.inst.pos[1], r[2] + g.inst.pos[2]]
            };
            let corners = &meshes.vertices[d.first as usize..(d.first + d.count) as usize];
            cost.land += draw(&mut targets, corners, &place, &roll, true, true) as f32;
        }
    }
    cost.land_cover = (covered(&targets) - before) as f32;
    // The sky fills whatever is left.
    if !scene.lists[sky].is_empty() {
        cost.sky = targets.iter().map(|t| t.depth.iter().filter(|&&z| z == 0.0).count()).sum::<usize>() as f32;
    }
    for m in (0..scene.lists.len()).filter(|&m| is_glow(m)) {
        let (first, count) = meshes.ranges[m];
        let corners = &meshes.vertices[first as usize..(first + count) as usize];
        for inst in &scene.lists[m] {
            let place = |p: [f32; 3]| at(inst, p);
            cost.glow += draw(&mut targets, corners, &place, &|n| n, false, false) as f32;
        }
    }
    let lists = scene.lists.iter().enumerate().filter(|(_, l)| !l.is_empty());
    cost.draws = ride.len() + lists.clone().count();
    cost.triangles = ride.iter().map(|d| (d.count * d.instances) as usize / 3).sum::<usize>()
        + lists.map(|(m, l)| l.len() * meshes.ranges[m].1 as usize / 3).sum::<usize>();
    for part in [&mut cost.land_cover, &mut cost.land, &mut cost.solid, &mut cost.sky, &mut cost.glow] {
        *part /= pixels;
    }
    cost
}

fn at(inst: &Instance, p: [f32; 3]) -> [f32; 3] {
    let r = math::quat_rotate(inst.rot, std::array::from_fn(|i| p[i] * inst.scale[i]));
    std::array::from_fn(|i| r[i] + inst.pos[i])
}

/// The worst view of each biome, plain land and in a drop.
pub fn biomes() -> Vec<[Cost; 2]> {
    let meshes = MeshSet::build();
    let boxes = ride_cull::bounds(&meshes);
    let blocks = ride_cull::blocks(&meshes);
    let hands = [HandPose::default(); 2];
    let menu_ride = f64::from(pulsefire_core::knobs::get(pulsefire_core::knobs::Knob::MenuRide));
    let loop_beats = (PIECES as f64 * f64::from(crate::terrain::PIECE_M)) / crate::terrain::RIDE_M_PER_BEAT;
    let mut scene = Scene::default();
    (0..THEMES as u8)
        .map(|theme| {
            let view = crate::game::View { theme, ..crate::game::View::default() };
            let mut worst = [Cost::default(); 2];
            for (drop, worst) in worst.iter_mut().enumerate() {
                for k in 0..VIEWS {
                    let ride = (k as f64 + 0.37) * loop_beats / VIEWS as f64;
                    scene.clear();
                    ambient_scene(&mut scene, ride / menu_ride, Some((ride, None)), &hands, &view, false);
                    if drop == 1 {
                        for g in &mut scene.ground {
                            if usize::from(g.piece) < THEMES * PIECES {
                                g.piece += (THEMES * PIECES) as u16;
                            }
                        }
                    }
                    *worst = worst.max(measure(&scene, &meshes, &boxes, &blocks));
                }
            }
            worst
        })
        .collect()
}

/// Seconds between measured frames of a played song. The play itself steps
/// at [`PLAY_HZ`], so bursts and flashes live and fade as in a real run.
const SAMPLE_SECS: f64 = 0.25;
const PLAY_HZ: i64 = 30;
const RATE: u32 = 48_000;

/// The song each biome is the arena of: the first in the catalogue.
pub fn song_of(theme: usize) -> Option<&'static str> {
    pulsefire_game::catalogue::songs().into_iter().find(|s| usize::from(pulsefire_game::catalogue::theme(s.id)) == theme).map(|s| s.id)
}

/// One biome's song in play.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    /// The frame with the most fill (a wall passing the head fills much of
    /// the view with solid, but hides the land and sky behind it), with the
    /// most draws and triangles of any frame.
    pub worst: Cost,
    /// The most additive glow in any frame: the drop's show beams and flashes.
    pub glow: f32,
    /// Targets hit, of those shot at: a test can tell the bot still plays.
    pub hit: usize,
    pub shot: usize,
}

/// Each biome's song played through on Expert with obstacles, every target
/// but the mines shot dead on its beat. Share the work as at launch.
pub fn songs() -> Vec<Played> {
    let meshes = MeshSet::build();
    let boxes = ride_cull::bounds(&meshes);
    let blocks = ride_cull::blocks(&meshes);
    let (meshes, boxes, blocks) = (&meshes, &boxes[..], &blocks[..]);
    crate::spread::map(THEMES, |theme| play_song(theme, meshes, boxes, blocks))
}

fn play_song(theme: usize, meshes: &MeshSet, boxes: &[ride_cull::Bounds], blocks: &[ride_cull::Partition]) -> Played {
    use pulsefire_core::{
        chart::{Difficulty, Hand, NoteKind},
        judge::{Arena, Judgement, TargetState},
        obstacle::Level,
    };
    // Blasters held low in front, pointing ahead: their sights draw.
    let hands = [-0.2, 0.2].map(|x| HandPose { pos: [x, 1.2, -0.3], rot: math::QUAT_ID, valid: true });
    let mut scene = Scene::default();
    let mut cues = Vec::new();
    let id = song_of(theme).expect("every biome has a song");
    let song = crate::songbank::Prepared::build(pulsefire_audio::song::find(id).expect("in the setlist"), RATE);
    let mut play = crate::game::Play::with_arena(song.chart(Difficulty::Expert), RATE, Arena { obstacles: Level::Full, ..Arena::default() });
    play.set_no_fail(true);
    play.view.theme = theme as u8;
    let step = i64::from(RATE) / PLAY_HZ;
    let every = (SAMPLE_SECS * f64::from(RATE)) as i64 / step;
    let (mut worst, mut glow, mut next, mut shot) = (Cost::default(), 0.0f32, 0, 0);
    for (k, frame) in (0..song.end_frame).step_by(step as usize).enumerate() {
        let t = frame as f64 / f64::from(RATE);
        while let Some(&tg) = play.judge.targets().get(next).filter(|tg| tg.frame <= frame) {
            next += 1;
            if tg.kind == NoteKind::Mine {
                continue;
            }
            let at = play.judge.position(&tg, tg.frame);
            let aim = [at.x - HEAD[0], at.y - HEAD[1], at.z - HEAD[2]];
            let hand = if tg.kind == NoteKind::Right { Hand::Right } else { Hand::Left };
            shot += 1;
            play.shoot(tg.frame, hand, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
        }
        play.update(frame, t, &mut cues);
        cues.clear();
        if k as i64 % every == 0 {
            scene.clear();
            play.build_scene_with(frame, t, song.tempo.beat_at_seconds(t), Some(&song.pulses), true, &hands, &mut scene);
            let c = measure(&scene, meshes, boxes, blocks);
            let (draws, triangles) = (worst.draws.max(c.draws), worst.triangles.max(c.triangles));
            glow = glow.max(c.glow);
            if c.fill() > worst.fill() {
                worst = c;
            }
            (worst.draws, worst.triangles) = (draws, triangles);
        }
    }
    // A shortened play loop can hit every shot it takes and skip the finale.
    let expected = play.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine).count();
    assert_eq!(shot, expected, "{id}: the bot did not attempt the entire chart");
    let hit = (0..play.judge.targets().len())
        .filter(|&i| matches!(play.judge.state(i), TargetState::Done(Judgement::Perfect | Judgement::Great | Judgement::Good)))
        .count();
    Played { worst, glow, hit, shot }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Per biome, by theme: draws, triangles, fill. Measured 20 Dec with the
    /// land drawn nearest first, plus a little room (4 draws, about 8% of the
    /// triangles, 0.08 of fill). A change that needs more must say what it
    /// buys and raise its row here; one that saves should lower it.
    const BUDGET: [(usize, usize, f32); THEMES] = [
        (25, 12_500, 1.33), // First Light
        (27, 12_000, 1.26), // Glasswork
        (26, 12_000, 1.30), // Ember Relay
        (25, 12_500, 1.24), // Static Bloom
        (29, 12_000, 1.30), // Lantern Drift
        (27, 12_500, 1.34), // Copper Circuit
        (29, 13_000, 1.24), // Undertow
        (24, 12_500, 1.35), // Parallax Engine
        (26, 13_500, 1.26), // Moth Parade
        (25, 13_500, 1.32), // Salt Radio
        (28, 14_500, 1.33), // Second Wind
        (28, 12_500, 1.33), // Night Courier
        (27, 14_500, 1.27), // Tin Carousel
    ];

    /// Per biome, by theme, the worst frame of its song in play: draws,
    /// triangles, fill, and the additive glow's share of that fill (show
    /// beams, flashes, tracers: what grows in a drop). Measured 20 Dec, plus
    /// a little room (4 draws, about 8% of the triangles, 0.08 of fill, 0.06
    /// of glow). Same rule as [`BUDGET`].
    const PLAY_BUDGET: [(usize, usize, f32, f32); THEMES] = [
        (33, 20_000, 1.44, 0.30), // First Light
        (32, 20_000, 1.46, 0.35), // Glasswork
        (35, 23_000, 1.44, 0.33), // Ember Relay
        (35, 23_000, 1.47, 0.33), // Static Bloom
        (38, 20_500, 1.44, 0.33), // Lantern Drift
        (35, 21_500, 1.48, 0.34), // Copper Circuit
        (40, 23_000, 1.44, 0.34), // Undertow
        (33, 23_500, 1.49, 0.34), // Parallax Engine
        (35, 23_000, 1.47, 0.35), // Moth Parade
        (34, 21_500, 1.44, 0.32), // Salt Radio
        (36, 25_000, 1.44, 0.34), // Second Wind
        (38, 22_500, 1.44, 0.31), // Night Courier
        (36, 23_500, 1.50, 0.33), // Tin Carousel
    ];

    /// The land in mesh order shaded each pixel it covers 1.3 to 1.6 times;
    /// nearest first, 1.1 to 1.23.
    const LAND_SHADED: f32 = 1.3;

    fn name(theme: usize) -> &'static str {
        song_of(theme).unwrap_or("?")
    }

    #[test]
    fn every_biome_keeps_to_its_gpu_budget() {
        let mut over = Vec::new();
        for (theme, (costs, &(draws, triangles, fill))) in biomes().iter().zip(&BUDGET).enumerate() {
            for (kind, c) in ["plain", "drop"].iter().zip(costs) {
                let line = format!(
                    "{theme:2} {:16} {kind:5} draws {:3} tris {:6} fill {:.2} (land {:.2} solid {:.2} sky {:.2} glow {:.2}), land shaded {:.2}x",
                    name(theme), c.draws, c.triangles, c.fill(), c.land, c.solid, c.sky, c.glow, c.land / c.land_cover
                );
                println!("{line}");
                if c.draws > draws || c.triangles > triangles || c.fill() > fill || c.land > c.land_cover * LAND_SHADED {
                    over.push(line);
                }
            }
        }
        assert!(over.is_empty(), "over budget (BUDGET, LAND_SHADED):\n{}", over.join("\n"));
    }

    #[test]
    fn every_song_keeps_to_its_gpu_budget_in_play() {
        let mut over = Vec::new();
        for (theme, (p, &(draws, triangles, fill, glow))) in songs().iter().zip(&PLAY_BUDGET).enumerate() {
            let c = &p.worst;
            let line = format!(
                "{theme:2} {:16} draws {:3} tris {:6} fill {:.2} (land {:.2} solid {:.2} sky {:.2} glow {:.2}), glow peak {:.2}, hit {} of {}",
                name(theme), c.draws, c.triangles, c.fill(), c.land, c.solid, c.sky, c.glow, p.glow, p.hit, p.shot
            );
            println!("{line}");
            assert!(p.shot > 0 && p.hit == p.shot, "the bot misses, so the song's peaks go unmeasured: {line}");
            if c.draws > draws || c.triangles > triangles || c.fill() > fill || p.glow > glow {
                over.push(line);
            }
        }
        assert!(over.is_empty(), "over budget in play (PLAY_BUDGET):\n{}", over.join("\n"));
    }

    #[test]
    fn the_rasteriser_fills_a_quad_once_and_hides_what_is_behind() {
        let views = eyes();
        let mut t = Target::new();
        let quad = |z: f32| [[-50.0, -50.0, z], [50.0, -50.0, z], [50.0, 50.0, z], [-50.0, 50.0, z]];
        let draw = |t: &mut Target, q: [[f32; 3]; 4], write: bool| {
            let c = q.map(|p| math::transform(&views[0], p));
            t.triangle([c[0], c[1], c[2]], write) + t.triangle([c[0], c[2], c[3]], write)
        };
        // A wall filling the view: every pixel once, none twice on the diagonal.
        assert_eq!(draw(&mut t, quad(-10.0), true), SIDE * SIDE);
        // Behind it nothing passes; in front everything does, and a glow
        // (no depth write) leaves the depth as it was.
        assert_eq!(draw(&mut t, quad(-20.0), true), 0);
        assert_eq!(draw(&mut t, quad(-5.0), false), SIDE * SIDE);
        assert_eq!(draw(&mut t, quad(-8.0), true), SIDE * SIDE);
        // A face crossing the eye is clipped at the near plane, not lost.
        let floor = [[-50.0, 0.0, 50.0], [-50.0, 0.0, -50.0], [50.0, 0.0, -50.0], [50.0, 0.0, 50.0]];
        let mut t = Target::new();
        let below = draw(&mut t, floor, true);
        assert!(below > SIDE * SIDE * 4 / 10 && below < SIDE * SIDE * 6 / 10, "{below}");
    }
}
