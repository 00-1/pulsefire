#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec2 v_uv;
layout(location = 1) flat in mediump vec3 v_col;
layout(location = 0) out mediump vec4 o_col;

void main() {
    mediump float f = max(1.0 - dot(v_uv, v_uv) * (1.0 / 0.93), 0.0);
    f *= f * f;
    // Rings of dots, fixed to the disc. Small ones (stars) stay smooth.
    // Finer steps near black keep the halo's soft edge.
    mediump float fine = clamp(1.5 - 25.0 * length(fwidth(v_uv)), 0.0, 1.0);
    mediump float q = floor(sqrt(f) * 12.0 + bayer(v_uv * 24.0)) * (1.0 / 12.0);
    f = mix(f, q * q, fine);
    o_col = vec4(v_col * f, 0.0);
}
