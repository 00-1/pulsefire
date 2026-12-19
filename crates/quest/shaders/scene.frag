#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec3 v_nrm;
layout(location = 1) in vec4 v_col;
layout(location = 0) out vec4 o_col;

const vec3 LIGHT = normalize(vec3(0.35, 0.85, 0.4));
const vec3 FOG = vec3(0.004, 0.006, 0.020);
const float NEAR = 0.05; // must match math::NEAR

void main() {
    vec3 n = normalize(v_nrm);
    float diffuse = max(dot(n, LIGHT), 0.0);
    // Faceted, slightly rim-lit base plus self-illumination.
    float lit = 0.18 + 0.55 * diffuse + 0.25 * (1.0 - abs(n.y));
    float light = mix(lit * 0.6, 1.25, v_col.a);
    // Reverse-Z: depth = NEAR / distance.
    float dist = NEAR / max(gl_FragCoord.z, 1e-6);
    float fog = exp(-dist * 0.045);
    // Quantise the shaded light reaching the eye once, after distance fog.
    o_col = vec4(FOG * (1.0 - fog) + v_col.rgb * ditherLight(light * fog, 24.0), 1.0);
}
