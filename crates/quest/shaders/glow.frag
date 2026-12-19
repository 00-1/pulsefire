#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec2 v_uv;
layout(location = 1) flat in vec3 v_col;
layout(location = 0) out vec4 o_col;

void main() {
    float f = max(1.0 - dot(v_uv, v_uv) / 0.93, 0.0);
    o_col = vec4(v_col * ditherLight(f * f * f, 16.0), 0.0);
}
