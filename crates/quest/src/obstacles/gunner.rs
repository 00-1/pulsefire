//! What fires a slug: a gunship of the biome's own blocks, 19 m out. It swoops
//! in, its eye lights while the shot gathers, it is kicked back as it fires,
//! and it turns away just before the shot lands. A slug shot down takes it
//! along. Drawing only, and worked out from the song frame alone, so a pause,
//! a rewind or a replay shows the same.

use pulsefire_core::geom::{spherical, Vec3};
use pulsefire_core::obstacle::{Kind, Obstacle, SLUG_M};

use super::materials::Blocks;
use super::EDGE;
use crate::debris::{self, Burst, Voxel};
use crate::game::{hash01, Scene, View};
use crate::math;
use crate::mesh::MeshId;

/// Left half with the middle column, top row first: `b` the biome's blocks,
/// `r` danger red, `d` dark, `e` the eye, which is the muzzle.
const HULL: [&[u8; 5]; 6] = [b"r....", b"bb.bb", b".bbbd", b"..bde", b"..bbd", b"...b."];
const EYE_ROW: i32 = 3;
const DARK: [f32; 3] = [0.02, 0.02, 0.03];
const HOT: [f32; 3] = [1.0, 0.92, 0.84];
/// The hull is this much brighter than a wall of the same blocks: it is a
/// small thing far off, and the walls are near black in the darker worlds.
const LIFT: f32 = 2.2;
/// Side of a block, and how far behind the muzzle the hull sits, metres.
const BLOCK: f32 = 0.34;
const BEHIND_M: f32 = 1.2;
/// Seconds before the shot that it comes into view, and that it is in place.
pub(crate) const IN_SECS: (f32, f32) = (1.3, 0.55);
/// Seconds it takes to leave: gone as its slug arrives.
pub(crate) const OUT_SECS: f32 = 0.5;
/// Where it comes from and leaves to: metres outwards and up.
const AWAY: (f32, f32) = (7.0, 4.5);
const KICK_M: f32 = 0.7;

/// Where it is and how it stands at one moment.
struct Pose {
    pos: Vec3,
    /// Radians it leans into its turn.
    roll: f32,
    scale: f32,
    /// Light of the eye, 0 to 1.
    eye: f32,
}

/// At `frame`, or None while it is away. `calm`: it grows and shrinks on the
/// spot instead of flying, and nothing kicks.
fn pose(o: &Obstacle, frame: i64, rate: u32, head: Vec3, calm: bool) -> Option<Pose> {
    let Kind::Slug { az, el } = o.kind else { return None };
    let secs = |n: i64| n as f32 / rate as f32;
    let (since, left) = (secs(frame - o.fired(rate)), secs(o.frame - frame));
    if since <= -IN_SECS.0 || left <= 0.0 {
        return None;
    }
    let ease = |k: f32| k * k * (3.0 - 2.0 * k);
    let come = ((since + IN_SECS.0) / (IN_SECS.0 - IN_SECS.1)).min(1.0);
    let go = (1.0 - left / OUT_SECS).max(0.0);
    // How far it is from its place: braking as it comes, speeding up as it goes.
    let off = if calm { 0.0 } else { (1.0 - come).powi(2) + go * go };
    let out = f32::from(az.signum());
    let dir = spherical(f32::from(az), f32::from(el), 1.0, 0.0).norm();
    let kick = if calm || since < 0.0 { 0.0 } else { (-7.0 * since).exp() };
    let bob = if calm { 0.0 } else { 0.1 * (3.0 * since).sin() };
    let shift = Vec3 { x: out * AWAY.0 * off, y: AWAY.1 * off + bob, z: 0.0 };
    let charge = ease(((since + 0.5) / 0.5).clamp(0.0, 1.0));
    Some(Pose {
        pos: head + dir * (SLUG_M + BEHIND_M + KICK_M * kick) + shift,
        roll: -out * 0.9 * off.min(1.0),
        scale: ease(come) * ease(1.0 - go),
        eye: if since < 0.0 { charge } else { 0.25 + 0.75 * (-5.0 * since).exp() },
    })
}

/// Every one in view. `first` is the first obstacle not yet answered: a slug
/// answered before it arrived was shot, and its gunner with it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn scene(scene: &mut Scene, view: &View, list: &[Obstacle], first: usize, frame: i64, rate: u32, head: Vec3, live: f32, kick: f32) {
    if live <= 0.0 {
        return;
    }
    let calm = view.reduce_motion;
    for (n, o) in list.iter().enumerate().skip(first) {
        // In order of arrival. The longest flight is well under this.
        if o.frame - frame > 8 * i64::from(rate) {
            break;
        }
        let Some(p) = pose(o, frame, rate, head, calm) else { continue };
        let blocks = Blocks::new(view);
        let d = p.pos - head;
        let turn = math::quat_mul(math::quat_look([d.x, d.y, d.z]), math::quat_axis_angle([0.0, 0.0, 1.0], p.roll));
        let side = BLOCK * p.scale * live;
        for (row, cells) in HULL.iter().enumerate() {
            for col in -4i32..=4 {
                let c = cells[(4 - col.abs()) as usize];
                if c == b'.' {
                    continue;
                }
                let row = row as i32;
                // The wings beat with the music, the tips most.
                let wing = (col.abs() - 2).max(0) as f32;
                let up = (EYE_ROW - row) as f32 + 0.45 * wing * if calm { 0.0 } else { kick };
                // Swept back, with the eye out in front.
                let (colour, light, size, fore) = match c {
                    b'e' => ([0, 1, 2].map(|i| EDGE[i] + (HOT[i] - EDGE[i]) * p.eye), 0.5 + 0.5 * p.eye, 1.15 + 0.35 * p.eye, 0.5),
                    b'r' => (EDGE, 0.7, 0.94, 0.0),
                    b'd' => (DARK, 0.0, 0.94, 0.2),
                    _ => (blocks.at(col, row, hash01((n as u32 * 41 + 7).wrapping_add((col * 31 + row * 7 + 300) as u32))).map(|v| LIFT * v), 0.4, 0.94, 0.0),
                };
                let at = math::quat_rotate(turn, [col as f32 * side, up * side, (fore - 0.5 * wing) * side]);
                let size = size * side;
                // Two blocks deep, so it is no flat sign as it banks.
                scene.push(MeshId::Cube, [p.pos.x + at[0], p.pos.y + at[1], p.pos.z + at[2]], [size, size, 1.8 * size], turn, [colour[0], colour[1], colour[2], light]);
            }
        }
    }
}

/// Its slug was shot at `frame`: the shot goes on and breaks it, a moment
/// after the slug. Returns where, if it was there.
#[allow(clippy::too_many_arguments)]
pub(crate) fn burst(o: &Obstacle, view: &View, frame: i64, rate: u32, head: Vec3, out: &mut Vec<Voxel>, cap: usize, t: f64) -> Option<[f32; 3]> {
    let p = pose(o, frame, rate, head, view.reduce_motion)?;
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    if !view.reduce_motion {
        let along = (p.pos - head).norm();
        let body = Blocks::new(view).body;
        let b = Burst {
            pos,
            along: [along.x, along.y, along.z],
            radius: 1.3,
            body: body.map(|v| LIFT * v),
            hot: EDGE,
            made_of: None,
            force: 1.0,
            struck: [0.0; 2], hold: 0.07,
            count: 24,
            seed: o.frame as u32 ^ 0x5A5A,
        };
        debris::shatter(out, cap, &b, t);
    }
    Some(pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Play;
    use pulsefire_audio::song::{Song, CATALOGUE};
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::judge::Arena;
    use pulsefire_core::obstacle::Level;

    const RATE: u32 = 48_000;

    fn slugs(song: usize, d: Difficulty) -> Vec<Obstacle> {
        let chart = Song::generate(CATALOGUE[song]).chart(d);
        let p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
        p.judge.obstacles().list().iter().filter(|o| o.is_slug()).copied().collect()
    }

    fn drawn(list: &[Obstacle], first: usize, frame: i64, calm: bool) -> usize {
        let mut s = Scene::default();
        let view = View { reduce_motion: calm, ..View::default() };
        scene(&mut s, &view, list, first, frame, RATE, Arena::default().head, 1.0, 0.0);
        s.lists[MeshId::Cube as usize].len()
    }

    #[test]
    fn it_is_in_place_before_the_shot_gathers_and_gone_when_it_lands() {
        let head = Arena::default().head;
        for song in 0..3 {
            for d in [Difficulty::Normal, Difficulty::Expert] {
                for o in slugs(song, d) {
                    let muzzle = head + o.slug_at(o.fired(RATE) + 1, RATE).unwrap();
                    let at = |f| pose(&o, f, RATE, head, false);
                    let ms = |n: i64| n * i64::from(RATE) / 1000;
                    for f in [-500, -250, -1] {
                        let p = at(o.fired(RATE) + ms(f)).unwrap();
                        assert!((p.pos - muzzle).len() < BEHIND_M + 0.15 && p.scale == 1.0);
                    }
                    assert!(at(o.frame).is_none() && at(o.frame - 1).unwrap().scale < 0.01);
                    assert!(at(o.fired(RATE) - ms(1_301)).is_none());
                    // Never near the player, and it moves without a jump.
                    let mut last: Option<Vec3> = None;
                    for f in (o.fired(RATE) - ms(1_299)..o.frame).step_by(ms(10) as usize) {
                        let p = at(f).unwrap();
                        assert!((p.pos - head).len() > SLUG_M && p.pos.y > head.y);
                        if let Some(q) = last.filter(|_| f != o.fired(RATE)) {
                            assert!((p.pos - q).len() < KICK_M + 0.1, "{}", (p.pos - q).len());
                        }
                        last = Some(p.pos);
                    }
                }
            }
        }
    }

    #[test]
    fn it_hides_neither_the_slug_nor_comes_back_once_shot() {
        for calm in [false, true] {
            let list = slugs(2, Difficulty::Hard);
            let o = list[0];
            let mid = o.fired(RATE) + i64::from(RATE) / 2;
            let cells = HULL.iter().flat_map(|r| r.iter().enumerate()).filter(|(_, c)| **c != b'.').map(|(k, _)| if k == 4 { 1 } else { 2 }).sum::<usize>();
            assert_eq!(drawn(&list[..1], 0, mid, calm), cells);
            assert_eq!(drawn(&list[..1], 1, mid, calm), 0);
            assert!(cells < 45, "{cells}");
            let mut out = Vec::new();
            let view = View { reduce_motion: calm, ..View::default() };
            let pos = burst(&o, &view, mid, RATE, Arena::default().head, &mut out, 100, 0.0);
            assert!(pos.is_some() && out.is_empty() == calm);
            assert!(burst(&o, &view, o.frame, RATE, Arena::default().head, &mut out, 100, 0.0).is_none());
        }
    }
}
