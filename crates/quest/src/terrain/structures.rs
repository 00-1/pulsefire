//! What was built along the way: a gate over it every eight bars, towers and
//! viaducts beside it, ruins and bridges in the valley,
//! First Light's abbey, Glasswork's crystal towers, Ember Relay's forge,
//! Static Bloom's garden, Lantern Drift's pagoda and covered bridge (`paddies`),
//! Copper Circuit's coil towers, power station and cable bridge (`substation`),
//! Second Wind's lighthouse and jetty (`harbour`), tower mill whose sails
//! open in drops (`mill`) and lookout whose windsock and flags fly out in
//! drops (`lookout`), Salt Radio's relay mast
//! (`relay`), Moth Parade's great lamp with its moths (`lamp`) and bandstand
//! whose lamps and valance light in drops (`bandstand`), Parallax
//! Engine's signal box and bracket signal (`signal`) and pithead whose cages
//! pass each other in drops (`pithead`) and water tower whose crane swings
//! out and pours in drops (`tank`), Undertow's wreck with its
//! bow dragged down (`wreck`) and giant clam that gapes in drops (`clam`),
//! and Night Courier's railway (`city`), clock tower stopped at midnight
//! in drops (`clock`), block of flats whose neon sign climbs (`flats`) and
//! gasholder whose bell rises in drops (`gasholder`), and Tin Carousel's
//! carousel whose horses rise and fall in threes in drops (`carousel`),
//! roller coaster whose train crests its lift in drops (`coaster`) and
//! helter-skelter whose three riders come down in drops (`helter`).
//!
//! A gate stands on a bar line, so the player passes under it on a downbeat.
//! Nothing here enters the targets' space: gates are above [`FIELD_SKY`],
//! what is in the valley ends at [`FIELD_TOP`], the rest stands beyond
//! [`FIELD_X`].

use super::*;

mod abbey;
mod bandstand;
mod carousel;
mod clam;
mod coaster;
mod city;
mod clock;
mod flats;
mod forge;
mod garden;
mod gasholder;
mod glass;
mod harbour;
mod helter;
mod lamp;
mod lookout;
mod mill;
mod paddies;
mod pithead;
mod relay;
mod signal;
#[cfg(test)]
mod sightlines;
mod substation;
mod tank;
mod wreck;

pub(super) use paddies::lantern_x;

/// Targets stay below this, so a gate may cross the way above it.
pub(super) const FIELD_SKY: f32 = 15.0;
/// The piece with the gate, the one with the bridge, and how far in they are:
/// the bar line in the middle of a piece.
const GATE: usize = 1;
const BRIDGE: usize = 3;
const MID: f32 = PIECE_M as f32 / 2.0;
/// Where the things beside the way stand.
const SIDE_X: f32 = 26.0;
const SIDE_Z: f32 = 6.5;

#[derive(Clone, Copy, PartialEq)]
enum Gate {
    /// Two great legs, a lintel on corbels.
    Stone,
    /// Two posts and two beams.
    Torii,
    /// Steelwork with lamps.
    Truss,
    /// Many blocks in a curve: ribs, boughs, crystal, a string of lamps.
    Curve { thick: f32, body: Mat, tip: Mat, every: i32 },
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Abbey,
    Bandstand,
    Clam,
    Crystal,
    Forge,
    Garden,
    Paddies,
    Substation,
    Lighthouse,
    Lamp,
    Lookout,
    Mill,
    Relay,
    Signal,
    Pithead,
    Tank,
    Wreck,
    Clock,
    Flats,
    Gasholder,
    Carousel,
    Coaster,
    Helter,
    Tower,
    Stack,
    Temple,
    Viaduct,
}

fn gate(theme: usize) -> Gate {
    match theme {
        1 => Gate::Curve { thick: 1.8, body: Mat::Leaf, tip: Mat::Glow, every: 4 },
        3 => Gate::Curve { thick: 1.2, body: Mat::Leaf, tip: Mat::Pale, every: 3 },
        6 => Gate::Curve { thick: 1.4, body: Mat::Pale, tip: Mat::Glow, every: 8 },
        8 => Gate::Curve { thick: 1.6, body: Mat::Dark, tip: Mat::Leaf, every: 2 },
        12 => Gate::Curve { thick: 0.7, body: Mat::Pale, tip: Mat::Glow, every: 2 },
        4 => Gate::Torii,
        5 | 7 | 11 => Gate::Truss,
        _ => Gate::Stone,
    }
}

/// What stands beside the way: on piece 0 left, 2 right and 3 left.
fn sides(theme: usize) -> [Side; 3] {
    use Side::*;
    match theme {
        0 => [Abbey, Abbey, Stack],
        1 => [Crystal; 3],
        2 => [Forge; 3],
        3 => [Garden; 3],
        4 => [Paddies; 3],
        5 => [Substation; 3],
        6 => [Wreck, Clam, Tower],
        7 => [Signal, Tank, Pithead],
        8 => [Lamp, Bandstand, Temple],
        9 => [Relay, Viaduct, Stack],
        10 => [Mill, Lighthouse, Lookout],
        11 => [Clock, Gasholder, Flats],
        12 => [Carousel, Coaster, Helter],
        _ => [Tower, Viaduct, Tower],
    }
}

/// The side structure of a piece: what, and on which side.
fn side_of(theme: usize, piece: usize) -> Option<(Side, f32)> {
    let s = sides(theme);
    match piece {
        0 => Some((s[0], -1.0)),
        2 => Some((s[1], 1.0)),
        3 => Some((s[2], -1.0)),
        _ => None,
    }
}

/// Whether a structure stands at (`x`, `z`) of a piece, so that no tree does.
pub(super) fn taken(theme: usize, piece: usize, x: f32, z: f32) -> bool {
    if city::taken(theme, x) || harbour::taken(theme, piece, x, z) {
        return true;
    }
    if piece == GATE && x.abs() > 14.0 && (z - MID).abs() < 3.5 {
        return true;
    }
    if piece == BRIDGE && x.abs() < FIELD_X && (z - MID).abs() < 2.5 {
        return true;
    }
    side_of(theme, piece).is_some_and(|(kind, side)| match kind {
        Side::Abbey | Side::Crystal | Side::Forge | Side::Garden | Side::Paddies => x * side >= FIELD_X,
        // Leave room at the foot of the mesas for scrub and cable drums.
        Side::Substation => x * side >= substation::BANK,
        Side::Relay => relay::taken(x, z, side),
        Side::Lamp => lamp::taken(x, z, side),
        Side::Bandstand => bandstand::taken(x, z, side),
        Side::Mill => mill::taken(x, z, side),
        Side::Lookout => lookout::taken(x, z, side),
        Side::Signal => signal::taken(x, z, side),
        Side::Pithead => pithead::taken(x, z, side),
        Side::Tank => tank::taken(x, z, side),
        Side::Wreck => wreck::taken(x, z, side),
        Side::Clam => clam::taken(x, z, side),
        Side::Clock => clock::taken(x, z, side),
        Side::Flats => flats::taken(x, z, side),
        Side::Gasholder => gasholder::taken(x, z, side),
        Side::Carousel => carousel::taken(x, z, side),
        Side::Coaster => coaster::taken(x, side),
        Side::Helter => helter::taken(x, z, side),
        _ => x * side > SIDE_X - 5.0 && (kind == Side::Viaduct || (z - SIDE_Z).abs() < 5.5),
    })
}

/// Walls and their dressing.
fn wall(theme: usize) -> (Mat, Mat) {
    match theme {
        1 => (Mat::Rock, Mat::Leaf),
        5 => (Mat::Dark, Mat::Turf),
        6 | 9 => (Mat::Rock, Mat::Pale),
        _ => (Mat::Dark, Mat::Pale),
    }
}

impl Faces {
    pub(super) fn structures(&mut self, theme: usize, piece: usize) {
        if piece == GATE {
            self.gate(theme);
        }
        if piece == BRIDGE {
            self.bridge(theme);
        }
        if let Some((kind, side)) = side_of(theme, piece) {
            self.beside(theme, piece, kind, side);
        }
        if theme == city::THEME {
            self.railway(piece);
        }
        if theme == harbour::THEME {
            self.harbour(piece);
        }
        for k in 0..4 {
            self.ruin(theme, piece, k);
        }
    }

    /// An upright block resting on the bank or a wider block. Its bottom is hidden
    /// and its top is above the platform’s sightline.
    fn course(&mut self, [x, z]: [f32; 2], [w, d]: [f32; 2], y: [f32; 2], mat: Mat) {
        let xs = [x - w / 2.0, x + w / 2.0];
        let zs = [z - d / 2.0, z + d / 2.0];
        self.along(x - x.signum() * w / 2.0, y, zs, -x.signum(), mat);
        self.across(xs, y, zs[1], 1.0, mat);
        self.across(xs, y, zs[0], -1.0, mat);
    }

    fn gate(&mut self, theme: usize) {
        let (body, trim) = wall(theme);
        let z = MID;
        let sky = FIELD_SKY;
        match gate(theme) {
            Gate::Stone => {
                for s in [-1.0f32, 1.0] {
                    self.block([s * 19.0, 3.5, z], [3.6, 23.0, 3.0], body);
                    self.block([s * 19.0, 4.0, z], [4.0, 1.0, 3.4], trim);
                    self.block([s * 18.9, sky + 0.5, z], [3.8, 1.0, 3.4], trim);
                    self.block([s * 15.5, sky + 1.5, z], [3.4, 2.0, 2.6], body);
                    self.block([s * 11.5, sky + 2.6, z], [5.0, 1.6, 2.4], body);
                    self.block([s * 19.0, 8.0, z + 1.55], [0.4, 2.4, 0.1], Mat::Glow);
                }
                self.block([0.0, sky + 4.2, z], [41.0, 1.8, 2.8], body);
                self.block([-9.0, sky + 5.6, z], [16.0, 1.0, 2.2], trim);
                self.block([0.0, sky + 2.6, z], [1.2, 1.6, 2.9], Mat::Glow);
            }
            Gate::Torii => {
                for s in [-1.0f32, 1.0] {
                    self.block([s * 18.2, 4.5, z], [1.6, 25.0, 1.6], Mat::Leaf);
                    self.block([s * 18.2, -1.0, z], [2.2, 3.0, 2.2], Mat::Dark);
                    self.block([s * 21.5, sky + 4.0, z], [3.0, 1.4, 2.4], Mat::Dark);
                }
                self.block([0.0, sky + 0.8, z], [38.0, 1.2, 1.2], Mat::Leaf);
                self.block([0.0, sky + 3.4, z], [41.0, 1.4, 2.4], Mat::Dark);
                self.block([0.0, sky + 2.1, z], [2.0, 1.6, 0.8], Mat::Glow);
                for x in [-12.0, -6.0, 6.0, 12.0] {
                    self.block([x, sky + 2.1, z], [0.8, 1.4, 0.8], Mat::Pale);
                }
            }
            Gate::Truss => {
                for s in [-1.0f32, 1.0] {
                    for dz in [-1.4, 1.4] {
                        self.block([s * 18.4, 4.0, z + dz], [0.8, 24.0, 0.8], body);
                    }
                    for j in 0..4 {
                        self.block([s * 18.4, -2.0 + 4.5 * j as f32, z], [1.0, 0.5, 3.4], trim);
                    }
                }
                self.block([0.0, sky + 0.4, z], [38.0, 0.6, 3.4], body);
                self.block([0.0, sky + 3.2, z], [38.0, 0.6, 2.4], body);
                for j in 0..9 {
                    let x = 4.2 * (j - 4) as f32;
                    self.block([x, sky + 1.8, z], [0.5, 2.4, 2.0], trim);
                    if j % 2 == 0 {
                        self.block([x + 2.1, sky + 1.6, z + 1.2], [1.6, 0.8, 0.2], Mat::Glow);
                    }
                }
            }
            Gate::Curve { thick, body, tip, every } => {
                // Up beside the way, and over it in an arc. What hangs from
                // the arc stays above the targets too.
                for s in [-1.0f32, 1.0] {
                    for j in 0..5 {
                        let lean = 1.6 * (j as f32 / 4.0 - 0.5).powi(2);
                        let w = thick * (1.6 - 0.12 * j as f32);
                        self.block([s * (18.6 + thick * 0.6 + lean), -5.0 + 4.6 * j as f32, z], [w, 4.8, w], body);
                    }
                }
                let n = 14;
                for j in 0..=n {
                    let u = j as f32 / n as f32 * 2.0 - 1.0;
                    let y = sky + thick + 0.6 + 5.0 * (1.0 - u * u);
                    let w = 38.0 / n as f32 + 0.3;
                    self.block([19.0 * u, y, z], [w, thick + 0.5 * (1.0 - u.abs()), thick], body);
                    if j % every == every / 2 {
                        self.block([19.0 * u, y - thick * 0.5 - 0.25, z + 0.2], [thick * 0.8, 0.7, thick * 0.9], tip);
                    }
                }
            }
        }
    }

    /// A low bridge over the valley, deck level with the highest bushes.
    fn bridge(&mut self, theme: usize) {
        let (body, trim) = wall(theme);
        self.block([0.0, FIELD_TOP - 0.45, MID], [33.8, 0.4, 2.4], trim);
        for j in 0..5 {
            let x = 7.4 * (j - 2) as f32;
            self.block([x, FIELD_TOP - 1.7, MID], [1.4, 2.4, 2.0], body);
            self.block([x, FIELD_TOP - 0.15, MID + 1.0], [0.5, 0.3, 0.3], Mat::Glow);
        }
        // The far rail, in parts.
        for j in 0..4 {
            self.block([7.4 * j as f32 - 11.1, FIELD_TOP - 0.15, MID + 1.05], [5.4, 0.3, 0.2], body);
        }
    }

    fn beside(&mut self, theme: usize, piece: usize, kind: Side, side: f32) {
        let r = |salt: i32| rnd(piece as i32, salt, 2000 + theme as i32);
        let (body, trim) = wall(theme);
        let x = side * SIDE_X;
        let z = SIDE_Z;
        let ground = |x: f32, z: f32| {
            let h = column(theme, &land(theme), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32).0;
            FLOOR + h as f32
        };
        let y = ground(x, z);
        match kind {
            Side::Abbey => self.abbey(side),
            Side::Crystal => self.crystals(piece, side),
            Side::Forge => self.forge(piece, side),
            Side::Garden => self.garden(piece, side),
            Side::Paddies => self.paddies(piece),
            Side::Substation => self.substation(piece),
            Side::Lighthouse => self.lighthouse(piece, side),
            Side::Relay => self.relay(piece, side),
            Side::Lamp => self.lamp(piece, side),
            Side::Bandstand => self.bandstand(piece, side),
            Side::Mill => self.mill(piece, side),
            Side::Lookout => self.lookout(piece, side),
            Side::Signal => self.signal(piece, side),
            Side::Pithead => self.pithead(piece, side),
            Side::Tank => self.tank(piece, side),
            Side::Wreck => self.wreck(piece, side),
            Side::Clam => self.clam(piece, side),
            Side::Clock => self.clock(piece, side),
            Side::Flats => self.flats(piece, side),
            Side::Gasholder => self.gasholder(piece, side),
            Side::Carousel => self.carousel(piece, side),
            Side::Coaster => self.coaster(piece, side),
            Side::Helter => self.helter(piece, side),
            // A ruined keep: battlements, one corner fallen, slits of light.
            Side::Tower => {
                let h = 11.0 + (4.0 * r(1)).round();
                self.block([x, y + h / 2.0 - 1.0, z], [4.6, h + 2.0, 4.6], body);
                self.block([x, y + h * 0.45, z], [5.2, 0.5, 5.2], trim);
                self.block([x, y + h, z], [5.4, 0.8, 5.4], trim);
                for (j, (dx, dz)) in [(-2.1, 2.1), (0.0, 2.1), (2.1, 2.1), (-side * 2.1, 0.0), (-side * 2.1, -2.1)].into_iter().enumerate() {
                    let up = 1.0 + 1.6 * r(10 + j as i32);
                    self.block([x + dx, y + h + 0.4 + up / 2.0, z + dz], [1.1, up, 1.1], body);
                }
                for j in 0..3 {
                    let up = y + h * (0.2 + 0.27 * j as f32);
                    self.across([x - 0.9, x - 0.55], [up, up + 1.1], z + 2.32, 1.0, Mat::Glow);
                    if self.drop || j == 1 {
                        self.across([x + 0.6, x + 0.95], [up, up + 1.1], z + 2.32, 1.0, Mat::Glow);
                    }
                    self.along(x - side * 2.32, [up, up + 1.1], [z - 0.2, z + 0.2], -side, Mat::Glow);
                }
                // The wall it once was part of.
                for j in 0..3 {
                    let up = 4.6 - 1.3 * j as f32 + r(20 + j);
                    self.block([x + side * 0.6, y + up / 2.0 - 1.0, z + 3.3 + 1.6 * j as f32], [1.4, up + 2.0, 1.7], body);
                }
            }
            // Boulders on one another, the widest near the top.
            Side::Stack => {
                let mut up = y - 1.0;
                for (j, w) in [5.0, 3.4, 2.6, 4.4, 3.0].into_iter().enumerate() {
                    let h = 2.0 + 1.8 * r(1 + j as i32);
                    let (dx, dz) = (r(10 + j as i32) - 0.5, r(20 + j as i32) - 0.5);
                    self.block([x + dx, up + h / 2.0, z + dz], [w, h, w * (0.8 + 0.3 * r(30 + j as i32))], if j == 2 { Mat::Deep } else { Mat::Rock });
                    up += h;
                }
                self.block([x, up + 0.2, z], [2.2, 0.4, 2.0], land(theme).cap.1);
                self.block([x - side * 2.0, y + 2.4, z + 1.0], [0.5, 1.2, 0.5], Mat::Glow);
            }
            // Columns on steps under what is left of a roof.
            Side::Temple => {
                self.block([x, y - 0.2, z], [8.0, 1.8, 8.6], body);
                self.block([x, y + 1.0, z], [7.0, 0.6, 7.6], trim);
                for (j, (dx, dz)) in [(-2.8, 3.0), (0.0, 3.0), (2.8, 3.0), (-side * 2.8, 0.0), (-side * 2.8, -3.0)].into_iter().enumerate() {
                    let h = if j == 1 { 3.0 } else { 6.0 };
                    self.block([x + dx, y + 1.3 + h / 2.0, z + dz], [0.9, h, 0.9], Mat::Pale);
                }
                self.block([x, y + 3.4, z - 0.6], [1.4, 3.4, 1.4], Mat::Glow);
                self.block([x - side * 2.8, y + 7.8, z], [1.8, 1.0, 8.0], trim);
                self.block([x - 1.9, y + 7.8, z + 3.0], [3.4, 1.0, 1.8], trim);
                self.block([x - side * 2.2, y + 8.8, z - 0.8], [3.0, 1.0, 5.4], body);
            }
            // A raised way along the whole piece, on three arches.
            Side::Viaduct => {
                let top = y + 8.0;
                self.block([x, top, MID], [3.2, 1.2, PIECE_M as f32], body);
                self.block([x - side * 1.7, top + 0.9, MID], [0.4, 0.6, PIECE_M as f32], trim);
                for j in 0..3 {
                    let z = 4.0 + 8.0 * j as f32;
                    let foot = ground(x, z).min(y) - 1.0;
                    self.block([x, (foot + top) / 2.0, z], [2.4, top - foot, 1.8], body);
                    self.block([x, top - 1.2, z], [2.8, 1.2, 4.6], body);
                    self.block([x - side * 1.75, top + 0.2, z], [0.3, 0.5, 0.9], Mat::Glow);
                }
            }
        }
    }

    /// Something broken in the valley: walls, columns, a heap of stones.
    fn ruin(&mut self, theme: usize, piece: usize, k: i32) {
        let r = |salt: i32| rnd(k + 8 * piece as i32, salt, 3000 + theme as i32);
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let x = side * (5.0 + (8.0 * r(1)).floor());
        // Clear of the bar lines, where the gate and the bridge are.
        let z = if k < 2 { 5.0 } else { 18.5 } + (3.0 * r(2)).floor() - 1.0;
        let (h, m) = column(theme, &land(theme), (x + HALF as f32) as i32, piece as i32 * PIECE_M + z as i32);
        let y = FLOOR + h as f32;
        let room = (FIELD_TOP - y).min(2.8);
        if m == Mat::Flow || room < 1.2 {
            return;
        }
        let (body, trim) = wall(theme);
        match (r(3) * 3.0) as i32 {
            0 => {
                for j in 0..4 {
                    let up = room * (1.0 - 0.22 * j as f32) * (0.8 + 0.2 * r(10 + j));
                    self.block([x + side * (j as f32 - 1.5), y + up / 2.0, z], [1.0, up, 0.8], body);
                }
                let up = room * 0.7;
                self.block([x - side * 1.6, y + up / 2.0, z + 1.4], [0.8, up, 2.0], body);
                self.block([x - side * 1.5, y + room * 0.9, z + 0.45], [0.5, 0.3, 0.1], Mat::Glow);
            }
            1 => {
                for j in 0..3 {
                    let up = room * [1.0, 0.55, 0.85][j as usize];
                    self.block([x + 1.8 * (j - 1) as f32, y + up / 2.0, z], [0.7, up, 0.7], trim);
                    self.block([x + 1.8 * (j - 1) as f32, y + 0.15, z], [1.1, 0.3, 1.1], body);
                }
                // One lies where it fell.
                self.block([x, y + 0.3, z + 1.6], [2.8, 0.6, 0.6], trim);
            }
            _ => {
                self.block([x, y + room * 0.3, z], [2.6, room * 0.6, 2.0], Mat::Rock);
                self.block([x + 0.4 * side, y + room * 0.75, z - 0.3], [1.4, room * 0.4, 1.2], Mat::Rock);
                self.block([x - 1.7 * side, y + 0.4, z + 0.8], [1.0, 0.8, 1.0], Mat::Deep);
            }
        }
    }
}
