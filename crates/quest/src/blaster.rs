//! The guns' voxel models (GAME_DESIGN §7 Rewards, `profile::BLASTERS`).
//!
//! Drawing only. Every model has the same barrel on the aim line, the same
//! muzzle and the same rear post, so they aim and answer a shot alike.

/// Side view, muzzle on the left, one voxel thick.
type Layer = [&'static [u8; COLS]; ROWS];

pub const ROWS: usize = 8;
pub const COLS: usize = 15;
/// The row on the aim line, and the barrel's length in voxels.
pub const AXIS: usize = 2;
pub const BARREL: usize = 9;

/// `c` the glowing barrel, `s` a strip in the hand colour, `d` dark and `w`
/// light metal, `t` the model's own trim. `m`, only in `sides`, is the rear
/// post on the outer side; it matches the target side mark.
pub struct Model {
    pub middle: Layer,
    /// Both outer layers.
    pub sides: Layer,
    pub dark: [f32; 3],
    pub light: [f32; 3],
    pub trim: [f32; 3],
}

const DARK: [f32; 3] = [0.09, 0.10, 0.14];
const LIGHT: [f32; 3] = [0.2, 0.22, 0.28];

/// In the order of `profile::BLASTERS`.
pub const MODELS: [Model; 8] = [
    // PULSE
    Model {
        middle: [
            b"         d     ",
            b"  ddddddwwwwww ",
            b"cccccccccwwwwww",
            b" dddddddwwwwwww",
            b"         wwwww ",
            b"         d ww  ",
            b"         ddww  ",
            b"           www ",
        ],
        sides: [
            b"             m ",
            b"        wwwwww ",
            b"         wwwwww",
            b"        wsssssw",
            b"         wwwww ",
            b"           ww  ",
            b"           ww  ",
            b"           www ",
        ],
        dark: DARK,
        light: LIGHT,
        trim: LIGHT,
    },
    // DRUM: a fat magazine hangs under a short body.
    Model {
        middle: [
            b"          dd   ",
            b"       dwwwwww ",
            b"cccccccccwwwwww",
            b"  ddd dttttdwww",
            b"      tttttt w ",
            b"      tttttt ww",
            b"       tttt  ww",
            b"             ww",
        ],
        sides: [
            b"             m ",
            b"         wwwww ",
            b"         wwwwww",
            b"       ttttssww",
            b"      t dd t w ",
            b"      t dd t ww",
            b"       tttt  ww",
            b"               ",
        ],
        dark: DARK,
        light: [0.21, 0.21, 0.22],
        trim: [0.30, 0.22, 0.12],
    },
    // RAIL: two long rails beside the barrel, open between.
    Model {
        middle: [
            b"               ",
            b"        ddwwww ",
            b"cccccccccwwwwww",
            b"        wwwwwww",
            b"         dwwww ",
            b"         d ww  ",
            b"         ddww  ",
            b"           www ",
        ],
        sides: [
            b"             m ",
            b"         ttttt ",
            b"tttdttdttwwwwww",
            b"        wsssssw",
            b"         dwwww ",
            b"           ww  ",
            b"           ww  ",
            b"           www ",
        ],
        dark: [0.06, 0.09, 0.13],
        light: [0.16, 0.23, 0.28],
        trim: [0.24, 0.34, 0.40],
    },
    // CAGE: four bars round the barrel, held by a hoop.
    Model {
        middle: [
            b"               ",
            b"  t    twwwwww ",
            b"cccccccccwwwwww",
            b"  t    twwwwww ",
            b"         dwww  ",
            b"         d ww  ",
            b"         ddww  ",
            b"           www ",
        ],
        sides: [
            b"             m ",
            b" tt  ttdwsssw  ",
            b"  t    twwwwwww",
            b" tttttttwsssww ",
            b"          www  ",
            b"           ww  ",
            b"           ww  ",
            b"           www ",
        ],
        dark: DARK,
        light: [0.24, 0.19, 0.16],
        trim: [0.34, 0.24, 0.15],
    },
    // FANG: a blade under the barrel.
    Model {
        middle: [
            b"          d    ",
            b"    d d dwwwww ",
            b"cccccccccwwwwww",
            b"  tttttttwwwwww",
            b"   ttttttdwwww ",
            b"     tttt  ww  ",
            b"       tt  www ",
            b"            www",
        ],
        sides: [
            b"             m ",
            b"         wwwww ",
            b"         wwwwww",
            b"       dsssssww",
            b"        ddwwww ",
            b"           ww  ",
            b"           www ",
            b"            www",
        ],
        dark: [0.11, 0.09, 0.15],
        light: [0.19, 0.17, 0.25],
        trim: [0.44, 0.45, 0.50],
    },
    // DRAGON: horns, an eye and a toothed jaw.
    Model {
        middle: [
            b"         t     ",
            b"  ddwwwwwwwwww ",
            b"cccccccccwwwwww",
            b"  t   t  wwwwww",
            b"  wwwwwwwwwwww ",
            b"      ddd  ww  ",
            b"           ww  ",
            b"           ww  ",
        ],
        sides: [
            b"           t m ",
            b"    d  wwswwtt ",
            b"        wwwwwwt",
            b"  t t   ssssssw",
            b"     dwwwwwww  ",
            b"           ww  ",
            b"           ww  ",
            b"           ww  ",
        ],
        dark: [0.07, 0.11, 0.11],
        light: [0.12, 0.24, 0.21],
        trim: [0.52, 0.46, 0.34],
    },
    // HELIX: three rings around the barrel, for a whole tour on Hard.
    Model {
        middle: [
            b"         d     ",
            b" t  t  t dwwww ",
            b"cccccccccwwwwww",
            b" t  t  t dwwwww",
            b"         wwwww ",
            b"           ww  ",
            b"          dww  ",
            b"           www ",
        ],
        sides: [
            b"             m ",
            b"         wwwww ",
            b" t  t  t  wwwww",
            b"         wsssss",
            b"         wwwww ",
            b"           ww  ",
            b"           ww  ",
            b"           www ",
        ],
        dark: DARK,
        light: [0.17, 0.20, 0.27],
        trim: [0.36, 0.62, 0.78],
    },
    // LAUREL: a wreath of leaves swept back along the barrel, for 40 medals.
    Model {
        middle: [
            b"          d    ",
            b"         dwwww ",
            b"cccccccccwwwwww",
            b"         wwwwww",
            b"         dwwww ",
            b"           ww  ",
            b"          dww  ",
            b"           www ",
        ],
        sides: [
            b" tt  tt  t   m ",
            b"  tt  tt tdwww ",
            b"          wwwww",
            b"  tt  tt twssss",
            b" tt  tt  t www ",
            b"           ww  ",
            b"           ww  ",
            b"           www ",
        ],
        dark: [0.10, 0.10, 0.08],
        light: [0.24, 0.22, 0.15],
        trim: [0.62, 0.56, 0.20],
    },
];

/// The model at `index` of `profile::BLASTERS`.
pub fn model(index: u8) -> &'static Model {
    MODELS.get(usize::from(index)).unwrap_or(&MODELS[0])
}

impl Model {
    /// Whether the middle voxel at (`row`, `col`) is boxed in on all six sides.
    pub fn hidden(&self, row: usize, col: usize) -> bool {
        let wide = |r: usize, c: usize| !matches!(self.sides[r][c], b' ' | b'm') && !matches!(self.middle[r][c], b' ' | b'c');
        wide(row, col) && row > 0 && row + 1 < ROWS && col > 0 && col + 1 < COLS && wide(row - 1, col) && wide(row + 1, col) && wide(row, col - 1) && wide(row, col + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_blaster_has_a_model_with_the_same_barrel_and_post() {
        assert_eq!(MODELS.len(), pulsefire_game::profile::BLASTERS.len());
        let cells = |l: &Layer, v: u8| l.iter().flat_map(|r| r.iter()).filter(|c| **c == v).count();
        for (i, m) in MODELS.iter().enumerate() {
            assert!(m.middle[AXIS].starts_with(&[b'c'; BARREL]), "model {i}");
            assert_eq!((cells(&m.middle, b'c'), cells(&m.sides, b'c')), (BARREL, 0), "model {i}");
            assert_eq!((cells(&m.middle, b'm'), cells(&m.sides, b'm'), m.sides[0][13]), (0, 1, b'm'), "model {i}");
            assert!(cells(&m.sides, b's') >= 2, "model {i} shows the hand's colour from outside");
            for l in [&m.middle, &m.sides] {
                assert!(l.iter().flat_map(|r| r.iter()).all(|c| b" cswdtm".contains(c)), "model {i}");
            }
        }
    }

    #[test]
    fn models_are_told_apart_by_shape_not_only_by_tone() {
        let solid = |m: &Model, r: usize, c: usize| m.middle[r][c] != b' ' || !matches!(m.sides[r][c], b' ' | b'm');
        for (i, a) in MODELS.iter().enumerate() {
            for (j, b) in MODELS.iter().enumerate().skip(i + 1) {
                let outline = (0..ROWS * COLS).filter(|k| solid(a, k / COLS, k % COLS) != solid(b, k / COLS, k % COLS)).count();
                let depth = (0..ROWS * COLS).filter(|k| (a.sides[k / COLS][k % COLS] == b' ') != (b.sides[k / COLS][k % COLS] == b' ')).count();
                assert!(outline + depth >= 15, "{i} and {j}: {outline} + {depth}");
            }
        }
    }
}
