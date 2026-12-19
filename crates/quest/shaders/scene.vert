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

layout(location = 0) out vec2 v_cell;
layout(location = 1) flat out vec4 v_col;

const vec3 LIGHT = normalize(vec3(0.35, 0.85, 0.4));

vec3 qrot(vec4 q, vec3 v) {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

void main() {
    vec3 world = i_pos.xyz + qrot(i_rot, a_pos * i_scale.xyz);
    // Opaque meshes have flat normals. Carry the face light in alpha.
    vec3 n = normalize(qrot(i_rot, a_nrm));
    float diffuse = max(dot(n, LIGHT), 0.0);
    float lit = 0.18 + 0.55 * diffuse + 0.25 * (1.0 - abs(n.y));
    v_col = vec4(i_col.rgb, mix(lit * 0.6, 1.25, i_col.a));
    // Project onto the local voxel face. Dots move and turn with the
    // object and both eyes sample the same cells, including on tilted guns.
    vec2 face = abs(a_nrm.y) > 0.5 ? a_pos.xz : abs(a_nrm.x) > 0.5 ? a_pos.zy : a_pos.xy;
    v_cell = face * 8.0;
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(world, 1.0);
}
