//! Walls and beams (`pulsefire_core::obstacle`) as voxels: a broken lattice
//! one can see targets through, a lit edge on the open side that goes out
//! once the head is clear, and an arrow that says which way to go. Drawing
//! only.

use pulsefire_core::judge::Arena;
use pulsefire_core::geom::Vec3;
use pulsefire_core::obstacle::{Kind, Obstacle, EDGE_M, VIEW_M};

use crate::debris::{self, Burst, Voxel};
use crate::game::{hash01, Scene, View};
use crate::math::QUAT_ID;
use crate::mesh::MeshId;

pub(crate) mod gunner;
mod materials;
pub(crate) mod slug;
mod sightlines;
use materials::Blocks;
pub(crate) use sightlines::Sightlines;

/// Side of a block, metres.
const BLOCK: f32 = 0.2;
/// Blocks across a wall, and down from its top.
const WALL: (i32, i32) = (6, 8);
/// Top of a wall over the eyes.
const WALL_TOP: f32 = 0.6;
/// Blocks across a beam to each side of the middle, and up.
const BEAM: (i32, i32) = (6, 3);
/// No hand colour, no mine: danger red, also told by its shape and arrow.
const EDGE: [f32; 3] = [1.0, 0.16, 0.20];
const ARROW: [f32; 4] = [1.0, 0.92, 0.85, 0.8];
const INK: [f32; 4] = [0.01, 0.01, 0.02, 0.0];
/// The lit edge of the next one goes out over this many metres past the
/// judged edge, so it only dims for a head that is clear, and head jitter
/// at the line shades it instead of making it flicker.
const OUT_M: f32 = 0.02;
/// Light of the lattice blocks, and of an edge that has gone out.
const BODY_LIGHT: f32 = 0.25;
/// It is gone before it fills the view: blocks shrink away between these
/// distances from the face.
const FADE_M: (f32, f32) = (1.1, 0.4);

/// Arrow pointing right, rotated to point through the opening.
const CHEVRON: [(f32, f32); 5] = [(-1.0, 2.0), (0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, -2.0)];

/// Overlap the steps so the arrow stays connected at distance. Outline the
/// strokes only: the middle stays open. Two layers of tiles cost 40 vertices
/// per eye, down from 120 for the five cubes. Draw all the ink first.
fn arrow(scene: &mut Scene, slots: [[f32; 3]; 3], [dx, dy]: [f32; 2], distance: f32, grow: f32) {
    // About two pixels of outline in the CI stereo rig from 6 to 12 m.
    // Limit the whole arrow to 40 cm along the direction of travel so
    // even the far duck cue fits above the beam's red row.
    let pitch = 0.085;
    let face = 0.12 * (distance / 15.0).clamp(1.0, 1.15);
    let border = 0.028 * (distance / 6.0).max(1.0);
    let ink = (face + 2.0 * border).min(0.226);
    let along = pitch + 0.5 * ink;
    let across = along + pitch;
    let half = if dx == 0.0 { [across, along] } else { [along, across] };
    let draw = |scene: &mut Scene, centre: [f32; 3], scale: f32| {
        if scale < 0.25 * grow || scale <= 0.0 {
            return; // avoid a white speck at the start or end of a handoff
        }
        for (colour, size, z) in [(INK, ink, 0.16), (ARROW, face, 0.165)] {
            for (x, y) in CHEVRON {
                let pos = [
                    centre[0] + (dx * x - dy * y) * pitch * scale,
                    centre[1] + (dy * x + dx * y) * pitch * scale,
                    centre[2] + z,
                ];
                scene.push(MeshId::Tile, pos, [size * scale, size * scale, 1.0], QUAT_ID, colour);
            }
        }
    };
    // Keep one chevron unless it has to shrink. As it yields, grow a
    // second one in a clear spot. The two meet at 76% of normal size.
    let primary = grow.min(scene.sightlines.arrow_scale(slots[0], half));
    draw(scene, slots[0], primary);
    let need = grow.min(4.0 * (0.95 * grow - primary));
    if need <= 0.0 {
        return;
    }
    // A horizontal hold can span the entire beam. Try the other two
    // positions first, then just beyond the obstacle on its blocked side.
    // Keep the cue on a fixed grid so it never follows a moving enemy.
    let mut best = (slots[1], 0.0);
    for offset in [0.0, 2.5 * BLOCK, 5.0 * BLOCK] {
        for [x, y, z] in slots {
            let centre = [x - dx * offset, y - dy * offset, z];
            if (centre[0] - slots[0][0]).abs() < 2.0 * half[0] && (centre[1] - slots[0][1]).abs() < 2.0 * half[1] {
                continue;
            }
            let fit = scene.sightlines.arrow_scale(centre, half);
            if fit >= grow {
                draw(scene, centre, need);
                return;
            }
            if fit > best.1 {
                best = (centre, fit);
            }
        }
    }
    draw(scene, best.0, need.min(best.1));
}

/// Every obstacle in view at `frame`, relative to the start of the run.
/// `live` falls from 1 to 0 on failure. `kick` is the musical pulse.
pub fn scene(scene: &mut Scene, view: &View, list: &[Obstacle], frame: i64, rate: u32, arena: &Arena, live: f32, kick: f32) {
    scene.sightlines.begin([0.0; 3], false);
    scene_from(scene, view, list, 0, frame, rate, arena, None, live, kick);
}

/// How far the lit edge has gone out, 0 to 1, for a head at `head` from
/// where it rests: 0 while it touches, 1 once clear by `OUT_M`.
pub(crate) fn edge_out(o: &Obstacle, head: Option<Vec3>) -> f32 {
    let Some(head) = head else { return 0.0 };
    let k = (o.margin(head) / OUT_M).clamp(0.0, 1.0);
    if k.is_nan() {
        return 0.0;
    }
    k * k * (3.0 - 2.0 * k)
}

// Keep the original index for the block pattern. In DODGE a second
// obstacle can already be visible when the first one is settled. `head` is
// the tracked head from where it rests (`game::rest`), None in WATCH: the
// edge of the first one goes out while it is clear.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scene_from(scene: &mut Scene, view: &View, list: &[Obstacle], first: usize, frame: i64, rate: u32, arena: &Arena, head_at: Option<Vec3>, live: f32, kick: f32) {
    let head = [arena.head.x, arena.head.y, arena.head.z];
    let pace = view.land_pace();
    for (i, o) in list.iter().enumerate().skip(first) {
        if matches!(o.kind, Kind::Slug { .. }) {
            continue; // `slug::scene`
        }
        // `ahead` keeps the music's pace: it comes into view, grows and
        // nears in the same beats at any RIDE SPEED. `d` is where it stands:
        // on the land, which RIDE SPEED slows, so it never slides over it.
        let ahead = o.distance(frame, rate);
        let d = ahead * pace;
        if d < FADE_M.1 || live <= 0.0 {
            continue;
        }
        if ahead > VIEW_M {
            break;
        }
        let blocks = Blocks::new(view);
        let grow = ((VIEW_M - ahead) / 3.0).min(1.0) * ((d - FADE_M.1) / (FADE_M.0 - FADE_M.1)).min(1.0) * live;
        // Brighter as it nears, never as bright as a target about to be shot.
        let near = 1.0 - ahead / VIEW_M;
        let mut put = |x: f32, y: f32, z: f32, size: f32, c: [f32; 3], light: f32| {
            let pos = [head[0] + x, head[1] + y, head[2] - d + z];
            let side = scene.sightlines.block(pos, size * grow);
            if side > 0.0 {
                scene.push(MeshId::Cube, pos, [side; 3], QUAT_ID, [c[0], c[1], c[2], light]);
            }
        };
        let out = if i == first { edge_out(o, head_at) } else { 0.0 };
        let lit = 0.35 + 0.35 * near + 0.2 * kick;
        let edge_light = lit * (1.0 - out) + BODY_LIGHT * out;
        let edge_colour = [0, 1, 2].map(|k| EDGE[k] * (1.0 - out) + blocks.body[k] * out);
        let cell = |a: i32, b: i32| hash01((i as u32 * 97 + 13).wrapping_add((a * 31 + b * 7 + 300) as u32));
        match o.kind {
            Kind::WallLeft | Kind::WallRight => {
                // Built as the left one; the right one is its mirror image.
                let side = if o.kind == Kind::WallLeft { 1.0 } else { -1.0 };
                let edge = o.clear - EDGE_M;
                for col in 0..WALL.0 {
                    for row in 0..WALL.1 {
                        let (x, y) = (edge - (col as f32 + 0.5) * BLOCK, WALL_TOP - (row as f32 + 0.5) * BLOCK);
                        if col == 0 {
                            put(side * x, y, 0.0, BLOCK * 0.94, edge_colour, edge_light);
                        } else if (col + row) % 2 == 0 && (col < 4 || cell(col, row) > 0.4) {
                            let c = blocks.at(col, row, cell(col, row));
                            put(side * x, y, 0.1 * (cell(row, col) - 0.5), BLOCK * 0.94, c, BODY_LIGHT);
                        }
                    }
                }
                // Between the inner columns at the two-beat warning. The
                // bottom two standing rows straddle -4 degrees. The inner
                // seated rows straddle eye height and the columns are closer.
                let (inset, y) = if arena.seated { (0.42, 0.0) } else { (0.8, -0.4) };
                let slots = [(inset, y), (0.96, 0.30), (0.43, -0.70)]
                    .map(|(x, y)| [head[0] + side * (edge - x), head[1] + y, head[2] - d]);
                arrow(scene, slots, [side, 0.0], d, grow);
            }
            Kind::Beam => {
                let bottom = EDGE_M - o.clear;
                for col in -BEAM.0..BEAM.0 {
                    for row in 0..BEAM.1 {
                        let (x, y) = ((col as f32 + 0.5) * BLOCK, bottom + (row as f32 + 0.5) * BLOCK);
                        if row == 0 {
                            put(x, y, 0.0, BLOCK * 0.94, edge_colour, edge_light);
                        } else if (col + row).rem_euclid(2) == 0 {
                            let c = blocks.at(col, BEAM.1 - 1 - row, cell(col, row));
                            put(x, y, 0.1 * (cell(row, col) - 0.5), BLOCK * 0.94, c, BODY_LIGHT);
                        }
                    }
                }
                // Posts at both ends, down past the platform.
                for k in 1..8 {
                    for col in [-BEAM.0, BEAM.0] {
                        let c = blocks.at(col, BEAM.1 - 1 + k, cell(col, k));
                        put(col as f32 * BLOCK, bottom - (k as f32 - 0.5) * BLOCK, 0.0, BLOCK * 0.94, c, BODY_LIGHT);
                    }
                }
                let slots = [0.0, -0.85, 0.85].map(|x| [head[0] + x, head[1] + bottom + 2.0 * BLOCK, head[2] - d]);
                arrow(scene, slots, [0.0, -1.0], d, grow);
            }
            Kind::Slug { .. } => {}
        }
    }
}

/// Where its sound comes from, -1 left to 1 right.
pub fn pan(o: &Obstacle) -> f32 {
    match o.kind {
        Kind::WallLeft => -0.6,
        Kind::WallRight => 0.6,
        Kind::Beam => 0.0,
        Kind::Slug { az, .. } => f32::from(az) / 40.0,
    }
}

/// The side of the view it was on: metres right and up at arm's length.
fn side(o: &Obstacle) -> (f32, f32) {
    match o.kind {
        Kind::WallLeft => (-0.6, 0.0),
        Kind::WallRight => (0.6, 0.0),
        Kind::Beam => (0.0, 0.45),
        Kind::Slug { az, el } => (f32::from(az) / 45.0, f32::from(el) / 45.0),
    }
}

/// Where a hit is marked when motion is reduced: its side, `dist` metres out.
pub fn mark(o: &Obstacle, head: [f32; 3], dist: f32) -> [f32; 3] {
    let (x, y) = side(o);
    [head[0] + x * dist / 1.6, head[1] + y * dist / 1.6, head[2] - dist]
}

/// A hit breaks a few blocks off, ahead and to its side: no flash, and
/// nothing thrown at the face.
pub fn crash(o: &Obstacle, view: &View, head: [f32; 3], out: &mut Vec<Voxel>, cap: usize, t: f64) {
    let (x, y) = side(o);
    let b = Burst {
        pos: [head[0] + x, head[1] + y, head[2] - 1.6],
        along: [x, y, -0.8],
        radius: 0.22,
        body: Blocks::new(view).body,
        hot: EDGE,
        made_of: None,
        force: 0.3, struck: [0.0; 2], hold: 0.0,
        count: 16,
        seed: o.frame as u32,
    };
    debris::shatter(out, cap, &b, t);
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];
    const RATE: u32 = 48_000;

    fn cubes(sc: &mut Scene, arena: Arena, o: Obstacle, frame: i64) -> &[crate::game::Instance] {
        sc.clear();
        scene(sc, &View::default(), &[o], frame, RATE, &arena, 1.0, 0.0);
        &sc.lists[MeshId::Cube as usize]
    }

    fn cases() -> impl Iterator<Item = (Arena, Obstacle)> {
        use pulsefire_core::tempo::{TempoMap, PPQ};
        use Kind::*;
        let tempo = TempoMap::constant(120_000);
        [(WallLeft, false), (WallRight, false), (Beam, false), (WallLeft, true), (WallRight, true)]
            .into_iter()
            .map(move |(kind, seated)| {
                let o = Obstacle::at(kind, 20 * u64::from(PPQ), &tempo, RATE, seated);
                (Arena { seated, ..Arena::default() }, o)
            })
    }

    #[test]
    fn biome_blocks_leave_the_same_holes_edges_and_arrows_in_every_arena() {
        use pulsefire_audio::song::CATALOGUE;
        use pulsefire_game::{catalogue, profile::ARENAS};

        let mut sc = Scene::default();
        let luma = |c: &[f32]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        for (arena, o) in cases() {
            // Two beats out, including a wall in the seated lesson.
            let draw = |sc: &mut Scene, view: &View| {
                sc.clear();
                scene(sc, view, &[o], o.frame - i64::from(RATE), RATE, &arena, 1.0, 0.0);
            };
            draw(&mut sc, &View::default());
            let blocks = sc.lists[MeshId::Cube as usize].clone();
            let arrows = sc.lists[MeshId::Tile as usize].clone();
            let mut stock = Vec::new();
            for song in CATALOGUE {
                for choice in 0..ARENAS.len() {
                    let (arena, sun) = catalogue::arena_palette(choice, song.id);
                    let theme = if choice == 3 { 0 } else { catalogue::theme(song.id) };
                    draw(&mut sc, &View { arena, sun, theme, ..View::default() });
                    assert_eq!(sc.lists[MeshId::Tile as usize], arrows);
                    let cubes = &sc.lists[MeshId::Cube as usize];
                    assert_eq!(cubes.len(), blocks.len());
                    for (a, b) in blocks.iter().zip(cubes) {
                        assert_eq!((a.pos, a.scale), (b.pos, b.scale));
                        if a.color[..3] == EDGE {
                            assert_eq!(a.color, b.color);
                        } else {
                            assert!(b.color.iter().all(|v| (0.0..=1.0).contains(v)));
                            assert!(luma(&b.color) < 0.6 * luma(&EDGE), "{} {choice}", song.id);
                        }
                    }
                    if choice == 0 {
                        let colours: Vec<_> = cubes.iter().map(|i| i.color).collect();
                        assert!(!stock.contains(&colours), "{} has a duplicate lattice", song.id);
                        stock.push(colours);
                    }
                }
            }
        }
    }

    #[test]
    fn arrows_join_up_and_point_to_safety_without_covering_the_edge() {
        let mut sc = Scene::default();
        for (arena, o) in cases() {
            let kind = o.kind;
            let towards = o.way_out().norm();
            let along = |i: &crate::game::Instance| {
                (i.pos[0] - HEAD[0]) * towards.x + (i.pos[1] - HEAD[1]) * towards.y
            };
            for metres in [21.0, 12.0, 6.0, 1.1, 0.5] {
                sc.clear();
                let frame = o.frame - (metres / o.speed * RATE as f32).round() as i64;
                scene(&mut sc, &View::default(), &[o], frame, RATE, &arena, 1.0, 0.0);
                let tiles = &sc.lists[MeshId::Tile as usize];
                assert_eq!(tiles.len(), 10);
                let (outline, white) = tiles.split_at(5);
                for (back, front) in outline.iter().zip(white) {
                    assert_eq!((back.color, front.color), (INK, ARROW));
                    assert_eq!(back.pos[..2], front.pos[..2]);
                    assert!(back.scale[0] > front.scale[0] && back.pos[2] < front.pos[2]);
                    assert!(HEAD[2] - front.pos[2] > 0.15);
                    let reach = along(back) + back.scale[0] * 0.5;
                    assert!(reach <= o.clear - EDGE_M - BLOCK, "{kind:?} at {metres} m");
                }
                assert!(along(&white[2]) > along(&white[0]) && along(&white[2]) > along(&white[4]));
                for pair in white.windows(2) {
                    for axis in 0..2 {
                        assert!((pair[0].pos[axis] - pair[1].pos[axis]).abs() < pair[0].scale[axis]);
                    }
                }
            }
        }
    }

    #[test]
    fn wall_arrows_miss_the_hard_grid_in_both_eyes_from_four_beats_to_two() {
        use pulsefire_core::chart::{cell_angles, Difficulty, COLUMNS};
        use pulsefire_core::geom::spherical;

        // Project each tile, including its outline, onto the depth of each
        // standard lock point. This checks the cue against a stationary
        // target core, not against moving shards, particle fans or rings.
        let mut sc = Scene::default();
        for (arena, o) in cases().filter(|(_, o)| o.kind != Kind::Beam) {
            for step in 0..=24 {
                let frame = o.frame - i64::from(RATE) * (24 + step) / 24;
                sc.clear();
                scene(&mut sc, &View::default(), &[o], frame, RATE, &arena, 1.0, 0.0);
                for col in 0..COLUMNS {
                    for row in 1..=4 {
                        let (az, el) = cell_angles(col as f32, row as f32, arena.seated);
                        let p = spherical(az, el, arena.strike, 0.0);
                        for eye in [-0.032, 0.032] {
                            for tile in &sc.lists[MeshId::Tile as usize] {
                                let k = p.z / tile.pos[2];
                                let half = tile.scale[0] * k * 0.5;
                                let dx = (p.x - eye - (tile.pos[0] - eye) * k).abs();
                                let dy = (p.y - (tile.pos[1] - HEAD[1]) * k).abs();
                                let gap = (dx - half).max(0.0).hypot((dy - half).max(0.0));
                                assert!(gap > Difficulty::Hard.target_radius(), "{o:?} {col},{row} at {frame}: {gap} m");
                            }
                        }
                    }
                }
            }
        }
    }

    /// RIDE SPEED slows the land (`game::arena`, 3 m a beat times
    /// `View::land_pace`). A wall or beam rides in at that pace too, so it
    /// stands still on the land, yet comes into view and passes on the same
    /// frames as at full speed, as it is judged.
    #[test]
    fn walls_and_beams_stand_on_the_land_at_every_ride_speed() {
        use pulsefire_core::obstacle::M_PER_BEAT;
        let mut sc = Scene::default();
        for (arena, o) in cases() {
            for ride in [1.0, 0.75, 0.5] {
                let view = View { ride, ..View::default() };
                // Blocks drawn `beats` before it passes, and the nearest one's z.
                let mut draw = |beats: f32| {
                    sc.clear();
                    let frame = o.frame - (beats * M_PER_BEAT / o.speed * RATE as f32).round() as i64;
                    scene(&mut sc, &view, &[o], frame, RATE, &arena, 1.0, 0.0);
                    let cubes = &sc.lists[MeshId::Cube as usize];
                    (cubes.len(), cubes.iter().map(|c| c.pos[2]).fold(f32::MIN, f32::max))
                };
                let (count, from) = draw(7.0);
                assert!(count > 0, "{:?} ride {ride}", o.kind);
                for beats in [6.0, 4.5, 3.0, 1.0] {
                    let (n, z) = draw(beats);
                    assert_eq!(n, count, "{:?} ride {ride}, {beats} beats out", o.kind);
                    let rode = ride * M_PER_BEAT * (7.0 - beats);
                    assert!((z - from - rode).abs() < 2e-3, "{:?} ride {ride}, {beats} beats out: rode {} m, the land {rode} m", o.kind, z - from);
                }
                // In view for the same beats as at full speed.
                let view_beats = VIEW_M / M_PER_BEAT;
                assert!(draw(view_beats - 0.05).0 > 0, "{:?} ride {ride}", o.kind);
                assert_eq!(draw(view_beats + 0.05).0, 0, "{:?} ride {ride}", o.kind);
            }
        }
    }

    /// Two of `o` drawn two beats out with the head at `at`: the lit edge
    /// blocks, and all blocks.
    fn edges(sc: &mut Scene, arena: Arena, o: Obstacle, at: Option<Vec3>) -> (usize, Vec<crate::game::Instance>) {
        sc.clear();
        sc.sightlines.begin([0.0; 3], false);
        scene_from(sc, &View::default(), &[o, o], 0, o.frame - i64::from(RATE), RATE, &arena, at, 1.0, 0.0);
        let v = sc.lists[MeshId::Cube as usize].clone();
        (v.iter().filter(|i| i.color[..3] == EDGE && i.color[3] > BODY_LIGHT).count(), v)
    }

    #[test]
    fn the_edge_goes_out_only_while_the_head_is_clear() {
        use pulsefire_core::geom::v3;
        let mut sc = Scene::default();
        let body = Blocks::new(&View::default()).body;
        for (arena, o) in cases() {
            let kind = o.kind;
            // Untracked (WATCH) and standing still: both lit.
            let (both, all) = edges(&mut sc, arena, o, None);
            assert!(both > 0 && both % 2 == 0);
            assert_eq!(edges(&mut sc, arena, o, Some(Vec3::ZERO)).0, both);
            // Clear: only the first one's edge goes out, into its lattice,
            // and only colours change.
            let (lit, clear) = edges(&mut sc, arena, o, Some(o.way_out()));
            assert_eq!(2 * lit, both, "{kind:?}");
            assert_eq!(clear.len(), all.len());
            let mut out = 0;
            for (a, b) in all.iter().zip(&clear) {
                assert_eq!((a.pos, a.scale), (b.pos, b.scale));
                if a.color != b.color {
                    assert_eq!(b.color, [body[0], body[1], body[2], BODY_LIGHT], "{kind:?}");
                    out += 1;
                }
            }
            assert_eq!(out, lit);
            // Across the judged line, 1 mm apart, with some movement along it.
            let way = o.way_out().norm();
            let mut last = 0.0;
            for mm in -60..=60 {
                let at = way * (o.clear + mm as f32 * 0.001) + v3(way.y, way.x, 0.3) * 0.05;
                let k = edge_out(&o, Some(at));
                assert!(if o.blocks(at) { k == 0.0 } else { k > 0.0 || mm == 0 }, "{kind:?} at {mm} mm: {k}");
                assert!(k >= last && k - last < 0.12, "{kind:?} smooth at {mm} mm: {last} to {k}");
                last = k;
            }
            assert_eq!(last, 1.0);
            assert_eq!(edge_out(&o, Some(v3(f32::NAN, f32::NAN, f32::NAN))), 0.0, "a lost pose is not clear");
        }
    }

    #[test]
    fn the_drawn_edge_is_inside_the_judged_one() {
        let mut sc = Scene::default();
        for (arena, o) in cases() {
            let kind = o.kind;
            let v = cubes(&mut sc, arena, o, o.frame - i64::from(RATE));
            assert!((20..80).contains(&v.len()), "{kind:?}: {} blocks", v.len());
            let reach = |f: &dyn Fn(&crate::game::Instance) -> f32| v.iter().map(f).fold(f32::MIN, f32::max);
            // How far blocks come towards the open side from the head's place.
            let open = match kind {
                Kind::WallLeft => reach(&|i| i.pos[0] + i.scale[0] / 2.0),
                Kind::WallRight => reach(&|i| -i.pos[0] + i.scale[0] / 2.0),
                // Between the posts.
                Kind::Beam => v.iter().filter(|i| i.pos[0].abs() < 1.1).map(|i| HEAD[1] - i.pos[1] + i.scale[1] / 2.0).fold(f32::MIN, f32::max),
                Kind::Slug { .. } => unreachable!(),
            };
            assert!(open <= o.clear - EDGE_M + 1e-3 && open >= o.clear - EDGE_M - 0.01, "{kind:?}: {open}");
        }
    }

    #[test]
    fn it_never_reaches_the_face_and_comes_into_view_small() {
        let mut sc = Scene::default();
        for (arena, o) in cases() {
            for back in 0..400 {
                let frame = o.frame - back * 480;
                for i in cubes(&mut sc, arena, o, frame) {
                    let gap = HEAD[2] - (i.pos[2] + i.scale[2] / 2.0);
                    assert!(gap > 0.15, "{gap} m from the face");
                }
            }
            assert!(cubes(&mut sc, arena, o, o.frame).is_empty());
            let far = cubes(&mut sc, arena, o, o.frame - (f64::from(RATE) * 3.99) as i64);
            assert!(!far.is_empty() && far[0].scale[0] < 0.01);
            assert!(cubes(&mut sc, arena, o, 0).is_empty(), "not in view yet");
        }
    }
}
