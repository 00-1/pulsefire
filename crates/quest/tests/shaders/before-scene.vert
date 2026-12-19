#version 450
#extension GL_EXT_multiview : require

// Per-eye view-projection (reverse-Z, infinite far). 128 bytes = the
// guaranteed push-constant minimum.
layout(push_constant) uniform PC { mat4 view_proj[2]; } pc;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;
layout(location = 2) in vec4 i_pos;
layout(location = 3) in vec4 i_scale;
layout(location = 4) in vec4 i_rot;   // quaternion xyzw
layout(location = 5) in vec4 i_col;   // rgb + emissive

layout(location = 0) out vec3 v_nrm;
layout(location = 1) out vec4 v_col;

vec3 qrot(vec4 q, vec3 v) {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

void main() {
    vec3 world = i_pos.xyz + qrot(i_rot, a_pos * i_scale.xyz);
    v_nrm = qrot(i_rot, a_nrm);
    v_col = i_col;
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(world, 1.0);
}
