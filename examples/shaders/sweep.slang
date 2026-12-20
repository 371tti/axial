// Sweep a soft highlight across the border once when the window gains focus.
float4 decorate(Decoration d) {
    if (d.edgeDistance() >= 2.0) return 0.0;
    if (!d.active) return d.color;

    // Start and end outside the window so both endpoints keep the theme color.
    float center = lerp(-0.2, 1.2, d.progress);
    float light = 1.0 - smoothstep(0.0, 0.2, abs(d.uv.x - center));
    float4 white = float4(1.0, 1.0, 1.0, 1.0) * d.color.a;
    return lerp(d.color, white, 0.35 * light * d.amount);
}
