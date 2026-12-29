#version 450 core
layout(binding=0) uniform sampler2D background;
layout(binding=1) uniform sampler2D foreground;
layout(location=0) out vec4 color;

void main() {
    ivec2 p = ivec2(gl_FragCoord.xy);
    uvec4 bg = uvec4(round(texelFetch(background, p, 0) * 255.0));
    uvec4 fg = uvec4(round(texelFetch(foreground, p, 0) * 255.0));
    color = vec4(fg + (bg * (255u - fg.a) + 127u) / 255u) / 255.0;
}
