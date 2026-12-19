//! A twin's chain snapping when its first half breaks: the links let go at
//! the broken end and whip back towards the other half, fanning out and
//! falling as they dim. Same voxels, drag and dither as a hit's debris.

use super::Voxel;
use crate::game::hash01;
use crate::math;

/// Links in a twin's chain.
pub const LINKS: usize = 9;
/// Longest life of a link.
const SECS: f32 = 0.45;
/// Metres per second towards the far half for the link at the break.
const WHIP: f32 = 3.0;
/// Metres per second away from the player, so no link flies at the eye.
const AWAY: f32 = 1.5;

/// Link `k` of the chain from `p` to `q` between two bodies of `size`:
/// centre, width and length. The drawn chain and its snap share this.
pub fn link(p: [f32; 3], q: [f32; 3], size: f32, k: usize) -> ([f32; 3], f32, f32) {
    let d = [q[0] - p[0], q[1] - p[1], q[2] - p[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let clear = (1.6 * size / len.max(1e-3)).min(0.5);
    let u = (k as f32 + 0.5) / LINKS as f32;
    let at = clear + (1.0 - 2.0 * clear) * u;
    let w = size * if k % 2 == 0 { 0.2 } else { 0.11 };
    let long = len * (1.0 - 2.0 * clear) / LINKS as f32 * 0.9;
    ([0, 1, 2].map(|i| p[i] + d[i] * at), w, long)
}

/// The chain that snapped.
#[derive(Clone, Copy, Debug)]
pub struct Chain {
    /// The half that broke first.
    pub from: [f32; 3],
    /// The half still standing.
    pub to: [f32; 3],
    /// Size of the halves, as drawn.
    pub size: f32,
    /// Unit direction from the player through the chain.
    pub along: [f32; 3],
    pub colour: [f32; 3],
    pub seed: u32,
}

/// The chain's links flying apart, at most `cap` voxels in `out`.
pub fn snap(out: &mut Vec<Voxel>, cap: usize, c: &Chain, t: f64) {
    let back = math::normalize([c.to[0] - c.from[0], c.to[1] - c.from[1], c.to[2] - c.from[2]]);
    // Across the chain and the shot: the links fan out to both sides of it.
    let side = math::normalize(math::cross(back, c.along));
    let side = if side.iter().all(|v| v.is_finite()) { side } else { [0.0, 1.0, 0.0] };
    for k in 0..LINKS {
        if out.len() >= cap {
            break;
        }
        let (pos, w, long) = link(c.from, c.to, c.size, k);
        let r = |salt: u32| hash01(c.seed.wrapping_mul(131).wrapping_add(k as u32 * 6151) ^ salt);
        // The break end whips hardest; the far end hardly moves.
        let u = (k as f32 + 0.5) / LINKS as f32;
        let whip = WHIP * (1.0 - u);
        let fan = if k % 2 == 0 { 1.0 } else { -1.0 } * (0.6 + 1.2 * r(0x11)) * (1.0 - 0.5 * u);
        let lift = 0.8 + 0.8 * r(0x55);
        let away = AWAY * (0.7 + 0.6 * r(0xAA));
        // Neighbours step down a tone at different times.
        let threshold = (((k * 4) % LINKS) as f32 + 0.5) / LINKS as f32;
        let vel = [0, 1, 2].map(|i| whip * back[i] + fan * side[i] + away * c.along[i] + if i == 1 { lift } else { 0.0 });
        out.push(Voxel::thrown(pos, vel, t, SECS * (0.6 + 0.4 * threshold), threshold, 3.0, 0.5 * (w + long), c.colour));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Scene;
    use crate::mesh::MeshId;

    fn chain() -> Chain {
        Chain { from: [-0.6, 1.6, -6.0], to: [0.6, 1.6, -6.0], size: 0.2, along: [0.0, 0.0, -1.0], colour: [0.85, 0.75, 1.0], seed: 3 }
    }

    fn centres(v: &[Voxel], t: f64) -> Vec<[f32; 3]> {
        let mut s = Scene::default();
        v.iter().for_each(|x| x.draw(t, &mut s));
        s.lists[MeshId::Cube as usize].iter().map(|i| [i.pos[0], i.pos[1], i.pos[2]]).collect()
    }

    #[test]
    fn every_link_starts_where_the_chain_was_drawn() {
        let c = chain();
        let mut v = Vec::new();
        snap(&mut v, 512, &c, 1.0);
        assert_eq!(v.len(), LINKS);
        let at = centres(&v, 1.0);
        for (k, p) in at.iter().enumerate() {
            assert_eq!(*p, link(c.from, c.to, c.size, k).0);
            // Between the halves, clear of both bodies.
            assert!(p[0] > c.from[0] + c.size && p[0] < c.to[0] - c.size, "link {k} at {p:?}");
        }
        let mut full = v[..5].to_vec();
        snap(&mut full, 7, &c, 1.0);
        assert_eq!(full.len(), 7, "capped");
    }

    #[test]
    fn the_broken_end_whips_back_and_nothing_flies_at_the_player() {
        let c = chain();
        let mut v = Vec::new();
        snap(&mut v, 512, &c, 1.0);
        let start = centres(&v, 1.0);
        let later = centres(&v, 1.1);
        assert_eq!(later.len(), LINKS);
        let moved: Vec<f32> = start.iter().zip(&later).map(|(a, b)| b[0] - a[0]).collect();
        // Towards the standing half, the first link most.
        assert!(moved.iter().all(|&m| m > 0.0), "{moved:?}");
        assert!(moved[0] > 4.0 * moved[LINKS - 1], "{moved:?}");
        for i in 0..=50 {
            let t = 1.0 + f64::from(i) * 0.01;
            for p in centres(&v, t) {
                assert!(p[2] <= c.from[2] + 1e-4, "never towards the eye at {t}");
            }
        }
    }

    #[test]
    fn links_fan_to_both_sides_and_are_gone_within_the_hit_debris_life() {
        let c = chain();
        let mut v = Vec::new();
        snap(&mut v, 512, &c, 2.0);
        // `side` is across the chain and the shot: vertical here.
        let start = centres(&v, 2.0);
        let later = centres(&v, 2.08);
        let rise: Vec<f32> = start.iter().zip(&later).map(|(a, b)| b[1] - a[1]).collect();
        let spread = rise.iter().copied().fold(f32::MIN, f32::max) - rise.iter().copied().fold(f32::MAX, f32::min);
        assert!(spread > 0.1, "{rise:?}");
        assert!(SECS <= super::super::MAX_SECS);
        assert!(v.iter().all(|x| x.live(2.0) && !x.live(2.0 + f64::from(SECS))));
    }
}
