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

    /// The land in mesh order shaded each pixel it covers 1.3 to 1.6 times;
    /// nearest first, 1.1 to 1.23.
    const LAND_SHADED: f32 = 1.3;

    fn name(theme: usize) -> &'static str {
        pulsefire_game::catalogue::songs()
            .iter()
            .find(|s| usize::from(pulsefire_game::catalogue::theme(s.id)) == theme)
            .map_or("?", |s| s.id)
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
