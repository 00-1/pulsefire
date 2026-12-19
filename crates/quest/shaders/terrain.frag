#version 450

layout(location = 0) in vec3 v_dir;
layout(location = 1) in vec3 v_cell;
layout(location = 2) flat in vec3 v_nrm;
layout(location = 3) flat in vec3 v_body;
layout(location = 4) flat in vec3 v_lit;
layout(location = 5) flat in vec4 v_sky;
layout(location = 6) flat in vec4 v_beat;
layout(location = 0) out vec4 o_col;

const vec3 FOG = vec3(0.004, 0.006, 0.020); // scene.frag

float hash(vec3 c) {
    return fract(52.9829189 * fract(dot(c, vec3(0.06711056, 0.00583715, 0.04127391))));
}

void main() {
    float dist = length(v_dir);
    // Half-metre voxels in four tones, steadier with distance (no shimmer).
    float near = exp(-dist * 0.035);
    float tone = floor(hash(floor(v_cell * 2.0)) * 4.0) / 3.0;
    vec3 c = v_body * (1.0 + (tone - 0.5) * 0.6 * near);
    if (v_sky.w > 6.5) {
        // Glints: each voxel of water lights up in its turn.
        float t = fract(hash(floor(v_cell * 1.0)) + v_beat.w);
        c += v_lit * (0.12 + 2.6 * max(t - 0.6, 0.0));
    } else {
        c += v_lit * (0.85 + 0.15 * tone);
    }
    // A row of voxels per beat, a brighter one per bar: the tempo, on the ground.
    float row = floor(v_cell.z);
    float beat = mod(row, 3.0) < 0.5 ? (mod(row, 12.0) < 0.5 ? 1.0 : 0.3) : 0.0;
    c += v_beat.rgb * (beat * (0.7 + 0.3 * tone));

    // Into the sky's own colour (sky.frag) before the way ends.
    float y = v_dir.y / dist;
    float below = smoothstep(0.15, 0.40, -y);
    vec3 sky = FOG + v_sky.rgb * exp(-5.0 * abs(y) * (1.0 + 1.2 * below)) * mix(1.0, 0.45, below);
    float fog = exp(-dist * 0.024) * (1.0 - smoothstep(44.0, 68.0, dist));
    o_col = vec4(mix(sky, c, fog), 1.0);
}
