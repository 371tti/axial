struct PushConstants {
    float4 rect;
    float4 uv01;
    float4 uv23;
    float4 color;
    float4 viewportTime;
    float4 parameters;
    float4 fromRect;
    float2 easingY;
    uint radii; // four whole-pixel radii in row order
    uint flags; // kind:3, rotation:2, clip:1, quarter pixels:8, unused:2, opacity:16
};

[[vk::push_constant]] ConstantBuffer<PushConstants> pushData;
[[vk::binding(0, 0)]] Texture2D<float4> sourceTexture;
[[vk::binding(1, 0)]] SamplerState sourceSampler;

struct VertexOutput {
    float4 position : SV_Position;
    float4 uvPixel : TEXCOORD0; // UV, then unrotated output pixels
};

// Positive inside. Use the same distance for the surface, blur and outline.
float insideEdge(float2 pixel, float2 size, float radius) {
    float2 edge = min(pixel, size - pixel);
    if (min(edge.x, edge.y) >= radius || radius == 0.0) return min(edge.x, edge.y);
    return radius - length(max(radius - edge, 0.0));
}

float cornerRadius(float2 pixel, float2 size) {
    uint corner = (pixel.x >= size.x * 0.5 ? 1u : 0u) + (pixel.y >= size.y * 0.5 ? 2u : 0u);
    uint whole = (pushData.radii >> (8 * corner)) & 255u;
    uint fraction = (pushData.flags >> (6 + 2 * corner)) & 3u;
    return min(float(whole) + 0.25 * fraction, 0.5 * min(size.x, size.y));
}

// Public input to decorate(). Coordinates are in unrotated output pixels.
struct Decoration {
    float2 pixel;
    float2 size;
    float2 uv;
    float2 origin;
    float2 viewportSize;
    float4 baseColor;
    float4 activeColor;
    float4 color;
    float progress;
    float motionProgress;
    float amount;
    bool active;
    float2 phase;
    float2 pitch;
    float radius;

    float edgeDistance() {
        return insideEdge(pixel, size, radius);
    }
};

float easing() {
    float t = pushData.viewportTime.w;
    float s = 1.0 - t;
    return 3.0 * s * t * (s * pushData.easingY.x + t * pushData.easingY.y) + t * t * t;
}

[shader("vertex")]
VertexOutput vertexMain(uint vertexID : SV_VulkanVertexID) {
    float2 points[6] = {
        float2(0, 0), float2(1, 0), float2(1, 1),
        float2(0, 0), float2(1, 1), float2(0, 1)
    };
    float2 uvs[6] = {
        pushData.uv01.xy, pushData.uv01.zw, pushData.uv23.xy,
        pushData.uv01.xy, pushData.uv23.xy, pushData.uv23.zw
    };
    // Keep the endpoint exact, including when the window has travelled a long way.
    float4 rect = pushData.rect;
    if ((pushData.flags & 7u) != 4 && pushData.viewportTime.w < 1.0) {
        rect = lerp(pushData.fromRect, rect, easing());
    }
    float2 pixel = rect.xy + points[vertexID] * rect.zw;
    VertexOutput output;
    float2 pos = 2.0 * pixel / pushData.viewportTime.xy - 1.0;
    uint rotation = (pushData.flags >> 3) & 3u;
    if (rotation == 1) pos = float2(-pos.y, pos.x);
    else if (rotation == 2) pos = -pos;
    else if (rotation == 3) pos = float2(pos.y, -pos.x);
    output.position = float4(pos, 0.0, 1.0);
    output.uvPixel = float4(uvs[vertexID], pixel);
    return output;
}

float decodeChannel(float encoded) {
    if (encoded <= 0.04045) return encoded / 12.92;
    return pow((encoded + 0.055) / 1.055, 2.4);
}

float3 decodeSrgb(float3 encoded) {
    return float3(
        decodeChannel(encoded.r),
        decodeChannel(encoded.g),
        decodeChannel(encoded.b)
    );
}

#if defined(AXIAL_BLUR)
// Pair adjacent tent weights into a single bilinear fetch per axis.
float2 tentPair(float offset, float width) {
    float a = max(0.0, width - offset);
    float b = max(0.0, a - 1.0);
    return float2(offset + b / max(a + b, 1.0), a + b);
}

float4 backdrop(float2 p, float2 invSize) {
    float4 bounds = pushData.uv01;
    float2 uv = clamp(p, bounds.xy + 0.5, bounds.zw - 0.5) * invSize;
    // Positive LOD selects our linear min filter while staying on mip zero.
    return sourceTexture.SampleLevel(sourceSampler, uv, 0.25);
}

float4 blur(float2 pixel) {
    uint w, h;
    sourceTexture.GetDimensions(w, h);
    float2 invSize = 1.0 / float2(w, h);
    float step = pushData.parameters.x;
    float width = pushData.parameters.y;
    float2 p = pixel * step;
    // Exact 4x4 and 2x2 box prefilters, then one bilinear lookup on enlargement.
    if (step == 4.0 || (step == 1.0 && width == 2.0)) {
        // Four half-texel offsets also give the exact 1:2:1 tent at radius one.
        float d = step == 4.0 ? 1.0 : 0.5;
        return 0.25 * (backdrop(p + float2(-d,-d), invSize) + backdrop(p + float2(d,-d), invSize)
                     + backdrop(p + float2(-d, d), invSize) + backdrop(p + float2(d, d), invSize));
    }
    if (step != 1.0) return backdrop(p, invSize);

    float2 a = tentPair(1.0, width);
    if (width == 3.0) {
        // All three taps along each axis have identical weight at radius two.
        float4 tent = 0.0;
        [unroll] for (int y = -1; y <= 1; ++y)
            [unroll] for (int x = -1; x <= 1; ++x)
                tent += backdrop(p + float2(x, y) * a.x, invSize);
        return tent / 9.0;
    }
    float2 b = tentPair(3.0, width);
    float offsets[5] = {-b.x, -a.x, 0.0, a.x, b.x};
    float weights[5] = {b.y, a.y, width, a.y, b.y};
    float total = width + 2.0 * (a.y + b.y);
    float4 sum = 0.0;
    [unroll] for (int y = 0; y < 5; ++y) {
        [unroll] for (int x = 0; x < 5; ++x) {
            sum += backdrop(p + float2(offsets[x], offsets[y]), invSize) * (weights[x] * weights[y]);
        }
    }
    return sum / (total * total);
}

#endif

[shader("fragment")]
float4 fragmentMain(VertexOutput input) : SV_Target0 {
    uint kind = pushData.flags & 7u;
    bool clipped = (pushData.flags & 32u) != 0;
    float4 frame = kind == 4 ? pushData.parameters : pushData.color;
    float2 pixel = input.uvPixel.zw - frame.xy;
    float radius = 0.0;
    float coverage = 1.0;
    if (clipped) {
        radius = cornerRadius(pixel, frame.zw);
        coverage = saturate(insideEdge(pixel, frame.zw, radius) + 0.5);
    }

#if defined(AXIAL_BLUR)
    return blur(input.position.xy) * coverage;
#else
    float4 result;
    if (kind == 4) {
        Decoration d;
        d.size = pushData.rect.zw;
        d.uv = input.uvPixel.xy;
        d.radius = radius;
        d.pixel = d.uv * d.size;
        d.origin = pushData.rect.xy;
        d.viewportSize = pushData.viewportTime.xy;
        d.baseColor = pushData.fromRect;
        d.activeColor = pushData.color;
        d.progress = pushData.viewportTime.z;
        d.motionProgress = pushData.viewportTime.w;
        d.amount = pushData.easingY.x;
        d.active = pushData.easingY.y != 0.0;
        d.color = lerp(d.baseColor, d.activeColor, d.amount);
        d.phase = clipped ? 0.0 : pushData.parameters.xy;
        d.pitch = clipped ? 0.0 : pushData.parameters.zw;
#if defined(AXIAL_DECORATION)
        return decorate(d) * coverage;
#elif defined(AXIAL_GRID)
        // Phase and pitch are in screen pixels. Fade each axis before lines alias.
        float2 pixel = d.pixel + d.phase;
        float2 dist = abs(pixel - round(pixel / d.pitch) * d.pitch);
        float2 visibility = smoothstep(4.0, 12.0, d.pitch);
        float2 line = (1.0 - smoothstep(0.0, 1.0, dist)) * visibility;
        float intersection = (1.0 - smoothstep(0.9, 1.9, length(dist))) * min(visibility.x, visibility.y);
        return d.color * max(intersection, 0.65 * max(line.x, line.y));
#else
        // The built-in outline is drawn in disjoint strips, all measured
        // from the same outer frame rather than from each strip.
        if (clipped) return d.color * coverage * saturate(2.5 - insideEdge(pixel, frame.zw, radius));
        return d.color;
#endif
    }
    if (kind == 2) {
        result = pushData.color;
    } else {
        float2 uv = input.uvPixel.xy;
#if !defined(AXIAL_FADE)
        if (pushData.parameters.z > 0.0)
            uv = clamp(uv, pushData.parameters.xy, pushData.parameters.zw);
#endif
        float4 encoded = sourceTexture.Sample(sourceSampler, uv);
        if (kind == 0) {
            if (encoded.a == 0.0) return float4(0.0, 0.0, 0.0, 0.0);
            result = float4(decodeSrgb(saturate(encoded.rgb / encoded.a)) * encoded.a, encoded.a);
        } else {
            result = float4(decodeSrgb(encoded.rgb), 1.0);
        }
        result *= (float(pushData.flags >> 16) / 65535.0) * coverage;
    }
#if defined(AXIAL_FADE)
    result *= saturate(lerp(pushData.parameters.x, pushData.parameters.y, easing()));
#endif
    return result;
#endif
}
