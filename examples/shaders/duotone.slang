// A persistent blue-to-violet gradient makes the active border easy to spot.
float4 decorate(Decoration d) {
    float width = lerp(2.0, 4.0, d.amount);
    float stroke = saturate(width + 0.5 - d.edgeDistance());
    float3 blue = float3(0.02, 0.65, 1.0);
    float3 violet = float3(0.68, 0.10, 1.0);
    float4 active = float4(lerp(blue, violet, d.uv.x), 1.0) * d.activeColor.a;
    return lerp(d.baseColor, active, d.amount) * stroke;
}
