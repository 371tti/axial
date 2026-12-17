// A three-pixel cyan-to-violet border. Leave the window interior transparent.
float4 decorate(float2 pixel, float2 size, float4 color, float4 params) {
    float2 edge = min(pixel, size - pixel);
    if (min(edge.x, edge.y) >= 3.0) return 0.0;
    float t = 0.65 * pixel.x / size.x + 0.35 * pixel.y / size.y;
    return lerp(color, float4(0.52, 0.12, 1.0, 1.0) * color.a, t);
}
