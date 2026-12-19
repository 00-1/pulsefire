#version 450

layout(location = 0) in vec3 v_dir;
layout(location = 1) flat in vec4 v_base;
layout(location = 2) flat in vec4 v_sun;
layout(location = 3) flat in vec3 v_sun_dir;
layout(location = 0) out vec4 o_col;

const vec3 FOG = vec3(0.004, 0.006, 0.020); // scene.frag

void main() {
    vec3 d = normalize(v_dir);
    // Below the horizon: a dimmer, tighter mirror image. The land (terrain.frag) ends in the same colours.
    float below = smoothstep(0.15, 0.40, -d.y);
    float y = abs(d.y) * (1.0 + 1.2 * below);
    vec3 m = vec3(d.x, y, d.z);
    float toward = max(dot(normalize(m), v_sun_dir), 0.0);
    float t2 = toward * toward;
    float t8 = t2 * t2 * t2 * t2;
    float haze = exp(-5.0 * y);
    float line = exp(-22.0 * y);
    float halo = t8 * t8 * t8; // ^24, about 25 degrees wide
    vec3 c = v_base.rgb * (0.15 * haze)
           + v_sun.rgb * (line * (0.015 + 0.05 * t8) + halo * (0.05 + 0.06 * v_sun.a));
    c = FOG + c * v_base.a * mix(1.0, 0.45, below);
    // Dither about one 8-bit sRGB step: dark gradients band on an LCD.
    float n = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    vec3 g = sqrt(c) + (n - 0.5) / 255.0;
    o_col = vec4(g * g, 1.0);
}
