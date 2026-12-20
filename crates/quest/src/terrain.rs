//! The ride: voxel biomes that stream past under the player (GAME_DESIGN §9).
//!
//! After brickmap and Scraped Again: a height field of 1 m voxels with
//! greedy-merged faces, flat shading in a few steps and one short colour ramp
//! per place. Each song has its own biome (`catalogue::theme`), meshed once at
//! start into [`PIECES`] pieces that repeat along the way; a frame only moves
//! four to six of them. The renderer can skip hidden ranges within a piece.
//!
//! Every piece has a second version for a song's drops: the same ground, with
//! lit plants and an avenue of lights, one pair a bar ([`Laid::for_drop`]).
//!
//! The player stands on a platform above a valley. Targets come in along
//! straight lines from 24 m out, the lowest from well below eye level, so
//! nothing in the valley (`|x| < FIELD_X`) is higher than [`FIELD_TOP`]. Hills,
//! towers and trees that rise higher stand to both sides.

use crate::mesh::Vertex;

mod structures;
mod detail;
mod near_first;
mod sealed;

pub const THEMES: usize = 13;
/// Pieces of one biome, each [`PIECE_M`] long: the way repeats after 96 m.
pub const PIECES: usize = 4;
pub const PIECE_M: i32 = 24;
const AROUND: i32 = PIECES as i32 * PIECE_M;

/// The ride's speed, metres per beat: a bar is half a piece.
pub const RIDE_M_PER_BEAT: f64 = 3.0;

/// How far the ride is drawn ahead of and behind the player, metres. The
/// shader has faded it into the sky by `AHEAD`.
pub const AHEAD: f32 = 70.0;
const BEHIND: f32 = 14.0;
/// Half width of a biome, metres.
const HALF: i32 = 32;

/// From a piece to its version for drops.
const DROP: u16 = (THEMES * PIECES) as u16;
/// The pairs of a drop's avenue stand this far out, metres. One passes the
/// player on every downbeat.
const AVENUE_X: f32 = 21.2;

/// Level of the valley floor.
pub const FLOOR: f32 = -8.0;
/// Targets cross the space to this far on either side.
pub const FIELD_X: f32 = 17.0;
/// Nothing between the two sides is higher than this.
pub const FIELD_TOP: f32 = -5.2;
/// Level tops above this are over every head: nobody sees them.
const TOP_SEEN: f32 = 2.5;

/// What a face is made of. The shader picks the colour from the arena's two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mat {
    /// Low ground, rock, and the light ground on top.
    Deep = 0,
    Rock = 1,
    Turf = 2,
    /// Snow, sand, paper: the pale end of the ramp.
    Pale = 3,
    /// Trunks, masts, walls.
    Dark = 4,
    Leaf = 5,
    /// Lights up with the kick.
    Glow = 6,
    /// Water and lava: glints that run with the beat.
    Flow = 7,
}

/// One biome's meshes: for each piece the first corner, the number without the
/// faces that look away from the player ahead, and the number with them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Piece {
    pub first: u32,
    pub ahead: u32,
    pub all: u32,
}

/// A small integer hash, as `game::hash01` but over three numbers.
fn rnd(a: i32, b: i32, c: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Value noise 0..=1 with features `pitch` metres across (a divisor of 96),
/// repeating along the way.
fn noise(x: f32, z: f32, pitch: i32, salt: i32) -> f32 {
    let (u, v) = (x / pitch as f32, z / pitch as f32);
    let (i, j) = (u.floor() as i32, v.floor() as i32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (fu, fv) = (ease(u - u.floor()), ease(v - v.floor()));
    let at = |i: i32, j: i32| rnd(i, j.rem_euclid(AROUND / pitch), salt);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    lerp(lerp(at(i, j), at(i + 1, j), fu), lerp(at(i, j + 1), at(i + 1, j + 1), fu), fv)
}

/// The lie of the land.
struct Land {
    /// Bumps on the valley floor, voxels.
    rough: f32,
    /// How many columns of the valley floor stand a voxel higher, 0..1.
    bumps: f32,
    /// Rise of the sides, metres per metre, and the height where they level off.
    slope: f32,
    crest: f32,
    /// Sides climb in steps this high.
    step: i32,
    /// How far hills swing the sides, metres.
    hills: f32,
    /// Half width of the stream, 0 for none, and what runs in it.
    stream: f32,
    floor: Mat,
    side: Mat,
    /// Tops above this height, and what covers them.
    cap: (f32, Mat),
}

fn land(theme: usize) -> Land {
    let d = Land { rough: 2.2, bumps: 0.05, slope: 1.0, crest: 7.0, step: 1, hills: 6.0, stream: 0.0, floor: Mat::Turf, side: Mat::Rock, cap: (9.0, Mat::Pale) };
    match theme {
        // Glasswork: a steep canyon of blue glass over still water.
        1 => Land { slope: 1.8, step: 2, stream: 5.0, floor: Mat::Rock, side: Mat::Deep, hills: 5.0, ..d },
        // Ember Relay: black rock with a lava river.
        2 => Land { rough: 2.6, bumps: 0.03, slope: 1.3, stream: 4.5, floor: Mat::Rock, side: Mat::Rock, ..d },
        // Static Bloom: a meadow.
        3 => Land { bumps: 0.02, slope: 0.8, hills: 5.0, side: Mat::Turf, ..d },
        // Lantern Drift: paddies stepping up from a pond.
        4 => Land { rough: 1.8, slope: 0.9, step: 2, stream: 6.0, side: Mat::Turf, ..d },
        // Copper Circuit: mesas.
        5 => Land { slope: 1.4, step: 4, hills: 8.0, floor: Mat::Rock, side: Mat::Rock, cap: (0.0, Mat::Turf), ..d },
        // Undertow: the sea bed; its ripples and mounds are in `detail`.
        6 => Land { bumps: 0.0, slope: 0.9, hills: 8.0, floor: Mat::Pale, side: Mat::Deep, ..d },
        // Parallax Engine: level plates.
        7 => Land { rough: 0.0, bumps: 0.1, slope: 2.4, step: 4, crest: 4.0, hills: 3.0, floor: Mat::Deep, side: Mat::Deep, ..d },
        // Moth Parade: a wood at night.
        8 => Land { bumps: 0.02, slope: 0.8, hills: 5.0, floor: Mat::Deep, side: Mat::Turf, ..d },
        // Salt Radio: snow hills over a frozen river.
        9 => Land { slope: 1.1, hills: 8.0, stream: 4.0, floor: Mat::Pale, side: Mat::Pale, cap: (-2.0, Mat::Pale), ..d },
        // Second Wind: an inlet of the sea between windmill downs.
        10 => Land { slope: 1.2, hills: 5.0, stream: 9.0, floor: Mat::Pale, side: Mat::Turf, ..d },
        // Night Courier: streets.
        11 => Land { rough: 0.0, bumps: 0.0, slope: 3.0, step: 3, crest: 3.0, hills: 0.0, floor: Mat::Deep, side: Mat::Deep, ..d },
        // Tin Carousel: a fairground field.
        12 => Land { rough: 1.4, bumps: 0.03, slope: 0.8, hills: 4.0, side: Mat::Turf, ..d },
        // First Light: a moor at dawn.
        _ => Land { slope: 0.9, hills: 7.0, stream: 2.0, ..d },
    }
}

/// Where the stream runs at `z`.
fn bend(z: f32) -> f32 {
    let a = z / AROUND as f32 * std::f32::consts::TAU;
    5.0 * a.sin() + 2.5 * (3.0 * a + 1.0).sin()
}

/// Ground level (voxels above [`FLOOR`]) and cover of one column; `x` counts
/// from the left edge, `z` towards the player.
fn column(theme: usize, l: &Land, x: i32, z: i32) -> (i32, Mat) {
    let (cx, cz) = ((x - HALF) as f32 + 0.5, z as f32 + 0.5);
    let salt = theme as i32 * 16;
    let n = 0.65 * noise(cx, cz, 12, salt) + 0.35 * noise(cx, cz, 6, salt + 1);
    if l.stream > 0.0 && (cx - bend(cz)).abs() < l.stream * (0.8 + 0.5 * n) {
        return (-1, Mat::Flow);
    }
    // The sides come and go along the way.
    let wide = cx.abs() - FIELD_X;
    let out = wide - 6.0 * noise(cx.signum() * 12.0, cz, 12, salt + 3);
    let mut h = (n * (l.rough + 0.9)) as i32 + i32::from(out <= 0.0 && rnd(x, z, salt + 4) < l.bumps);
    if wide <= 0.0 {
        h = h.min(2);
    }
    if out > 0.0 {
        // Level at last, and above eye height: nobody looks over the edge.
        let swing = l.hills * (n - 0.4) * (out / 6.0).min(1.0);
        let up = (out * l.slope + swing).clamp(0.0, l.crest - FLOOR);
        let up = if wide > 12.5 { up.max(11.5) } else { up };
        h += (up / l.step as f32).round() as i32 * l.step;
    }
    let y = FLOOR + h as f32;
    let cover = if y >= l.cap.0 {
        l.cap.1
    } else if out > 1.0 && h > 2 {
        l.side
    } else if noise(cx, cz, 4, salt + 2) > 0.72 {
        // Patches.
        if l.floor == Mat::Deep { Mat::Rock } else { Mat::Deep }
    } else {
        l.floor
    };
    (h, cover)
}

/// How many small and tall things stand on each piece.
fn count(theme: usize) -> (i32, i32) {
    match theme {
        8 => (40, 34),
        3 => (54, 18),
        7 => (18, 20),
        11 => (24, 16),
        _ => (30, 22),
    }
}

fn spot_rnd(theme: usize, piece: usize, k: i32, salt: i32) -> f32 {
    rnd(k + 64 * piece as i32, salt, 1000 + theme as i32)
}

/// Where thing `k` of a piece stands, and on which side; None in water.
/// Small ones are in the valley, tall ones spread over both sides.
fn spot(theme: usize, piece: usize, k: i32) -> Option<([f32; 3], f32)> {
    let r = |salt: i32| spot_rnd(theme, piece, k, salt);
    let side = if k % 2 == 0 { -1.0 } else { 1.0 };
    let x: f32 = if k >= count(theme).0 { side * (FIELD_X + 4.0 + 8.5 * r(1)) } else { side * 15.0 * r(1) };
    // Whole voxels inside the piece, with room for a crown.
    let x = x.floor() + 0.5;
    let z = 2.5 + (r(2) * (PIECE_M - 5) as f32).floor();
    let (h, m) = column(theme, &land(theme), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32);
    (m != Mat::Flow && !structures::taken(theme, piece, x, z)).then_some(([x, FLOOR + h as f32, z], side))
}

const W: usize = 2 * HALF as usize;
const D: usize = PIECE_M as usize;
/// Level and cover of every column of a piece, with a row more at both ends.
type Grid = [[(i32, Mat); W]; D + 2];

fn grid(theme: usize, piece: usize) -> Grid {
    let l = land(theme);
    let z0 = piece as i32 * PIECE_M;
    let mut h = [[(0, Mat::Deep); W]; D + 2];
    for (j, row) in h.iter_mut().enumerate() {
        for (i, c) in row.iter_mut().enumerate() {
            *c = column(theme, &l, i as i32, (z0 + j as i32 - 1).rem_euclid(AROUND));
        }
    }
    h
}

type Quad = [[f32; 3]; 4];

/// Faces of one piece, those seen from ahead of them kept apart.
#[derive(Default)]
struct Faces {
    front: Vec<Vertex>,
    back: Vec<Vertex>,
    /// Keep every side of a block: it will turn.
    whole: bool,
    /// The version for drops.
    drop: bool,
    /// Every block's extent, for the faces that lie inside another.
    solids: Vec<sealed::Solid>,
}

impl Faces {
    fn quad(&mut self, p: Quad, n: [f32; 3], m: Mat) {
        // Counter-clockwise seen from the side of `n`: the other is culled.
        let [a, b] = [1, 2].map(|i: usize| [0, 1, 2].map(|k| p[i][k] - p[0][k]));
        let out = crate::math::cross(a, b).iter().zip(n).map(|(x, y)| x * y).sum::<f32>() >= 0.0;
        let p = if out { p } else { [p[0], p[3], p[2], p[1]] };
        // The shader reads the cover from the normal's length, and from what
        // is left over how much shade a corner lies in: the foot of a wall,
        // and everything seen from below.
        let foot = p.iter().fold(f32::MAX, |a, c| a.min(c[1]));
        let shade = |y: f32| if m == Mat::Glow || n[1] > 0.0 { 0.0 } else if n[1] < 0.0 { 0.75 } else if y > foot { 0.0 } else { 0.75 };
        let list = if n[2] < 0.0 { &mut self.back } else { &mut self.front };
        list.extend([0, 1, 2, 0, 2, 3].map(|i| Vertex { pos: p[i], nrm: n.map(|v| v * (1.0 + f32::from(m as u8) + 0.5 * shade(p[i][1]))) }));
    }

    /// Level face, seen from above (or from below with `up` -1).
    fn level(&mut self, x: [f32; 2], y: f32, z: [f32; 2], up: f32, m: Mat) {
        self.quad([[x[0], y, z[0]], [x[0], y, z[1]], [x[1], y, z[1]], [x[1], y, z[0]]], [0.0, up, 0.0], m);
    }

    /// Upright face across the way, seen from `towards` (1 the player's side).
    fn across(&mut self, x: [f32; 2], y: [f32; 2], z: f32, towards: f32, m: Mat) {
        self.quad([[x[0], y[0], z], [x[1], y[0], z], [x[1], y[1], z], [x[0], y[1], z]], [0.0, 0.0, towards], m);
    }

    /// Upright face along the way, seen from `side`.
    fn along(&mut self, x: f32, y: [f32; 2], z: [f32; 2], side: f32, m: Mat) {
        self.quad([[x, y[0], z[0]], [x, y[0], z[1]], [x, y[1], z[1]], [x, y[1], z[0]]], [side, 0.0, 0.0], m);
    }

    /// A block: the sides somebody on the platform can see.
    fn block(&mut self, c: [f32; 3], size: [f32; 3], m: Mat) {
        let [x, y, z] = [0, 1, 2].map(|k| [c[k] - size[k] / 2.0, c[k] + size[k] / 2.0]);
        self.solids.push([x, y, z]);
        if self.whole || y[1] < TOP_SEEN {
            self.level(x, y[1], z, 1.0, m);
        }
        if self.whole || y[0] > 1.0 {
            self.level(x, y[0], z, -1.0, m);
        }
        self.across(x, y, z[1], 1.0, m);
        self.across(x, y, z[0], -1.0, m);
        if self.whole || x[0] > -3.0 {
            self.along(x[0], y, z, -1.0, m);
        }
        if self.whole || x[1] < 3.0 {
            self.along(x[1], y, z, 1.0, m);
        }
    }

    /// The ground of one piece.
    fn ground(&mut self, theme: usize, h: &Grid) {
        // In a drop the valley's patches shine like water.
        let (drop, floor) = (self.drop, land(theme).floor);
        let top = |(v, m): (i32, Mat)| if drop && FLOOR + v as f32 <= FIELD_TOP && m != floor { Mat::Flow } else { m };
        let y = |v: i32| FLOOR + v as f32;
        let x = |i: usize| i as f32 - HALF as f32;
        // Tops: the largest rectangle from each corner not covered yet.
        let mut done = [[false; W]; D];
        for j in 0..D {
            for i in 0..W {
                let c = h[j + 1][i];
                if done[j][i] || y(c.0) > TOP_SEEN {
                    continue;
                }
                let mut w = 1;
                while i + w < W && !done[j][i + w] && h[j + 1][i + w] == c {
                    w += 1;
                }
                let mut d = 1;
                while j + d < D && (i..i + w).all(|k| !done[j + d][k] && h[j + d + 1][k] == c) {
                    d += 1;
                }
                for row in &mut done[j..j + d] {
                    row[i..i + w].fill(true);
                }
                let m = top(c);
                self.level([x(i), x(i + w)], y(c.0), [j as f32, (j + d) as f32], 1.0, m);
            }
        }
        // A wall wears what its top does, but for water and snow.
        let wall = |m: Mat| match m {
            Mat::Flow | Mat::Pale | Mat::Turf => Mat::Rock,
            m => m,
        };
        // Steps across the way, merged sideways. Row j + 1 is nearer.
        for j in 0..D {
            for (next, z, towards) in [(j + 2, j + 1, 1.0), (j, j, -1.0)] {
                let step = |i: usize| {
                    let (a, b) = (h[j + 1][i], h[next][i].0);
                    (a.0 > b).then(|| (b, a.0, wall(a.1)))
                };
                let mut i = 0;
                while i < W {
                    let s = step(i);
                    let mut w = 1;
                    while i + w < W && step(i + w) == s {
                        w += 1;
                    }
                    if let Some((lo, hi, m)) = s {
                        self.across([x(i), x(i + w)], [y(lo), y(hi)], z as f32, towards, m);
                    }
                    i += w;
                }
            }
        }
        // Steps along the way, merged lengthwise, facing the middle.
        for i in 0..W {
            let right = i as i32 >= HALF;
            for side in [-1i32, 1] {
                let far = i as i32 + side;
                if (right == (side > 0) && (i as i32 - HALF).abs() > 3) || !(0..W as i32).contains(&far) {
                    continue;
                }
                let step = |j: usize| {
                    let (a, b) = (h[j + 1][i], h[j + 1][far as usize].0);
                    (a.0 > b).then(|| (b, a.0, wall(a.1)))
                };
                let mut j = 0;
                while j < D {
                    let s = step(j);
                    let mut d = 1;
                    while j + d < D && step(j + d) == s {
                        d += 1;
                    }
                    if let Some((lo, hi, m)) = s {
                        let at = if side > 0 { x(i + 1) } else { x(i) };
                        self.along(at, [y(lo), y(hi)], [j as f32, (j + d) as f32], side as f32, m);
                    }
                    j += d;
                }
            }
        }
    }

    /// What stands on it.
    fn props(&mut self, theme: usize, piece: usize) {
        for k in 0..count(theme).0 + count(theme).1 {
            let Some((at, side)) = spot(theme, piece, k) else { continue };
            let r = |salt: i32| spot_rnd(theme, piece, k, salt);
            if k >= count(theme).0 {
                self.landmark(theme, at, side, k, &r);
            } else {
                self.plant(theme, at, &r);
            }
        }
        self.structures(theme, piece);
        if self.drop {
            self.avenue(theme, piece);
        }
    }

    /// A drop's avenue: the biome's own landmark, all alike, in pairs at each
    /// bar line.
    fn avenue(&mut self, theme: usize, piece: usize) {
        let l = land(theme);
        for bar in 0..2 {
            for side in [-1.0f32, 1.0] {
                let (x, z) = (side * AVENUE_X, 12.0 * bar as f32 + 0.7);
                let (h, m) = column(theme, &l, (x + HALF as f32).floor() as i32, piece as i32 * PIECE_M + 12 * bar);
                if m == Mat::Flow || structures::taken(theme, piece, x, z) {
                    continue;
                }
                let at = [x, FLOOR + h as f32, z];
                match theme {
                    // Lighthouses: a windmill's sails would be missing here.
                    10 => {
                        self.block([x, at[1] + 2.5, z], [1.6, 5.0, 1.6], Mat::Pale);
                        self.block([x, at[1] + 5.6, z], [1.1, 1.2, 1.1], Mat::Glow);
                        self.block([x, at[1] + 6.4, z], [1.6, 0.4, 1.6], Mat::Dark);
                    }
                    // Tents, not the legs of a wheel.
                    12 => self.landmark(theme, at, side, 1, &|_| 0.5),
                    _ => self.landmark(theme, at, side, 0, &|_| 0.5),
                }
            }
        }
    }

    /// Something small for the valley, at most 3 m over the floor.
    fn plant(&mut self, theme: usize, [x, y, z]: [f32; 3], r: &dyn Fn(i32) -> f32) {
        let room = FIELD_TOP - y;
        if room < 0.8 {
            return;
        }
        let h = (0.8 + 2.2 * r(3)).min(room);
        let drop = self.drop;
        // How many are lit, of those that can be.
        let lit = |some: f32| if drop { 0.85 } else { some };
        match theme {
            // Crystals, embers, coral: a dark foot and a lit head.
            1 | 2 | 6 => {
                self.block([x, y + h * 0.35, z], [0.7, h * 0.7, 0.7], Mat::Rock);
                self.block([x, y + h * 0.85, z], [0.4, h * 0.3, 0.4], Mat::Glow);
            }
            // Flowers.
            3 => {
                self.block([x, y + h * 0.4, z], [0.15, h * 0.8, 0.15], Mat::Leaf);
                self.block([x, y + h * 0.85, z], [0.9, h * 0.2, 0.9], if r(4) < lit(0.3) { Mat::Glow } else { Mat::Pale });
            }
            // Lantern posts, street lamps.
            4 | 8 | 11 if r(4) < lit(0.35) => {
                self.block([x, y + h * 0.4, z], [0.15, h * 0.8, 0.15], Mat::Dark);
                self.block([x, y + h * 0.9, z], [0.5, h * 0.2, 0.5], Mat::Glow);
            }
            // Plates and kiosks.
            5 | 7 | 11 | 12 => {
                self.block([x, y + h * 0.3, z], [2.0, h * 0.6, 1.2], Mat::Rock);
                self.block([x, y + h * 0.6 + 0.08, z], [2.0, 0.16, 1.2], if r(5) < if drop { 0.6 } else { 0.4 } { Mat::Glow } else { Mat::Turf });
            }
            // Bushes and boulders.
            _ => {
                let m = if theme == 9 { Mat::Pale } else if r(4) < 0.3 { Mat::Rock } else { Mat::Leaf };
                let w = 0.8 + 1.2 * r(5);
                self.block([x, y + h * 0.25, z], [w, h * 0.5, w], m);
                self.block([x, y + h * 0.6, z], [w * 0.6, h * 0.3, w * 0.6], if drop && r(6) < 0.6 { Mat::Glow } else { m });
            }
        }
    }

    /// Something tall for the sides.
    fn landmark(&mut self, theme: usize, [x, y, z]: [f32; 3], side: f32, k: i32, r: &dyn Fn(i32) -> f32) {
        match theme {
            // Glass spires, in three leaning pieces.
            1 => {
                let h = 4.0 + 6.0 * r(3);
                for (j, (w, u)) in [(1.8, 0.0), (1.2, 0.4), (0.6, 0.75)].into_iter().enumerate() {
                    let tall = h * [0.4, 0.35, 0.25][j];
                    let m = [Mat::Rock, Mat::Leaf, Mat::Glow][j];
                    self.block([x - side * 0.3 * j as f32, y + h * u + tall / 2.0, z], [w, tall, w], m);
                }
            }
            // Basalt columns with a molten seam.
            2 => {
                for j in 0..3 {
                    let h = 3.0 + 5.0 * r(3 + j);
                    let dx = side * 1.2 * j as f32;
                    self.block([x + dx, y + h / 2.0, z + (j % 2) as f32], [1.2, h, 1.2], Mat::Dark);
                }
                self.block([x - side * 0.62, y + 1.5, z], [0.1, 3.0, 0.3], Mat::Glow);
            }
            // Giant flowers.
            3 => {
                let h = 4.0 + 5.0 * r(3);
                let w = 1.0 + 0.6 * r(4);
                self.block([x, y + h / 2.0, z], [0.3, h, 0.3], Mat::Leaf);
                self.block([x, y + h, z], [3.0 * w, w, 0.4], Mat::Pale);
                self.block([x, y + h, z], [w, 3.0 * w, 0.4], Mat::Pale);
                self.block([x, y + h, z + 0.1], [w, w, 0.6], Mat::Glow);
            }
            // Paper lanterns on poles, and pines.
            4 if k % 4 < 2 => {
                let h = 3.0 + 4.0 * r(3);
                self.block([x, y + h / 2.0, z], [0.2, h, 0.2], Mat::Dark);
                self.block([x, y + h - 0.2, z], [1.0, 1.5, 1.0], Mat::Glow);
                self.block([x, y + h + 0.65, z], [1.3, 0.2, 1.3], Mat::Dark);
            }
            // Coil towers.
            5 => {
                let h = 4.0 + 5.0 * r(3);
                self.block([x, y + h / 2.0, z], [1.0, h, 1.0], Mat::Dark);
                for j in 0..4 {
                    let w = 2.2 - 0.3 * j as f32;
                    self.block([x, y + h * (0.35 + 0.18 * j as f32), z], [w, 0.25, w], if j % 2 == 0 { Mat::Glow } else { Mat::Turf });
                }
            }
            // Ribs of a vast hull, and kelp.
            6 if k % 3 == 0 => {
                for j in 0..5 {
                    let u = j as f32 / 4.0;
                    // Curling in over the valley, never over the targets.
                    let dx = -side * (3.0 * u * u).min(x.abs() - FIELD_X - 0.5);
                    self.block([x + dx, y + 1.3 + 2.6 * j as f32, z], [0.9, 2.7, 0.9], if j == 4 { Mat::Glow } else { Mat::Pale });
                }
            }
            6 => {
                let h = 4.0 + 6.0 * r(3);
                for j in 0..4 {
                    let dx = 0.35 * if j % 2 == 0 { -1.0 } else { 1.0 };
                    self.block([x + dx, y + h * (0.125 + 0.25 * j as f32), z], [0.5, h * 0.25, 0.3], Mat::Leaf);
                }
            }
            // Slabs with a lit edge.
            7 => {
                let h = 5.0 + 8.0 * r(3);
                self.block([x, y + h / 2.0, z], [2.5, h, 0.6], Mat::Rock);
                self.block([x - side * 1.3, y + h / 2.0, z], [0.1, h, 0.7], Mat::Glow);
            }
            // Street lamps among the trees.
            8 if k % 5 == 0 => {
                let h = 6.0 + 2.0 * r(3);
                self.block([x, y + h / 2.0, z], [0.2, h, 0.2], Mat::Dark);
                self.block([x, y + h, z], [0.9, 0.6, 0.9], Mat::Glow);
            }
            // Radio masts.
            9 if k % 3 == 0 => {
                let h = 8.0 + 4.0 * r(3);
                for j in 0..4 {
                    let w = 1.2 - 0.28 * j as f32;
                    self.block([x, y + h * (0.125 + 0.25 * j as f32), z], [w, h * 0.22, w], Mat::Dark);
                    self.block([x, y + h * (0.25 + 0.25 * j as f32), z], [w * 1.2, 0.2, w * 1.2], if j == 3 { Mat::Glow } else { Mat::Rock });
                }
            }
            // Windmills.
            10 if k % 4 < 2 => {
                let h = 6.0 + 3.0 * r(3);
                self.block([x, y + h / 2.0, z], [0.5, h, 0.5], Mat::Pale);
                // Its sails turn: see `movers`.
                self.block([x, y + h, z + 0.5], [0.7, 0.7, 0.3], Mat::Glow);
            }
            // Houses with lit floors.
            11 => {
                let h = (6.0 + 9.0 * r(3)).round();
                let w = 3.0 + (2.0 * r(4)).round();
                self.block([x, y + h / 2.0, z], [w, h, 3.0], Mat::Dark);
                for j in 0..(h / 2.0) as i32 {
                    if r(10 + j) < 0.55 {
                        let up = y + 1.2 + 2.0 * j as f32;
                        let part = 0.3 + 0.5 * r(30 + j);
                        self.across([x - w * part / 2.0, x + w * part / 2.0], [up, up + 0.5], z + 1.52, 1.0, Mat::Glow);
                        let face = x - side * (w / 2.0 + 0.02);
                        self.along(face, [up, up + 0.5], [z - 1.5 * part, z + 1.5 * part], -side, Mat::Glow);
                    }
                }
            }
            // The legs of a big wheel, which turns: see `movers`.
            12 if k % WHEEL_EVERY == 0 => {
                for (dx, dz) in [(-1.2, -0.9), (1.2, -0.9), (-1.2, 0.9), (1.2, 0.9)] {
                    for j in 0..3 {
                        let u = 1.0 - j as f32 / 3.0;
                        self.block([x + dx * u, y + WHEEL_UP * (j as f32 + 0.5) / 3.0, z + dz], [0.4, WHEEL_UP / 3.0, 0.3], Mat::Dark);
                    }
                }
            }
            // A swing ship's frame; the boat is a mover.
            12 if swing::ship(theme, k, x) => self.ship_frame([x, y, z]),
            // Striped tents.
            12 => {
                let w = 4.0 + (2.0 * r(3)).round();
                self.block([x, y + 1.2, z], [w, 2.4, w.min(4.0)], Mat::Pale);
                for j in 0..4 {
                    let s = 1.0 - 0.24 * j as f32;
                    self.block([x, y + 2.8 + 0.8 * j as f32, z], [w * 1.1 * s, 0.8, w.min(4.0) * 1.1 * s], if j % 2 == 0 { Mat::Leaf } else { Mat::Pale });
                }
                self.block([x, y + 6.6, z], [0.4, 0.9, 0.4], Mat::Glow);
            }
            // Standing stones.
            0 => {
                let h = 4.0 + 5.0 * r(3);
                self.block([x, y + h / 2.0, z], [1.4, h, 1.0], Mat::Dark);
                self.block([x, y + h + 0.1, z], [1.5, 0.2, 1.1], Mat::Glow);
            }
            // Trees: a trunk and a crown in three parts.
            _ => {
                let h = 4.0 + 4.0 * r(3);
                let pine = theme == 9 || theme == 4;
                self.block([x, y + h * 0.25, z], [0.5, h * 0.5, 0.5], Mat::Dark);
                let parts: [(f32, f32); 3] = if pine { [(3.2, 0.45), (2.2, 0.65), (1.1, 0.85)] } else { [(2.4, 0.55), (3.2, 0.72), (1.8, 0.92)] };
                for (j, (w, u)) in parts.into_iter().enumerate() {
                    let m = if self.drop && j == 2 { Mat::Glow } else if theme == 9 && j > 0 { Mat::Pale } else { Mat::Leaf };
                    // A lit top is a lamp, not a whole crown: it is level with the targets.
                    let w = if m == Mat::Glow { 0.9 } else { w };
                    self.block([x, y + h * u, z], [w, h * 0.2, w], m);
                }
            }
        }
    }
}

mod swing;

/// Meshes that move, after the biomes' pieces.
const SAILS: u16 = 2 * DROP;
const WHEEL: u16 = SAILS + 1;
const MOTH: u16 = SAILS + 2;
const CAR: u16 = SAILS + 3;
const LANTERN: u16 = SAILS + 4;
const FISH: u16 = SAILS + 5;
const SHIP: u16 = SAILS + 6;
const MOVING: u16 = 7;

/// A big wheel instead of every so many-th tent, and its hub's height.
const WHEEL_EVERY: i32 = 7;
const WHEEL_UP: f32 = 5.0;

fn moving(mesh: u16) -> Faces {
    let mut f = Faces { whole: true, ..Faces::default() };
    match mesh {
        // Four sails, each with its cloth on the same hand.
        SAILS => {
            for (dx, dy) in [(1.0f32, 0.0f32), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                f.block([1.4 * dx, 1.4 * dy, 0.0], [0.2 + 2.4 * dx.abs(), 0.2 + 2.4 * dy.abs(), 0.12], Mat::Dark);
                f.block([1.7 * dx - 0.45 * dy, 1.7 * dy + 0.45 * dx, 0.05], [0.8 + dx.abs(), 0.8 + dy.abs(), 0.1], Mat::Pale);
            }
        }
        WHEEL => {
            f.block([0.0; 3], [7.0, 0.2, 0.2], Mat::Dark);
            f.block([0.0; 3], [0.2, 7.0, 0.2], Mat::Dark);
            f.block([0.0; 3], [0.9, 0.9, 0.5], Mat::Glow);
            for j in 0..12 {
                let (sin, cos) = (j as f32 / 12.0 * std::f32::consts::TAU).sin_cos();
                f.block([3.4 * cos, 3.4 * sin, 0.0], [0.7, 0.7, 0.6], if j % 3 == 0 { Mat::Glow } else { Mat::Pale });
            }
        }
        MOTH => f.block([0.0; 3], [0.34, 0.1, 0.2], Mat::Pale),
        CAR => {
            f.block([0.0; 3], [0.8, 0.4, 1.8], Mat::Dark);
            f.block([0.0, 0.0, 0.95], [0.7, 0.16, 0.1], Mat::Glow);
            f.block([0.0, 0.0, -2.0], [0.16, 0.1, 2.2], Mat::Glow);
        }
        LANTERN => {
            f.block([0.0; 3], [0.7, 0.9, 0.7], Mat::Glow);
            f.block([0.0, 0.5, 0.0], [0.8, 0.12, 0.8], Mat::Dark);
        }
        SHIP => swing::ship_mesh(&mut f),
        _ => {
            f.block([0.0; 3], [0.25, 0.5, 1.1], Mat::Leaf);
            f.block([0.0, 0.0, -0.75], [0.1, 0.6, 0.4], Mat::Glow);
        }
    }
    f
}

/// Append every biome to `out`; the ranges go by `theme * PIECES + piece`,
/// then the same again for drops, then come the meshes that move. Biomes do
/// not depend on one another, so a few threads share them.
pub fn build(out: &mut Vec<Vertex>) -> Vec<Piece> {
    let mut pieces = Vec::with_capacity(usize::from(SAILS + MOVING));
    let both = crate::spread::map(THEMES * PIECES, |i| {
        let (theme, piece) = (i / PIECES, i % PIECES);
        let g = grid(theme, piece);
        [false, true].map(|drop| {
            let mut f = Faces { drop, ..Faces::default() };
            f.ground(theme, &g);
            f.props(theme, piece);
            detail::scatter(&mut f, theme, piece, &g);
            f.seal(Some(&g));
            near_first::order(&mut f.front);
            f
        })
    });
    out.reserve(both.iter().flatten().map(|f| f.front.len() + f.back.len()).sum());
    let mut add = |mut f: Faces| {
        let first = out.len() as u32;
        let (ahead, back) = (f.front.len() as u32, f.back.len() as u32);
        out.append(&mut f.front);
        out.append(&mut f.back);
        pieces.push(Piece { first, ahead, all: ahead + back });
    };
    let mut lit = Vec::with_capacity(both.len());
    for [plain, drop] in both {
        add(plain);
        lit.push(drop);
    }
    lit.into_iter().for_each(&mut add);
    (SAILS..SAILS + MOVING).for_each(|m| {
        let mut f = moving(m);
        f.seal(None);
        add(f);
    });
    pieces
}

/// Something that moves by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mover {
    pub piece: u16,
    pub pos: [f32; 3],
    /// Turn about the way's axis, radians.
    pub roll: f32,
}

/// Most movers in one frame.
pub const MAX_MOVERS: usize = 96;

/// Hubs and lamps by piece, worked out once: where a mover has its place.
fn hubs(theme: usize) -> &'static [(usize, [f32; 3], i32)] {
    static ALL: std::sync::OnceLock<[Vec<(usize, [f32; 3], i32)>; THEMES]> = std::sync::OnceLock::new();
    &ALL.get_or_init(|| {
        std::array::from_fn(|theme| {
            let mut v = Vec::new();
            for piece in 0..PIECES {
                for k in count(theme).0..count(theme).0 + count(theme).1 {
                    let Some(([x, y, z], _)) = spot(theme, piece, k) else { continue };
                    let h = spot_rnd(theme, piece, k, 3);
                    // Heights as in `landmark`.
                    let up = match theme {
                        10 if k % 4 < 2 => 6.0 + 3.0 * h,
                        12 if k % WHEEL_EVERY == 0 => WHEEL_UP,
                        12 if swing::ship(theme, k, x) => swing::SHIP_UP,
                        8 if k % 5 == 0 => 6.0 + 2.0 * h,
                        _ => continue,
                    };
                    v.push((piece, [x, y + up, z], k));
                }
            }
            v
        })
    })[theme]
}

/// Everything that moves by itself in view at `beat`. One mesh per biome, so
/// that they take one draw; Tin Carousel has two, its wheels and then its
/// ships, so two.
pub fn movers(theme: u8, beat: f64, mut put: impl FnMut(Mover)) {
    let theme = usize::from(theme).min(THEMES - 1);
    let wrap = |x: f64| x.rem_euclid(1.0) as f32;
    let turn = |every: f64, phase: f32| wrap(beat / every + f64::from(phase)) * std::f32::consts::TAU;
    let mut left = MAX_MOVERS;
    let mut put = |piece: u16, pos: [f32; 3], roll: f32| {
        if left > 0 {
            left -= 1;
            put(Mover { piece, pos, roll });
        }
    };
    // Each kind of mover in a pass of its own, so that each is one draw.
    for pass in 0..1 + usize::from(theme == 12) {
        for l in laid(theme as u8, beat) {
            for &(_, [x, y, z], k) in hubs(theme).iter().filter(|h| h.0 == usize::from(l.piece) % PIECES) {
                let (z, r) = (z + l.z, rnd(k, l.piece.into(), 77));
                match theme {
                    10 => put(SAILS, [x, y, z + 0.42], turn(16.0, r)),
                    12 if (k % WHEEL_EVERY == 0) != (pass == 0) => {}
                    12 if k % WHEEL_EVERY == 0 => put(WHEEL, [x, y, z], turn(48.0, r)),
                    12 => put(SHIP, [x, y, z], swing::swing(beat, k)),
                    _ => {
                        for j in 0..2 {
                            let way = if j == 0 { 1.0 } else { -1.0 };
                            let (sin, cos) = (way * turn(6.0 + f64::from(j), r + 0.4 * j as f32)).sin_cos();
                            let bob = 0.35 * turn(2.0, r).sin();
                            // Two wing beats a beat.
                            put(MOTH, [x + 1.3 * cos, y + bob + 0.3 * way, z + 1.3 * sin], 0.6 * turn(0.5, r).sin());
                        }
                    }
                }
            }
        }
    }
    let length = f64::from(AHEAD + BEHIND);
    let along = |r: f32, speed: f64| BEHIND - length as f32 * (1.0 - wrap(f64::from(r) + beat * speed / length));
    for k in 0..18 {
        let r = |salt: i32| rnd(k, salt, 500 + theme as i32);
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        match theme {
            // Up over the hills, slowly, with the land.
            4 => {
                let z = along(r(3), RIDE_M_PER_BEAT);
                let x = structures::lantern_x(side, r(1), z, beat);
                let y = FLOOR + 40.0 * wrap(beat / 96.0 + f64::from(r(2)));
                put(LANTERN, [x, y, z], 0.12 * turn(8.0, r(4)).sin());
            }
            // Streets: towards the player on the left, overtaken on the right.
            11 => put(CAR, [side * (5.0 + 3.0 * (k % 3) as f32), -5.9, along(r(3), if side < 0.0 { 5.5 } else { 1.0 })], 0.0),
            // Shoals beside the way.
            6 => put(FISH, [side * (18.0 + 8.0 * r(1)), -2.0 + 9.0 * r(2) + 0.5 * turn(8.0, r(4)).sin(), along(r(3), 4.5 + f64::from(r(5)))], 0.25 * turn(2.0, r(4)).sin()),
            _ => {}
        }
    }
}

/// One piece of the way in a frame: which, whether it needs the faces that
/// look away from the player, and where its far edge is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
    pub piece: u16,
    pub behind: bool,
    pub z: f32,
    /// The beat at which its middle passes the player.
    pub beat: f64,
}

impl Laid {
    /// The same piece as it looks in a drop. Which version a piece has is
    /// fixed by the beats it passes on, so it never changes in view.
    pub fn for_drop(self) -> u16 {
        self.piece + DROP
    }
}

/// The pieces in view at `beat`, nearest first.
pub fn laid(theme: u8, beat: f64) -> impl Iterator<Item = Laid> {
    let length = f64::from(PIECE_M);
    // In f64: an hour of riding must not jitter.
    let way = beat * RIDE_M_PER_BEAT;
    let turn = (way / length).floor();
    let into = (way - turn * length) as f32;
    let near = (BEHIND / PIECE_M as f32).ceil() as i64;
    let theme = usize::from(theme).min(THEMES - 1);
    (-(AHEAD / PIECE_M as f32).ceil() as i64 - 1..=near).rev().filter_map(move |k| {
        let z = k as f32 * PIECE_M as f32 + into;
        let seen = z < BEHIND && z + PIECE_M as f32 > -AHEAD;
        seen.then(|| Laid {
            // The way comes towards the player: later pieces lie further out.
            piece: (theme * PIECES) as u16 + (k - turn as i64).rem_euclid(PIECES as i64) as u16,
            behind: z + PIECE_M as f32 > -3.0,
            z,
            beat: ((turn as i64 - k) as f64 - 0.5) * length / RIDE_M_PER_BEAT,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::structures::FIELD_SKY;
    use super::*;
    use pulsefire_core::chart::cell_angles;

    fn built() -> (Vec<Vertex>, Vec<Piece>) {
        let mut v = Vec::new();
        let p = build(&mut v);
        (v, p)
    }

    #[test]
    fn the_target_field_is_open_and_the_player_has_room() {
        // The lowest way in: corner cells of the lowest row, seated and low,
        // from the spawn shell, with the Easy lean and a target's radius.
        for (seated, eye) in [(false, 1.5), (true, 1.1)] {
            let (az, el) = cell_angles(0.0, 1.0, seated);
            let low = eye + 24.0 * el.to_radians().sin() - 0.3;
            assert!(low > FIELD_TOP, "seated {seated}: {low}");
            assert!(24.0 * (az.abs() + 6.0).to_radians().sin() < FIELD_X);
            // The highest way in passes below the gates wherever they are.
            let (_, el) = cell_angles(0.0, 4.0, seated);
            assert!(eye + 0.5 + 24.0 * el.to_radians().sin() + 0.5 < FIELD_SKY);
        }
        let (v, pieces) = built();
        for p in &v[..pieces[usize::from(SAILS)].first as usize] {
            assert!(p.pos[1] <= FIELD_TOP + 1e-3 || p.pos[1] >= FIELD_SKY - 1e-3 || p.pos[0].abs() >= FIELD_X - 1e-3, "{:?}", p.pos);
            assert!(p.pos.iter().chain(&p.nrm).all(|c| c.is_finite()));
        }
    }

    #[test]
    fn biomes_fit_the_vertex_budget_and_differ() {
        let (v, p) = built();
        assert_eq!(p.len(), 2 * THEMES * PIECES + usize::from(MOVING));
        // Wheels, ships, sails and moths are drawn whole, beside the land.
        let moving = |theme, beat| {
            let mut n = 0;
            movers(theme, beat, |m| n += p[usize::from(m.piece)].all);
            n
        };
        let (mut seen, mut sizes) = (Vec::new(), Vec::new());
        for theme in 0..THEMES {
            let [most, lit] = [false, true].map(|drop| (0..320).map(|i| {
                laid(theme as u8, f64::from(i) * 0.1).map(|l| {
                    let q = p[usize::from(if drop { l.for_drop() } else { l.piece })];
                    if l.behind { q.all } else { q.ahead }
                }).sum::<u32>()
            }).max().unwrap());
            let movers = (0..320).map(|i| moving(theme as u8, f64::from(i) * 0.1)).max().unwrap();
            println!("biome {theme}: {most} vertices in view, {lit} in a drop, {movers} more that move");
            sizes.push((theme, most, lit, movers));
            let s: Vec<u32> = p[theme * PIECES..(theme + 1) * PIECES].iter().map(|q| q.all).collect();
            assert!(!seen.contains(&s));
            seen.push(s);
        }
        // Judged last, so that a failure shows every biome above.
        for (theme, most, lit, movers) in sizes {
            assert!((5_000..=45_000).contains(&most), "theme {theme}: {most} vertices in view");
            assert!((most + 1..=45_000).contains(&lit), "theme {theme}: {lit} vertices in a drop");
            // Second Wind's sails are the most. What is culled of all this
            // before it reaches the GPU is `gpu_budget`'s to measure.
            assert!(lit + movers <= 56_000, "theme {theme}: {lit} vertices in a drop and {movers} that move");
        }
        println!("{} vertices, {} MB", v.len(), v.len() * 24 >> 20);
    }

    #[test]
    fn what_moves_stays_out_of_the_field_and_moves_smoothly() {
        let (v, p) = built();
        let mut themes = 0;
        for theme in 0..THEMES as u8 {
            let at = |beat: f64| {
                let mut m = Vec::new();
                movers(theme, beat, |x| m.push(x));
                m
            };
            themes += u32::from(!at(0.0).is_empty());
            for i in 0..400 {
                let beat = f64::from(i) * 0.37;
                let now = at(beat);
                let draws = 1 + now.windows(2).filter(|w| w[0].piece != w[1].piece).count();
                assert!(now.len() <= MAX_MOVERS && draws <= 1 + usize::from(theme == 12), "one draw a mesh: {draws}");
                let next = at(beat + 0.01);
                for m in &now {
                    let q = p[usize::from(m.piece)];
                    let mesh = &v[q.first as usize..(q.first + q.all) as usize];
                    let (wide, high) = mesh.iter().fold((0.0f32, 0.0f32), |a, v| (a.0.max(v.pos[0].hypot(v.pos[1])), a.1.max(v.pos[1])));
                    assert!(m.pos[0].abs() - wide >= FIELD_X - 0.1 || m.pos[1] + high <= FIELD_TOP, "theme {theme}: {m:?}");
                    let step = next.iter().map(|n| (0..3).map(|k| (n.pos[k] - m.pos[k]).powi(2)).sum::<f32>()).fold(f32::MAX, f32::min);
                    let ends = m.pos[2] > BEHIND - 0.2 || m.pos[2] < 0.2 - AHEAD || m.pos[1] > 31.0;
                    assert!(ends || step.sqrt() < 0.25, "theme {theme} beat {beat}: {m:?} jumped {}", step.sqrt());
                }
            }
        }
        assert_eq!(themes, 6);
    }

    #[test]
    fn a_piece_knows_the_beats_it_passes_on() {
        let half = f64::from(PIECE_M) / RIDE_M_PER_BEAT / 2.0;
        for beat in [-4.0, 0.0, 0.3, 7.99, 8.0, 31.9, 4000.6] {
            for l in laid(5, beat) {
                // Its near edge passes first, then its middle.
                let near = beat - f64::from(l.z + PIECE_M as f32) / RIDE_M_PER_BEAT;
                assert!((l.beat - near - half).abs() < 1e-4, "beat {beat}: {l:?}");
                assert!((l.beat + half).rem_euclid(4.0) < 1e-9, "edges are bar lines");
            }
        }
    }

    #[test]
    fn every_cover_is_one_the_shader_knows() {
        let (v, _) = built();
        for p in &v {
            let n: f32 = p.nrm.iter().map(|c| c.abs()).sum();
            // A whole number for the cover, and up to a half for the shade.
            assert!((1.0..8.5).contains(&n) && n.fract() <= 0.5);
            assert_eq!(p.nrm.iter().filter(|c| **c != 0.0).count(), 1, "square to the world");
        }
        for m in 1..=8u32 {
            assert!(v.iter().any(|p| p.nrm.iter().map(|c| c.abs()).sum::<f32>().floor() == m as f32), "cover {m} unused");
        }
    }

    #[test]
    fn the_way_has_no_gap_and_keeps_its_pieces_as_it_moves() {
        for beat in [-4.0, 0.0, 0.3, 7.99, 8.0, 31.9, 4000.6] {
            let a: Vec<Laid> = laid(3, beat).collect();
            assert!((4..=6).contains(&a.len()), "{}", a.len());
            assert!(a.windows(2).all(|w| (w[0].z - w[1].z - PIECE_M as f32).abs() < 1e-3));
            assert!(a[0].z + PIECE_M as f32 >= BEHIND - 1e-3 && a.last().unwrap().z <= -AHEAD + 1e-3, "beat {beat}: {a:?}");
            // A moment later the same pieces, a little closer.
            for l in laid(3, beat + 0.01) {
                if let Some(m) = a.iter().find(|m| (m.z - l.z).abs() < 1.0) {
                    assert_eq!(m.piece, l.piece, "beat {beat}");
                    assert!((l.z - m.z - 0.03).abs() < 1e-2);
                }
            }
        }
    }
}
