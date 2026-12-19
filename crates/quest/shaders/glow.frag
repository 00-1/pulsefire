#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec2 v_uv;
layout(location = 1) flat in vec3 v_col;
layout(location = 0) out vec4 o_col;

void main() {
    float f = max(1.0 - dot(v_uv, v_uv) / 0.93, 0.0);
    f *= f * f;
    // Rings of dots, fixed to the disc. Small ones (stars) stay smooth.
    float fine = clamp(1.5 - 25.0 * length(fwidth(v_uv)), 0.0, 1.0);
    float q = floor(f * 6.0 + surface_dots(v_uv * 24.0 + 64.0, 2.5)) / 6.0;
    o_col = vec4(v_col * mix(f, q, 0.7 * fine), 0.0);
}
