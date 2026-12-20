//! Local cutaways in the lattice. Work in world space once for both eyes,
//! with a disc in the XY plane around each *drawn* aim point.

/// Same allowance as rising grades, including a turned or tilted head.
const EYE: f32 = 0.04;

/// Aim points reserved up front, so a dense passage never grows the list
/// mid-song: four holds of 12 joints and a cursor each, and 20 targets, with
/// room to spare (N8 of the 00:15 review: 64 was too few).
const AIMS: usize = 256;

struct Aim {
    x: f32,
    y: f32,
    depth: f32,
    radius: f32,
    slope: f32,
    trail: bool,
}

impl Aim {
    /// Signed room on each axis before an axis-aligned box intersects
    /// a sightline. Use the full depth even when the block later shrinks.
    fn gaps(&self, x: f32, y: f32, depth: f32, half_depth: f32) -> [f32; 2] {
        let k = depth / self.depth;
        // At fraction k along any eye-to-disc ray, XY can differ from
        // the central ray by this much. Its Z can be off by 'eye', too.
        // Moving along that ray to either face costs at most slope * dz.
        let eye = EYE * (1.0 - k).abs();
        let margin = k * self.radius + eye + (half_depth + eye) * self.slope;
        [(x - k * self.x).abs() - margin, (y - k * self.y).abs() - margin]
    }
}

/// Scene scratch. Reserve for dense passages once, outside the frame loop.
pub(crate) struct Sightlines {
    viewer: [f32; 3],
    active: bool,
    aims: Vec<Aim>,
}

impl Default for Sightlines {
    fn default() -> Self {
        Self { viewer: [0.; 3], active: false, aims: Vec::with_capacity(AIMS) }
    }
}

impl Sightlines {
    pub(crate) fn begin(&mut self, viewer: [f32; 3], active: bool) {
        self.viewer = viewer;
        self.active = active;
        self.aims.clear();
    }

    pub(crate) fn protect(&mut self, pos: [f32; 3], radius: f32) {
        self.add(pos, radius, false);
    }

    /// A hold can pass in front of the arrow too. Let it influence the
    /// cue without cutting the full length of a tube out of a wall.
    pub(crate) fn trail(&mut self, pos: [f32; 3], radius: f32) {
        self.add(pos, radius, true);
    }

    fn add(&mut self, pos: [f32; 3], radius: f32, trail: bool) {
        if !self.active {
            return;
        }
        let [x, y, z] = self.relative(pos);
        if z > EYE && radius > 0.0 {
            // Bound either transverse component along a ray from any eye
            // to any point in the disc, per metre forward.
            let slope = (x.abs().max(y.abs()) + radius + EYE) / (z - EYE);
            self.aims.push(Aim { x, y, depth: z, radius, slope, trail });
        }
    }

    fn relative(&self, pos: [f32; 3]) -> [f32; 3] {
        let [x, y, z] = self.viewer;
        [pos[0] - x, pos[1] - y, z - pos[2]]
    }

    pub(super) fn block(&self, pos: [f32; 3], size: f32) -> f32 {
        let [x, y, z] = self.relative(pos);
        let mut half = 0.5 * size;
        for aim in &self.aims {
            // A block wholly behind the enemy can stay at full size.
            // Ease the opening in as the block draws level with the body.
            let behind = z - aim.depth - aim.radius;
            if !aim.trail && behind < half {
                let [dx, dy] = aim.gaps(x, y, z, 0.5 * size);
                half = half.min(behind.max(dx).max(dy));
                if half <= 0.0 {
                    return 0.0;
                }
            }
        }
        2.0 * half
    }

    /// The live movement guide shares the score plane. Keep its entire
    /// footprint off aim points and hold paths, even after the wall fades.
    pub(crate) fn guide_fits(&self, centre: [f32; 3], half: f32) -> bool {
        let [x, y, z] = self.relative(centre);
        z > EYE && self.aims.iter().all(|aim| {
            let [dx, dy] = aim.gaps(x, y, z, half);
            dx > half || dy > half
        })
    }

    /// Keep the complete chevron clear, including its outline. Test in
    /// *both* depth orders so a nearer target cannot hide the cue either.
    pub(super) fn arrow_scale(&self, centre: [f32; 3], half: [f32; 2]) -> f32 {
        let [x, y, z] = self.relative(centre);
        let mut scale = 1.0f32;
        for aim in &self.aims {
            // Ink and white faces sit 16 and 16.5 cm in front of the wall.
            let [dx, dy] = aim.gaps(x, y, z - 0.1625, 0.0025);
            scale = scale.min((dx / half[0]).max(dy / half[1]));
        }
        scale.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Instance, Scene, View};
    use crate::mesh::MeshId;
    use crate::obstacles::{scene_from, ARROW, EDGE};
    use pulsefire_core::judge::Arena;
    use pulsefire_core::obstacle::{Kind, Obstacle};
    use pulsefire_core::tempo::TempoMap;

    const RATE: u32 = 48_000;

    #[test]
    fn four_holds_and_twenty_targets_fit_without_growing_the_list() {
        let mut s = Sightlines::default();
        let reserved = s.aims.capacity();
        s.begin([0.0, 1.6, 0.0], true);
        for k in 0..4 * 13 + 20 {
            s.protect([0.01 * k as f32, 1.6, -2.0], 0.1);
        }
        assert_eq!(s.aims.len(), 4 * 13 + 20);
        assert_eq!(s.aims.capacity(), reserved, "the list grew mid-song");
    }

    #[test]
    fn a_block_covering_just_one_eye_shrinks_for_both() {
        let mut lines = Sightlines::default();
        lines.begin([0.; 3], true);
        lines.protect([0., 0., -12.], 0.2);
        // At 3 m the disc spans 5 cm to either side of the centre ray.
        // The block's inside edge at 6 cm only overlaps from the right.
        let size = lines.block([0.16, 0., -3.], 0.2);
        assert!(size > 0.0 && 0.16 - size * 0.5 > 0.05 + EYE * 0.75);
        assert_eq!(lines.block([0., 0., -3.], 0.2), 0.0);
        assert_eq!(lines.block([0., 0., -13.], 0.2), 0.2);
        assert_eq!(lines.block([0., 0.21, -3.], 0.2), 0.2);
    }

    #[test]
    fn the_guide_yields_even_if_only_one_eye_would_lose_the_aim_point() {
        let mut lines = Sightlines::default();
        let panel = [0., 0., -3.];
        for side in [-1., 1.] {
            lines.begin([0.; 3], true);
            // At halfway the disc's inside edge is 13.5 cm from the
            // centre ray, but 11.9 cm from the opposite eye's ray.
            lines.protect([side * 0.29, 0., -6.], 0.02);
            assert!(!lines.guide_fits(panel, 0.12));
            assert!(lines.guide_fits(panel, 0.08));
        }
        lines.begin([0.; 3], true);
        lines.trail([0., 0., -9.], 0.1);
        assert!(!lines.guide_fits(panel, 0.12));
        lines.begin([0.; 3], true);
        assert!(lines.guide_fits(panel, 0.12));
    }

    #[test]
    fn a_lean_moves_the_opening_and_the_next_frame_starts_clean() {
        let mut lines = Sightlines::default();
        let size = |s: &Sightlines, x| s.block([x, 1.6, -2.], 0.18);
        lines.begin([0.24, 1.6, 0.], true);
        lines.protect([0., 1.6, -10.], 0.2);
        assert_eq!(size(&lines, 0.192), 0.0);
        assert_eq!(size(&lines, 0.0), 0.18);
        lines.begin([0.24, 1.6, 0.], false);
        lines.protect([0., 1.6, -10.], 0.2);
        assert_eq!(size(&lines, 0.192), 0.18);
    }

    // Independent segment/box test, including the front and back of a
    // voxel. Tile meshes are flat even though the instance has Z scale 1.
    fn intersects(i: &Instance, tile: bool, eye: [f32; 3], to: [f32; 3]) -> bool {
        let (mut near, mut far) = (0.0f32, 1.0f32);
        for k in 0..3 {
            let h = if k == 2 && tile { 0.0 } else { i.scale[k] * 0.5 };
            let d = to[k] - eye[k];
            let c = i.pos[k] - eye[k];
            if d == 0.0 {
                if c.abs() > h {
                    return false;
                }
            } else {
                let (a, b) = ((c - h) / d, (c + h) / d);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }
        near <= far
    }

    #[test]
    fn a_target_crossing_the_arrow_keeps_both_eyes_clear_and_a_whole_direction_cue() {
        use Kind::*;
        let mut sc = Scene::default();
        let tempo = TempoMap::constant(120_000);
        for (kind, seated) in [(WallLeft, false), (WallRight, false), (Beam, false), (WallLeft, true), (WallRight, true)] {
            let arena = Arena { seated, ..Arena::default() };
            let o = Obstacle::at(kind, 960, &tempo, RATE, seated);
            let draw = |sc: &mut Scene| scene_from(sc, &View::default(), &[o], 0, 0, RATE, &arena, None, 1.0, 0.0);
            sc.clear();
            sc.sightlines.begin([0.; 3], false);
            draw(&mut sc);
            let tip = sc.lists[MeshId::Tile as usize][7];
            let viewer = arena.head + o.way_out() * 0.5;
            let head = [viewer.x, viewer.y, viewer.z];
            // Behind the tip from halfway through the lean, or in front
            // of it like the Glasswork hold crossing the four-beat cue.
            for k in [2.0, 0.65] {
                let point = [0, 1, 2].map(|j| head[j] + k * (tip.pos[j] - head[j]));
                sc.clear();
                sc.sightlines.begin(head, true);
                if k > 1.0 {
                    sc.sightlines.protect(point, 0.2);
                } else {
                    sc.sightlines.trail(point, 0.1);
                }
                draw(&mut sc);
                let tiles = &sc.lists[MeshId::Tile as usize];
                let cubes = &sc.lists[MeshId::Cube as usize];
                assert_eq!(tiles.len(), 10);
                assert_eq!((tiles[7].color, tiles[7].scale), (ARROW, tip.scale));
                assert_ne!(tiles[7].pos, tip.pos);
                assert!(cubes.iter().filter(|i| i.color[..3] == EDGE).count() >= 4);
                for dx in [-0.036, 0.036] {
                    let eye = [head[0] + dx, head[1], head[2]];
                    let ray = [0, 1, 2].map(|j| eye[j] + (point[j] - eye[j]) * 2.0);
                    assert!(intersects(&tip, true, eye, ray));
                    assert!(!tiles.iter().any(|i| intersects(i, true, eye, ray)));
                    assert!(!cubes.iter().any(|i| intersects(i, false, eye, point)));
                }
            }
        }
    }

    #[test]
    fn a_horizontal_hold_across_the_beam_keeps_a_down_arrow_above_it() {
        let mut sc = Scene::default();
        let arena = Arena::default();
        let o = Obstacle::at(Kind::Beam, 1440, &TempoMap::constant(120_000), RATE, false);
        sc.sightlines.begin([0., 1.6, 0.], true);
        for k in -6..=6 {
            // Three beats out, a nearer slide spans all three starting positions.
            sc.sightlines.trail([k as f32 * 0.15, 1.85, -7.0], 0.12);
        }
        scene_from(&mut sc, &View::default(), &[o], 0, 0, RATE, &arena, None, 1.0, 0.0);
        let tiles = &sc.lists[MeshId::Tile as usize];
        assert_eq!(tiles.len(), 10);
        assert_eq!((tiles[7].color, tiles[7].scale[0]), (ARROW, 0.12));
        assert!(tiles[7].pos[1] > 2.12 && tiles[7].pos[1] < tiles[5].pos[1]);
    }

    #[test]
    fn catalogue_warnings_keep_an_arrow_and_a_clear_aim_in_both_eyes() {
        use crate::game::{HandPose, Play, PulseTrack};
        use pulsefire_audio::song::{Song, CATALOGUE};
        use pulsefire_core::{chart::Difficulty, obstacle::Level, tempo::PPQ};

        let mut sc = Scene::default();
        let mut lattice = Scene::default();
        let reserved = sc.sightlines.aims.capacity();
        let mut outcomes = Vec::new();
        let pulses = PulseTrack::default();
        let mut checked = 0;
        let mut small = 0;
        let mut worst = (1.0, String::new());
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for difficulty in Difficulty::ALL {
                let chart = song.chart(difficulty);
                let bars = spec.boss_bars();
                let boss = [bars.start, bars.end].map(|b| chart.tempo.tick_to_frame(b * 4 * u64::from(PPQ), RATE));
                for (seated, obstacles) in [(false, Level::Full), (true, Level::Full), (false, Level::Low), (true, Level::Low)] {
                    let arena = Arena { seated, obstacles, ..Arena::default() };
                    let mut play = Play::with_arena(&chart, RATE, arena);
                    play.set_boss(boss);
                    let list = play.judge.obstacles().list().to_vec();
                    for (index, o) in list.iter().enumerate().filter(|(_, o)| !o.is_slug()) {
                        // Leave all nearby targets on screen, including mines.
                        // Start the lean on the warning, reaching clearance by 3 m.
                        for metres in [12., 9., 7., 6., 5., 4., 3., 2.] {
                            let f = o.frame - (metres / o.speed * RATE as f32).round() as i64;
                            let t = f as f64 / f64::from(RATE);
                            outcomes.clear();
                            play.judge.update_inputs(&[], f, &mut outcomes);
                            let v = arena.head + o.way_out() * ((6.0 - metres) / 3.0).clamp(0., 1.);
                            let viewer = [v.x, v.y, v.z];
                            sc.clear();
                            play.build_tracked_scene(f, t, chart.tempo.beat_at_seconds(t), &pulses, true, &[HandPose::default(); 2], viewer, &mut sc);
                            assert_eq!(sc.sightlines.viewer, viewer);
                            assert!(sc.sightlines.active);
                            assert_eq!(sc.sightlines.aims.capacity(), reserved);
                            let largest = sc.lists[MeshId::Tile as usize].iter().filter(|i| i.color == ARROW)
                                .map(|i| i.scale[0] / 0.12).fold(0.0, f32::max);
                            if largest < 0.75 {
                                small += 1;
                                if largest < worst.0 {
                                    worst = (largest, format!("{} {difficulty:?} seated={seated} {obstacles:?} {index} {o:?} at {metres} m", spec.id));
                                }
                            }

                            // Isolate the obstacle meshes from the HUD, guns
                            // and enemies. Cast to each actual drawn centre.
                            lattice.clear();
                            std::mem::swap(&mut lattice.sightlines, &mut sc.sightlines);
                            scene_from(&mut lattice, &play.view, &list, index, f, RATE, &arena, None, 1., 0.);
                            for aim in lattice.sightlines.aims.iter().filter(|a| !a.trail) {
                                let to = [v.x + aim.x, v.y + aim.y, v.z - aim.depth];
                                for dx in [-0.036, 0.036] {
                                    let eye = [v.x + dx, v.y, v.z];
                                    for mesh in [MeshId::Cube, MeshId::Tile] {
                                        assert!(!lattice.lists[mesh as usize].iter().any(|i| intersects(i, mesh == MeshId::Tile, eye, to)),
                                            "{} {difficulty:?} {o:?} at {metres} m covers {to:?} from {eye:?}", spec.id);
                                    }
                                    checked += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(checked > 10_000);
        assert_eq!(small, 0, "{checked} clear sightlines, smallest arrow {worst:?}");
    }
}
