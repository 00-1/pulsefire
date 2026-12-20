#version 450
#extension GL_GOOGLE_include_directive : require
#include "dither.glsl"

layout(location = 0) in vec3 v_dir;
layout(location = 1) flat in mediump vec4 v_base;
layout(location = 2) flat in mediump vec4 v_sun;
layout(location = 3) flat in vec3 v_sun_dir;
layout(location = 4) flat in vec4 v_weather; // drift, clear sky, fineness, level
layout(location = 0) out mediump vec4 o_col;

// Which of the two this pipeline draws (render.rs).
layout(constant_id = 0) const bool AURORA = false;

// Clouds in two flat tones, or curtains of light. The drift only appears in
// whole multiples, so its wrap is not seen.
mediump vec3 weather(vec3 d, mediump float toward) {
    float t = v_weather.x;
    if (AURORA) {
        vec2 h = d.xz * min(inversesqrt(dot(d.xz, d.xz)), 20.0);
        float fold = h.x * v_weather.z;
        mediump float foot = 0.36 + 0.07 * sin(4.0 * fold + t) + 0.04 * sin(9.0 * fold - 3.0 * h.y - 2.0 * t);
        mediump float v = d.y - foot;
        mediump float light = smoothstep(0.0, 0.05, v) * exp(-5.0 * max(v, 0.0));
        mediump float rays = 0.65 + 0.35 * sin(34.0 * h.x + 5.0 * sin(3.0 * h.x + t));
        return mix(v_sun.rgb, v_base.rgb, clamp(v * 3.0, 0.0, 1.0)) * (0.075 * light * rays * (1.0 + 0.5 * v_sun.a));
    }
    // A level sheet of cloud that comes over with the land.
    float near = 1.0 / (d.y + 0.15);
    float x = d.x * near * v_weather.z;
    float z = 2.0 * d.z * near - t;
    mediump float f = sin(z + 1.3 * x)
            + 0.7 * sin(2.0 * z - 2.1 * x + 1.5 * sin(z + 0.6 * x))
            + 0.5 * sin(3.0 * z + 3.7 * x + sin(z - 1.1 * x));
    mediump float a = v_weather.y;
    mediump float tone = 0.45 * smoothstep(a, a + 0.12, f) + 0.55 * smoothstep(a + 0.7, a + 0.82, f);
    return mix(v_base.rgb, v_sun.rgb, 0.25) * (0.04 * tone * (1.0 + 1.5 * toward));
}

void main() {
    vec3 d = normalize(v_dir);
    // Below the horizon: a dimmer, tighter mirror image. The land (terrain.frag) ends in the same colours.
    mediump float below = smoothstep(0.15, 0.40, -d.y);
    float y = abs(d.y) * (1.0 + 1.2 * below);
    // That image's direction, made one long again.
    mediump float toward = max(dot(vec3(d.x, y, d.z), v_sun_dir) * inversesqrt(1.0 + y * y - d.y * d.y), 0.0);
    mediump float t2 = toward * toward;
    mediump float t8 = t2 * t2 * t2 * t2;
    mediump float haze = exp(-5.0 * y);
    mediump float line = exp(-22.0 * y);
    mediump float halo = t8 * t8 * t8; // ^24, about 25 degrees wide
    mediump vec3 c = v_base.rgb * (0.15 * haze)
           + v_sun.rgb * (line * (0.015 + 0.05 * t8) + halo * (0.05 + 0.06 * v_sun.a));
    // Only well above the land, which fades into the plain sky.
    mediump float up = smoothstep(0.22, 0.46, d.y) * v_weather.w;
    if (up > 0.0) {
        c += weather(d, t8) * up;
    }
    c = FOG + c * v_base.a * mix(1.0, 0.45, below);
    // Few levels with a dot pattern between them. The land fades into the same.
    o_col = vec4(posterise(c, sky_dots(d)), 1.0);
}
