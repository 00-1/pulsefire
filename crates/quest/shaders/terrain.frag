#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec3 v_dir;
layout(location = 1) in vec3 v_cell;
layout(location = 2) in vec3 v_tex;
layout(location = 3) flat in mediump vec3 v_body;
layout(location = 4) flat in mediump vec3 v_lit;
layout(location = 5) flat in mediump vec4 v_sky;
layout(location = 6) flat in vec4 v_beat;
layout(location = 7) flat in float v_inv_h;
layout(location = 0) out mediump vec4 o_col;

float hash(vec3 c) {
    return fract(52.9829189 * fract(dot(c, vec3(0.06711056, 0.00583715, 0.04127391))));
}

void main() {
    float dist2 = dot(v_dir, v_dir);
    float inv = inversesqrt(dist2);
    float dist = dist2 * inv;
    vec3 dir = v_dir * inv;
    int cover = int(v_sky.w + 0.5);
    bool masonry = cover == 4;
    bool leaves = cover == 2 || cover == 5;
    bool water = cover == 7;
    mediump float dots = surface_dots(v_tex.xy, dist2, v_inv_h);
    mediump float clear = exp(-dist * 0.022);

    // What each cover is made of, darker to lighter, in blocks no finer than
    // a quarter of a metre. Two hashes serve them all. Masonry has courses
    // half a metre high with dark joints.
    float y = v_tex.y * 2.0;
    float row = floor(y);
    float x = v_tex.x + (fract(row * 0.5) < 0.25 ? 0.0 : 0.5);
    float brick = floor(x);
    mediump float joint = y - row <= 0.25 || x - brick <= 0.125 ? 1.6 : 0.4;
    mediump float h = hash(masonry ? vec3(brick, row, 3.0) : floor(v_cell * (leaves ? 4.0 : 2.0)));
    // Strata on the walls and slabs on top, or a voxel of water.
    mediump float layer = hash(floor(water ? v_cell : vec3(v_cell.y * 2.0, 7.0, v_cell.x * (1.0 / 6.0))));
    mediump float grain = masonry ? h - joint
        : leaves ? (h > 0.82 ? 1.0 : h < 0.2 ? -0.9 : 0.7 * h - 0.35)
        : cover < 2 ? 1.1 * h + 0.9 * layer - 1.0
        : 0.9 * h - 0.45;

    // Light in fifths, dithered: the grain, darker towards the foot of a wall.
    mediump float light = 0.72 + 0.30 * grain * clear - 0.62 * v_tex.z;
    mediump float q = clamp(floor(light * 5.0 + dots) * 0.2, 0.0, 1.2);
    // Glints: each voxel of water lights up in its turn.
    mediump float turn = fract(layer + v_beat.w);
    mediump float glint = floor(0.6 + 13.0 * max(turn - 0.6, 0.0) + dots) * 0.2;
    // Shadows lean to blue.
    mediump vec3 c = v_body * mix(vec3(0.34, 0.38, 0.52), vec3(1.25, 1.22, 1.16), q)
                   + v_lit * (water ? glint : 0.82 + 0.18 * q);
    // A row of voxels per beat, a brighter one per bar: the tempo, on the ground.
    float line = floor(v_cell.z);
    mediump vec3 beat_colour = v_beat.rgb;
    mediump float beat = mod(line, 3.0) < 0.5 ? (mod(line, 12.0) < 0.5 ? 1.0 : 0.3) : 0.0;
    c += beat_colour * (beat * (0.55 + 0.5 * q));

    // Into the sky's own colour and dots (sky.frag) before the way ends. Far
    // off, the dots that thin the land are the sky's too: it crumbles away.
    mediump float below = smoothstep(0.15, 0.40, -dir.y);
    mediump vec3 sky = FOG + v_sky.rgb * exp(-5.0 * abs(dir.y) * (1.0 + 1.2 * below)) * mix(1.0, 0.45, below);
    mediump float fog = clear;
    if (dist > 18.0) {
        mediump float far = sky_dots(dir);
        sky = posterise(sky, far);
        fog *= 1.0 - smoothstep(44.0, 68.0, dist);
        dots = mix(dots, far, smoothstep(18.0, 34.0, dist));
    }
    fog = floor(fog * 7.0 + dots) * (1.0 / 7.0);
    o_col = vec4(mix(sky, c, fog), 1.0);
}
