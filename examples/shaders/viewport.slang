// Leave the center open. Short corner marks grow as Mod reveals the overview.
float4 decorate(Decoration d) {
    if (d.edgeDistance() >= 2.0) return 0.0;
    float2 edge = min(d.pixel, d.size - d.pixel);
    float length = lerp(8.0, 24.0, d.amount);
    return d.color * (max(edge.x, edge.y) < length ? 1.0 : 0.35);
}
