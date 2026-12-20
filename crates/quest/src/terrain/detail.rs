//! Small things on the ground, so a biome's floor is not one flat colour:
//! tufts, stones, low mounds, and the clutter of the place (bales, crates,
//! barrels, duckboards, dropped hoopla rings and tent pegs at the fair, bollards, kerb stones, manholes, drains, cones,
//! bins and hydrants in the streets, gorse, flints, fence lengths, creels and
//! driftwood on the downs by the sea, aerials, ice holes, tipped
//! drums, sledge tracks and young firs in the snow, toadstools, logs, stumps,
//! ferns, roots and fallen leaves in the wood, vents, pipes,
//! rail lengths, fallen cogs, valve wheels and coal heaps on the engine's plates, dry scrub, cable drums, lightning rods,
//! fallen insulators, cable runs, junction boxes and copper ore on the
//! mesas, rice shoots, sheaves, stepping stones, baskets, bamboo and stone
//! lanterns in the paddies, daisies, clover, molehills, stepping stones and bee skeps in the
//! meadow, cinders, basalt stubs, iron ingots, lengths of chain, tipped
//! crucibles, ash heaps, lava ropes and fumaroles by the lava, glass clusters, chips, split
//! geodes, broken panes, scree, cracks and glass veins on the canyon floor, shells, urchins, anemones, sand
//! ripples, starfish, worm casts, brain coral and a wreck's jars on the sea bed, heather and fallen dressed stones on the moor).
//! Each is under a metre, stays inside its column of ground and keeps clear of
//! what already stands there.

use super::{count, land, spot, Faces, Grid, Mat, FIELD_TOP, FIELD_X, FLOOR, HALF, PIECE_M, TOP_SEEN, W};

/// One kind of thing on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bit {
    /// Three blades of grass.
    Tuft,
    /// A flat stone, sometimes with a smaller one on it.
    Stone,
    /// Two steps of the ground's own cover over a 2 × 2 m patch.
    Mound,
    /// A bale of straw.
    Bale,
    /// One or two crates.
    Crate,
    /// A post with a lamp, at the kerb.
    Bollard,
    /// A kerb stone along the way.
    Kerb,
    /// A plank washed up on the shore.
    Drift,
    /// A snow drift in two steps.
    Bank,
    /// Two splinters of ice.
    Shard,
    /// A small aerial with a cross bar and a lamp.
    Aerial,
    /// One or two toadstools, some of them lit.
    Toadstool,
    /// A fallen log, across the way or along it.
    Log,
    /// A grate in the plate with a lit slot.
    Vent,
    /// A short pipe along the way with a collar.
    Pipe,
    /// Two bolt heads.
    Bolt,
    /// A low dry bush in two steps.
    Scrub,
    /// A cable drum lying on its side.
    Coil,
    /// A lightning rod with a lit tip.
    Rod,
    /// A short row of rice shoots.
    Shoots,
    /// A stone lantern, some of them lit.
    Lantern,
    /// A daisy: a stem, a ring of petals and a centre, a few of them lit.
    Daisy,
    /// A lump of slag with a glowing crack.
    Cinder,
    /// The stub of a basalt column, sometimes with a shorter one beside it.
    Stub,
    /// Three glass prisms of falling height, the tallest sometimes lit.
    Cluster,
    /// Flat chips of broken glass.
    Chips,
    /// A dark stone split open on a lit seam.
    Geode,
    /// A clam, its lid ajar, now and then on a lit pearl.
    Shell,
    /// A dark urchin with spines out four ways and up.
    Urchin,
    /// An anemone: a foot, two stalks and a crown, a few of them lit.
    Anemone,
    /// Two low ridges of sand across the way.
    Ripple,
    /// A low clump of heather in two steps, a few with pale bells on top.
    Heather,
    /// A squared stone fallen from the abbey, half sunk, sometimes with a
    /// smaller one beside it.
    Ashlar,
    /// A manhole cover in its frame, crossed by two ribs.
    Manhole,
    /// A drain grate by the kerb, three slots across it.
    Drain,
    /// A traffic cone in three steps with a band, sometimes a second one
    /// knocked over beside it.
    Cone,
    /// A wheelie bin, its lid sometimes left open.
    Bin,
    /// A hydrant: a foot, a barrel with two nozzles and a cap.
    Hydrant,
    /// A gorse bush in two steps, a few with pale flecks of flower on top.
    Gorse,
    /// Two or three dark flint nodules turned up in the chalk.
    Flint,
    /// A length of post-and-rail fence across the way, a post at each end.
    Fence,
    /// A lobster creel set down on the grass, two hoops over its base.
    Creel,
    /// A sheaf of cut rice stood up to dry: a pale bundle tied with a dark
    /// band, its ears splayed on top, sometimes a second one leant on it.
    Sheaf,
    /// Two or three flat stepping stones in a row along the way.
    Steps,
    /// A woven basket: a dark base, a pale rim, sometimes a lid set beside it.
    Basket,
    /// Two or three bamboo canes with dark joints and a leaf at the top.
    Bamboo,
    /// A pane of glass standing across the way in a dark sill, its top
    /// broken off in a step, sometimes its fallen piece lying in front.
    Pane,
    /// Three rocks of falling size tumbled down the way.
    Scree,
    /// A dark crack along the way with splinters of glass standing in it.
    Fissure,
    /// A pale vein of glass across the floor, rising into a short prism.
    Vein,
    /// A short length of track: two rails along the way on two sleepers.
    Rail,
    /// A cog lying flat, four teeth round a hub, sometimes a smaller one on it.
    Cog,
    /// A valve standing out of the plate: a flange, a stem and a handwheel.
    Valve,
    /// A heap of coal in two steps, a lump fallen beside it.
    Coal,
    /// A string of pale insulator discs on a dark pin, standing or fallen.
    Insulator,
    /// A dark cable along the way, kinked up over a stone in its middle.
    Cable,
    /// A junction box: a dark body, ribs on its side and a pale warning plate.
    Junction,
    /// A lump of copper ore, green with weather along its top.
    Ore,
    /// Two iron ingots along the way, a third laid across them.
    Ingot,
    /// A length of iron chain along the way, its links flat and upright in turn.
    Chain,
    /// An iron crucible tipped on its side, its dark mouth to the player,
    /// sometimes a dark spill of cooled slag before it.
    Crucible,
    /// A low heap of pale ash in two steps.
    Ash,
    /// Lava ropes: three low folds across the way where the crust set.
    Ropes,
    /// A fumarole: a ring of rock round a dark throat, its far lip higher.
    Fumarole,
    /// A barrel stood on end, two hoops round it, sometimes its lid off
    /// and leant against it.
    Barrel,
    /// A duckboard over the trodden grass: three slats across the way on two
    /// runners along it.
    Boards,
    /// A hoopla ring dropped on the grass, now and then round its block.
    Hoop,
    /// A tent peg, its guy line climbing away from the way in three steps.
    Peg,
    /// A sawn stump, its pale cut face up, now and then a shelf of bracket
    /// fungus on the side to the player.
    Stump,
    /// A fern: a crown and four fronds arching out and down.
    Fern,
    /// A root arching out of the floor across the way, sometimes a smaller
    /// one along it.
    Root,
    /// Fallen leaves lying flat, and a twig among them.
    Litter,
    /// A hole cut in the river's ice: a rim of ice round dark water, and the
    /// snow dug out of it.
    Hole,
    /// A fuel drum tipped on its side in the snow, snow on top.
    Drum,
    /// Two sledge runners' tracks along the way, pressed dark into the snow.
    Tracks,
    /// A young fir in two tiers, snow on its tip.
    Fir,
    /// A starfish lying flat on the sand: two crossed arms, only their tops.
    Star,
    /// Worm casts: three dark burrow mouths flat on the sand, only their tops.
    Casts,
    /// A jar from the wreck on its side along the way, its dark mouth to the
    /// player.
    Amphora,
    /// A low head of brain coral in two steps, a dark groove over its crown.
    Brain,
    /// Clover flat in the grass: three round leaves and a dark gap, only their tops.
    Clover,
    /// A molehill: dark earth heaped in two steps.
    Molehill,
    /// Two stepping stones along the way, flat in the grass, only their tops.
    Flags,
    /// A straw bee skep in three tiers, its dark door to the player.
    Skep,
}

/// What lies around in a biome, by weight, and the share of level columns that
/// get something.
fn kit(theme: usize) -> (&'static [(Bit, f32)], f32) {
    use Bit::*;
    match theme {
        // Tin Carousel: a trodden fairground field.
        // Nothing new is lit: no more light in a drop before C17.
        12 => (&[(Tuft, 4.0), (Bale, 1.5), (Crate, 1.2), (Mound, 1.5), (Barrel, 1.2), (Boards, 1.2), (Hoop, 1.0), (Peg, 1.0), (Stone, 0.5)], FAIR_SHARE),
        // Night Courier: pavements between the lanes.
        // Unlit but for the old bollards: no more light in a drop before C17.
        11 => (&[(Kerb, 3.0), (Manhole, 1.5), (Cone, 1.5), (Drain, 1.2), (Bollard, 1.2), (Bin, 1.2), (Hydrant, 0.8), (Crate, 1.0), (Stone, 0.6)], STREET_SHARE),
        // Second Wind: downs above the inlet.
        // Dark things on the pale chalk; nothing lit, as before C17.
        10 => (&[(Tuft, 3.0), (Gorse, 2.0), (Flint, 2.0), (Stone, 1.5), (Mound, 1.5), (Fence, 1.0), (Drift, 1.0), (Creel, 0.8)], DOWNS_SHARE),
        // Salt Radio: snow over the frozen river, the station's aerials.
        // Banks are pale on the pale snow and hardly show, so they give way to
        // darker things: the ice holes' water, drums, tracks and firs. Nothing
        // new is lit: no more light in a drop before C17.
        9 => (&[(Tracks, 2.5), (Bank, 1.5), (Shard, 1.5), (Stone, 1.5), (Fir, 1.0), (Hole, 1.2), (Drum, 0.8), (Aerial, 0.6)], SNOW_SHARE),
        // Moth Parade: the floor of a wood at night.
        // Nothing new is lit: no more light in a drop before C17.
        8 => (&[(Toadstool, 3.0), (Tuft, 1.5), (Log, 1.5), (Fern, 1.5), (Litter, 1.5), (Stump, 1.0), (Root, 1.0), (Stone, 0.8)], WOOD_SHARE),
        // Parallax Engine: fittings on level plates.
        // Nothing new is lit: no more light in a drop before C17.
        7 => (&[(Bolt, 2.5), (Vent, 1.5), (Pipe, 1.5), (Rail, 1.5), (Cog, 1.5), (Mound, 1.5), (Valve, 1.0), (Coal, 1.0), (Crate, 0.8)], ENGINE_SHARE),
        // Copper Circuit: scrub and old works on the mesas.
        // Nothing new is lit: no more light in a drop before C17.
        5 => (&[(Stone, 2.5), (Scrub, 2.5), (Ore, 1.5), (Mound, 1.5), (Cable, 1.2), (Insulator, 1.0), (Coil, 1.0), (Junction, 0.7), (Rod, 0.8)], MESA_SHARE),
        // Lantern Drift: rice in the paddies, lanterns on their banks.
        // Nothing new is lit: no more light in a drop before C17.
        4 => (&[(Shoots, 3.5), (Sheaf, 1.5), (Steps, 1.5), (Tuft, 1.2), (Bamboo, 1.2), (Basket, 1.0), (Stone, 1.0), (Lantern, 1.0)], PADDY_SHARE),
        // Static Bloom: a meadow, light, as its garden already fills the view.
        // Clover and the stepping stones are single faces; the skeps are for
        // the bees that fly here. Nothing new is lit (C17), nothing new pale.
        3 => (&[(Daisy, 2.5), (Clover, 2.0), (Flags, 1.5), (Molehill, 1.2), (Mound, 1.2), (Skep, 0.6), (Stone, 0.8)], MEADOW_SHARE),
        // Ember Relay: cooled slag and broken columns on the black rock.
        // Nothing new is lit: no more light in a drop before C17. The lava's
        // own shapes, ropes and fumaroles, are dark: no more pale by the field.
        2 => (&[(Stub, 2.5), (Cinder, 2.0), (Ingot, 1.2), (Ash, 1.2), (Ropes, 1.2), (Stone, 1.0), (Chain, 1.0), (Mound, 1.0), (Crucible, 0.8), (Fumarole, 0.8)], FORGE_SHARE),
        // Glasswork: glass grown and broken on the canyon's rock floor.
        // Nothing new is lit: no more light in a drop before C17.
        1 => (&[(Cluster, 3.0), (Chips, 2.0), (Stone, 1.5), (Scree, 1.5), (Mound, 1.5), (Shard, 1.2), (Fissure, 1.2), (Pane, 1.0), (Vein, 1.0), (Geode, 0.7)], CANYON_SHARE),
        // Undertow: the sea bed, rippled, with shells, urchins and anemones.
        // Dark things on the pale sand. Starfish and casts are single faces,
        // so they cost a quarter of a block; nothing new is lit (C17).
        6 => (&[(Ripple, 2.5), (Shell, 1.5), (Star, 1.5), (Casts, 1.5), (Urchin, 1.0), (Anemone, 1.0), (Brain, 1.0), (Amphora, 0.8), (Mound, 1.0), (Stone, 0.8)], SEA_SHARE),
        // First Light: heather and stonework on the moor. Unlit, as the abbey
        // is, and light: it is where the tutorial is played.
        0 => (&[(Heather, 3.0), (Tuft, 2.0), (Ashlar, 1.5), (Stone, 1.5), (Mound, 1.0)], 0.05),
        _ => (&[(Stone, 1.0)], 0.0),
    }
}

/// Share of Tin Carousel's level columns that get something. The field had
/// the plainest set left (tufts, bales, crates, mounds and stones on 2% of
/// its columns) and room in the budget: 40.8k vertices in view before the
/// new kinds, 42.9k after (44.2k in a drop), under Undertow's 43.1k, so the
/// most any biome draws does not rise. At 0.03 it drew 45.2k.
const FAIR_SHARE: f32 = 0.025;

/// Share of Salt Radio's level columns that get something. Its snow had
/// banks, shards, stones and aerials on 4% of its columns, and drew the most
/// of any biome in a drop (45.2k vertices). The tracks and the ice holes'
/// water are single faces, so the busier set draws less: 42.1k in view (was
/// 42.6k) and 44.8k in a drop. At 0.043 it drew 45.2k in a drop again.
const SNOW_SHARE: f32 = 0.042;

/// Share of Moth Parade's level columns that get something. The wood had
/// toadstools, tufts, logs and stones on 3% of its columns, and room in the
/// budget: 40.6k vertices in view before the stumps, ferns, roots and leaves,
/// 43.0k after (43.6k in a drop), under Undertow's 43.05k, so the most any
/// biome draws does not rise. At 0.035 it drew 46k. With the leaves and twig
/// drawn as tops only it draws 43.9k in view and 44.3k in a drop (was 44.9k).
const WOOD_SHARE: f32 = 0.03;

/// Share of Undertow's level columns that get something. The sea bed had
/// ripples, shells, urchins, anemones, mounds and stones on 3.5% of its
/// columns and drew 43.1k vertices in view, 44.8k in a drop. Starfish and
/// casts are single faces and take weight from the urchins and anemones, so
/// the busier set draws less: 42.8k in view and 44.55k in a drop. At 0.05 it
/// drew 45.6k in a drop, over the busiest biome's 44.9k.
const SEA_SHARE: f32 = 0.045;

/// Share of Static Bloom's level columns that get something. The meadow had
/// daisies, mounds and stones on 3% of its columns and drew 42.0k vertices in
/// view, 42.8k in a drop. CHECKME
const MEADOW_SHARE: f32 = 0.043;

/// Share of Night Courier's level columns that get something. Its streets
/// were the sparsest ground of all (23k vertices in view), so they take more.
const STREET_SHARE: f32 = 0.13;

/// Share of Second Wind's level columns that get something: the downs had
/// tufts and stones only and room in the budget (37k vertices in view).
const DOWNS_SHARE: f32 = 0.09;

/// Share of Lantern Drift's level columns that get something: the paddies
/// had shoots, tufts and stones mostly, and room in the budget (37.6k vertices
/// in view).
const PADDY_SHARE: f32 = 0.08;

/// Share of Glasswork's level columns that get something: the canyon floor
/// had the sparsest ground left and room in the budget (37k vertices in view).
const CANYON_SHARE: f32 = 0.09;

/// Share of Parallax Engine's level columns that get something. Its plates
/// are level, so nearly every column could take one: a little under the old
/// 0.07, as the railway things cost more than bolts (39.6k vertices in view
/// before them, 42.4k after).
const ENGINE_SHARE: f32 = 0.06;

/// Share of Copper Circuit's level columns that get something. The mesas had
/// stones and scrub mostly, and room in the budget (41.0k vertices in view
/// before the old works, 42.9k after). Its insulators and boxes cost more than
/// stones: at 0.06 the biome went over the cap.
const MESA_SHARE: f32 = 0.055;

/// Share of Ember Relay's level columns that get something. The black rock
/// had stubs, cinders and stones only, and room in the budget (41.5k vertices
/// in view before the forge's leavings, 43.9k after: under Tin Carousel's
/// 44.9k, so the most any biome draws does not rise). The ropes and
/// fumaroles cost more than stubs: 0.1 with them drew 44.7k, so 0.095 keeps
/// the biome at 43.9k.
const FORGE_SHARE: f32 = 0.095;

/// Night Courier's cars run in these lanes (`terrain::movers`): nothing there.
fn in_lane(theme: usize, x: f32) -> bool {
    theme == 11 && (4.0..12.0).contains(&x.abs())
}

/// How close to a plant's or landmark's foot nothing is put, metres.
const CLEAR: f32 = 1.4;

/// Where the things of piece `piece` lie: their kind, the middle of the
/// column's top and the column's cover.
fn bits(theme: usize, piece: usize, g: &Grid) -> Vec<(Bit, [f32; 3], Mat)> {
    let (kinds, share) = kit(theme);
    let total: f32 = kinds.iter().map(|k| k.1).sum();
    let floor = land(theme).floor;
    let feet: Vec<[f32; 3]> = (0..count(theme).0 + count(theme).1).filter_map(|k| spot(theme, piece, k).map(|s| s.0)).collect();
    let mut taken = vec![[false; W]; PIECE_M as usize];
    let mut out = Vec::new();
    let r = |i: usize, j: usize, salt: i32| super::rnd(i as i32 + 97 * piece as i32, j as i32, 4000 + 16 * theme as i32 + salt);
    // A row's ground is `g[j + 1]`; the last row and column hold no mound.
    for j in 0..PIECE_M as usize {
        for i in 0..W {
            if r(i, j, 0) >= share || taken[j][i] || super::structures::taken(theme, piece, (i as i32 - HALF) as f32 + 0.5, j as f32 + 0.5) {
                continue;
            }
            let (h, m) = g[j + 1][i];
            let [x, y, z] = [i as f32 - HALF as f32 + 0.5, FLOOR + h as f32, j as f32 + 0.5];
            // Water, and the valley's patches that shine in a drop, stay bare.
            let wet = m == Mat::Flow || (y <= FIELD_TOP && m != floor);
            let room = if x.abs() < FIELD_X { FIELD_TOP - y } else { TOP_SEEN - y };
            if wet || room < 1.0 || in_lane(theme, x) || feet.iter().any(|f| (f[0] - x).hypot(f[2] - z) < CLEAR) {
                continue;
            }
            let mut pick = r(i, j, 1) * total;
            let bit = kinds.iter().find(|k| {
                pick -= k.1;
                pick < 0.0
            });
            let mut bit = bit.map_or(kinds[0].0, |k| k.0);
            // A mound needs the column on its right and the one nearer level too.
            if bit == Bit::Mound {
                let level = i + 1 < W && j + 1 < PIECE_M as usize && [(i + 1, j), (i, j + 1), (i + 1, j + 1)].iter().all(|&(a, b)| g[b + 1][a] == (h, m) && !taken[b][a]);
                if !level || in_lane(theme, x + 1.0) {
                    bit = kinds[0].0;
                } else {
                    for (a, b) in [(i + 1, j), (i, j + 1), (i + 1, j + 1)] {
                        taken[b][a] = true;
                    }
                }
            }
            taken[j][i] = true;
            out.push((bit, [x, y, z], m));
        }
    }
    out
}

/// Put the things of a piece on its ground.
pub(super) fn scatter(f: &mut Faces, theme: usize, piece: usize, g: &Grid) {
    for (n, (bit, at, cover)) in bits(theme, piece, g).into_iter().enumerate() {
        put(f, theme, piece, n, bit, at, cover);
    }
}

/// Bit number `n` of a piece, standing on the middle of a column's top.
fn put(f: &mut Faces, theme: usize, piece: usize, n: usize, bit: Bit, [x, y, z]: [f32; 3], cover: Mat) {
    let r = |salt: i32| super::rnd(n as i32, piece as i32, 5000 + 16 * theme as i32 + salt);
    // Off the column's middle in whole tenths, as far as a thing `half` wide
    // keeps inside its column: nothing hangs over a step.
    let jig = |salt: i32, half: f32| ((r(salt) - 0.5) * 2.0 * (0.48 - half) * 10.0).trunc() / 10.0;
    if bit == Bit::Mound {
        // On the corner it shares with its three neighbours.
        let (cx, cz) = (x + 0.5, z + 0.5);
        f.block([cx, y + 0.25, cz], [2.0, 0.5, 2.0], cover);
        f.block([cx + jig(6, 0.0), y + 0.65, cz + jig(7, 0.0)], [1.0, 0.3, 1.0], cover);
        return;
    }
    let size = match bit {
        Bit::Tuft => [0.3, 0.25],
        Bit::Bale | Bit::Kerb => [0.32, 0.45],
        Bit::Crate => [0.35, 0.35],
        Bit::Bollard => [0.13, 0.13],
        Bit::Shard | Bit::Bolt => [0.3, 0.3],
        Bit::Aerial => [0.25, 0.1],
        Bit::Toadstool => [0.35, 0.35],
        Bit::Vent => [0.4, 0.4],
        Bit::Pipe => [0.16, 0.48],
        Bit::Scrub => [0.3, 0.3],
        Bit::Coil => [0.36, 0.25],
        Bit::Rod => [0.1, 0.1],
        Bit::Shoots => [0.1, 0.4],
        Bit::Lantern => [0.2, 0.2],
        Bit::Daisy => [0.18, 0.18],
        Bit::Cinder => [0.3, 0.3],
        Bit::Stub => [0.32, 0.32],
        Bit::Cluster => [0.3, 0.25],
        Bit::Chips => [0.35, 0.35],
        Bit::Geode => [0.3, 0.25],
        Bit::Shell => [0.2, 0.16],
        Bit::Urchin => [0.27, 0.27],
        Bit::Anemone => [0.18, 0.18],
        Bit::Ripple => [0.45, 0.3],
        Bit::Heather => [0.3, 0.27],
        Bit::Ashlar => [0.38, 0.3],
        Bit::Manhole => [0.36, 0.36],
        Bit::Drain => [0.32, 0.2],
        Bit::Cone => [0.42, 0.3],
        Bit::Bin => [0.3, 0.3],
        Bit::Hydrant => [0.2, 0.2],
        Bit::Gorse => [0.3, 0.27],
        Bit::Flint => [0.3, 0.25],
        Bit::Fence => [0.45, 0.06],
        Bit::Creel => [0.3, 0.22],
        Bit::Sheaf => [0.32, 0.3],
        Bit::Steps => [0.2, 0.42],
        Bit::Basket => [0.26, 0.4],
        Bit::Bamboo => [0.3, 0.22],
        Bit::Pane => [0.42, 0.24],
        Bit::Scree => [0.26, 0.42],
        Bit::Fissure => [0.12, 0.46],
        Bit::Vein => [0.46, 0.14],
        Bit::Rail => [0.42, 0.47],
        Bit::Cog => [0.34, 0.34],
        Bit::Valve => [0.24, 0.24],
        Bit::Coal => [0.32, 0.3],
        Bit::Insulator => [0.42, 0.2],
        Bit::Cable => [0.14, 0.47],
        Bit::Junction => [0.26, 0.24],
        Bit::Ore => [0.3, 0.27],
        Bit::Ingot => [0.26, 0.31],
        Bit::Chain => [0.1, 0.45],
        Bit::Crucible => [0.22, 0.44],
        Bit::Ash => [0.3, 0.26],
        Bit::Ropes => [0.42, 0.32],
        Bit::Fumarole => [0.32, 0.32],
        Bit::Barrel => [0.28, 0.28],
        Bit::Boards => [0.36, 0.42],
        Bit::Hoop => [0.24, 0.24],
        Bit::Peg => [0.1, 0.44],
        Bit::Stump => [0.26, 0.38],
        Bit::Fern => [0.44, 0.31],
        Bit::Root => [0.4, 0.32],
        Bit::Litter => [0.36, 0.36],
        Bit::Hole => [0.31, 0.39],
        Bit::Drum => [0.33, 0.43],
        Bit::Tracks => [0.26, 0.47],
        Bit::Fir => [0.25, 0.25],
        Bit::Star => [0.3, 0.3],
        Bit::Casts => [0.32, 0.32],
        Bit::Amphora => [0.16, 0.37],
        Bit::Brain => [0.28, 0.26],
        Bit::Clover => [0.26, 0.24],
        Bit::Molehill => [0.24, 0.22],
        Bit::Flags => [0.22, 0.36],
        Bit::Skep => [0.22, 0.24],
        _ => [0.45, 0.45],
    };
    let (x, z) = (x + jig(1, size[0]), z + jig(2, size[1]));
    match bit {
        Bit::Tuft => {
            for (k, (dx, dz)) in [(-0.18f32, -0.1f32), (0.08, 0.15), (0.2, -0.12)].into_iter().enumerate() {
                let h = 0.4 + 0.5 * r(3 + k as i32);
                f.block([x + dx, y + h / 2.0, z + dz], [0.2, h, 0.2], Mat::Leaf);
            }
        }
        Bit::Stone => {
            let (w, d) = (0.5 + 0.4 * r(3), 0.4 + 0.4 * r(4));
            f.block([x, y + 0.12, z], [w, 0.24, d], Mat::Rock);
            if r(5) < 0.4 {
                f.block([x + 0.05, y + 0.34, z - 0.05], [w * 0.5, 0.2, d * 0.5], Mat::Rock);
            }
        }
        Bit::Bale => {
            f.block([x, y + 0.3, z], [0.6, 0.6, 0.9], Mat::Pale);
            f.block([x, y + 0.31, z], [0.64, 0.62, 0.08], Mat::Dark);
        }
        Bit::Crate => {
            let s = 0.5 + 0.2 * r(3);
            f.block([x, y + s / 2.0, z], [s, s, s], Mat::Dark);
            if r(4) < 0.35 {
                f.block([x + 0.08, y + s + 0.2, z - 0.06], [0.4, 0.4, 0.4], Mat::Dark);
            }
        }
        Bit::Bollard => {
            f.block([x, y + 0.4, z], [0.2, 0.8, 0.2], Mat::Dark);
            f.block([x, y + 0.85, z], [0.26, 0.1, 0.26], if f.drop || r(3) < 0.3 { Mat::Glow } else { Mat::Rock });
        }
        Bit::Kerb => f.block([x, y + 0.1, z], [0.3, 0.2, 0.9], Mat::Rock),
        Bit::Drift => f.block([x, y + 0.08, z], [0.9, 0.16, 0.22], Mat::Dark),
        Bit::Bank => {
            f.block([x, y + 0.11, z], [0.9, 0.22, 0.6], Mat::Pale);
            f.block([x + 0.1, y + 0.3, z - 0.05], [0.55, 0.16, 0.35], Mat::Pale);
        }
        Bit::Shard => {
            let h = 0.5 + 0.4 * r(3);
            f.block([x - 0.06, y + h / 2.0, z], [0.18, h, 0.18], Mat::Leaf);
            f.block([x + 0.16, y + 0.18, z - 0.12], [0.14, 0.36, 0.14], Mat::Leaf);
        }
        Bit::Aerial => {
            f.block([x, y + 0.45, z], [0.1, 0.9, 0.1], Mat::Dark);
            f.block([x, y + 0.72, z], [0.5, 0.06, 0.06], Mat::Dark);
            f.block([x, y + 0.95, z], [0.14, 0.1, 0.14], if f.drop || r(3) < 0.3 { Mat::Glow } else { Mat::Rock });
        }
        Bit::Toadstool => {
            let cap = if f.drop || r(3) < 0.25 { Mat::Glow } else { Mat::Leaf };
            f.block([x - 0.08, y + 0.15, z], [0.12, 0.3, 0.12], Mat::Pale);
            f.block([x - 0.08, y + 0.36, z], [0.42, 0.12, 0.42], cap);
            if r(4) < 0.5 {
                f.block([x + 0.2, y + 0.08, z + 0.2], [0.08, 0.16, 0.08], Mat::Pale);
                f.block([x + 0.2, y + 0.2, z + 0.2], [0.22, 0.08, 0.22], cap);
            }
        }
        Bit::Log => {
            let size = if r(3) < 0.5 { [0.9, 0.3, 0.32] } else { [0.32, 0.3, 0.9] };
            f.block([x, y + 0.15, z], size, Mat::Dark);
        }
        Bit::Vent => {
            f.block([x, y + 0.05, z], [0.8, 0.1, 0.8], Mat::Dark);
            f.block([x, y + 0.12, z], [0.56, 0.04, 0.14], if f.drop || r(3) < 0.4 { Mat::Glow } else { Mat::Rock });
        }
        Bit::Pipe => {
            f.block([x, y + 0.14, z], [0.24, 0.24, 0.96], Mat::Rock);
            f.block([x, y + 0.16, z + 0.2 * (r(3) - 0.5)], [0.32, 0.32, 0.12], Mat::Dark);
        }
        Bit::Bolt => {
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.2 * s, y + 0.06, z - 0.12 * s], [0.16, 0.12, 0.16], Mat::Rock);
            }
        }
        Bit::Scrub => {
            let w = 0.45 + 0.15 * r(3);
            f.block([x, y + 0.15, z], [w, 0.3, w * 0.9], Mat::Leaf);
            f.block([x + 0.05, y + 0.38, z - 0.04], [w * 0.55, 0.16, w * 0.5], Mat::Leaf);
        }
        Bit::Coil => {
            f.block([x, y + 0.25, z], [0.72, 0.5, 0.18], Mat::Dark);
            f.block([x, y + 0.25, z], [0.34, 0.24, 0.5], Mat::Rock);
        }
        Bit::Rod => {
            let h = 0.6 + 0.25 * r(3);
            f.block([x, y + 0.04, z], [0.2, 0.08, 0.2], Mat::Rock);
            f.block([x, y + h / 2.0, z], [0.06, h, 0.06], Mat::Dark);
            f.block([x, y + h + 0.04, z], [0.1, 0.08, 0.1], if f.drop || r(4) < 0.3 { Mat::Glow } else { Mat::Rock });
        }
        Bit::Shoots => {
            for k in 0..3 {
                let h = 0.3 + 0.25 * r(3 + k);
                f.block([x, y + h / 2.0, z + 0.3 * (k as f32 - 1.0)], [0.08, h, 0.08], Mat::Leaf);
            }
        }
        Bit::Lantern => {
            f.block([x, y + 0.2, z], [0.14, 0.4, 0.14], Mat::Rock);
            f.block([x, y + 0.52, z], [0.26, 0.24, 0.26], if f.drop || r(3) < 0.5 { Mat::Glow } else { Mat::Dark });
            f.block([x, y + 0.7, z], [0.4, 0.1, 0.4], Mat::Rock);
        }
        Bit::Daisy => {
            // Lit centres follow the garden's flowers: a few, and not more in a drop.
            let h = 0.3 + 0.3 * r(3);
            f.block([x, y + h / 2.0, z], [0.06, h, 0.06], Mat::Leaf);
            f.block([x, y + h + 0.03, z], [0.3, 0.05, 0.3], Mat::Pale);
            f.block([x, y + h + 0.07, z], [0.1, 0.04, 0.1], if r(4) < 0.2 { Mat::Glow } else { Mat::Rock });
        }
        Bit::Cinder => {
            let w = 0.42 + 0.14 * r(3);
            f.block([x, y + 0.13, z], [w, 0.26, w * 0.8], Mat::Dark);
            // The crack shows on top, as a thin seam across the lump.
            f.block([x, y + 0.27, z], [w * 0.8, 0.03, 0.06], if r(4) < 0.5 { Mat::Glow } else { Mat::Rock });
        }
        Bit::Stub => {
            let h = 0.35 + 0.45 * r(3);
            f.block([x, y + h / 2.0, z], [0.36, h, 0.36], Mat::Rock);
            if r(4) < 0.5 {
                f.block([x + 0.22, y + 0.12, z - 0.18], [0.22, 0.24, 0.22], Mat::Dark);
            }
        }
        Bit::Cluster => {
            // Each prism a little shorter, leaning out from the first.
            let h = 0.6 + 0.35 * r(3);
            // As few lit in a drop as in a verse: many would crowd the score.
            let tip = if r(4) < 0.2 { Mat::Glow } else { Mat::Pale };
            f.block([x, y + h / 2.0, z], [0.2, h, 0.2], Mat::Leaf);
            f.block([x, y + h + 0.06, z], [0.12, 0.12, 0.12], tip);
            for (k, (dx, dz)) in [(0.2f32, 0.08f32), (-0.16, -0.14)].into_iter().enumerate() {
                let s = h * [0.6, 0.4][k];
                f.block([x + dx, y + s / 2.0, z + dz], [0.14, s, 0.14], Mat::Leaf);
            }
        }
        Bit::Chips => {
            for (k, (dx, dz)) in [(-0.2f32, 0.12f32), (0.1, -0.2), (0.22, 0.2)].into_iter().enumerate() {
                let w = 0.14 + 0.1 * r(3 + k as i32);
                f.block([x + dx, y + 0.03, z + dz], [w, 0.06, w * 0.7], if k == 1 { Mat::Pale } else { Mat::Leaf });
            }
        }
        Bit::Geode => {
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.16 * s, y + 0.18, z], [0.24, 0.36, 0.48], Mat::Dark);
            }
            f.block([x, y + 0.14, z], [0.08, 0.28, 0.3], if r(3) < 0.5 { Mat::Glow } else { Mat::Leaf });
        }
        Bit::Shell => {
            f.block([x, y + 0.04, z], [0.36, 0.08, 0.3], Mat::Rock);
            // The lid sits back and up, so the inside shows towards the player.
            f.block([x, y + 0.14, z - 0.03], [0.34, 0.06, 0.26], Mat::Rock);
            if r(3) < 0.15 {
                f.block([x, y + 0.11, z + 0.06], [0.07, 0.06, 0.07], Mat::Glow);
            }
        }
        Bit::Urchin => {
            f.block([x, y + 0.12, z], [0.3, 0.24, 0.3], Mat::Dark);
            f.block([x, y + 0.14, z], [0.54, 0.04, 0.04], Mat::Dark);
            f.block([x, y + 0.14, z], [0.04, 0.04, 0.54], Mat::Dark);
            f.block([x, y + 0.24, z], [0.04, 0.28, 0.04], Mat::Dark);
        }
        Bit::Anemone => {
            // A few crowns are lit, and not more in a drop: the sea's coral already is.
            let h = 0.25 + 0.25 * r(3);
            f.block([x, y + 0.08, z], [0.28, 0.16, 0.28], Mat::Rock);
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.07 * s, y + 0.16 + h / 2.0, z + 0.05 * s], [0.06, h, 0.06], Mat::Leaf);
            }
            f.block([x, y + 0.18 + h, z], [0.32, 0.05, 0.32], if r(4) < 0.2 { Mat::Glow } else { Mat::Leaf });
        }
        Bit::Ripple => {
            for s in [-1.0f32, 1.0] {
                f.block([x, y + 0.05, z + 0.17 * s], [0.9, 0.1, 0.18], cover);
            }
        }
        Bit::Heather => {
            let w = 0.42 + 0.16 * r(3);
            f.block([x, y + 0.12, z], [w, 0.24, w * 0.85], Mat::Leaf);
            f.block([x - 0.04, y + 0.3, z + 0.03], [w * 0.6, 0.12, w * 0.5], if r(4) < 0.3 { Mat::Pale } else { Mat::Leaf });
        }
        Bit::Ashlar => {
            // Sunk to a third of its height, so it lies in the turf.
            let h = 0.3 + 0.2 * r(3);
            f.block([x - 0.06, y + h / 3.0, z], [0.6, h * 2.0 / 3.0, 0.5], Mat::Rock);
            if r(4) < 0.4 {
                f.block([x + 0.26, y + 0.09, z - 0.18], [0.2, 0.18, 0.2], Mat::Rock);
            }
        }
        Bit::Manhole => {
            // Proud of the paving by a few centimetres, so the rim catches light.
            f.block([x, y + 0.02, z], [0.72, 0.04, 0.72], Mat::Rock);
            f.block([x, y + 0.03, z], [0.58, 0.04, 0.58], Mat::Dark);
            f.block([x, y + 0.05, z], [0.5, 0.02, 0.06], Mat::Rock);
            f.block([x, y + 0.05, z], [0.06, 0.02, 0.5], Mat::Rock);
        }
        Bit::Drain => {
            f.block([x, y + 0.02, z], [0.64, 0.04, 0.4], Mat::Rock);
            for k in [-1.0f32, 0.0, 1.0] {
                f.block([x + 0.18 * k, y + 0.03, z], [0.08, 0.04, 0.3], Mat::Dark);
            }
        }
        Bit::Cone => {
            f.block([x, y + 0.03, z], [0.42, 0.06, 0.42], Mat::Dark);
            for (k, (w, h)) in [(0.3f32, 0.22f32), (0.22, 0.18), (0.13, 0.16)].into_iter().enumerate() {
                let base = [0.06, 0.28, 0.46][k];
                f.block([x, y + base + h / 2.0, z], [w, h, w], if k == 1 { Mat::Dark } else { Mat::Pale });
            }
            if r(3) < 0.35 {
                // One knocked over, lying along the kerb.
                f.block([x + 0.3, y + 0.06, z], [0.12, 0.12, 0.44], Mat::Pale);
            }
        }
        Bit::Bin => {
            f.block([x, y + 0.38, z], [0.5, 0.76, 0.5], Mat::Dark);
            if r(3) < 0.3 {
                // Left open: the lid stands up at the back.
                f.block([x, y + 1.0, z - 0.27], [0.56, 0.48, 0.05], Mat::Rock);
            } else {
                f.block([x, y + 0.79, z - 0.02], [0.56, 0.06, 0.58], Mat::Rock);
            }
            f.block([x, y + 0.08, z - 0.24], [0.56, 0.16, 0.06], Mat::Rock);
        }
        Bit::Hydrant => {
            f.block([x, y + 0.04, z], [0.3, 0.08, 0.3], Mat::Rock);
            f.block([x, y + 0.3, z], [0.2, 0.44, 0.2], Mat::Pale);
            f.block([x, y + 0.36, z], [0.38, 0.08, 0.08], Mat::Pale);
            f.block([x, y + 0.56, z], [0.26, 0.08, 0.26], Mat::Rock);
            f.block([x, y + 0.64, z], [0.1, 0.08, 0.1], Mat::Rock);
        }
        Bit::Gorse => {
            let w = 0.44 + 0.14 * r(3);
            f.block([x, y + 0.17, z], [w, 0.34, w * 0.9], Mat::Leaf);
            f.block([x + 0.04, y + 0.42, z - 0.03], [w * 0.6, 0.16, w * 0.55], Mat::Leaf);
            if r(4) < 0.3 {
                f.block([x + 0.04, y + 0.52, z - 0.03], [w * 0.3, 0.04, w * 0.3], Mat::Pale);
            }
        }
        Bit::Flint => {
            for (k, (dx, dz)) in [(-0.14f32, 0.06f32), (0.12, -0.1), (0.18, 0.16)].into_iter().enumerate() {
                if k == 2 && r(3) < 0.5 {
                    break;
                }
                let s = 0.14 + 0.08 * r(4 + k as i32);
                f.block([x + dx, y + s * 0.35, z + dz], [s, s * 0.7, s * 0.8], Mat::Dark);
            }
        }
        Bit::Fence => {
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.4 * s, y + 0.36, z], [0.1, 0.72, 0.1], Mat::Dark);
            }
            f.block([x, y + 0.58, z], [0.9, 0.07, 0.05], Mat::Dark);
            // Some have lost their lower rail.
            if r(3) < 0.6 {
                f.block([x, y + 0.3, z], [0.9, 0.07, 0.05], Mat::Dark);
            }
        }
        Bit::Creel => {
            f.block([x, y + 0.06, z], [0.56, 0.12, 0.4], Mat::Dark);
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.17 * s, y + 0.24, z], [0.05, 0.24, 0.4], Mat::Rock);
            }
            f.block([x, y + 0.37, z], [0.4, 0.04, 0.05], Mat::Rock);
        }
        Bit::Sheaf => {
            // Tied a third of the way up; the ears splay wider than the stalks.
            f.block([x, y + 0.3, z], [0.24, 0.6, 0.24], Mat::Pale);
            f.block([x, y + 0.24, z], [0.28, 0.06, 0.28], Mat::Dark);
            f.block([x, y + 0.66, z], [0.36, 0.12, 0.36], Mat::Pale);
            if r(3) < 0.4 {
                // A second sheaf leant against the first, lower and to the side.
                f.block([x + 0.2, y + 0.22, z - 0.12], [0.18, 0.44, 0.18], Mat::Pale);
                f.block([x + 0.2, y + 0.18, z - 0.12], [0.22, 0.05, 0.22], Mat::Dark);
            }
        }
        Bit::Steps => {
            let n = if r(3) < 0.5 { 2 } else { 3 };
            for k in 0..n {
                let dz = 0.3 * (k as f32 - (n - 1) as f32 / 2.0);
                let w = 0.26 + 0.1 * r(4 + k);
                f.block([x + 0.06 * (r(7 + k) - 0.5), y + 0.04, z + dz], [w, 0.08, 0.2], Mat::Rock);
            }
        }
        Bit::Basket => {
            f.block([x, y + 0.14, z], [0.4, 0.28, 0.4], Mat::Dark);
            f.block([x, y + 0.3, z], [0.48, 0.05, 0.48], Mat::Pale);
            if r(3) < 0.35 {
                // The lid, set down on the ground beside it.
                f.block([x + 0.04, y + 0.02, z + 0.3], [0.4, 0.04, 0.16], Mat::Pale);
            }
        }
        Bit::Bamboo => {
            let n = if r(3) < 0.5 { 2 } else { 3 };
            for (k, (dx, dz)) in [(-0.1f32, 0.04f32), (0.1, -0.08), (0.02, 0.14)].into_iter().take(n).enumerate() {
                // Under a metre: the room the field leaves on its banks.
                let h = 0.6 + 0.35 * r(4 + k as i32);
                f.block([x + dx, y + h / 2.0, z + dz], [0.08, h, 0.08], Mat::Leaf);
                f.block([x + dx, y + h * 0.45, z + dz], [0.1, 0.04, 0.1], Mat::Dark);
                if k == 0 {
                    // One leaf off the top, sideways.
                    f.block([x + dx - 0.1, y + h - 0.06, z + dz], [0.2, 0.03, 0.08], Mat::Leaf);
                }
            }
        }
        Bit::Pane => {
            // The sill, then the glass: one side stands taller, where it broke.
            let h = 0.45 + 0.25 * r(3);
            let s = if r(4) < 0.5 { -1.0 } else { 1.0 };
            f.block([x, y + 0.05, z], [0.84, 0.1, 0.16], Mat::Dark);
            f.block([x, y + 0.1 + h / 2.0, z], [0.72, h, 0.06], Mat::Leaf);
            f.block([x + 0.18 * s, y + 0.1 + h + 0.1, z], [0.36, 0.2, 0.06], Mat::Leaf);
            if r(5) < 0.4 {
                // The piece that broke off, flat on the ground in front.
                f.block([x - 0.12 * s, y + 0.02, z + 0.16], [0.34, 0.04, 0.12], Mat::Pale);
            }
        }
        Bit::Scree => {
            for (k, (s, dx)) in [(0.4f32, -0.04f32), (0.28, 0.1), (0.18, -0.08)].into_iter().enumerate() {
                let s = s * (0.85 + 0.3 * r(3 + k as i32));
                let dz = [-0.24, 0.1, 0.34][k];
                f.block([x + dx, y + s * 0.4, z + dz], [s * 1.2, s * 0.8, s], Mat::Rock);
            }
        }
        Bit::Fissure => {
            f.block([x, y + 0.01, z], [0.18, 0.02, 0.9], Mat::Dark);
            for (k, dz) in [-0.22f32, 0.18].into_iter().enumerate() {
                let h = 0.2 + 0.25 * r(3 + k as i32);
                f.block([x, y + h / 2.0, z + dz], [0.08, h, 0.1], Mat::Leaf);
            }
        }
        Bit::Vein => {
            let h = 0.35 + 0.3 * r(3);
            let s = if r(4) < 0.5 { -1.0 } else { 1.0 };
            f.block([x, y + 0.02, z], [0.9, 0.04, 0.1], Mat::Pale);
            f.block([x + 0.32 * s, y + h / 2.0, z], [0.14, h, 0.14], Mat::Leaf);
            f.block([x + 0.32 * s, y + h + 0.04, z], [0.08, 0.08, 0.08], Mat::Pale);
        }
        Bit::Rail => {
            for s in [-1.0f32, 1.0] {
                f.block([x, y + 0.04, z + 0.26 * s], [0.8, 0.08, 0.18], Mat::Dark);
                f.block([x + 0.22 * s, y + 0.12, z], [0.06, 0.08, 0.92], Mat::Rock);
            }
        }
        Bit::Cog => {
            let mut cog = |w: f32, base: f32, dx: f32, dz: f32| {
                f.block([x + dx, y + base + 0.04, z + dz], [w * 0.6, 0.08, w * 0.6], Mat::Rock);
                f.block([x + dx, y + base + 0.04, z + dz], [w, 0.06, w * 0.2], Mat::Rock);
                f.block([x + dx, y + base + 0.04, z + dz], [w * 0.2, 0.06, w], Mat::Rock);
            };
            cog(0.64, 0.0, 0.0, 0.0);
            if r(3) < 0.4 {
                // A smaller cog dropped on the first, off its middle.
                cog(0.36, 0.08, 0.1, -0.08);
            }
        }
        Bit::Valve => {
            f.block([x, y + 0.03, z], [0.28, 0.06, 0.28], Mat::Dark);
            let h = 0.3 + 0.2 * r(3);
            f.block([x, y + h / 2.0, z], [0.1, h, 0.1], Mat::Rock);
            // The handwheel, flat on top: two spokes crossed under a dark rim.
            f.block([x, y + h, z], [0.44, 0.04, 0.06], Mat::Dark);
            f.block([x, y + h, z], [0.06, 0.04, 0.44], Mat::Dark);
            f.block([x, y + h + 0.03, z], [0.3, 0.02, 0.3], Mat::Dark);
        }
        Bit::Coal => {
            let w = 0.5 + 0.12 * r(3);
            f.block([x, y + 0.09, z], [w, 0.18, w * 0.85], Mat::Dark);
            f.block([x - 0.04, y + 0.25, z + 0.03], [w * 0.55, 0.14, w * 0.5], Mat::Dark);
            f.block([x + 0.26, y + 0.05, z - 0.2], [0.12, 0.1, 0.12], Mat::Dark);
        }
        Bit::Insulator => {
            if r(3) < 0.5 {
                // Still standing on its pin: three discs, narrowing upwards.
                f.block([x, y + 0.25, z], [0.06, 0.5, 0.06], Mat::Dark);
                for (k, w) in [0.32f32, 0.28, 0.24].into_iter().enumerate() {
                    f.block([x, y + 0.14 + 0.14 * k as f32, z], [w, 0.06, w], Mat::Pale);
                }
            } else {
                // Fallen across the way: the discs stand on edge along the pin.
                f.block([x, y + 0.12, z], [0.8, 0.05, 0.05], Mat::Dark);
                for k in [-1.0f32, 0.0, 1.0] {
                    f.block([x + 0.2 * k, y + 0.13, z], [0.06, 0.26, 0.26], Mat::Pale);
                }
            }
        }
        Bit::Cable => {
            // A run on the ground, kinked up over a stone in its middle.
            f.block([x, y + 0.04, z], [0.08, 0.08, 0.92], Mat::Dark);
            f.block([x, y + 0.08, z], [0.2, 0.16, 0.2], Mat::Rock);
            f.block([x, y + 0.2, z], [0.08, 0.08, 0.3], Mat::Dark);
        }
        Bit::Junction => {
            let h = 0.45 + 0.2 * r(3);
            f.block([x, y + h / 2.0, z], [0.4, h, 0.32], Mat::Dark);
            f.block([x, y + h + 0.03, z], [0.48, 0.06, 0.4], Mat::Rock);
            // Ribs on one side, a plate on the side that faces the player.
            for k in [-1.0f32, 1.0] {
                f.block([x + 0.21, y + h / 2.0, z + 0.08 * k], [0.04, h * 0.7, 0.04], Mat::Rock);
            }
            f.block([x, y + h * 0.6, z + 0.17], [0.18, 0.14, 0.02], Mat::Pale);
        }
        Bit::Ore => {
            let w = 0.42 + 0.14 * r(3);
            f.block([x, y + 0.14, z], [w, 0.28, w * 0.85], Mat::Rock);
            // Weathered copper on top, and a smaller lump knocked off.
            f.block([x - 0.03, y + 0.3, z + 0.02], [w * 0.6, 0.05, w * 0.5], Mat::Leaf);
            if r(4) < 0.5 {
                f.block([x + 0.24, y + 0.07, z - 0.16], [0.14, 0.14, 0.14], Mat::Leaf);
            }
        }
        Bit::Ingot => {
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.1 * s, y + 0.06, z], [0.16, 0.12, 0.6], Mat::Leaf);
            }
            f.block([x, y + 0.18, z + 0.1 * (r(3) - 0.5)], [0.5, 0.12, 0.16], Mat::Leaf);
        }
        Bit::Chain => {
            // Four links, flat and upright in turn, a little off a straight line.
            for k in 0..4 {
                let dz = 0.22 * (k as f32 - 1.5);
                let dx = 0.04 * (r(3 + k) - 0.5);
                let size = if k % 2 == 0 { [0.16, 0.04, 0.24] } else { [0.04, 0.16, 0.24] };
                f.block([x + dx, y + size[1] / 2.0, z + dz], size, Mat::Leaf);
            }
        }
        Bit::Crucible => {
            // On its side, its mouth to the player, so the dark inside shows.
            f.block([x, y + 0.18, z - 0.02], [0.4, 0.36, 0.42], Mat::Leaf);
            f.block([x, y + 0.18, z + 0.2], [0.3, 0.26, 0.04], Mat::Dark);
            if r(3) < 0.5 {
                // What ran out of it, cooled flat on the rock.
                f.block([x + 0.04, y + 0.015, z + 0.33], [0.3, 0.03, 0.2], Mat::Dark);
            }
        }
        Bit::Ash => {
            // Low, so the pale heap stays under the eye's line to the field.
            let w = 0.44 + 0.14 * r(3);
            f.block([x, y + 0.06, z], [w, 0.12, w * 0.85], Mat::Pale);
            f.block([x + 0.04, y + 0.16, z - 0.03], [w * 0.5, 0.08, w * 0.45], Mat::Pale);
        }
        Bit::Ropes => {
            // Each fold a little lower than the one behind it, bowed to one side.
            let s = if r(3) < 0.5 { -1.0 } else { 1.0 };
            for (k, dz) in [-0.22f32, 0.0, 0.22].into_iter().enumerate() {
                let h = 0.12 - 0.025 * k as f32;
                f.block([x + 0.05 * s * (1.0 - k as f32), y + h / 2.0, z + dz], [0.76, h, 0.12], Mat::Dark);
            }
        }
        Bit::Fumarole => {
            // The ring, the dark throat inside it, and its far lip built up.
            f.block([x, y + 0.08, z], [0.6, 0.16, 0.6], Mat::Rock);
            f.block([x, y + 0.161, z], [0.32, 0.02, 0.32], Mat::Dark);
            f.block([x + 0.1 * (r(3) - 0.5), y + 0.2, z - 0.22], [0.34, 0.08, 0.14], Mat::Rock);
        }
        Bit::Barrel => {
            let h = 0.5 + 0.12 * r(3);
            f.block([x, y + h / 2.0, z], [0.4, h, 0.4], Mat::Dark);
            // The hoops stand proud of the staves, a third from each end.
            for k in [1.0f32, 2.0] {
                f.block([x, y + h * k / 3.0, z], [0.44, 0.05, 0.44], Mat::Rock);
            }
            if r(4) < 0.35 {
                // Its lid, leant on the side away from the way.
                let s = if x < 0.0 { -1.0 } else { 1.0 };
                f.block([x + 0.25 * s, y + 0.17, z], [0.04, 0.34, 0.34], Mat::Dark);
            }
        }
        Bit::Boards => {
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.2 * s, y + 0.03, z], [0.08, 0.06, 0.84], Mat::Dark);
            }
            for k in [-1.0f32, 0.0, 1.0] {
                f.block([x, y + 0.08, z + 0.28 * k], [0.72, 0.04, 0.2], Mat::Dark);
            }
        }
        Bit::Hoop => {
            // Four flat sides of a square ring, pale as the stall's rings.
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.2 * s, y + 0.02, z], [0.08, 0.04, 0.48], Mat::Pale);
                f.block([x, y + 0.02, z + 0.2 * s], [0.32, 0.04, 0.08], Mat::Pale);
            }
            if r(3) < 0.4 {
                // The block it was thrown at, and missed.
                f.block([x, y + 0.1, z], [0.16, 0.2, 0.16], Mat::Dark);
            }
        }
        Bit::Peg => {
            f.block([x, y + 0.08, z + 0.34], [0.12, 0.16, 0.1], Mat::Dark);
            // The guy line rises away from the player towards a tent unseen.
            for k in 0..3 {
                let k = k as f32;
                f.block([x, y + 0.16 + 0.1 * k, z + 0.18 - 0.24 * k], [0.04, 0.04, 0.24], Mat::Rock);
            }
        }
        Bit::Stump => {
            let h = 0.3 + 0.25 * r(3);
            f.block([x, y + h / 2.0, z], [0.5, h, 0.5], Mat::Dark);
            // The cut face: pale wood round a dark heart, a hair above the bark.
            f.block([x, y + h + 0.01, z], [0.42, 0.02, 0.42], Mat::Pale);
            f.block([x, y + h + 0.015, z], [0.14, 0.02, 0.14], Mat::Dark);
            if r(4) < 0.4 {
                // A shelf of bracket fungus on the side to the player.
                f.block([x - 0.04, y + h * 0.55, z + 0.3], [0.3, 0.05, 0.14], Mat::Rock);
            }
        }
        Bit::Fern => {
            // A crown under two crossed fronds; the fronds to the sides droop
            // at their tips, as the player sees them across the way.
            let h = 0.28 + 0.12 * r(3);
            f.block([x, y + h / 2.0, z], [0.14, h, 0.14], Mat::Leaf);
            f.block([x, y + h, z], [0.6, 0.04, 0.1], Mat::Leaf);
            f.block([x, y + h - 0.02, z], [0.1, 0.04, 0.6], Mat::Leaf);
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.36 * s, y + h - 0.08, z], [0.14, 0.04, 0.08], Mat::Leaf);
            }
        }
        Bit::Root => {
            // Out of the floor at both ends, over the top in a low arch.
            for s in [-1.0f32, 1.0] {
                f.block([x + 0.32 * s, y + 0.07, z], [0.14, 0.14, 0.14], Mat::Dark);
            }
            f.block([x, y + 0.17, z], [0.64, 0.1, 0.12], Mat::Dark);
            if r(3) < 0.4 {
                // A smaller root along the way, under the first.
                f.block([x + 0.1, y + 0.04, z + 0.06], [0.08, 0.08, 0.52], Mat::Dark);
            }
        }
        Bit::Litter => {
            // Flat, so the leaves stay part of the floor and never stand out.
            // Only their tops are drawn: no one sees a leaf's edge.
            for (k, (dx, dz)) in [(-0.2f32, 0.1f32), (0.05, -0.18), (0.2, 0.14)].into_iter().enumerate() {
                let w = 0.07 + 0.04 * r(3 + k as i32);
                f.level([x + dx - w, x + dx + w], y + 0.02, [z + dz - 0.7 * w, z + dz + 0.7 * w], 1.0, if k % 2 == 0 { Mat::Leaf } else { Mat::Dark });
            }
            // The twig, a hair over the leaves it lies across.
            f.level([x - 0.27, x + 0.23], y + 0.03, [z - 0.04, z], 1.0, Mat::Dark);
        }
        Bit::Hole => {
            // The rim a hair above the snow; the water a face on it.
            f.block([x, y + 0.02, z], [0.62, 0.04, 0.62], Mat::Leaf);
            f.level([x - 0.18, x + 0.18], y + 0.05, [z - 0.18, z + 0.18], 1.0, Mat::Dark);
            if r(3) < 0.6 {
                // The dug snow, heaped on the far side, low.
                f.block([x + 0.1 * (r(4) - 0.5), y + 0.07, z - 0.32], [0.5, 0.14, 0.14], Mat::Pale);
            }
        }
        Bit::Drum => {
            // On its side across the way, its end to the player's side.
            let w = 0.56 + 0.1 * r(3);
            f.block([x, y + 0.17, z], [w, 0.34, 0.34], Mat::Dark);
            f.block([x - 0.04, y + 0.36, z], [w * 0.7, 0.04, 0.3], Mat::Pale);
            if r(4) < 0.4 {
                // A second, stood on end beside it, its lid white.
                f.block([x + 0.08, y + 0.2, z + 0.28], [0.3, 0.4, 0.3], Mat::Dark);
                f.block([x + 0.08, y + 0.41, z + 0.28], [0.26, 0.02, 0.26], Mat::Pale);
            }
        }
        Bit::Tracks => {
            // Pressed into the snow: two dark lines on it, never a shape. Only
            // their tops are drawn, a quarter of what two thin blocks cost.
            for s in [-1.0f32, 1.0] {
                f.level([x + 0.22 * s - 0.04, x + 0.22 * s + 0.04], y + 0.01, [z - 0.47, z + 0.47], 1.0, Mat::Rock);
            }
        }
        Bit::Fir => {
            // Two tiers narrowing up, and the snow on its tip.
            let h = 0.3 + 0.1 * r(3);
            f.block([x, y + h / 2.0, z], [0.5, h, 0.5], Mat::Leaf);
            f.block([x, y + 1.4 * h, z], [0.28, 0.8 * h, 0.28], Mat::Leaf);
            f.block([x, y + 1.8 * h + 0.05, z], [0.12, 0.1, 0.12], Mat::Pale);
        }
        Bit::Star => {
            // Two arms crossed a hair above the sand, one longer, so it does
            // not read as a plus sign; its middle shares their colour.
            let (a, b) = (0.26 + 0.04 * r(3), 0.2 + 0.04 * r(4));
            f.level([x - a, x + a], y + 0.02, [z - 0.05, z + 0.05], 1.0, Mat::Rock);
            f.level([x - 0.05, x + 0.05], y + 0.02, [z - b, z + b], 1.0, Mat::Rock);
        }
        Bit::Casts => {
            // Burrow mouths, never a shape: a third of a stone's cost.
            for (k, (dx, dz)) in [(-0.2f32, -0.12f32), (0.12, 0.2), (0.22, -0.18)].into_iter().enumerate() {
                let w = 0.05 + 0.04 * r(3 + k as i32);
                f.level([x + dx - w, x + dx + w], y + 0.01, [z + dz - w, z + dz + w], 1.0, Mat::Dark);
            }
        }
        Bit::Amphora => {
            // Half sunk along the way, its neck to the player and its mouth a
            // dark face on the neck's end.
            f.block([x, y + 0.11, z - 0.06], [0.28, 0.22, 0.5], Mat::Rock);
            f.block([x, y + 0.1, z + 0.28], [0.14, 0.12, 0.16], Mat::Rock);
            f.across([x - 0.04, x + 0.04], [y + 0.06, y + 0.14], z + 0.361, 1.0, Mat::Dark);
        }
        Bit::Brain => {
            let w = 0.42 + 0.12 * r(3);
            f.block([x, y + 0.1, z], [w, 0.2, w * 0.9], Mat::Rock);
            f.block([x, y + 0.26, z], [w * 0.7, 0.12, w * 0.6], Mat::Rock);
            // The groove that makes it a brain and not a stone.
            f.level([x - w * 0.3, x + w * 0.3], y + 0.321, [z - 0.025, z + 0.025], 1.0, Mat::Dark);
        }
        Bit::Clover => {
            // Three round leaves about a dark gap in the grass, never a shape.
            f.level([x - 0.06, x + 0.06], y + 0.01, [z - 0.06, z + 0.06], 1.0, Mat::Dark);
            let w = 0.08 + 0.03 * r(3);
            for (dx, dz) in [(-0.13f32, 0.06f32), (0.13, 0.06), (0.0, -0.13)] {
                f.level([x + dx - w, x + dx + w], y + 0.02, [z + dz - w, z + dz + w], 1.0, Mat::Leaf);
            }
        }
        Bit::Molehill => {
            let w = 0.38 + 0.08 * r(3);
            f.block([x, y + 0.07, z], [w, 0.14, w * 0.9], Mat::Dark);
            f.block([x + 0.04 * (r(4) - 0.5), y + 0.19, z], [w * 0.55, 0.1, w * 0.5], Mat::Dark);
        }
        Bit::Flags => {
            // Two stones on the path to the garden, the nearer a little aside.
            let s = if r(3) < 0.5 { -1.0 } else { 1.0 };
            for (dx, dz) in [(0.0f32, -0.22f32), (0.06 * s, 0.22)] {
                f.level([x + dx - 0.16, x + dx + 0.16], y + 0.01, [z + dz - 0.13, z + dz + 0.13], 1.0, Mat::Rock);
            }
        }
        Bit::Skep => {
            // Straw coiled into a dome, in three tiers narrowing up.
            f.block([x, y + 0.11, z], [0.42, 0.22, 0.42], Mat::Rock);
            f.block([x, y + 0.3, z], [0.3, 0.16, 0.3], Mat::Rock);
            f.block([x, y + 0.42, z], [0.14, 0.08, 0.14], Mat::Rock);
            // The door at its foot, a dark face on the side to the player.
            f.across([x - 0.05, x + 0.05], [y, y + 0.08], z + 0.211, 1.0, Mat::Dark);
        }
        Bit::Mound => unreachable!(),
    }
}

/// The ground level under every bit of `theme`'s piece `piece`, from scratch,
/// to check against.
#[cfg(test)]
fn ground_at(theme: usize, piece: usize, x: f32, z: f32) -> (i32, Mat) {
    super::column(theme, &land(theme), (x + HALF as f32).floor() as i32, piece as i32 * PIECE_M + z.floor() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::{grid, PIECES, THEMES};

    #[test]
    fn every_biome_has_busy_ground() {
        for theme in 0..THEMES {
            for piece in 0..PIECES {
                let n = bits(theme, piece, &grid(theme, piece)).len();
                assert!((15..=80).contains(&n), "theme {theme} piece {piece}: {n} bits");
            }
        }
    }

    #[test]
    fn bits_sit_on_dry_ground_clear_of_props_and_lanes() {
        for theme in 0..THEMES {
            let mut kinds = Vec::new();
            for piece in 0..PIECES {
                let g = grid(theme, piece);
                let feet: Vec<[f32; 3]> = (0..count(theme).0 + count(theme).1).filter_map(|k| spot(theme, piece, k).map(|s| s.0)).collect();
                let all = bits(theme, piece, &g);
                for &(bit, [x, y, z], m) in &all {
                    let (h, under) = ground_at(theme, piece, x, z);
                    assert_eq!((FLOOR + h as f32, under), (y, m), "theme {theme}: {bit:?} at {x} {z}");
                    assert_ne!(m, Mat::Flow);
                    assert!(!in_lane(theme, x), "{bit:?} in a lane at {x}");
                    assert!(feet.iter().all(|f| (f[0] - x).hypot(f[2] - z) >= CLEAR));
                    if !kinds.contains(&bit) {
                        kinds.push(bit);
                    }
                }
                // No two on one column.
                for (a, p) in all.iter().enumerate() {
                    assert!(all[a + 1..].iter().all(|q| q.1 != p.1));
                }
            }
            assert!(kinds.len() >= 3, "theme {theme}: only {kinds:?}");
            // Every kind of the biome's set turns up somewhere along the way.
            assert!(kit(theme).0.iter().all(|k| kinds.contains(&k.0)), "theme {theme}: only {kinds:?}");
        }
    }

    #[test]
    fn salt_radios_tracks_are_only_their_tops() {
        let (theme, piece) = (9, 0);
        let all = bits(theme, piece, &grid(theme, piece));
        let (n, &(bit, at, cover)) = all.iter().enumerate().find(|b| b.1 .0 == Bit::Tracks).expect("tracks in piece 0");
        let mut f = Faces::default();
        put(&mut f, theme, piece, n, bit, at, cover);
        // Two quads of two triangles, both facing up, a hair above the snow.
        assert!(f.back.is_empty());
        assert_eq!(f.front.len(), 2 * 6);
        assert!(f.front.iter().all(|v| v.pos[1] == at[1] + 0.01 && v.nrm[1] > 0.0));
    }

    #[test]
    fn undertows_starfish_and_casts_are_only_their_tops() {
        let (theme, piece) = (6, 0);
        let all = bits(theme, piece, &grid(theme, piece));
        for (kind, quads) in [(Bit::Star, 2), (Bit::Casts, 3)] {
            let (n, &(bit, at, cover)) = all.iter().enumerate().find(|b| b.1 .0 == kind).expect("in piece 0");
            let mut f = Faces::default();
            put(&mut f, theme, piece, n, bit, at, cover);
            // Flat on the sand, facing up: nothing to see from the side.
            assert!(f.back.is_empty());
            assert_eq!(f.front.len(), quads * 6, "{kind:?}");
            assert!(f.front.iter().all(|v| v.pos[1] > at[1] && v.pos[1] <= at[1] + 0.02 && v.nrm[1] > 0.0), "{kind:?}");
        }
    }

    #[test]
    fn litter_clover_and_stepping_stones_are_only_their_tops() {
        for (theme, kind, quads) in [(8, Bit::Litter, 4), (3, Bit::Clover, 4), (3, Bit::Flags, 2)] {
            let (piece, n, (bit, at, cover)) = (0..PIECES)
                .find_map(|piece| bits(theme, piece, &grid(theme, piece)).into_iter().enumerate().find(|b| b.1 .0 == kind).map(|(n, b)| (piece, n, b)))
                .expect("somewhere along the way");
            let mut f = Faces::default();
            put(&mut f, theme, piece, n, bit, at, cover);
            assert!(f.back.is_empty(), "{kind:?}");
            assert_eq!(f.front.len(), quads * 6, "{kind:?}");
            assert!(f.front.iter().all(|v| v.pos[1] > at[1] && v.pos[1] <= at[1] + 0.03 && v.nrm[1] > 0.0), "{kind:?}");
        }
    }

    #[test]
    fn bits_are_small_and_stay_under_the_targets() {
        for theme in 0..THEMES {
            for piece in 0..PIECES {
                let g = grid(theme, piece);
                for drop in [false, true] {
                    for (n, (bit, at, cover)) in bits(theme, piece, &g).into_iter().enumerate() {
                        let mut f = Faces { drop, ..Faces::default() };
                        put(&mut f, theme, piece, n, bit, at, cover);
                        assert!(!f.front.is_empty());
                        for v in f.front.iter().chain(&f.back) {
                            let [x, y, z] = v.pos;
                            // Inside its column (a mound: its four), on the ground and low.
                            let reach = if bit == Bit::Mound { 1.5 } else { 0.5 };
                            assert!((x - at[0]).abs() <= reach && (z - at[2]).abs() <= reach, "{bit:?}: {:?}", v.pos);
                            assert!((at[1] - 1e-3..=at[1] + 1.3).contains(&y), "{bit:?}: {:?}", v.pos);
                            assert!((0.0..=PIECE_M as f32).contains(&z), "inside its piece: {z}");
                            assert!(x.abs() >= FIELD_X || y <= FIELD_TOP + 1e-3, "theme {theme}: {:?}", v.pos);
                        }
                    }
                }
            }
        }
    }
}
