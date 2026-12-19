//! A dark edge behind the score's digits and signs, so that they stay
//! readable while bright ground runs past behind them.
use super::Scene;
use crate::mesh::MeshId;

/// Nearly black, and lit by itself: the same tone in every arena.
pub const INK: [f32; 4] = [0.008, 0.010, 0.020, 1.0];
/// How far the edge reaches past a bar, and how far it stands behind, metres
/// at full scale. Every edge is behind every bar, so none covers a digit.
pub const REACH: f32 = 0.018;
const BEHIND: f32 = 0.012;

/// Where the bars to edge begin in the scene.
pub struct Edge([usize; 2]);

const LISTS: [usize; 2] = [MeshId::Tile as usize, MeshId::Cube as usize];

impl Edge {
    pub fn start(scene: &Scene) -> Edge {
        Edge(LISTS.map(|l| scene.lists[l].len()))
    }

    /// Put an edge behind every bar drawn since `start`.
    pub fn finish(self, scene: &mut Scene, scale: f32) {
        // Both ends first: the edges are tiles too.
        let ends = LISTS.map(|l| scene.lists[l].len());
        for ((l, from), to) in LISTS.into_iter().zip(self.0).zip(ends) {
            for i in from..to {
                let bar = scene.lists[l][i];
                let [x, y, z, _] = bar.pos;
                let [w, h, ..] = bar.scale;
                let more = 2.0 * REACH * scale;
                scene.push(MeshId::Tile, [x, y, z - BEHIND * scale], [w + more, h + more, 1.0], bar.rot, INK);
            }
        }
    }
}

/// One dark strip behind something that is already a solid row.
pub fn strip(scene: &mut Scene, centre: [f32; 3], [w, h]: [f32; 2], scale: f32) {
    let more = 2.0 * REACH * scale;
    scene.push(MeshId::Tile, [centre[0], centre[1], centre[2] - BEHIND * scale], [w + more, h + more, 1.0], crate::math::QUAT_ID, INK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::QUAT_ID;

    #[test]
    fn every_bar_gets_one_edge_behind_it() {
        let mut s = Scene::default();
        s.push(MeshId::Tile, [9.0; 3], [1.0; 3], QUAT_ID, [1.0; 4]);
        let edge = Edge::start(&s);
        s.push(MeshId::Tile, [1.0, 2.0, -3.0], [0.1, 0.02, 1.0], QUAT_ID, [1.0; 4]);
        s.push(MeshId::Cube, [2.0, 2.0, -3.0], [0.1, 0.02, 0.02], QUAT_ID, [1.0; 4]);
        edge.finish(&mut s, 0.5);
        let tiles = &s.lists[MeshId::Tile as usize];
        assert_eq!((tiles.len(), s.lists[MeshId::Cube as usize].len()), (4, 1));
        for (dark, x) in tiles[2..].iter().zip([1.0, 2.0]) {
            assert_eq!(dark.color, INK);
            assert_eq!(dark.pos[..2], [x, 2.0]);
            assert!(dark.pos[2] < -3.0, "behind the bar");
            assert!((dark.scale[0] - 0.1 - REACH).abs() < 1e-6 && (dark.scale[1] - 0.02 - REACH).abs() < 1e-6);
        }
    }
}
