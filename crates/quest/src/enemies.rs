//! The creatures and machines that targets are drawn as (GAME_DESIGN §2).
//! Drawing only: the judge knows spheres.
//!
//! Each is a small picture in letters, blown up into voxels: thicker the
//! further a cell is from the outline. Body and limbs are meshes built once at
//! start, so an enemy costs one to three instances and animates by moving them.
//! The body is in the hand's colour, the trim in one of the biome's. What says
//! how to shoot it (colour, side marks, ring) is drawn over this by `game.rs`.

use crate::game::{Instance, Scene};
use crate::math::{self, Quat};
use crate::mesh::{MeshId, Vertex, BASE_MESHES};
use std::f32::consts::{PI, TAU};

mod bloom;
mod circuit;
mod courier;
mod downs;
mod forge;
mod glass_rays;
mod paddy;
mod parade;
mod parallax;
mod salt;
mod tin;
mod undertow;

/// What a voxel is made of. Carried to `scene.vert` as the length of its
/// normal; 1 is every other mesh's plain colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Body = 2,
    Trim = 3,
    Dark = 4,
    Hot = 5,
    Shade = 6,
}

fn tone(c: u8) -> Option<Tone> {
    Some(match c {
        b'b' => Tone::Body,
        b't' => Tone::Trim,
        b'd' => Tone::Dark,
        b'h' => Tone::Hot,
        b's' => Tone::Shade,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Species {
    Moth,
    Jelly,
    Crab,
    Beetle,
    Fish,
    Drone,
    Lantern,
    Watcher,
    Owl,
    Gearbot,
    Hopper,
    Sprout,
    /// The small one: bursts and what a splitter leaves.
    Mite,
    Skate,
    Stingray,
    Manta,
    CrownRay,
    Crucible,
    Stamper,
    Bellows,
    Furnace,
    Windup,
    Pony,
    Drum,
    Carousel,
    Tulip,
    Bumblebee,
    Dandelion,
    Sunflower,
    Cat,
    Pigeon,
    Signal,
    Tram,
    Tadpole,
    Dragonfly,
    Boatman,
    Bullfrog,
    Coil,
    Dynamo,
    Relay,
    Breaker,
    Anglerfish,
    Squid,
    SeaTurtle,
    Pufferfish,
    Semaphore,
    Boiler,
    Flywheel,
    Locomotive,
    LunaMoth,
    HawkMoth,
    PlumeMoth,
    AtlasMoth,
    SnowHare,
    Ptarmigan,
    ArcticFox,
    Radio,
    Gull,
    Kite,
    Sheep,
    Windmill,
}

pub const SPECIES: usize = 61;
pub const ALL: [Species; SPECIES] = {
    use Species::*;
    [
        Moth, Jelly, Crab, Beetle, Fish, Drone, Lantern, Watcher, Owl, Gearbot, Hopper, Sprout, Mite,
        Skate, Stingray, Manta, CrownRay,
        Crucible, Stamper, Bellows, Furnace,
        Windup, Pony, Drum, Carousel,
        Tulip, Bumblebee, Dandelion, Sunflower,
        Cat, Pigeon, Signal, Tram,
        Tadpole, Dragonfly, Boatman, Bullfrog,
        Coil, Dynamo, Relay, Breaker,
        Anglerfish, Squid, SeaTurtle, Pufferfish,
        Semaphore, Boiler, Flywheel, Locomotive,
        LunaMoth, HawkMoth, PlumeMoth, AtlasMoth,
        SnowHare, Ptarmigan, ArcticFox, Radio,
        Gull, Kite, Sheep, Windmill,
    ]
};

/// Left half of each body with the middle column, top row first.
const BODIES: [&[&str]; SPECIES] = [
    &["t....", ".t...", "..bbb", ".bbbb", ".ddbb", ".dhbb", ".bbbb", "..ttt", "..bbb", "...tt"],
    &["...bb", "..bbb", ".bbtb", "bbbbb", "bdhbb", "bddbb", "bbbbb", "tstst", "t.t.t", "..t.."],
    &[".h...", ".b...", "..bbb", ".bbbb", "bbtbt", "bdhbb", "bddbb", "bbbbb", "t.t.t", "t..t."],
    &["..t..", "..ttt", "..bbb", ".bdhb", ".bbbb", "tttbs", "tttts", "tttts", ".ttts", "..tts"],
    &["...tt", "..bbb", ".bbbb", "bddbb", "bdhbb", "bbbbb", ".bbtt", "..ttt", "...bb"],
    &["....h", "...tt", ".bbbb", "bbbbb", "bdddd", "bdhhd", "bbbbb", ".tttt", "..t.."],
    &["....t", "..ttt", ".bbbb", ".bhhh", ".bhdh", ".bhhh", ".bbbb", "..ttt", "...t."],
    &["..bbb", ".bbbb", "bbbhh", "bbhdd", "bbhdd", "bbbhh", ".bbbb", "..sss"],
    &[".t...", ".bbbb", "bhhbb", "bhdbt", "bhhbt", "bbbbb", ".bsbs", ".bbsb", "..t.."],
    &["....h", ".tttt", ".bbbb", ".bddb", ".bdhb", ".bbbb", ".bsss", ".tttt", ".t..."],
    &[".bb..", "bhdb.", "bhdbb", "bbbbb", "bssss", "bbttt", ".bttt", "tb.bb", "tt..."],
    &["..t.t", "...tt", "..bbb", ".bbbb", ".bdhb", ".bddb", ".bbss", "..bbb", "...tt"],
    &[".t..", "..bb", ".bbb", "bdhb", "bddb", ".bbb", ".t.t"],
    glass_rays::SKATE,
    glass_rays::STINGRAY,
    glass_rays::MANTA,
    glass_rays::CROWN,
    forge::CRUCIBLE,
    forge::STAMPER,
    forge::BELLOWS,
    forge::FURNACE,
    tin::WINDUP,
    tin::PONY,
    tin::DRUM,
    tin::CAROUSEL,
    bloom::TULIP,
    bloom::BUMBLEBEE,
    bloom::DANDELION,
    bloom::SUNFLOWER,
    courier::CAT,
    courier::PIGEON,
    courier::SIGNAL,
    courier::TRAM,
    paddy::TADPOLE,
    paddy::DRAGONFLY,
    paddy::BOATMAN,
    paddy::BULLFROG,
    circuit::COIL,
    circuit::DYNAMO,
    circuit::RELAY,
    circuit::BREAKER,
    undertow::ANGLERFISH,
    undertow::SQUID,
    undertow::SEA_TURTLE,
    undertow::PUFFERFISH,
    parallax::SEMAPHORE,
    parallax::BOILER,
    parallax::FLYWHEEL,
    parallax::LOCOMOTIVE,
    parade::LUNA,
    parade::HAWK,
    parade::PLUME,
    parade::ATLAS,
    salt::HARE,
    salt::PTARMIGAN,
    salt::FOX,
    salt::RADIO,
    downs::GULL,
    downs::KITE,
    downs::SHEEP,
    downs::WINDMILL,
];

/// A moving part: a flat picture whose left column is the joint. A `whole`
/// one is the left half of something that turns about its middle.
struct Part {
    rows: &'static [&'static str],
    whole: bool,
}

const WING: usize = 0;
const CLAW: usize = 1;
const FIN: usize = 2;
const LEG: usize = 3;
const ROTOR: usize = 4;
const COG: usize = 5;
const LEAF: usize = 6;
const SAIL: usize = 7;
const HAMMER: usize = 8;
const FOLDS: usize = 9;
const PRESS: usize = 10;
const KEY: usize = 11;
const RIDERS: usize = 12;
const PETAL: usize = 13;
const BEE_WING: usize = 14;
const COROLLA: usize = 15;
const TAIL: usize = 16;
const PINION: usize = 17;
const PANTOGRAPH: usize = 18;
const DOUBLE_WING: usize = 19;
const PADDLE: usize = 20;
const PLUNGER: usize = 21;
const POLES: usize = 22;
const ARM: usize = 23;
const BLADE: usize = 24;
const TENTACLE: usize = 25;
const FLIPPER: usize = 26;
const FLAG: usize = 27;
const SPOKES: usize = 28;
const ROD: usize = 29;
const LUNA_WING: usize = 30;
const PLUME_WING: usize = 31;
const ATLAS_WING: usize = 32;
const EAR: usize = 33;
const GROUSE_WING: usize = 34;
const AERIAL: usize = 35;
const GULL_WING: usize = 36;
const KITE_TAIL: usize = 37;
const SAILS: usize = 38;
const PARTS: [Part; 39] = [
    Part { rows: &[".tt.", "tttt", "tbtt", "tttt", "ttt.", ".tt.", ".t.."], whole: false },
    Part { rows: &["..b.b", "..bbb", "bbbb.", "...b."], whole: false },
    Part { rows: &["..t", "ttt", "tst", "ttt", "..t"], whole: false },
    Part { rows: &["tt.", "..t", "tt.", "..t"], whole: false },
    Part { rows: &["tthh"], whole: true },
    Part { rows: &["...tt", ".t.tt", "..ttt", "ttt..", "ttt..", "ttt..", "..ttt", ".t.tt", "...tt"], whole: true },
    Part { rows: &[".tt", "ttt", "tt."], whole: false },
    Part { rows: glass_rays::SAIL, whole: false },
    Part { rows: forge::HAMMER, whole: false },
    Part { rows: forge::FOLDS, whole: true },
    Part { rows: forge::PRESS, whole: true },
    Part { rows: tin::KEY, whole: true },
    Part { rows: tin::RIDERS, whole: true },
    Part { rows: bloom::PETAL, whole: false },
    Part { rows: bloom::BEE_WING, whole: false },
    Part { rows: bloom::COROLLA, whole: true },
    Part { rows: courier::TAIL, whole: false },
    Part { rows: courier::PINION, whole: false },
    Part { rows: courier::PANTOGRAPH, whole: true },
    Part { rows: paddy::WINGS, whole: false },
    Part { rows: paddy::PADDLE, whole: false },
    Part { rows: circuit::PLUNGER, whole: true },
    Part { rows: circuit::ROTOR, whole: true },
    Part { rows: circuit::ARM, whole: false },
    Part { rows: circuit::BLADE, whole: false },
    Part { rows: undertow::TENTACLE, whole: false },
    Part { rows: undertow::FLIPPER, whole: false },
    Part { rows: parallax::FLAG, whole: false },
    Part { rows: parallax::SPOKES, whole: true },
    Part { rows: parallax::ROD, whole: false },
    Part { rows: parade::TAILS, whole: false },
    Part { rows: parade::FRINGE, whole: false },
    Part { rows: parade::HOOK, whole: false },
    Part { rows: salt::EAR, whole: false },
    Part { rows: salt::WING, whole: false },
    Part { rows: salt::AERIAL, whole: false },
    Part { rows: downs::GULL_WING, whole: false },
    Part { rows: downs::KITE_TAIL, whole: true },
    Part { rows: downs::SAILS, whole: true },
];

pub const ENEMY_MESHES: usize = SPECIES + PARTS.len();

/// Voxel side over a body's size: ten rows fill the target's sphere.
const EDGE: f32 = 0.18;
/// Thickest bulge, voxels.
const BULGE: i32 = 3;

#[derive(Clone, Copy, Debug)]
enum Move {
    /// Up and down about the joint: radians, times a beat.
    Flap(f32, f32),
    /// Downstroke and a swept-back recovery, strokes per beat.
    Glide(f64),
    /// Round the body's upright axis, turns a beat.
    Whirl(f32),
    /// Like a wheel facing the player, turns a beat.
    Wheel(f32),
    /// Slide vertically, striking on alternate beats for paired hammers.
    Strike,
    /// Squeeze both sides of the bellows together.
    Pump,
    /// Ride a pole up and down, rides a beat.
    Bob(f64),
    /// Two petals hinged at the base of a cup.
    Unfold,
    /// Eight petals open together behind a sunflower's face.
    Bloom,
    /// Snap up on the beat and sink back, touches a beat.
    Reach(f64),
    /// Paired oars with a narrower recovery stroke.
    Row,
    /// Straight and hinged contacts close with the timing ring.
    Plunge,
    Switch,
    /// Draw the squid's tentacles together on the beat.
    Jet,
    /// Raise a railway signal as its ring closes.
    SignalClear,
    /// Follow the locomotive's crankpins.
    Couple,
    /// Lift and sweep together through the long eighth of a shuffle.
    Flutter(f32),
    /// The ears and aerial follow Salt Radio's 3+3+2.
    Listen,
    Tune,
    /// A quarter turn of a mill's sails in a gust on each bar.
    Gust,
}

struct Limb {
    part: usize,
    /// Joint, in voxels from the body's centre; mirrored for the other side.
    at: [f32; 3],
    /// Both sides have one.
    pair: bool,
    how: Move,
}

fn limb(s: Species) -> Option<Limb> {
    let pair = |part, x, y, z, how| Some(Limb { part, at: [x, y, z], pair: true, how });
    let one = |part, y, z, how| Some(Limb { part, at: [0.0, y, z], pair: false, how });
    match s {
        Species::Moth => pair(WING, 2.0, 0.5, -0.5, Move::Flap(0.55, 1.0)),
        Species::Owl => pair(WING, 2.6, -0.5, -1.0, Move::Flap(0.4, 0.5)),
        Species::Crab => pair(CLAW, 2.8, -0.5, 1.0, Move::Flap(0.35, 0.5)),
        Species::Fish => pair(FIN, 3.2, -0.2, 0.0, Move::Flap(0.45, 1.0)),
        Species::Beetle => pair(LEG, 3.6, -1.5, 0.0, Move::Flap(0.25, 1.0)),
        Species::Sprout => pair(LEAF, 3.0, 0.0, 0.0, Move::Flap(0.4, 0.5)),
        Species::Drone => one(ROTOR, 5.0, 0.0, Move::Whirl(0.75)),
        Species::Gearbot => one(COG, -0.3, -1.5, Move::Wheel(0.125)),
        Species::Manta => pair(SAIL, 2.0, 0.25, -0.65, Move::Glide(1.0)),
        Species::CrownRay => pair(SAIL, 2.0, 1.0, -0.65, Move::Glide(0.5)),
        Species::Stamper => pair(HAMMER, 2.3, 0.0, -1.25, Move::Strike),
        Species::Bellows => one(FOLDS, 0.0, -1.25, Move::Pump),
        Species::Furnace => one(PRESS, 0.0, -1.25, Move::Strike),
        // Far enough back that the turning bows stay behind the ring.
        Species::Windup => one(KEY, 5.5, -3.0, Move::Whirl(0.5)),
        Species::Carousel => one(RIDERS, 0.0, -1.25, Move::Bob(0.5)),
        Species::Tulip => pair(PETAL, 1.6, -0.5, -1.25, Move::Unfold),
        Species::Bumblebee => pair(BEE_WING, 2.35, 1.55, -1.25, Move::Flap(0.6, 2.0)),
        Species::Sunflower => one(COROLLA, 0.0, -1.25, Move::Bloom),
        // One tail, at the cat's right haunch and behind it.
        Species::Cat => Some(Limb { part: TAIL, at: [3.5, -3.0, -1.0], pair: false, how: Move::Flap(0.35, 0.5) }),
        Species::Pigeon => pair(PINION, 2.6, -0.5, -1.0, Move::Flap(0.5, 1.0)),
        Species::Tram => one(PANTOGRAPH, 5.0, -2.0, Move::Reach(1.0)),
        Species::Jelly | Species::Lantern | Species::Watcher | Species::Hopper | Species::Mite | Species::Skate | Species::Stingray | Species::Crucible | Species::Pony | Species::Drum | Species::Dandelion | Species::Signal => None,
        Species::Dragonfly => pair(DOUBLE_WING, 1.65, 0.0, -1.25, Move::Flap(0.42, 2.0)),
        Species::Boatman => pair(PADDLE, 2.0, -0.6, -1.25, Move::Row),
        Species::Tadpole | Species::Bullfrog => None,
        Species::Coil => one(PLUNGER, 3.0, -1.0, Move::Plunge),
        Species::Dynamo => one(POLES, 0.0, -1.0, Move::Wheel(0.125)),
        Species::Relay => pair(ARM, 0.5, 2.0, -1.0, Move::Switch),
        Species::Breaker => pair(BLADE, 1.5, 2.0, -1.0, Move::Switch),
        Species::Anglerfish | Species::Pufferfish => None,
        Species::Squid => pair(TENTACLE, 1.45, -2.05, -1.25, Move::Jet),
        Species::SeaTurtle => pair(FLIPPER, 1.8, -0.6, -1.25, Move::Glide(0.5)),
        Species::Semaphore => Some(Limb { part: FLAG, at: [1.4, 1.5, -1.25], pair: false, how: Move::SignalClear }),
        Species::Boiler => None,
        Species::Flywheel => one(SPOKES, 0.0, -1.25, Move::Wheel(0.125)),
        Species::Locomotive => pair(ROD, 2.6, -0.5, -1.25, Move::Couple),
        Species::LunaMoth => pair(LUNA_WING, 0.3, 0.05, -0.85, Move::Flutter(0.28)),
        Species::HawkMoth => None,
        Species::PlumeMoth => pair(PLUME_WING, 0.7, 0.75, -0.8, Move::Flutter(0.43)),
        Species::AtlasMoth => pair(ATLAS_WING, 0.35, 0.2, -0.85, Move::Flutter(0.28)),
        Species::SnowHare => pair(EAR, 1.15, 0.5, -0.8, Move::Listen),
        Species::Ptarmigan => pair(GROUSE_WING, 1.3, 0.0, -0.8, Move::Glide(1.0)),
        Species::ArcticFox => None,
        Species::Radio => one(AERIAL, 0.9, -0.8, Move::Tune),
        // Slow soaring beats, once in two beats.
        Species::Gull => pair(GULL_WING, 2.6, -0.5, -1.0, Move::Flap(0.4, 0.5)),
        // Hung from behind the lower spar, swinging once in two beats.
        Species::Kite => one(KITE_TAIL, -3.5, -1.0, Move::Flap(0.35, 0.5)),
        Species::Sheep => None,
        // The hub on the cap, behind it.
        Species::Windmill => one(SAILS, 2.5, -1.25, Move::Gust),
    }
}

/// Who lives where, by `catalogue::theme`: three common ones and a heavy one.
const BIOMES: [[Species; 4]; 13] = {
    use Species::*;
    [
        [Owl, Jelly, Moth, Beetle],
        [Stingray, Skate, Manta, CrownRay],
        [Crucible, Stamper, Bellows, Furnace],
        [Tulip, Bumblebee, Dandelion, Sunflower],
        [Tadpole, Dragonfly, Boatman, Bullfrog],
        [Coil, Dynamo, Relay, Breaker],
        [Anglerfish, Squid, SeaTurtle, Pufferfish],
        [Semaphore, Boiler, Flywheel, Locomotive],
        [LunaMoth, HawkMoth, PlumeMoth, AtlasMoth],
        [SnowHare, Ptarmigan, ArcticFox, Radio],
        [Gull, Kite, Sheep, Windmill],
        [Cat, Pigeon, Signal, Tram],
        [Windup, Pony, Drum, Carousel],
    ]
};

/// One of the biome's common species for note `id`.
pub fn common(theme: u8, id: u32) -> Species {
    BIOMES[usize::from(theme) % BIOMES.len()][(crate::game::hash01(id.wrapping_mul(2_654_435_761)) * 3.0) as usize % 3]
}

/// The biome's heavy species.
pub fn heavy(theme: u8) -> Species {
    BIOMES[usize::from(theme) % BIOMES.len()][3]
}

/// Trims. None is a mine's purple.
const TRIMS: [[f32; 3]; 5] = [[1.00, 0.15, 0.62], [0.50, 1.00, 0.16], [0.16, 0.36, 1.00], [0.08, 0.92, 0.42], [1.00, 0.20, 0.16]];
/// A trim this close in hue to a hand's colour would pass for it, degrees.
const HUE_CLEAR: f32 = 38.0;
/// And this close to the body's own it would not stand out.
const HUE_APART: f32 = 55.0;

/// Hue in degrees; None for greys.
fn hue(c: [f32; 3]) -> Option<f32> {
    let (top, low) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = top - low;
    if d < 0.05 {
        return None;
    }
    let h = if top == c[0] {
        (c[1] - c[2]) / d
    } else if top == c[1] {
        2.0 + (c[2] - c[0]) / d
    } else {
        4.0 + (c[0] - c[1]) / d
    };
    Some((h * 60.0).rem_euclid(360.0))
}

fn hues_apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    match (hue(a), hue(b)) {
        (Some(a), Some(b)) => {
            let d = (a - b).abs();
            d.min(360.0 - d)
        }
        _ => 180.0,
    }
}

/// The trim of `s` in biome `theme` on a body of colour `body`: its own, or
/// the next that stands out on it and that neither hand wears.
pub fn trim(theme: u8, s: Species, body: [f32; 3], hands: &[[f32; 3]; 2]) -> [f32; 3] {
    let first = usize::from(theme) + s as usize;
    // Every body is near white or a hand's colour.
    let own = hue(body).filter(|_| body.iter().fold(1.0, |a: f32, b| a.min(*b)) < 0.7).is_some();
    let clear = |c: &[f32; 3]| hands.iter().all(|h| hues_apart(*c, *h) >= HUE_CLEAR) && (!own || hues_apart(*c, body) >= HUE_APART);
    if matches!(s, Species::Crucible | Species::Furnace) && clear(&forge::EMBER) {
        return forge::EMBER;
    }
    (0..TRIMS.len()).map(|k| TRIMS[(first + k) % TRIMS.len()]).find(clear).unwrap_or(TRIMS[0])
}

/// A colour in one float, exact: `scene.vert` takes it apart.
fn pack(c: [f32; 3]) -> f32 {
    c.iter().fold(0.0, |a, v| a * 256.0 + (v.clamp(0.0, 1.0) * 255.0).round())
}

/// How an enemy stands.
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub pos: [f32; 3],
    /// +Z to the player.
    pub face: Quat,
    /// Radius of the target's shell.
    pub size: f32,
    pub body: [f32; 3],
    pub trim: [f32; 3],
    pub glow: f32,
    /// Musical beat that drives the animation; None holds still (reduce motion).
    pub beat: Option<f64>,
    /// Neighbours differ by this.
    pub id: u32,
}

/// `x` beats as an angle, in f64 so a long song does not jitter.
fn turn(x: f64) -> f32 {
    x.rem_euclid(1.0) as f32 * TAU
}

pub fn draw(scene: &mut Scene, s: Species, st: &Stance) {
    draw_timed(scene, s, st, None);
}

/// A target has the ring's countdown in song seconds. The giant and
/// the gallery have only the musical beat.
pub(crate) fn draw_timed(scene: &mut Scene, s: Species, st: &Stance, to_hit: Option<f32>) {
    let (rot, width, height) = body_pose(s, st);
    scene.add(BASE_MESHES + s as usize, instance(st, st.pos, [st.size * width, st.size * height, st.size], rot));
    for l in limbs(s, st, to_hit).into_iter().flatten() {
        scene.add(l.mesh, l.inst);
    }
}

/// One limb as drawn: its mesh list, its instance, and the side of the body
/// it hangs on (1 right, -1 left, seen from the player).
#[derive(Clone, Copy, Debug)]
pub(crate) struct LimbPose {
    pub mesh: usize,
    pub inst: Instance,
    pub side: f32,
}

fn instance(st: &Stance, p: [f32; 3], scale: [f32; 3], rot: Quat) -> Instance {
    Instance { pos: [p[0], p[1], p[2], pack(st.trim)], scale: [scale[0], scale[1], scale[2], 0.0], rot, color: [st.body[0], st.body[1], st.body[2], st.glow] }
}

/// The body's turn and its squash across and up, from the beat.
fn body_pose(s: Species, st: &Stance) -> (Quat, f32, f32) {
    let phase = f64::from(st.id % 8) / 8.0;
    // Leans from side to side and crouches on the beat. The body stays on the
    // judged point.
    let (lean, width, height) = st.beat.map_or((0.0, 1.0, 1.0), |b| {
        // Keep the cab and radio level with their armour.
        if matches!(s, Species::Locomotive | Species::Radio) {
            return (0.0, 1.0, 1.0);
        }
        let lean = match s {
            // A horse rocks on its pole (`tin::rock`) instead of swaying.
            Species::Pony => 0.0,
            // A signal swings on its wire to the snare.
            Species::Signal => courier::swing(Some(b), st.id),
            // A sheep leans into the gust that turns the mill's sails.
            Species::Sheep => downs::brace(Some(b)).0,
            _ => 0.14 * turn(b / 4.0 + phase).sin(),
        };
        if s == Species::Pufferfish {
            let size = undertow::inflate(b);
            return (lean, size, size);
        }
        let squash = match s {
            Species::Bullfrog => paddy::breath(b),
            Species::Drum => tin::thump(b),
            // It hunkers in the gust, and keeps the beat's crouch between.
            Species::Sheep => downs::brace(Some(b)).1.max(0.09 * (-5.0 * b.rem_euclid(1.0) as f32).exp()),
            // Rigid housings keep their stops aligned with the moving parts.
            Species::Coil | Species::Dynamo | Species::Relay | Species::Breaker => 0.0,
            Species::Semaphore | Species::Boiler | Species::Flywheel => 0.0,
            // Keep the wing roots steady through the turnaround.
            Species::LunaMoth | Species::PlumeMoth | Species::AtlasMoth => 0.0,
            Species::SnowHare | Species::Ptarmigan => 0.0,
            Species::Signal => 0.0,
            _ => 0.09 * (-5.0 * b.rem_euclid(1.0) as f32).exp(),
        };
        (lean, 1.0 + squash, 1.0 - squash)
    });
    let rot = math::quat_mul(st.face, math::quat_axis_angle([0.0, 0.0, 1.0], lean));
    if s == Species::Pony {
        return (math::quat_mul(rot, math::quat_axis_angle([1.0, 0.0, 0.0], tin::rock(st.beat))), width, height);
    }
    (rot, width, height)
}

/// The moving parts of `s` standing as `st`, as [`draw_timed`] draws them:
/// none, one, or a pair.
pub(crate) fn limbs(s: Species, st: &Stance, to_hit: Option<f32>) -> [Option<LimbPose>; 2] {
    let mut out = [None; 2];
    let Some(mut l) = limb(s) else { return out };
    let phase = f64::from(st.id % 8) / 8.0;
    let (rot, _, _) = body_pose(s, st);
    // The Atlas has no timing ring on the giant or in the gallery.
    // Spread its wings from the shoulders to show the full hooks.
    if s == Species::AtlasMoth && to_hit.is_none() {
        l.at[0] = 2.0;
    }
    let about_y = |a| math::quat_axis_angle([0.0, 1.0, 0.0], a);
    let about_z = |a| math::quat_axis_angle([0.0, 0.0, 1.0], a);
    for (slot, side) in [1.0f32, -1.0].into_iter().take(if l.pair { 2 } else { 1 }).enumerate() {
        let mut joint = l.at;
        let mut scale = [st.size; 3];
        // Turned about, the same part is the other side's.
        let hinge = |a| math::quat_mul(about_z(side * a), about_y(if side > 0.0 { 0.0 } else { PI }));
        let own = match l.how {
            Move::Flap(amp, rate) => hinge(amp * st.beat.map_or(0.3, |b| turn(b * f64::from(rate) + phase).cos())),
            Move::Glide(rate) => glass_rays::glide(st.beat, rate, side),
            Move::Whirl(rate) => about_y(st.beat.map_or(0.0, |b| turn(b * f64::from(rate) + phase))),
            Move::Wheel(rate) => about_z(st.beat.map_or(0.0, |b| turn(b * f64::from(rate) + phase))),
            Move::Strike => {
                joint[1] += forge::lift(st.beat, side);
                if side > 0.0 { math::QUAT_ID } else { [0.0, 1.0, 0.0, 0.0] }
            }
            Move::Pump => {
                scale[0] *= forge::spread(st.beat);
                math::QUAT_ID
            }
            Move::Bob(rate) => {
                joint[1] += tin::bob(st.beat, rate);
                math::QUAT_ID
            }
            Move::Reach(rate) => {
                joint[1] += courier::reach(st.beat, rate);
                math::QUAT_ID
            }
            Move::Unfold => hinge(1.05 - 0.90 * bloom::opening(st.beat, 1.0)),
            Move::Bloom => {
                let open = bloom::opening(st.beat, 0.5);
                scale[0] *= 0.76 + 0.24 * open;
                scale[1] = scale[0];
                about_z(0.22 * (1.0 - open))
            }
            Move::Row => {
                let (angle, breadth) = paddy::stroke(st.beat);
                scale[1] *= breadth;
                hinge(angle)
            }
            Move::Plunge => {
                joint[1] += 2.0 * circuit::gap(st.beat, to_hit);
                math::QUAT_ID
            }
            Move::Switch => hinge(0.76 * circuit::gap(st.beat, to_hit)),
            Move::Jet => hinge(undertow::jet(st.beat)),
            Move::Flutter(amp) => parade::wing(st.beat, amp, side),
            Move::Listen => hinge(1.10 - 0.32 * side * salt::sway(st.beat)),
            Move::Tune => about_z(PI * 0.5 - 0.68 * salt::sway(st.beat)),
            Move::Gust => about_z(downs::gust(st.beat)),
            Move::SignalClear => about_z(parallax::signal(st.beat, to_hit)),
            Move::Couple => {
                let [x, y] = parallax::crank(st.beat, side);
                joint[0] += x;
                joint[1] += y;
                if side > 0.0 { math::QUAT_ID } else { [0.0, 1.0, 0.0, 0.0] }
            }
        };
        let j = joint.map(|v| v * EDGE * st.size);
        let o = math::quat_rotate(rot, [side * j[0], j[1], j[2]]);
        let at = [st.pos[0] + o[0], st.pos[1] + o[1], st.pos[2] + o[2]];
        // A single limb hangs on the side its joint is on.
        let side = if l.pair || joint[0] == 0.0 { side } else { joint[0].signum() };
        out[slot] = Some(LimbPose { mesh: BASE_MESHES + SPECIES + l.part, inst: instance(st, at, scale, math::quat_mul(rot, own)), side });
    }
    out
}

/// Steel of plates and shields: no target and no biome is this grey.
pub(crate) const STEEL: [f32; 3] = [0.42, 0.46, 0.56];

/// The plates still on an armoured one, one for each hit after the next.
/// They cover it from below, so its eyes are always free.
pub fn plates(scene: &mut Scene, st: &Stance, left: u8) {
    plates_lit(scene, st, left, 0.55);
}

/// [`plates`] with their steel at glow `steel`: an off-beat shot makes
/// them flash (`game/plate_ring.rs`).
pub fn plates_lit(scene: &mut Scene, st: &Stance, left: u8, steel: f32) {
    for k in 0..left {
        let o = math::quat_rotate(st.face, plate_offset(k).map(|v| v * st.size));
        plate(scene, [st.pos[0] + o[0], st.pos[1] + o[1], st.pos[2] + o[2]], st.face, st.size, st.body, st.glow.max(0.5), steel);
    }
}

/// Centre of plate `k` (0 nearest the body) in shell radii, before turning.
pub(crate) fn plate_offset(k: u8) -> [f32; 3] {
    [0.0, -0.22 - 0.42 * f32::from(k), 0.62 + 0.06 * f32::from(k)]
}

/// One steel plate centred at `at`, turned by `face`: its rivets, in the
/// body colour at `glow`, count the hits from afar. A shed plate fades
/// its `steel` glow (0.55 when worn).
pub(crate) fn plate(scene: &mut Scene, at: [f32; 3], face: Quat, size: f32, body: [f32; 3], glow: f32, steel: f32) {
    scene.push(MeshId::Cube, at, [1.75 * size, 0.34 * size, 0.2 * size], face, [STEEL[0], STEEL[1], STEEL[2], steel]);
    for x in [-0.62, 0.62] {
        let o = math::quat_rotate(face, [x * size, 0.0, 0.12 * size]);
        scene.push(MeshId::Cube, [at[0] + o[0], at[1] + o[1], at[2] + o[2]], [0.16 * size; 3], face, [body[0], body[1], body[2], glow]);
    }
}

/// Local centres and full extents in shell radii. The steel plate comes
/// first, then its two rims and central stud. Deflections use these boxes.
pub(crate) const SHIELD_BLOCKS: [([f32; 3], [f32; 3]); 4] = [
    ([0.0; 3], [0.9, 2.0, 0.22]),
    ([0.0, -0.9, 0.06], [1.0, 0.2, 0.26]),
    ([0.0, 0.9, 0.06], [1.0, 0.2, 0.26]),
    ([0.0, 0.0, 0.14], [0.3, 0.3, 0.1]),
];

/// A shield at `at`: taller than its owner, rimmed in the trim.
pub fn shield(scene: &mut Scene, st: &Stance, at: [f32; 3]) {
    for (i, (offset, size)) in SHIELD_BLOCKS.into_iter().enumerate() {
        let o = math::quat_rotate(st.face, offset.map(|v| v * st.size));
        let pos = [at[0] + o[0], at[1] + o[1], at[2] + o[2]];
        let (c, glow) = if i == 0 { (STEEL, 0.55) } else { (st.trim, 0.7) };
        scene.push(MeshId::Cube, pos, size.map(|v| v * st.size), st.face, [c[0], c[1], c[2], glow]);
    }
}

/// Where a voxel of a body sits, as a share of its size, and what it is.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub at: [f32; 3],
    pub tone: Tone,
}

/// Front voxels of every species, for what a hit throws. Call once before
/// play: the first call builds the table.
pub fn cells(s: Species) -> &'static [Cell] {
    static CELLS: std::sync::OnceLock<Vec<Vec<Cell>>> = std::sync::OnceLock::new();
    &CELLS.get_or_init(|| {
        BODIES
            .iter()
            .map(|rows| {
                let g = Grid::body(rows);
                let mut v: Vec<Cell> = Vec::new();
                for y in 0..g.h {
                    for x in 0..g.w {
                        if let Some(tone) = g.at(x, y) {
                            v.push(Cell { at: g.place([x as f32 + 0.5, y as f32 + 0.5, g.bulge(x, y) as f32 - 0.5]), tone });
                        }
                    }
                }
                // Shuffled, so that the first few come from all over it.
                let n = v.len();
                let step = (n * 5 / 8..).find(|s| gcd(*s, n) == 1).unwrap_or(1);
                even_tones((0..n).map(|i| v[i * step % n]).collect())
            })
            .collect()
    })[s as usize]
}

/// Reorders cells so that any short stretch holds each tone in about the
/// share it has of the whole: a small burst keeps the enemy's colours.
fn even_tones(cells: Vec<Cell>) -> Vec<Cell> {
    let n = cells.len();
    let mut tones: Vec<(Vec<Cell>, usize)> = Vec::new();
    for c in cells {
        match tones.iter_mut().find(|(v, _)| v[0].tone == c.tone) {
            Some((v, _)) => v.push(c),
            None => tones.push((vec![c], 0)),
        }
    }
    (1..=n)
        .map(|i| {
            // The tone furthest behind its share goes next.
            let owed = |(v, used): &(Vec<Cell>, usize)| (v.len() * i) as i64 - (used * n) as i64;
            let (v, used) = tones.iter_mut().filter(|(v, used)| *used < v.len()).max_by_key(|t| owed(t)).expect("a cell left");
            *used += 1;
            v[*used - 1]
        })
        .collect()
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// A picture as cells, x to the right and y up.
struct Grid {
    w: i32,
    h: i32,
    cells: Vec<Option<Tone>>,
    bulge: Vec<i32>,
    /// Cell coordinates of the origin.
    origin: [f32; 2],
    flat: bool,
}

impl Grid {
    fn new(rows: &[&str], mirrored: bool, flat: bool) -> Grid {
        let half = rows[0].len() as i32;
        let (w, h) = (if mirrored { 2 * half - 1 } else { half }, rows.len() as i32);
        let mut cells = vec![None; (w * h) as usize];
        for (r, row) in rows.iter().enumerate() {
            assert_eq!(row.len() as i32, half, "{row}");
            for (x, c) in row.bytes().enumerate() {
                let y = h - 1 - r as i32;
                cells[(y * w + x as i32) as usize] = tone(c);
                if mirrored {
                    cells[(y * w + w - 1 - x as i32) as usize] = tone(c);
                }
            }
        }
        let mut g = Grid { w, h, cells, bulge: vec![1; (w * h) as usize], origin: [if mirrored { w as f32 / 2.0 } else { 0.0 }, h as f32 / 2.0], flat };
        if !flat {
            for i in 0..w * h {
                let (x, y) = (i % w, i / w);
                let deep = (1..BULGE).take_while(|&d| (-d..=d).all(|k| [(x - d, y + k), (x + d, y + k), (x + k, y - d), (x + k, y + d)].iter().all(|&(a, b)| g.at(a, b).is_some())));
                g.bulge[i as usize] = 1 + deep.count() as i32;
            }
        }
        g
    }
    fn body(rows: &[&str]) -> Grid {
        Grid::new(rows, true, false)
    }
    fn at(&self, x: i32, y: i32) -> Option<Tone> {
        if (0..self.w).contains(&x) && (0..self.h).contains(&y) { self.cells[(y * self.w + x) as usize] } else { None }
    }
    fn bulge(&self, x: i32, y: i32) -> i32 {
        self.bulge[(y * self.w + x) as usize]
    }
    /// Solid at depth `z`: a body from -1, a flat part one voxel thick.
    fn solid(&self, [x, y, z]: [i32; 3]) -> Option<Tone> {
        let low = if self.flat { 0 } else { -1 };
        self.at(x, y).filter(|_| z >= low && z < self.bulge(x, y))
    }
    fn place(&self, p: [f32; 3]) -> [f32; 3] {
        let z = if self.flat { p[2] - 0.5 } else { p[2] };
        [(p[0] - self.origin[0]) * EDGE, (p[1] - self.origin[1]) * EDGE, z * EDGE]
    }

    /// Outside faces, like ones merged into rectangles. A body is never seen
    /// from behind, so it has no back.
    fn mesh(&self) -> Vec<Vertex> {
        let mut out = Vec::new();
        let size = [self.w, self.h, BULGE + 1];
        for (axis, sign) in [(0, 1), (0, -1), (1, 1), (1, -1), (2, 1), (2, -1)] {
            if (axis, sign) == (2, -1) && !self.flat {
                continue;
            }
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            for layer in 0..size[axis] {
                let cell = |a: i32, b: i32| {
                    let mut c = [0; 3];
                    (c[axis], c[u], c[v]) = (layer, a, b);
                    c[2] -= 1;
                    let mut next = c;
                    next[axis] += sign;
                    self.solid(c).filter(|_| self.solid(next).is_none())
                };
                let mut mask: Vec<Option<Tone>> = (0..size[u] * size[v]).map(|i| cell(i % size[u], i / size[u])).collect();
                for i in 0..mask.len() {
                    let Some(t) = mask[i] else { continue };
                    let (a0, b0) = (i as i32 % size[u], i as i32 / size[u]);
                    let same = |m: &[Option<Tone>], a: i32, b: i32| m[(b * size[u] + a) as usize] == Some(t);
                    let a1 = (a0..size[u]).take_while(|&a| same(&mask, a, b0)).last().unwrap() + 1;
                    let b1 = (b0..size[v]).take_while(|&b| (a0..a1).all(|a| same(&mask, a, b))).last().unwrap() + 1;
                    for b in b0..b1 {
                        mask[(b * size[u] + a0) as usize..(b * size[u] + a1) as usize].fill(None);
                    }
                    let corner = |a: i32, b: i32| {
                        let mut p = [0.0; 3];
                        (p[axis], p[u], p[v]) = ((layer + i32::from(sign > 0)) as f32, a as f32, b as f32);
                        p[2] -= 1.0;
                        self.place(p)
                    };
                    let mut nrm = [0.0; 3];
                    nrm[axis] = (sign * t as i32) as f32;
                    let q = [corner(a0, b0), corner(a1, b0), corner(a1, b1), corner(a0, b1)];
                    let order = if sign > 0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                    out.extend(order.map(|k| Vertex { pos: q[k], nrm }));
                }
            }
        }
        out
    }
}

/// Every body, then every part, in mesh order after the plain meshes.
pub fn meshes() -> Vec<Vec<Vertex>> {
    let parts = PARTS.iter().map(|p| Grid::new(p.rows, p.whole, true).mesh());
    BODIES.iter().map(|rows| Grid::body(rows).mesh()).chain(parts).collect()
}

/// The bodies drawn in `scene`, limbs left out.
pub fn bodies(scene: &Scene) -> impl Iterator<Item = &Instance> {
    scene.lists[BASE_MESHES..BASE_MESHES + SPECIES].iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::QUAT_ID;
    use pulsefire_game::profile::HAND_COLOURS;

    fn stance(beat: Option<f64>) -> Stance {
        Stance { pos: [0.0, 1.6, -7.0], face: QUAT_ID, size: 0.3, body: [0.1, 0.85, 1.0], trim: [1.0, 0.0, 0.0], glow: 0.3, beat, id: 3 }
    }

    #[test]
    fn meshes_are_cheap_outward_and_fit_the_target() {
        for (m, v) in meshes().iter().enumerate() {
            let quads = v.len() / 6;
            assert!(quads > 4 && quads <= 130, "mesh {m}: {quads} quads");
            for t in v.chunks(3) {
                let e = |a: usize| [0, 1, 2].map(|k| t[a].pos[k] - t[0].pos[k]);
                let n = math::cross(e(1), e(2));
                assert!((0..3).map(|k| n[k] * t[0].nrm[k]).sum::<f32>() > 0.0, "mesh {m}: wound the wrong way");
            }
            if m < SPECIES {
                assert!(v.iter().all(|v| v.pos[0].abs() <= 0.85 && v.pos[1].abs() <= 0.95), "mesh {m} leaves its sphere");
                assert!(v.iter().any(|v| v.nrm[2] == Tone::Dark as i32 as f32), "mesh {m} has no eyes");
            }
        }
    }

    #[test]
    fn limbs_stay_near_the_shell_and_move_with_the_beat_only() {
        let all = meshes();
        for s in ALL {
            let draw_at = |beat: Option<f64>| {
                let mut sc = Scene::default();
                draw(&mut sc, s, &stance(beat));
                sc
            };
            for b in 0..16 {
                let sc = draw_at(Some(40.0 + f64::from(b) / 4.0));
                for (m, list) in sc.lists.iter().enumerate().skip(BASE_MESHES) {
                    for i in list {
                        for v in &all[m - BASE_MESHES] {
                            let r = math::quat_rotate(i.rot, [0, 1, 2].map(|k| v.pos[k] * i.scale[k]));
                            let o = [i.pos[0] + r[0], i.pos[1] + r[1] - 1.6];
                            assert!(o[0].hypot(o[1]) < 1.5 * 0.3, "{s:?} reaches {}", o[0].hypot(o[1]) / 0.3);
                        }
                    }
                }
                assert_eq!(sc.lists[BASE_MESHES + s as usize][0].pos[..3], [0.0, 1.6, -7.0], "the body is where the judge has it");
            }
            assert!(draw_at(Some(1.0)).lists != draw_at(Some(1.3)).lists);
            assert!(draw_at(None).lists == draw_at(None).lists);
        }
    }

    #[test]
    fn a_trim_is_never_a_hands_colour() {
        let free = [0.85, 0.75, 1.00];
        for (name, l, r) in HAND_COLOURS {
            for theme in 0..13 {
                let mut seen = Vec::new();
                for (s, body) in BIOMES[usize::from(theme)].into_iter().flat_map(|s| [l, r, free].map(|b| (s, b))) {
                    let t = trim(theme, s, body, &[l, r]);
                    assert!([l, r].into_iter().all(|h| hues_apart(t, h) >= HUE_CLEAR), "{name}, biome {theme}: {t:?}");
                    assert!(body == free || hues_apart(t, body) >= HUE_APART, "{name}, biome {theme}: {t:?} on {body:?}");
                    if !seen.contains(&t) {
                        seen.push(t);
                    }
                }
                assert!(seen.len() >= 2, "{name}, biome {theme}: one trim only");
            }
        }
    }

    #[test]
    fn every_biome_has_its_own_cast() {
        for (i, a) in BIOMES.iter().enumerate() {
            assert!(BIOMES[..i].iter().all(|b| a[..3] != b[..3]), "biome {i}");
            assert!((1..4).all(|k| !a[..k].contains(&a[k])), "biome {i} repeats one");
            let met: Vec<Species> = (0..40).map(|id| common(i as u8, id)).collect();
            assert!(a[..3].iter().all(|s| met.contains(s)), "biome {i}");
        }
    }

    #[test]
    fn trims_survive_the_trip_to_the_shader() {
        let p = pack([1.0, 0.2, 0.4]);
        assert!(p < (1 << 24) as f32 && p == f32::from(255u8) * 65536.0 + 51.0 * 256.0 + 102.0);
        for s in ALL {
            assert!(cells(s).len() >= 24, "{s:?}");
        }
    }
}
