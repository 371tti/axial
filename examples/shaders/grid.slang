// Dots anchored to the World grid. Fade out before adjacent dots overlap.
float4 decorate(Decoration d) {
    float2 p = d.pixel + d.phase;
    float2 delta = p - round(p / d.pitch) * d.pitch;
    float visibility = smoothstep(4.0, 12.0, min(d.pitch.x, d.pitch.y));
    float radius = lerp(0.75, 1.5, d.amount);
    return d.color * visibility * (1.0 - smoothstep(radius - 0.5, radius + 0.5, length(delta)));
}
