//! Tin Carousel's helter-skelter: a square dark tower on the left bank where
//! the ruined keep stood, with a striped slide wound round it two and a half
//! times from a gallery under a stepped roof down to the bank. Its three
//! riders are the song's signature again (`GAME_DESIGN` §5, "rising and
//! falling in threes"): at rest they wait on the gallery, the bulbs along
//! the slide dark; in a drop they are on the way down, one high, one half
//! way and one near the foot, and the bulbs and the finial are lit.
//!
//! All of it stands beyond [`FIELD_X`], and it keeps the fairground's tall
//! rides clear of it.

use super::super::*;
use super::SIDE_Z;

/// Tin Carousel.
const THEME: usize = 12;
/// The middle: how far out from the way.
const OUT: f32 = 26.0;
/// The tower's half width, and how far the slide reaches out from it.
const CORE: f32 = 1.5;
const LIP: f32 = 1.1;
/// The slide's middle line, as a half width of the square it winds round.
const RING: f32 = CORE + LIP / 2.0 + 0.05;
/// The gallery over the highest bank under the tower, where the slide starts.
const TALL: f32 = 11.0;
/// Parts of the slide: three to a side, 2.5 times round.
const PARTS: usize = 30;
/// The slide's top at its foot, over the bank, and how deep it is.
const FOOT: f32 = 0.5;
const DEEP: f32 = 0.4;
/// Posts holding the roof over the gallery, and the roof's steps: half width
/// and height.
const POSTS: f32 = 2.0;
const ROOF: [(f32, f32); 4] = [(CORE + LIP + 0.3, 0.8), (CORE + 0.6, 0.9), (CORE - 0.2, 1.0), (0.45, 1.1)];
/// Room kept clear round it for a tent, a big wheel or a swing ship.
const ROOM: f32 = 7.5;

/// Whether the helter-skelter, or the room a fairground ride needs beside
/// it, is at (`x`, `z`) of a piece seen from `side`.
pub(super) fn taken(x: f32, z: f32, side: f32) -> bool {
    x * side > OUT - CORE - LIP - ROOM && (z - SIDE_Z).abs() < CORE + LIP + ROOM
}

/// The top of slide part `i` over the bank, falling evenly from the gallery.
fn top(i: usize) -> f32 {
    TALL - (TALL - FOOT) * i as f32 / (PARTS - 1) as f32
}

/// Which side of the tower part `i` runs along, counted round from the one
/// facing the player, and the part's middle across and along from the tower's.
fn part(i: usize) -> (usize, [f32; 2]) {
    // Starting on the far bank's side, so the last turn ends facing the player.
    let k = (i / 3 + 3) % 4;
    let len = (2.0 * RING + LIP) / 3.0;
    let u = -RING - LIP / 2.0 + (i % 3) as f32 * len + len / 2.0;
    // Round the tower: the near side left to right, then away, and back.
    let at = match k {
        0 => [u, RING],
        1 => [RING, -u],
        2 => [-u, -RING],
        _ => [-RING, u],
    };
    (k, at)
}

/// Where the three riders are: the slide part each sits on, or none while
/// they wait on the gallery.
fn riders(drop: bool) -> [Option<usize>; 3] {
    if drop {
        [Some(4), Some(PARTS / 2), Some(PARTS - 2)]
    } else {
        [None; 3]
    }
}

impl Faces {
    /// The helter-skelter.
    pub(super) fn helter(&mut self, piece: usize, side: f32) {
        let ground = |x: f32, z: f32| FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32;
        let (x, z) = (side * OUT, SIDE_Z);
        let drop = self.drop;
        let reach = CORE + LIP;
        let under: Vec<f32> = [-1.0f32, 0.0, 1.0].iter().flat_map(|a| [-1.0f32, 0.0, 1.0].map(|b| ground(x + a * reach, z + b * reach))).collect();
        let foot = under.iter().cloned().fold(f32::MAX, f32::min) - 1.0;
        let base = under.iter().cloned().fold(f32::MIN, f32::max);
        // The tower, sunk into the bank, and its gallery.
        let gallery = base + TALL;
        self.block([x, (foot + gallery) / 2.0, z], [2.0 * CORE, gallery - foot, 2.0 * CORE], Mat::Dark);
        self.block([x, gallery + 0.2, z], [2.0 * reach, 0.4, 2.0 * reach], Mat::Pale);
        // The slide: stripes, each part reaching down to the next one's top
        // so the way down has no gaps; the last one down into the bank.
        let lamp = if drop { Mat::Glow } else { Mat::Pale };
        for i in 0..PARTS {
            let (k, [a, b]) = part(i);
            let (hi, lo) = (base + top(i), if i + 1 < PARTS { base + top(i + 1) - DEEP } else { foot });
            let len = (2.0 * RING + LIP) / 3.0;
            let size = if k % 2 == 0 { [len, hi - lo, LIP] } else { [LIP, hi - lo, len] };
            let m = if (i / 3) % 2 == 0 { Mat::Leaf } else { Mat::Pale };
            self.block([x + a, (hi + lo) / 2.0, z + b], size, m);
            // A bulb on the lip of every part the player can see.
            let y = [hi - 0.4, hi - 0.05];
            match k {
                0 => self.across([x + a - 0.25, x + a + 0.25], y, z + b + LIP / 2.0 + 0.02, 1.0, lamp),
                1 if side < 0.0 => self.along(x + a + LIP / 2.0 + 0.02, y, [z + b - 0.25, z + b + 0.25], 1.0, lamp),
                3 if side > 0.0 => self.along(x + a - LIP / 2.0 - 0.02, y, [z + b - 0.25, z + b + 0.25], -1.0, lamp),
                _ => {}
            }
        }
        // Posts at the gallery's corners and a stepped, striped roof on them.
        for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            let c = reach - 0.2;
            self.block([x + dx * c, gallery + 0.4 + POSTS / 2.0, z + dz * c], [0.25, POSTS, 0.25], Mat::Dark);
        }
        let mut up = gallery + 0.4 + POSTS;
        for (j, (w, h)) in ROOF.into_iter().enumerate() {
            self.block([x, up + h / 2.0, z], [2.0 * w, h, 2.0 * w], if j % 2 == 0 { Mat::Leaf } else { Mat::Pale });
            up += h;
        }
        self.block([x, up + 0.6, z], [0.3, 1.2, 0.3], if drop { Mat::Glow } else { Mat::Pale });
        self.across([x, x - side * 1.1], [up + 0.6, up + 1.2], z + 0.2, 1.0, Mat::Leaf);
        // The riders: on the gallery's near edge, or sitting on the slide.
        for (n, at) in riders(drop).into_iter().enumerate() {
            let (c, seat) = match at {
                Some(i) => {
                    let (_, [a, b]) = part(i);
                    ([x + a, z + b], base + top(i))
                }
                None => ([x + (n as f32 - 1.0) * 0.9, z + reach - 0.35], gallery + 0.4),
            };
            self.block([c[0], seat + 0.35, c[1]], [0.45, 0.7, 0.45], Mat::Pale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{side_of, Side};
    use crate::terrain::{count as count_of, spot};

    fn only(drop: bool, piece: usize, side: f32) -> Faces {
        let mut f = Faces { drop, ..Faces::default() };
        f.helter(piece, side);
        f
    }

    fn all(f: &Faces) -> impl Iterator<Item = &crate::mesh::Vertex> {
        f.front.iter().chain(&f.back)
    }

    fn count(f: &Faces, m: Mat) -> usize {
        all(f)
            .filter(|v| {
                let over = v.nrm.iter().map(|c| c * c).sum::<f32>().sqrt() - 1.0 - m as u8 as f32;
                over.abs() < 0.01 || (over - 0.375).abs() < 0.01
            })
            .count()
    }

    fn helter() -> (usize, f32) {
        (0..PIECES)
            .find_map(|p| match side_of(THEME, p) {
                Some((Side::Helter, s)) => Some((p, s)),
                _ => None,
            })
            .unwrap()
    }

    fn at(piece: usize, x: f32, z: f32) -> f32 {
        FLOOR + column(THEME, &land(THEME), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0 as f32
    }

    #[test]
    fn one_helter_skelter_in_tin_carousel_only() {
        let n = (0..PIECES).filter(|&p| matches!(side_of(THEME, p), Some((Side::Helter, _)))).count();
        assert_eq!(n, 1);
        for theme in (0..THEMES).filter(|&t| t != THEME) {
            assert!((0..PIECES).all(|p| !matches!(side_of(theme, p), Some((Side::Helter, _)))));
        }
        assert_eq!(THEME, THEMES - 1);
        assert_ne!(helter().0, super::super::GATE);
        // Every piece of the fairground now has its own landmark: no keep.
        assert!((0..PIECES).all(|p| !matches!(side_of(THEME, p), Some((Side::Tower, _)))));
    }

    #[test]
    fn the_helter_skelter_stays_beyond_the_field_in_its_piece_and_keeps_rides_off() {
        let (piece, side) = helter();
        for drop in [false, true] {
            let f = only(drop, piece, side);
            assert!(!f.front.is_empty());
            for v in all(&f) {
                assert!(v.pos[0] * side > FIELD_X + 4.0, "{:?}", v.pos);
                assert!(v.pos[0].abs() < HALF as f32 + 1.0, "{:?}", v.pos);
                assert!((0.0..=PIECE_M as f32).contains(&v.pos[2]), "{:?}", v.pos);
                assert!(taken(v.pos[0], v.pos[2], side), "{:?}", v.pos);
                assert!(super::super::taken(THEME, piece, v.pos[0], v.pos[2]), "{:?}", v.pos);
            }
        }
        assert!(!super::super::taken(THEME, piece, -side * OUT, SIDE_Z + 12.0));
        // No tent, wheel or swing ship reaches into the tower or its slide:
        // the swing ship reaches furthest, 7 m from its axle.
        let reach = CORE + LIP;
        for k in count_of(THEME).0..count_of(THEME).0 + count_of(THEME).1 {
            if let Some(([hx, _, hz], _)) = spot(THEME, piece, k) {
                let gap = ((hx - side * OUT).abs() - reach).max((hz - SIDE_Z).abs() - reach);
                assert!(gap > 7.0, "ride {k} at {hx}, {hz}");
            }
        }
    }

    #[test]
    fn the_slide_winds_down_round_the_tower_without_gaps_into_the_bank() {
        // Two and a half times round, three parts to a side, falling evenly.
        assert_eq!(PARTS, 30);
        assert!((1..PARTS).all(|i| top(i) < top(i - 1)));
        assert!((top(0) - TALL).abs() < 1e-5 && (top(PARTS - 1) - FOOT).abs() < 1e-5);
        // Each part reaches down to the next one's top, and the parts of a
        // side meet end to end, the corner parts across the corner.
        let len = (2.0 * RING + LIP) / 3.0;
        for i in 1..PARTS {
            let ((k0, a), (k1, b)) = (part(i - 1), part(i));
            let d = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
            if k0 == k1 {
                assert!((d - len).abs() < 1e-4, "{i}: {d}");
            } else {
                // Turning a corner: both cover it.
                let corner = [(a[0] + b[0]).signum() * RING, (a[1] + b[1]).signum() * RING];
                for (k, c) in [(k0, a), (k1, b)] {
                    let half = if k % 2 == 0 { [len, LIP] } else { [LIP, len] };
                    assert!((0..2).all(|n| (corner[n] - c[n]).abs() <= half[n] / 2.0 + 1e-4), "{i}: {c:?} misses {corner:?}");
                }
            }
        }
        // It hugs the tower: its inner edge touches the walls, its outer one
        // is the gallery's edge.
        assert!((RING - LIP / 2.0 - CORE).abs() < 0.1);
        // It starts by the gallery on the far side's corner and ends on the
        // side facing the player, so the player sees it reach the bank.
        assert_eq!(part(PARTS - 1).0, 0);
        let (piece, side) = helter();
        let (x, z) = (side * OUT, SIDE_Z);
        let f = only(false, piece, side);
        let low = all(&f).map(|v| v.pos[1]).fold(f32::MAX, f32::min);
        let reach = CORE + LIP;
        for (a, b) in [(-1.0f32, -1.0f32), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0), (0.0, 0.0)] {
            assert!(low < at(piece, x + a * reach, z + b * reach), "{low}");
        }
        // Every part's top is clear of the bank under it.
        let base = [-1.0f32, 0.0, 1.0].iter().flat_map(|a| [-1.0f32, 0.0, 1.0].map(|b| at(piece, x + a * reach, z + b * reach))).fold(f32::MIN, f32::max);
        assert!((0..PARTS).all(|i| base + top(i) > at(piece, x + part(i).1[0], z + part(i).1[1])));
        // The roof narrows as it goes up, and the finial tops the carousel
        // and the tents.
        assert!(ROOF.windows(2).all(|w| w[1].0 < w[0].0));
        let peak = all(&f).map(|v| v.pos[1]).fold(f32::MIN, f32::max);
        assert!(peak > base + TALL + 5.0, "{peak}");
    }

    #[test]
    fn the_riders_wait_at_rest_and_ride_down_in_threes_in_a_drop() {
        assert_eq!(riders(false), [None; 3]);
        let on: Vec<usize> = riders(true).iter().map(|r| r.unwrap()).collect();
        // One high, one half way, one near the foot, spread down the slide,
        // all on the side facing the player.
        assert!(on.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] >= PARTS / 3));
        assert!(top(on[0]) > TALL * 0.75 && top(on[2]) < TALL * 0.3);
        assert!(on.iter().all(|&i| part(i).0 == 0), "{on:?}");
        // In a drop the bulbs and the finial light up; at rest nothing glows.
        let (piece, side) = helter();
        let (plain, lit) = (only(false, piece, side), only(true, piece, side));
        assert_eq!(count(&plain, Mat::Glow), 0);
        let seen = (0..PARTS).filter(|&i| matches!(part(i).0, 0) || part(i).0 == if side < 0.0 { 1 } else { 3 }).count();
        assert!(seen >= 12, "{seen} bulbs");
        assert!(count(&lit, Mat::Glow) >= 6 * (seen + 1));
        // The riders do not make the drop much dearer to draw.
        assert!(lit.front.len() + lit.back.len() <= plain.front.len() + plain.back.len() + 3 * 12);
    }
}
