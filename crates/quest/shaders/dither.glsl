// Ordered dither, after brickmap: few tones, and a visible 4x4 Bayer pattern
// between them. Never fixed to the screen: the two eyes would see different
// dots, and they would swim as the head turns. Callers fix it to a surface
// or to a direction in the world instead.
//
// `mediump` marks what may be worked out in 16 bits, which the Quest's GPU
// does twice as fast: light and colour. Places, distances, directions and
// hashes need all 32. CI draws the arenas in real 16-bit maths and compares
// (screenshot set "half"); `tools/adreno_cost.sh` counts what a pixel costs.

precision highp float;
precision highp int;

const mediump vec3 FOG = vec3(0.004, 0.006, 0.020); // scene.frag

// 1/32 to 31/32, for a whole-numbered cell: the two low bits of x ^ y and of
// y, interleaved.
mediump float bayer_at(ivec2 c) {
    int x = c.x ^ c.y;
    int rank = ((x & 1) << 3) | ((c.y & 1) << 2) | (x & 2) | ((c.y >> 1) & 1);
    return float(rank) * 0.0625 + 0.03125;
}

mediump float bayer(vec2 cell) {
    return bayer_at(ivec2(floor(cell)));
}

// About a third of a degree at the centre of a sky face.
const float DOTS_PER_RADIAN = 170.0;

// One dot spans d/170 metres face-on, or d*d/(170 h) along a receding
// surface, where h is the perpendicular distance to its plane. Both eyes
// use the same footprint, even when a fragment covers several pixels.
mediump float surface_dots(vec2 metres, float dist2, float inv_h) {
    const float CELLS_PER_M = 16.0;
    float lod = log2(max(dist2 * inv_h * (CELLS_PER_M / DOTS_PER_RADIAN), 1.0));
    // Halving a cell's size twice over is a shift of its number.
    int level = int(lod);
    ivec2 c = ivec2(floor(metres * CELLS_PER_M)) >> level;
    mediump float part = lod - float(level);
    return mix(bayer_at(c), bayer_at(c >> 1), part);
}

// Thresholds on the sky.
mediump float sky_dots(vec3 d) {
    vec3 a = abs(d);
    vec3 p = a.z >= max(a.x, a.y) ? d.xyz : a.x >= a.y ? d.zyx : d.xzy;
    return bayer(p.xy * (DOTS_PER_RADIAN / abs(p.z)));
}

// Few levels of light, the hue kept, with a band of plain colour between the
// dotted ones. `t` is a threshold.
mediump vec3 posterise(mediump vec3 c, mediump float t) {
    const mediump float STEPS = 26.0;
    mediump float g = sqrt(dot(c, vec3(0.3, 0.55, 0.15))) * STEPS;
    mediump float q = max(floor(g + 0.19 + 0.62 * t), 1.0) / max(g, 0.5);
    return c * (q * q);
}
