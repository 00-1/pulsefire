#version 450
#extension GL_EXT_multiview : require

// Additive soft discs and strips (halos, tracers, flashes, stars).
layout(push_constant) uniform PC { mat4 view_proj[2]; } pc;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;   // xy = falloff coordinate, 1 at the edge
layout(location = 2) in vec4 i_pos;
layout(location = 3) in vec4 i_scale; // w = 1: no distance fog (stars)
layout(location = 4) in vec4 i_rot;
layout(location = 5) in vec4 i_col;   // rgb * intensity

layout(location = 0) out vec2 v_uv;
layout(location = 1) flat out vec3 v_col;

vec3 qrot(vec4 q, vec3 v) {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

void main() {
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(i_pos.xyz + qrot(i_rot, a_pos * i_scale.xyz), 1.0);
    // Same fog as scene.frag, per instance (from its centre).
    float dist = (pc.view_proj[gl_ViewIndex] * vec4(i_pos.xyz, 1.0)).w;
    float fog = mix(exp(-max(dist, 0.0) * 0.045), 1.0, i_scale.w);
    v_uv = a_nrm.xy;
    v_col = i_col.rgb * (i_col.a * fog);
}
