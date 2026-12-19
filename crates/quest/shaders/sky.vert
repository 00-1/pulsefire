#version 450
#extension GL_EXT_multiview : require

// Sky dome at infinity. One instance whose attributes carry the palette
// (game::sky): no texture, no uniform buffer.
layout(push_constant) uniform PC { mat4 view_proj[2]; } pc;

layout(location = 0) in vec3 a_pos;
layout(location = 2) in vec4 i_base;  // arena rgb, sky level
layout(location = 3) in vec4 i_sun;   // accent rgb, pulse 0..1
layout(location = 4) in vec4 i_weather; // scenery::weather
layout(location = 5) in vec4 i_dir;   // unit direction of the beat sun

layout(location = 0) out vec3 v_dir;
layout(location = 1) flat out vec4 v_base;
layout(location = 2) flat out vec4 v_sun;
layout(location = 3) flat out vec3 v_sun_dir;
layout(location = 4) flat out vec4 v_weather;

void main() {
    v_dir = a_pos;
    v_base = i_base;
    v_sun = i_sun;
    v_sun_dir = i_dir.xyz;
    v_weather = i_weather;
    // w = 0 drops the eye position; reverse-Z puts infinity at depth 0.
    gl_Position = pc.view_proj[gl_ViewIndex] * vec4(a_pos, 0.0);
    gl_Position.z = 0.0;
}
