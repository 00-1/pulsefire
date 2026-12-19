#version 450
#extension GL_EXT_multiview : require

// Per-eye view-projection (reverse-Z, infinite far). 128 bytes = the
// guaranteed push-constant minimum.
layout(push_constant) uniform PC { mat4 view_proj[2]; } pc;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;
layout(location = 2) in vec4 i_pos;   // w: an enemy's trim, packed (enemies::pack)
layout(location = 3) in vec4 i_scale;
layout(location = 4) in vec4 i_rot;   // quaternion xyzw
layout(location = 5) in vec4 i_col;   // rgb + emissive

layout(location = 0) out vec2 v_cell;
layout(location = 1) flat out vec4 v_col;

const float VOXEL = 0.18; // must match enemies::EDGE
const vec3 LIGHT = normalize(vec3(0.35, 0.85, 0.4));

vec3 qrot(vec4 q, vec3 v) {
    return v + 2.0 * cross(q.xyz, cross(q.xyz, v) + q.w * v);
}

// An enemy's voxels (enemies::Tone): the length of the normal says what they
// are. Each side has its own tone, so they keep their shape when fully lit.
vec4 voxel(float kind, vec3 n) {
    float side = n.y > 0.5 ? 1.0 : n.y < -0.5 ? 0.5 : abs(n.z) > 0.5 ? 0.88 : 0.66;
    vec3 trim = floor(mod(i_pos.w / vec3(65536.0, 256.0, 1.0), 256.0)) / 255.0;
    // More of their own light than a plain mesh: vivid from far off, and still
    // at their brightest on the beat.
    float glow = 0.45 + 0.55 * i_col.a;
    if (kind < 2.5) return vec4(i_col.rgb * side, glow);
    if (kind < 3.5) return vec4(trim * side, glow);
    if (kind < 4.5) return vec4(vec3(0.02, 0.02, 0.04), i_col.a);
    if (kind < 5.5) return vec4(mix(i_col.rgb, vec3(1.0), 0.75), 0.4 + 0.6 * i_col.a);
    return vec4(i_col.rgb * side * 0.5, glow);
}

void main() {
    vec3 world = i_pos.xyz + qrot(i_rot, a_pos * i_scale.xyz);
    // Opaque meshes have flat normals. Carry the face light in alpha.
    vec3 n = normalize(qrot(i_rot, a_nrm));
    float diffuse = max(dot(n, LIGHT), 0.0);
    float lit = 0.18 + 0.55 * diffuse + 0.25 * (1.0 - abs(n.y));
    float kind = length(a_nrm);
    vec4 base = kind < 1.5 ? i_col : voxel(kind, a_nrm / kind);
    v_col = vec4(base.rgb, mix(lit * 0.6, 1.25, base.a));
    // Project onto the local voxel face. Dots move and turn with the
    // object and both eyes sample the same cells, including on tilted guns.
    vec2 face = abs(a_nrm.y) > 0.5 ? a_pos.xz : abs(a_nrm.x) > 0.5 ? a_pos.zy : a_pos.xy;
    // An enemy's voxel is VOXEL across, and gets two dots a side.
    v_cell = face * (kind < 1.5 ? 8.0 : 2.0 / VOXEL);
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(world, 1.0);
}
