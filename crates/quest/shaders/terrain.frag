#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec3 v_dir;
layout(location = 1) in vec3 v_cell;
layout(location = 2) in vec3 v_tex;
layout(location = 3) flat in vec3 v_body;
layout(location = 4) flat in vec3 v_lit;
layout(location = 5) flat in vec4 v_sky;
layout(location = 6) flat in vec4 v_beat;
layout(location = 7) flat in float v_inv_h;
layout(location = 0) out vec4 o_col;

float hash(vec3 c) {
    return fract(52.9829189 * fract(dot(c, vec3(0.06711056, 0.00583715, 0.04127391))));
}

// What each cover is made of: -1..1, darker to lighter, in blocks no finer
// than a quarter of a metre.
float grain(int cover) {
    vec2 p = v_tex.xy;
    if (cover == 4) {
        // Masonry: courses half a metre high, with dark joints.
        float row = floor(p.y * 2.0);
        vec2 b = vec2(p.x + 0.5 * mod(row, 2.0), p.y * 2.0);
        float joint = step(fract(b.y), 0.25) + step(fract(b.x), 0.125);
        return hash(vec3(floor(b), 3.0)) - 0.4 - 1.2 * min(joint, 1.0);
    }
    if (cover == 2 || cover == 5) {
        // Tufts and leaves.
        float tuft = hash(floor(v_cell * 4.0));
        return tuft > 0.82 ? 1.0 : tuft < 0.2 ? -0.9 : 0.7 * (tuft - 0.5);
    }
    if (cover < 2) {
        // Strata on the walls, slabs on top.
        float layer = hash(vec3(floor(v_cell.y * 2.0), 7.0, floor(v_cell.x / 6.0)));
        return 1.1 * (hash(floor(v_cell * 2.0)) - 0.5) + 0.9 * (layer - 0.5);
    }
    return 0.9 * (hash(floor(v_cell * 2.0)) - 0.5);
}

void main() {
    float dist2 = dot(v_dir, v_dir);
    float dist = sqrt(dist2);
    vec3 dir = v_dir / dist;
    int cover = int(v_sky.w + 0.5);
    float dots = surface_dots(v_tex.xy, dist2, v_inv_h);
    float clear = exp(-dist * 0.022);

    // Light in fifths, dithered: the grain, darker towards the foot of a wall.
    float light = 0.72 + 0.30 * grain(cover) * clear - 0.62 * v_tex.z;
    float q = clamp(floor(light * 5.0 + dots) / 5.0, 0.0, 1.2);
    // Shadows lean to blue.
    vec3 c = v_body * mix(vec3(0.34, 0.38, 0.52), vec3(1.25, 1.22, 1.16), q);
    if (cover == 7) {
        // Glints: each voxel of water lights up in its turn.
        float t = fract(hash(floor(v_cell)) + v_beat.w);
        float g = 0.12 + 2.6 * max(t - 0.6, 0.0);
        c += v_lit * (floor(g * 5.0 + dots) / 5.0);
    } else {
        c += v_lit * (0.82 + 0.18 * q);
    }
    // A row of voxels per beat, a brighter one per bar: the tempo, on the ground.
    float row = floor(v_cell.z);
    float beat = mod(row, 3.0) < 0.5 ? (mod(row, 12.0) < 0.5 ? 1.0 : 0.3) : 0.0;
    c += v_beat.rgb * (beat * (0.55 + 0.5 * q));

    // Into the sky's own colour and dots (sky.frag) before the way ends. Far
    // off, the dots that thin the land are the sky's too: it crumbles away.
    float below = smoothstep(0.15, 0.40, -dir.y);
    vec3 sky = FOG + v_sky.rgb * exp(-5.0 * abs(dir.y) * (1.0 + 1.2 * below)) * mix(1.0, 0.45, below);
    float fog = clear;
    if (dist > 18.0) {
        float far = sky_dots(dir);
        sky = posterise(sky, far);
        fog *= 1.0 - smoothstep(44.0, 68.0, dist);
        dots = mix(dots, far, smoothstep(18.0, 34.0, dist));
    }
    fog = floor(fog * 7.0 + dots) / 7.0;
    o_col = vec4(mix(sky, c, fog), 1.0);
}
