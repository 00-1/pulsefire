//! One shared ride ramp. The six spare alpha channels carry the lifted
//! base and softened sun, also used for lamps, water and beat lines.
use super::Instance;

pub type Ramp = [[f32; 4]; 6];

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
    let mut out = [[0.; 4]; 6];
    for c in 0..3 {
        let x = base[c];
        out[0][c] = x * [0.13, 0.17, 0.27][c];
        out[1][c] = x * [0.30, 0.31, 0.38][c];
        out[2][c] = mix(x, soft[c], 0.08) * 0.48;
        out[3][c] = mix(x, pale, 0.5) * 0.72;
        out[4][c] = x * [0.14, 0.15, 0.22][c];
        out[5][c] = mix(x, soft[c], 0.55) * 0.54;
        out[c][3] = x;
        out[c + 3][3] = soft[c];
    }
    out
}
