#version 450
#extension GL_EXT_multiview : require

// The ride (terrain.rs): static biome meshes, moved along the way by one
// instance per piece. That instance also carries the arena's palette.
layout(push_constant) uniform PC { mat4 view_proj[2]; } pc;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in uint a_face;  // mesh/upload.rs
layout(location = 2) in vec4 i_pos;   // offset, kick 0..1
layout(location = 3) in vec4 i_base;  // arena rgb, light level
layout(location = 4) in vec4 i_sun;   // accent rgb, accent flash 0..1
layout(location = 5) in vec4 i_misc;  // glint phase, sky level, beat lines, roll

layout(location = 0) out vec3 v_dir;
layout(location = 1) out vec3 v_cell;
layout(location = 2) out vec3 v_tex;        // place on the face in metres, shade 0..1
layout(location = 3) flat out vec3 v_body;
layout(location = 4) flat out vec3 v_lit;
layout(location = 5) flat out vec4 v_sky;   // haze rgb, cover
layout(location = 6) flat out vec4 v_beat;  // beat line rgb, glint phase
layout(location = 7) flat out float v_inv_h;

void main() {
    // Pieces of land have no roll; sails and wheels do.
    float s = sin(i_misc.w);
    float co = cos(i_misc.w);
    mat2 roll = mat2(co, s, -s, co);
    vec3 world = vec3(roll * a_pos.xy, a_pos.z) + i_pos.xyz;
    v_dir = world - vec3(0.0, 1.6, 0.0);
    float len = uintBitsToFloat((a_face >> 3) + floatBitsToUint(1.0));
    int cover = int(len + 0.01) - 1;
    float shade = clamp((len - float(cover + 1)) * 2.0, 0.0, 1.0);
    vec3 axis = vec3(equal(uvec3(a_face & 3u), uvec3(0, 1, 2)));
    vec3 n = (a_face & 4u) != 0u ? -axis : axis;
    // Just inside the voxel, so that a face never falls between two cells.
    v_cell = a_pos - n * 0.1;
    v_tex = vec3(abs(n.y) > 0.5 ? a_pos.xz : abs(n.x) > 0.5 ? a_pos.zy : a_pos.xy, shade);
    n.xy = roll * n.xy;
    // Distance to this plane from the shared fog origin is constant across
    // a merged face. Guard faces that pass through the origin as they roll.
    v_inv_h = 1.0 / max(abs(dot(n, v_dir)), 0.01);

    // One short ramp per place: shadows lean to blue, light to the accent.
    // The darkest places are lifted, and all of them a little more colourful
    // than the sky.
    vec3 base = i_base.rgb * max(0.34 / max(max(i_base.r, i_base.g), max(i_base.b, 0.05)), 1.0);
    base = max(mix(vec3(dot(base, vec3(0.3, 0.55, 0.15))), base, 1.3), 0.0);
    vec3 sun = i_sun.rgb;
    float grey = dot(sun, vec3(0.3, 0.55, 0.15));
    vec3 soft = mix(vec3(grey), sun, 0.85);
    vec3 ramp[6] = vec3[6](
        base * vec3(0.13, 0.17, 0.27),
        base * vec3(0.30, 0.31, 0.38),
        mix(base, soft, 0.08) * 0.48,
        mix(base, vec3(dot(base, vec3(0.333)) * 1.6), 0.5) * 0.72,
        base * vec3(0.14, 0.15, 0.22),
        mix(base, soft, 0.55) * 0.54);
    // The sky is ahead, so faces towards the player are the dark ones.
    float face = max(n.y, 0.0) + 0.3 * max(-n.y, 0.0) + 0.62 * abs(n.x) + 0.42 * abs(n.z);
    // Deep places are darker.
    float depth = mix(0.62, 1.0, smoothstep(-9.0, 2.0, world.y));
    v_body = cover < 6 ? ramp[min(cover, 5)] * (face * depth * i_base.a) : base * 0.16 * i_base.a;
    v_lit = cover == 6 ? soft * ((0.50 + 0.80 * i_pos.w) * min(i_base.a, 1.2)) : cover == 7 ? soft * (0.52 * i_base.a) : vec3(0.0);
    v_sky = vec4(i_base.rgb * (0.15 * i_misc.y), float(cover));
    v_beat = vec4(n.y > 0.5 && cover < 6 ? mix(base, soft, 0.5) * (i_misc.z * i_base.a * (0.10 + 0.30 * i_sun.a)) : vec3(0.0), i_misc.x);
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(world, 1.0);
}
