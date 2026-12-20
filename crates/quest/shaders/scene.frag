#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec2 v_cell;
layout(location = 1) flat in mediump vec4 v_col;
layout(location = 0) out mediump vec4 o_col;

const float NEAR = 0.05; // must match math::NEAR

void main() {
    // Reverse-Z: depth = NEAR / distance.
    float dist = NEAR / max(gl_FragCoord.z, 1e-6);
    mediump float fog = exp(-dist * 0.045);
    mediump float light = v_col.a * fog;
    // Step the light reaching the eye once, after fog and before tint.
    // Blend back to smooth on tiny faces and narrow text strokes.
    vec2 span = fwidth(v_cell);
    mediump float fine = clamp(1.5 - 1.5 * max(span.x, span.y), 0.0, 1.0);
    mediump float q = floor(sqrt(max(light, 0.0)) * 24.0 + bayer(v_cell)) * (1.0 / 24.0);
    light = mix(light, q * q, fine);
    o_col = vec4(FOG * (1.0 - fog) + v_col.rgb * light, 1.0);
}
