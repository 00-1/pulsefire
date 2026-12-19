// Ordered dither, after brickmap: few tones, and a visible 4x4 Bayer pattern
// between them. Never fixed to the screen: the two eyes would see different
// dots, and they would swim as the head turns. Callers fix it to a surface
// or to a direction in the world instead.

const vec3 FOG = vec3(0.004, 0.006, 0.020); // scene.frag

float bayer2(vec2 a) {
    return fract(a.x * 0.5 + a.y * a.y * 0.75);
}

// 1/32 to 31/32, for a whole-numbered cell.
float bayer(vec2 cell) {
    vec2 a = mod(floor(cell), 4.0);
    return bayer2(floor(a * 0.5)) * 0.25 + bayer2(a) + 0.03125;
}

// About a third of a degree at the centre of a sky face.
const float DOTS_PER_RADIAN = 170.0;

// One dot spans d/170 metres face-on, or d*d/(170 h) along a receding
// surface, where h is the perpendicular distance to its plane. Both eyes
// use the same footprint, even when a fragment covers several pixels.
float surface_dots(vec2 metres, float dist2, float inv_h) {
    const float CELLS_PER_M = 16.0;
    float cells = dist2 * inv_h * (CELLS_PER_M / DOTS_PER_RADIAN);
    float lod = log2(max(cells, 1.0));
    vec2 p = metres * (CELLS_PER_M * exp2(-floor(lod)));
    return mix(bayer(p), bayer(p * 0.5), fract(lod));
}

// Thresholds on the sky.
float sky_dots(vec3 d) {
    vec3 a = abs(d);
    vec2 p = a.z >= max(a.x, a.y) ? d.xy / a.z : a.x >= a.y ? d.zy / a.x : d.xz / a.y;
    return bayer(p * DOTS_PER_RADIAN + 512.0);
}

// Few levels of light, the hue kept, with a band of plain colour between the
// dotted ones. `t` is a threshold.
vec3 posterise(vec3 c, float t) {
    const float STEPS = 26.0;
    float g = sqrt(dot(c, vec3(0.3, 0.55, 0.15))) * STEPS;
    float q = max(floor(g + 0.5 + 0.62 * (t - 0.5)), 1.0) / max(g, 0.5);
    return c * (q * q);
}
