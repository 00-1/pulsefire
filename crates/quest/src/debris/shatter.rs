//! A hit splits the shell to either side of the aim ray. The original cell
//! determines when a chunk dims and vanishes, identically for both eyes.

use super::{cube, STEPS};
use crate::enemies::{Cell, Tone};
use crate::game::{hash01, Scene};
use crate::math;

const GRAVITY: f32 = 9.8;
/// Air drag (1/s): a burst opens fast, then hangs and falls.
const DRAG: f32 = 4.0;
/// Longest life of a voxel from a shot.
pub const MAX_SECS: f32 = 0.5;
/// Size of a voxel held by the hit-stop.
const HOLD_SWELL: f32 = 1.15;

/// One voxel thrown by a hit.
#[derive(Clone, Copy, Debug)]
pub struct Voxel {
    pos: [f32; 3],
    vel: [f32; 3],
    t0: f64,
    /// Hangs still and a little larger this long first (hit-stop).
    hold: f32,
    secs: f32,
    size: f32,
    threshold: f32,
    /// Share of its brightness lost per second.
    dims: f32,
    colour: [f32; 3],
}

impl Voxel {
    pub fn live(&self, t: f64) -> bool {
        t - self.t0 < f64::from(self.secs)
    }

    /// Centre `age` seconds after the hit.
    #[cfg(test)]
    fn at(&self, age: f32) -> [f32; 3] {
        self.along(Flight::after((age - self.hold).max(0.0)))
    }

    /// Centre after `f`, its own drag curve or one of its burst's.
    fn along(&self, f: Flight) -> [f32; 3] {
        [self.pos[0] + self.vel[0] * f.glide, self.pos[1] + self.vel[1] * f.glide - f.sink, self.pos[2] + self.vel[2] * f.glide]
    }

    /// A voxel of another breakage in `debris` that lives `secs` and loses
    /// `dims` of its brightness per second, stepping down at `threshold`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn thrown(pos: [f32; 3], vel: [f32; 3], t0: f64, secs: f32, threshold: f32, dims: f32, size: f32, colour: [f32; 3]) -> Voxel {
        Voxel { pos, vel, t0, hold: 0.0, secs, size, threshold, dims, colour }
    }

    /// The same voxel hanging still, a little larger, for `hold` seconds of its life first.
    pub(super) fn waiting(self, hold: f32) -> Voxel {
        Voxel { hold, ..self }
    }

    /// This voxel alone at `t`, with a drag curve of its own.
    #[cfg(test)]
    pub fn draw(&self, t: f64, scene: &mut Scene) {
        draw_all(std::slice::from_ref(self), t, scene);
    }

    /// Draw it at `age`, if still alive. `flight` is the last drag curve
    /// worked out, under the throw's time and hit-stop: a burst shares both.
    fn draw_at(&self, age: f32, flight: &mut Option<((f64, f32), Flight)>, scene: &mut Scene) {
        let k = age / self.secs;
        if k >= 1.0 {
            return;
        }
        let key = (self.t0, self.hold);
        let f = match *flight {
            Some((last, f)) if last == key => f,
            _ => {
                let f = Flight::after((age - self.hold).max(0.0));
                *flight = Some((key, f));
                f
            }
        };
        // Hold the first 40 ms, then dither between adjacent tones. The
        // last tone dissolves one shrinking cube at a time (see secs).
        let tones = STEPS * (1.0 - self.dims * (age - 0.04));
        let level = (tones + self.threshold).floor().clamp(1.0, STEPS) / STEPS;
        let swell = if age < self.hold { HOLD_SWELL } else { 1.0 };
        cube(scene, self.along(f), self.size * swell * (1.0 - k * k), self.colour, level);
    }
}

/// How far a voxel has come along its drag curve, for its velocity, and how
/// far it has fallen. The same for every voxel thrown at one instant.
#[derive(Clone, Copy, Debug)]
struct Flight {
    glide: f32,
    sink: f32,
}

#[cfg(test)]
thread_local! {
    static FLIGHTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Flight {
    /// `age` seconds after it started flying (after the hit-stop).
    fn after(age: f32) -> Flight {
        #[cfg(test)]
        FLIGHTS.set(FLIGHTS.get() + 1);
        // Closed-form linear drag on all axes, including the fall.
        let glide = (1.0 - (-DRAG * age).exp()) / DRAG;
        Flight { glide, sink: (GRAVITY / DRAG) * (age - glide) }
    }
}

/// Draw every voxel at `t`. A burst's voxels lie together and start flying
/// at one instant, so a run of them shares one drag curve: one exponential a
/// burst a frame instead of one a voxel.
pub fn draw_all(voxels: &[Voxel], t: f64, scene: &mut Scene) {
    let mut flight = None;
    for v in voxels {
        v.draw_at((t - v.t0).max(0.0) as f32, &mut flight, scene);
    }
}

/// The enemy that broke: its voxels and its second colour.
#[derive(Clone, Copy, Debug)]
pub struct Made {
    pub cells: &'static [Cell],
    pub trim: [f32; 3],
}

impl Made {
    /// Colour of cell `k` (they come shuffled, each tone evenly spread) of an enemy in `body`.
    fn colour(&self, k: u32, body: [f32; 3]) -> [f32; 3] {
        match self.cells[k as usize % self.cells.len()].tone {
            Tone::Body => body,
            Tone::Trim => self.trim,
            Tone::Shade => body.map(|x| x * 0.5),
            Tone::Dark => [0.12, 0.12, 0.16],
            Tone::Hot => [1.0; 3],
        }
    }
}

/// What broke, and how hard.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub pos: [f32; 3],
    /// Unit direction of the shot: the debris leaves with it, away from the player.
    pub along: [f32; 3],
    /// Radius of the body that broke.
    pub radius: f32,
    /// Two voxels in three take the body's colour, the rest the hot one.
    pub body: [f32; 3],
    pub hot: [f32; 3],
    /// The body's voxels take the colours of this enemy's own. None: all `body`.
    pub made_of: Option<Made>,
    /// 0..=1, a little over for the last shot through armour.
    pub force: f32,
    /// Seconds the pieces hang before they fly, out of the same life.
    pub hold: f32,
    /// Where the shot struck, from the middle: right and up as the player
    /// sees it, 1 at the edge. The pieces fly harder to the far side.
    pub struck: [f32; 2],
    pub count: u32,
    pub seed: u32,
}

/// Share of its speed a piece gains on the far side of a shot through the
/// edge, and loses on the near one: there it still has to clear the aim line.
const FAR_SIDE: f32 = 0.6;
const NEAR_SIDE: f32 = 0.12;
/// Metres per second a shot through the top or bottom edge adds the other way.
const FAR_LIFT: f32 = 1.2;

// Perimeter of a 3x3 slice across the shot. Opposite pairs keep the
// smallest pip (four pieces) balanced. The third column is a dither rank.
// At half coverage alternate cells survive, reversed on adjacent slices.
//   0  7  2
//   5  .  4
//   3  6  1
const RIM: [(f32, f32, u32); 8] = [
    (-1.0, 1.0, 0), (1.0, -1.0, 1),
    (-1.0, 0.0, 5), (1.0, 0.0, 4),
    (-1.0, -1.0, 3), (1.0, 1.0, 2),
    (0.0, -1.0, 6), (0.0, 1.0, 7),
];

/// Break a body into `count` voxels of its own grid, at most `cap` in `out`.
pub fn shatter(out: &mut Vec<Voxel>, cap: usize, b: &Burst, t: f64) {
    let pitch = b.radius * 0.5;
    let mirror = if b.seed & 1 == 0 { 1.0 } else { -1.0 };
    let right = math::normalize(math::cross(b.along, [0.0, 1.0, 0.0]));
    let up = math::cross(right, b.along);
    for k in 0..b.count {
        if out.len() >= cap {
            break;
        }
        let layer = k / 8 % 3;
        let z = [0.0, -1.0, 1.0][layer as usize];
        let (x, y, rank) = RIM[(k % 8) as usize];
        let order = if layer == 0 { rank } else { 7 - rank };
        let threshold = ((order * 3 + layer) as f32 + 0.5) / 24.0;
        let r = |salt: u32| hash01(b.seed.wrapping_mul(97).wrapping_add(k * 7919) ^ salt);

        // Even the top and bottom cells peel off sideways. Small, hot
        // chips lead the two fans. Keep the upward kick below the grade.
        let hot = k % 3 == 0;
        let side = mirror * if x != 0.0 { x } else { y };
        let (kick, size) = if hot { (4.0, 0.50) } else { (2.0, 0.75) };
        let far = -b.struck[0] * side;
        let across = side * (2.5 + b.force * (kick + 2.0 * r(0x11))) * (1.0 + far * if far > 0.0 { FAR_SIDE } else { NEAR_SIDE });
        let lift = (y * 1.8 + 3.0 * (r(0x55) - 0.5) - FAR_LIFT * b.struck[1]).min(1.85);
        let away = 2.5 + 2.0 * r(0xAA);
        out.push(Voxel {
            pos: [0, 1, 2].map(|i| b.pos[i] + pitch * (mirror * x * right[i] + y * up[i] + z * b.along[i])),
            vel: [0, 1, 2].map(|i| across * right[i] + lift * up[i] + away * b.along[i]),
            t0: t,
            hold: b.hold,
            secs: 0.3 + (MAX_SECS - 0.3) * threshold,
            threshold,
            dims: 3.0,
            size: pitch * (size + 0.2 * r(0x99)),
            colour: if hot { b.hot } else { b.made_of.map_or(b.body, |m| m.colour(b.seed.wrapping_add(k - k / 3 - 1), b.body)) },
        });
    }
}

/// The boss, or a piece of it, coming apart far behind the targets: its own
/// cells fly outwards from where they were. It faces the player square on.
#[derive(Clone, Copy, Debug)]
pub struct Giant {
    pub pos: [f32; 3],
    pub radius: f32,
    pub body: [f32; 3],
    pub hot: [f32; 3],
    pub made: Made,
    /// Metres per second, roughly.
    pub speed: f32,
    /// Longest life of its voxels.
    pub secs: f32,
    /// Seconds its pieces hang before they fly.
    pub hold: f32,
    pub count: u32,
    pub seed: u32,
}

/// A 4x4 ordered dither, by rows.
const BAYER: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

pub fn fall_apart(out: &mut Vec<Voxel>, cap: usize, g: &Giant, t: f64) {
    for k in 0..g.count.min(cap.saturating_sub(out.len()) as u32) {
        let at = g.made.cells[g.seed.wrapping_add(k) as usize % g.made.cells.len()].at;
        let r = |salt: u32| hash01(g.seed.wrapping_mul(97).wrapping_add(k * 7919) ^ salt);
        let dir = math::normalize([at[0] + 0.4 * (r(0x11) - 0.5), at[1] + 0.4 * (r(0x55) - 0.2), at[2] + 0.4 * (r(0xAA) - 0.5)]);
        let speed = g.speed * (0.5 + r(0x1234));
        let threshold = (f32::from(BAYER[(k % 16) as usize]) + 0.5) / 16.0;
        out.push(Voxel {
            pos: [0, 1, 2].map(|i| g.pos[i] + at[i] * g.radius),
            vel: dir.map(|d| d * speed),
            t0: t,
            hold: g.hold,
            secs: g.secs * (0.5 + 0.5 * threshold),
            threshold,
            dims: 1.5 / g.secs,
            size: 0.36 * g.radius.sqrt() * (0.7 + 0.5 * r(0x99)),
            colour: if k % 3 == 0 { g.hot } else { g.made.colour(g.seed.wrapping_add(k), g.body) },
        });
    }
}

/// Embers thrown up where a giant fell, sinking back as they go out.
pub fn embers(out: &mut Vec<Voxel>, cap: usize, g: &Giant, t: f64) {
    const COUNT: u32 = 32;
    for k in 0..COUNT.min(cap.saturating_sub(out.len()) as u32) {
        let r = |salt: u32| hash01(g.seed.wrapping_mul(131).wrapping_add(k * 6151) ^ salt);
        let threshold = (f32::from(BAYER[(k % 16) as usize]) + 0.5) / 16.0;
        out.push(Voxel {
            pos: [g.pos[0] + (r(0x11) - 0.5) * 1.2 * g.radius, g.pos[1], g.pos[2]],
            vel: [(r(0x55) - 0.5) * 24.0, 18.0 + 22.0 * r(0xAA), -4.0 * r(0x77)],
            t0: t,
            hold: 0.0,
            secs: g.secs * (0.5 + 0.5 * threshold),
            threshold,
            dims: 1.5 / g.secs,
            size: 0.16 * g.radius.sqrt() * (0.7 + 0.5 * r(0x99)),
            colour: if k % 2 == 0 { g.hot } else { g.body },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Instance;
    use crate::mesh::MeshId;
    use pulsefire_core::chart::{cell_angles, Difficulty};
    use pulsefire_core::geom::{spherical, v3};

    fn hit(count: u32) -> Burst {
        Burst { pos: [0.0, 1.6, -7.0], along: [0.0, 0.0, -1.0], radius: 0.25, body: [0.1, 0.8, 1.0], hot: [1.0; 3], made_of: None, force: 1.0, hold: 0.0, struck: [0.0; 2], count, seed: 5 }
    }

    fn burst(count: u32) -> Vec<Voxel> {
        let mut v = Vec::new();
        shatter(&mut v, 512, &hit(count), 2.0);
        v
    }

    fn cubes(s: &Scene) -> &[Instance] {
        &s.lists[MeshId::Cube as usize]
    }

    /// A busy moment: six hits a tenth of a second apart, two of them held
    /// by the hit-stop, and an unravelled beam whose joints each wait their
    /// own time: about 225 voxels.
    fn busy() -> Vec<Voxel> {
        let mut v = Vec::new();
        for k in 0..6u32 {
            let b = Burst { hold: if k % 3 == 0 { 0.06 } else { 0.0 }, seed: k * 13 + 1, ..hit(36) };
            shatter(&mut v, 512, &b, 2.0 + 0.1 * f64::from(k));
        }
        let beam = crate::debris::Beam { joints: std::array::from_fn(|k| [0.3 * k as f32, 1.4, -6.0]), along: [0.0, 0.0, -1.0], radius: 0.2, colour: [0.4, 0.9, 0.3], seed: 7 };
        crate::debris::unravel(&mut v, 512, &beam, 2.45);
        v
    }

    #[test]
    fn a_burst_shares_one_drag_curve_and_draws_as_each_voxel_did_alone() {
        let v = busy();
        // Runs of voxels that start flying at one instant.
        let runs = 1 + v.windows(2).filter(|w| (w[0].t0, w[0].hold) != (w[1].t0, w[1].hold)).count();
        for t in [2.0, 2.03, 2.07, 2.31, 2.5, 2.62, 2.9, 3.4] {
            let mut alone = Scene::default();
            for x in &v {
                x.draw(t, &mut alone);
            }
            let mut shared = Scene::default();
            FLIGHTS.set(0);
            draw_all(&v, t, &mut shared);
            assert!(FLIGHTS.get() <= runs, "t {t}: {} drag curves for {runs} runs", FLIGHTS.get());
            let (a, b) = (cubes(&alone), cubes(&shared));
            assert_eq!(a.len(), b.len(), "t {t}");
            for (x, y) in a.iter().zip(b) {
                assert_eq!((x.pos, x.scale, x.color), (y.pos, y.scale, y.color), "t {t}");
            }
        }
    }

    #[test]
    fn drag_curve_budget() {
        // One exponential per burst a frame, not one per voxel: the
        // beam's end bits share one and its joints, each waiting its own time, one each.
        let v = busy();
        let mut s = Scene::default();
        FLIGHTS.set(0);
        draw_all(&v, 2.52, &mut s);
        let drawn = cubes(&s).len();
        assert!(drawn > 150, "{drawn} drawn");
        assert!(FLIGHTS.get() <= 6 + 1 + crate::debris::BEAM_JOINTS, "{} drag curves for {drawn} voxels", FLIGHTS.get());
    }

    #[test]
    fn a_body_breaks_along_its_own_grid() {
        let v = burst(24);
        assert_eq!(v.len(), 24);
        for (i, a) in v.iter().enumerate() {
            assert!(v[..i].iter().all(|b| b.pos != a.pos), "each voxel from a cell of its own");
            assert!((0..3).all(|k| (a.pos[k] - [0.0, 1.6, -7.0][k]).abs() < 0.25), "inside the body");
        }
        let mut full = v[..10].to_vec();
        shatter(&mut full, 12, &hit(24), 0.0);
        assert_eq!(full.len(), 12, "capped");
    }

    #[test]
    fn an_enemy_breaks_into_its_own_colours() {
        use crate::enemies::{cells, ALL};
        for s in ALL {
            let made = Made { cells: cells(s), trim: [1.0, 0.2, 0.6] };
            let share = |t| made.cells.iter().filter(|c| c.tone == t).count() as f32 / made.cells.len() as f32;
            // Whichever cell the burst starts from.
            for seed in 0..made.cells.len() as u32 {
                let mut v = Vec::new();
                shatter(&mut v, 24, &Burst { made_of: Some(made), hot: [0.0, 1.0, 0.0], seed, ..hit(24) }, 0.0);
                let body = v.iter().filter(|x| x.colour == [0.1, 0.8, 1.0]).count() as f32;
                assert!((body - 16.0 * share(Tone::Body)).abs() <= 3.0, "{s:?} seed {seed}: {body}");
            }
            let mut v = Vec::new();
            shatter(&mut v, 24, &Burst { made_of: Some(made), hot: [0.0, 1.0, 0.0], ..hit(24) }, 0.0);
            let of = |c: [f32; 3]| v.iter().filter(|x| x.colour == c).count();
            assert_eq!(of([0.0, 1.0, 0.0]), 8, "a third in the grade's colour");
            let trimmed = made.cells.iter().any(|c| c.tone == Tone::Trim);
            assert_eq!(of(made.trim) > 0, trimmed, "{s:?}");
        }
    }

    #[test]
    fn a_giant_falls_apart_wide_far_off_and_in_time() {
        let made = Made { cells: crate::enemies::cells(crate::enemies::heavy(1)), trim: [1.0; 3] };
        let g = Giant { pos: crate::boss::CENTRE, radius: 4.5, body: [0.5; 3], hot: [1.0; 3], made, speed: 12.0, secs: 1.8, hold: 0.0, count: 96, seed: 3 };
        let mut v = Vec::new();
        fall_apart(&mut v, 80, &g, 1.0);
        assert_eq!(v.len(), 80, "capped");
        let wide = |age: f32| v.iter().map(|x| (x.at(age)[0] - g.pos[0]).abs()).fold(0.0, f32::max);
        assert!(wide(0.5) > wide(0.0) + 1.5, "{} {}", wide(0.0), wide(0.5));
        assert!(v.iter().all(|x| x.at(x.secs)[2] < -18.0), "behind the targets");
        assert!(v.iter().all(|x| x.live(1.8) && !x.live(1.0 + 1.8)));
    }

    #[test]
    fn a_perfect_hangs_for_a_moment_then_flies() {
        let mut v = Vec::new();
        shatter(&mut v, 24, &Burst { hold: 0.03, ..hit(24) }, 2.0);
        let draw = |t: f64| {
            let mut s = Scene::default();
            v.iter().for_each(|x| x.draw(t, &mut s));
            cubes(&s).to_vec()
        };
        let (a, b, c) = (draw(2.0), draw(2.02), draw(2.06));
        for i in 0..24 {
            assert_eq!(a[i].pos, b[i].pos, "held");
            assert_ne!(a[i].pos, c[i].pos, "then gone");
            assert!(b[i].scale[0] > 1.1 * v[i].size);
        }
        assert!(v.iter().all(|x| !x.live(2.0 + f64::from(MAX_SECS))), "no longer a life");
    }

    #[test]
    fn embers_rise_behind_the_targets_and_go_out() {
        let made = Made { cells: crate::enemies::cells(crate::enemies::heavy(1)), trim: [1.0; 3] };
        let g = Giant { pos: crate::boss::CENTRE, radius: 4.5, body: [0.5; 3], hot: [1.0; 3], made, speed: 12.0, secs: 1.8, hold: 0.0, count: 96, seed: 3 };
        let mut v = Vec::new();
        embers(&mut v, 20, &g, 1.0);
        assert_eq!(v.len(), 20, "capped");
        assert!(v.iter().all(|x| x.at(0.4)[1] > g.pos[1] + 1.5));
        assert!(v.iter().all(|x| x.at(x.secs)[2] < -18.0 && !x.live(1.0 + 1.8)));
    }

    #[test]
    fn each_grade_clears_the_aim_line_across_the_chart() {
        let mut voxels = Vec::with_capacity(24);
        for seated in [false, true] {
            for col in 0..7 {
                for row in 1..=4 {
                    let (az, el) = cell_angles(col as f32, row as f32, seated);
                    let dir = spherical(az, el, 1.0, 0.0);
                    let right = dir.cross(v3(0.0, 1.0, 0.0)).norm();
                    let vec = |p: [f32; 3]| v3(p[0], p[1], p[2]);
                    for (count, force) in [
                        (64, 1.3), (42, 1.0), (28, 2.0 / 3.0), (14, 1.0 / 3.0),
                        (24, 1.0), (16, 2.0 / 3.0), (8, 1.0 / 3.0), (12, 1.0), (8, 2.0 / 3.0), (4, 1.0 / 3.0),
                    ] {
                        // The largest body and smallest kick give the least clearance.
                        let radius = Difficulty::Easy.target_radius() * 0.85;
                        let hold = if force == 1.0 { 0.03 } else { 0.0 };
                        // Through either edge too.
                        let struck = [[0.0; 2], [1.0, 0.0], [-1.0, 0.0]][(col + row) as usize % 3];
                        let b = Burst { along: [dir.x, dir.y, dir.z], radius, force, hold, struck, seed: col * 4 + row, ..hit(count) };
                        voxels.clear();
                        shatter(&mut voxels, 64, &b, 0.0);
                        let mut left = 0;
                        let mut spark_balance = 0i32;
                        for v in &voxels {
                            let side = (vec(v.at(0.12)) - vec(b.pos)).dot(right);
                            left += u32::from(side < 0.0);
                            if v.colour == b.hot {
                                spark_balance += if side < 0.0 { -1 } else { 1 };
                            }
                            // Include the cube's full projected half-width, even before shrink.
                            let half = 0.5 * v.size * (right.x.abs() + right.z.abs());
                            assert!(side.abs() - half > 0.1, "{az} {el} {count}: {side} ± {half}");
                            for age in [0.04, 0.12, 0.25, v.secs] {
                                assert!((vec(v.at(age)) - vec(v.pos)).dot(dir) > 0.0, "toward the head");
                            }
                        }
                        assert_eq!(left, count / 2, "both fans");
                        assert!(spark_balance.abs() <= 1, "grade colour shared between fans");
                    }
                }
            }
        }
    }

    #[test]
    fn pieces_fly_harder_away_from_where_the_shot_struck() {
        // Mean speed to the right, to the left and up.
        let flown = |struck: [f32; 2]| {
            let mut v = Vec::new();
            shatter(&mut v, 24, &Burst { struck, ..hit(24) }, 0.0);
            let mean = |f: &dyn Fn(&Voxel) -> f32| v.iter().map(f).sum::<f32>() / 12.0;
            (mean(&|x| x.vel[0].max(0.0)), mean(&|x| (-x.vel[0]).max(0.0)), mean(&|x| x.vel[1]))
        };
        let (right, left, up) = flown([0.0; 2]);
        let (r, l, _) = flown([-1.0, 0.0]);
        assert!(r > 1.5 * right && l < left && l > 0.8 * left, "struck on the left: {r} and {l}, was {right} and {left}");
        let (r, l, _) = flown([1.0, 0.0]);
        assert!(l > 1.5 * left && r < right && r > 0.8 * right, "struck on the right");
        assert!(flown([0.0, -1.0]).2 > up && flown([0.0, 1.0]).2 < up - 1.0);
    }

    #[test]
    fn top_row_expert_burst_stays_below_the_grade() {
        // Tightest gap, looking up and out to a corner. At this angle even
        // the depth of a cube contributes to its apparent height.
        let (az, el) = cell_angles(6.0, 4.0, false);
        let dir = spherical(az, el, 1.0, 0.0);
        let strike = dir * pulsefire_core::judge::Arena::default().strike;
        let right = dir.cross(v3(0.0, 1.0, 0.0)).norm();
        let radius = Difficulty::Expert.target_radius();
        let mut s = Scene::default();
        for seed in [0, 31, 88 * 31] {
            let b = Burst {
                pos: [strike.x, strike.y, strike.z],
                along: [dir.x, dir.y, dir.z],
                radius: radius * 0.85,
                seed,
                ..hit(24)
            };
            let mut v = Vec::new();
            shatter(&mut v, 24, &b, 0.0);
            for i in 0..40 {
                let t = f64::from(i) * 0.01;
                s.clear();
                v.iter().for_each(|x| x.draw(t, &mut s));
                // Play::fx_scene draws seven rows of tiles on a rising baseline.
                // Plane from the head through the bottom edge of those tiles.
                let k = t as f32 / 0.4;
                let bottom = radius * 1.3 + 0.35 * k * (2.0 - k) - 3.5 * 0.036 * (1.0 - 0.85 * k * k);
                let n = right.cross(strike + v3(0.0, bottom, 0.0));
                for c in cubes(&s) {
                    let half = 0.5 * c.scale[0] * (n.x.abs() + n.y.abs() + n.z.abs());
                    assert!(v3(c.pos[0], c.pos[1], c.pos[2]).dot(n) + half < 0.0, "seed {seed} at {t}s");
                }
            }
        }
    }

    #[test]
    fn dither_staggers_adjacent_cells_then_drops_half_the_cubes() {
        let v = burst(24);
        let mut s = Scene::default();
        for x in &v {
            x.draw(2.165, &mut s);
        }
        // At 165 ms the desired intensity is halfway between tones 2 and 3.
        // Both colours have a full blue channel.
        let levels: Vec<_> = cubes(&s).iter().map(|i| i.color[2]).collect();
        assert_eq!(levels.iter().filter(|&&l| l == 0.5).count(), 12);
        assert_eq!(levels.iter().filter(|&&l| l == 0.75).count(), 12);
        for (i, a) in v.iter().enumerate() {
            for (j, b) in v[..i].iter().enumerate() {
                let distance: f32 = (0..3).map(|k| (a.pos[k] - b.pos[k]).abs()).sum();
                if distance < hit(24).radius * 0.6 {
                    assert_ne!(levels[i], levels[j], "face neighbours {i} and {j}");
                }
            }
        }
        for (t, remaining) in [(2.3, 24), (2.35, 18), (2.4, 12), (2.45, 6), (2.5, 0)] {
            s.clear();
            v.iter().for_each(|x| x.draw(t, &mut s));
            assert_eq!(s.len(), remaining);
            assert_eq!(v.iter().filter(|x| x.live(t)).count(), remaining);
        }
    }

    #[test]
    fn fade_is_monotone_and_uses_elapsed_time_only() {
        let v = burst(24);
        let mut s = Scene::default();
        let mut reference = None;
        for hz in [72, 90, 120] {
            let mut previous = [1.0; 24];
            let mut samples = Vec::new();
            for frame in 0..=hz / 2 {
                let t = 2.0 + f64::from(frame) / f64::from(hz);
                s.clear();
                for (x, last) in v.iter().zip(&mut previous) {
                    let before = cubes(&s).len();
                    x.draw(t, &mut s);
                    let level = cubes(&s).get(before).map_or(0.0, |c| c.color[2]);
                    assert!(level <= *last && (level > 0.0) == x.live(t));
                    *last = level;
                }
                if frame % (hz / 6) == 0 {
                    samples.push(cubes(&s).to_vec());
                }
            }
            assert_eq!(previous, [0.0; 24]);
            assert_eq!(reference.get_or_insert_with(|| samples.clone()), &samples);
        }
    }

    #[test]
    fn debris_opens_never_reaches_the_player_and_is_gone_in_time() {
        let v = burst(24);
        let spread = |t: f64| {
            let mut s = Scene::default();
            v.iter().for_each(|x| x.draw(t, &mut s));
            let c = cubes(&s);
            (c.len(), c.iter().map(|i| i.pos[0].abs()).fold(0.0, f32::max), c.iter().map(|i| i.pos[2]).fold(f32::MIN, f32::max), c.iter().map(|i| i.scale[0]).fold(0.0, f32::max))
        };
        assert!(spread(2.1).1 > spread(2.0).1 + 0.15);
        for i in 0..60 {
            assert!(spread(2.0 + f64::from(i) * 0.01).2 < -5.0, "stays by the target");
        }
        assert!(spread(2.0 + 0.97 * f64::from(MAX_SECS)).3 < 0.03, "shrinks out");
        assert_eq!(spread(2.0 + f64::from(MAX_SECS)).0, 0);
        assert!(v.iter().all(|x| x.live(2.0) && !x.live(2.0 + f64::from(MAX_SECS))));
    }
}
