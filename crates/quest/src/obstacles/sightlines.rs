//! Local cutaways in the lattice. Work in world space once for both eyes,
//! with a disc in the XY plane around each *drawn* aim point.

/// Same allowance as rising grades, including a turned or tilted head.
const EYE: f32 = 0.04;

struct Aim {
    x: f32,
    y: f32,
    depth: f32,
    radius: f32,
    slope: f32,
}

impl Aim {
    /// How far an axis-aligned square can extend from (x,y) before it
    /// intersects a sightline. Include the block's full depth even when it
    /// later shrinks. Signed distance in the more widely separated axis.
    fn gap(&self, x: f32, y: f32, depth: f32, half_depth: f32) -> f32 {
        let k = depth / self.depth;
        let separation = (x - k * self.x).abs().max((y - k * self.y).abs());
        // At fraction k along any eye-to-disc ray, XY can differ from
        // the central ray by this much. Its Z can be off by 'eye', too.
        // Moving along that ray to either face costs at most slope * dz.
        let eye = EYE * (1.0 - k).abs();
        separation - k * self.radius - eye - (half_depth + eye) * self.slope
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
        Self { viewer: [0.; 3], active: false, aims: Vec::with_capacity(32) }
    }
}

impl Sightlines {
    pub(crate) fn begin(&mut self, viewer: [f32; 3], active: bool) {
        self.viewer = viewer;
        self.active = active;
        self.aims.clear();
    }

    pub(crate) fn protect(&mut self, pos: [f32; 3], radius: f32) {
        if !self.active {
            return;
        }
        let [x, y, z] = self.relative(pos);
        if z > EYE && radius > 0.0 {
            // Bound either transverse component along a ray from any eye
            // to any point in the disc, per metre forward.
            let slope = (x.abs().max(y.abs()) + radius + EYE) / (z - EYE);
            self.aims.push(Aim { x, y, depth: z, radius, slope });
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
            if behind < half {
                let gap = aim.gap(x, y, z, 0.5 * size);
                half = half.min(behind.max(gap));
                if half <= 0.0 {
                    return 0.0;
                }
            }
        }
        2.0 * half
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
