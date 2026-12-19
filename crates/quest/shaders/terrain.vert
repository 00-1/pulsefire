#version 450
#extension GL_EXT_multiview : require

// The ride (terrain.rs): static biome meshes, moved along the way by one
// instance per piece. That instance also carries the arena's palette.
layout(push_constant) uniform PC { mat4 view_proj[2]; } pc;

layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_nrm;   // axis * (1 + cover)
layout(location = 2) in vec4 i_pos;   // offset, kick 0..1
layout(location = 3) in vec4 i_base;  // arena rgb, light level
layout(location = 4) in vec4 i_sun;   // accent rgb, accent flash 0..1
layout(location = 5) in vec4 i_misc;  // glint phase, sky level, beat lines, -

layout(location = 0) out vec3 v_dir;
layout(location = 1) out vec3 v_cell;
layout(location = 2) flat out vec3 v_nrm;
layout(location = 3) flat out vec3 v_body;
layout(location = 4) flat out vec3 v_lit;
layout(location = 5) flat out vec4 v_sky;   // haze rgb, cover
layout(location = 6) flat out vec4 v_beat;  // beat line rgb, glint phase

void main() {
    vec3 world = a_pos + i_pos.xyz;
    v_dir = world - vec3(0.0, 1.6, 0.0);
    float len = abs(a_nrm.x) + abs(a_nrm.y) + abs(a_nrm.z);
    int cover = int(len + 0.5) - 1;
    vec3 n = a_nrm / len;
    // Just inside the voxel, so that a face never falls between two cells.
    v_cell = a_pos - n * 0.1;
    v_nrm = n;

    // One short ramp per place: shadows lean to blue, light to the accent.
    vec3 base = i_base.rgb;
    vec3 sun = i_sun.rgb;
    float grey = dot(sun, vec3(0.3, 0.55, 0.15));
    vec3 soft = mix(vec3(grey), sun, 0.7);
    vec3 ramp[6] = vec3[6](
        base * vec3(0.30, 0.34, 0.46),
        base * vec3(0.55, 0.56, 0.62),
        mix(base, soft, 0.12) * 0.85,
        mix(base, vec3(dot(base, vec3(0.333)) * 1.6), 0.55) * 1.05,
        base * vec3(0.20, 0.20, 0.28),
        mix(base, soft, 0.30) * 0.75);
    // The sky is ahead, so faces towards the player are the dark ones.
    float face = n.y > 0.5 ? 1.0 : (abs(n.x) > 0.5 ? 0.62 : 0.42);
    // Deep places are darker.
    float depth = mix(0.62, 1.0, smoothstep(-9.0, 2.0, world.y));
    v_body = cover < 6 ? ramp[min(cover, 5)] * (face * depth * i_base.a) : base * 0.16 * i_base.a;
    v_lit = cover == 6 ? soft * ((0.30 + 0.60 * i_pos.w) * min(i_base.a, 1.2)) : cover == 7 ? soft * (0.35 * i_base.a) : vec3(0.0);
    v_sky = vec4(base * (0.085 * i_misc.y), float(cover));
    v_beat = vec4(n.y > 0.5 && cover < 6 ? mix(base, soft, 0.5) * (i_misc.z * i_base.a * (0.10 + 0.30 * i_sun.a)) : vec3(0.0), i_misc.x);
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(world, 1.0);
}
