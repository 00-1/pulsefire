//! One shared ride ramp. The six spare alpha channels carry the sky
//! and beat colours. Rows six and seven light water and lamps.
use super::Instance;

pub type Ramp = [[f32; 4]; 8];

pub fn ramp(i: &Instance) -> Ramp {
    let [r, g, b, _] = i.scale;
    let lift = (0.34 / r.max(g).max(b.max(0.05))).max(1.);
    let grey = |[r, g, b]: [f32; 3]| r * 0.3 + g * 0.55 + b * 0.15;
    let mix = |x: f32, y: f32, t: f32| x * (1. - t) + y * t;
    let rgb = [r, g, b].map(|v| v * lift);
    let base = rgb.map(|v| mix(grey(rgb), v, 1.3).max(0.));
    let [r, g, b, _] = i.rot;
    let sun = [r, g, b];
    let soft = sun.map(|v| mix(grey(sun), v, 0.85));
    let pale = base.map(|v| v * 0.333).into_iter().sum::<f32>() * 1.6;
    let light = i.scale[3];
    let beat = light * (0.10 + 0.30 * i.rot[3]);
    let mut out = [[0.; 4]; 8];
    for c in 0..3 {
        let x = base[c];
        out[0][c] = x * [0.13, 0.17, 0.27][c];
        out[1][c] = x * [0.30, 0.31, 0.38][c];
        out[2][c] = mix(x, soft[c], 0.08) * 0.48;
        out[3][c] = mix(x, pale, 0.5) * 0.72;
        out[4][c] = x * [0.14, 0.15, 0.22][c];
        out[5][c] = mix(x, soft[c], 0.55) * 0.54;
        out[c][3] = i.scale[c] * (0.15 * i.color[1]);
        out[c + 3][3] = mix(x, soft[c], 0.5) * beat;
        out[6][c] = x * 0.16 * light;
        out[7][c] = soft[c];
    }
    out[6][3] = light;
    out[7][3] = (0.50 + 0.80 * i.pos[3]) * light.min(1.2);
    out
}

/// After culling, reuse the kick, sky and base colour slots consumed by
/// the shared ramp. Compute lighting once for each rotated axis pair.
pub fn orient(mut i: Instance) -> Instance {
    let roll = i.color[3];
    let (s, c) = if roll == 0. { (0., 1.) } else { roll.sin_cos() };
    i.pos[3] = s;
    i.color[1] = c;
    let light = |x: f32, y: f32| y.max(0.) + 0.3 * (-y).max(0.) + 0.62 * x.abs();
    i.scale = [light(c, s), light(-s, c), light(-c, -s), light(s, -c)];
    i
}

#[test]
fn rolled_sides_match_the_world_normal_lighting() {
    for step in -64..=64 {
        let angle = step as f32 * std::f32::consts::TAU / 64.;
        let mut i = Instance::default();
        i.color[3] = angle;
        let out = orient(i);
        let (s, c) = (out.pos[3], out.color[1]);
        assert_eq!((s, c), angle.sin_cos());
        for (bits, x, y) in [(0, c, s), (1, -s, c), (4, -c, -s), (5, s, -c)] {
            let slot = ((bits & 4) >> 1) | (bits & 1);
            let expected = y.max(0.) + 0.3 * (-y).max(0.) + 0.62 * x.abs();
            assert_eq!(out.scale[slot], expected);
        }
    }
}
