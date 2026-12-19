// The desktop screenshot test can compile out the effect for a paired draw.
layout(constant_id = 0) const bool DITHER = true;

// 4x4 Bayer ranks, using the low coordinate bits for the coarse checker
// and the next bits for its subdivisions. Same phase in both eyes, every
// frame. Centre each threshold in its bin so a whole tile rounds evenly.
float bayer4() {
    uvec2 p = uvec2(gl_FragCoord.xy);
    uint x = p.x ^ p.y;
    uint rank = ((x & 1u) << 3) | ((p.y & 1u) << 2) | (x & 2u) | ((p.y >> 1) & 1u);
    return (float(rank) + 0.5) / 16.0;
}

// Step intensity before tinting it, so hand colours stay intact. Spacing
// steps in sqrt light gives dim halos finer steps and leaves zero black.
float ditherLight(float light, float steps) {
    if (!DITHER) return light;
    float level = floor(sqrt(max(light, 0.0)) * steps + bayer4()) / steps;
    return level * level;
}
