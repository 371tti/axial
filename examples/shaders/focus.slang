// Keep the inner edge still. The outer pixel gains a subtle violet tint on focus.
float4 decorate(Decoration d) {
    float edge = d.edgeDistance();
    if (edge >= 2.0) return 0.0;

    float violet = 0.32 * d.amount * (0.25 + 0.75 * d.uv.x);
    float4 tint = float4(0.52, 0.18, 1.0, 1.0) * d.color.a;
    float4 color = lerp(d.color, tint, edge < 1.0 ? violet : 0.0);
    // Soften the edge slightly in motion. Both endpoints stay unchanged.
    float t = d.motionProgress;
    return color * (1.0 - 0.4 * t * (1.0 - t));
}
