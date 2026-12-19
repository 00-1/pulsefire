#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec2 v_uv;
layout(location = 1) flat in vec3 v_col;
layout(location = 0) out vec4 o_col;

layout(constant_id = 0) const bool DITHER = true; // desktop A/B

void main() {
    float f = max(1.0 - dot(v_uv, v_uv) / 0.93, 0.0);
    f *= f * f;
    if (DITHER) {
        // Rings of dots, fixed to the disc. Small ones (stars) stay smooth.
        // Finer steps near black keep the halo's soft edge.
        float fine = clamp(1.5 - 25.0 * length(fwidth(v_uv)), 0.0, 1.0);
        float q = floor(sqrt(f) * 12.0 + bayer(v_uv * 24.0 + 64.0)) / 12.0;
        f = mix(f, q * q, fine);
    }
    o_col = vec4(v_col * f, 0.0);
}
