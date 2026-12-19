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

// Thresholds on a surface at `p`, whose dots are one unit apart close by and
// double in size as often as needed to stay `px` pixels wide.
float surface_dots(vec2 p, float px) {
    float lod = max(log2(max(length(dFdx(p)), length(dFdy(p))) * px), 0.0);
    float size = exp2(floor(lod));
    return mix(bayer(p / size), bayer(p / (size * 2.0)), fract(lod));
}

// Thresholds on the sky, dots a third of a degree wide.
float sky_dots(vec3 d) {
    vec3 a = abs(d);
    vec2 p = a.z >= max(a.x, a.y) ? d.xy / a.z : a.x >= a.y ? d.zy / a.x : d.xz / a.y;
    return bayer(p * 170.0 + 512.0);
}

// Few levels of light, the hue kept, with a band of plain colour between the
// dotted ones. `t` is a threshold.
vec3 posterise(vec3 c, float t) {
    const float STEPS = 26.0;
    float g = sqrt(dot(c, vec3(0.3, 0.55, 0.15))) * STEPS;
    float q = max(floor(g + 0.5 + 0.62 * (t - 0.5)), 1.0) / max(g, 0.5);
    return c * (q * q);
}
