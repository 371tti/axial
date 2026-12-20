struct PushConstants {
    float4 rect;
    float4 uv01;
    float4 uv23;
    float4 color;
    float4 viewportTime;
    float4 parameters;
    float4 fromRect;
    float2 easingY;
    uint kind;
    uint rotation;
};

[[vk::push_constant]] ConstantBuffer<PushConstants> pushData;
[[vk::binding(0, 0)]] Texture2D<float4> sourceTexture;
[[vk::binding(1, 0)]] SamplerState sourceSampler;

struct VertexOutput {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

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

    float edgeDistance() {
        float2 d = min(pixel, size - pixel);
        return min(d.x, d.y);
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
    if (pushData.kind != 4 && pushData.viewportTime.w < 1.0) {
        rect = lerp(pushData.fromRect, rect, easing());
    }
    float2 pixel = rect.xy + points[vertexID] * rect.zw;
    VertexOutput output;
    float2 pos = 2.0 * pixel / pushData.viewportTime.xy - 1.0;
    if (pushData.rotation == 1) pos = float2(-pos.y, pos.x);
    else if (pushData.rotation == 2) pos = -pos;
    else if (pushData.rotation == 3) pos = float2(pos.y, -pos.x);
    output.position = float4(pos, 0.0, 1.0);
    output.uv = uvs[vertexID];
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

[shader("fragment")]
float4 fragmentMain(VertexOutput input) : SV_Target0 {
    float4 result;
    if (pushData.kind == 3) {
        // Sample the already composited backdrop in physical pixels, including on rotated outputs.
        uint w, h;
        sourceTexture.GetDimensions(w, h);
        int2 end = int2(w, h) - 1;
        float4 sum = 0.0;
        for (int y = -2; y <= 2; ++y)
            for (int x = -2; x <= 2; ++x) {
                int2 p = clamp(int2(input.position.xy) + int2(x, y), int2(0), end);
                sum += sourceTexture.Load(int3(p, 0)) * ((3 - abs(x)) * (3 - abs(y)));
            }
        return sum / 81.0;
    }
    if (pushData.kind == 4) {
        Decoration d;
        d.size = pushData.rect.zw;
        d.uv = input.uv;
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
        d.phase = pushData.parameters.xy;
        d.pitch = pushData.parameters.zw;
#if defined(AXIAL_DECORATION)
        return decorate(d);
#elif defined(AXIAL_GRID)
        // Phase and pitch are in screen pixels. Fade each axis before lines alias.
        float2 pixel = d.pixel + d.phase;
        float2 dist = abs(pixel - round(pixel / d.pitch) * d.pitch);
        float2 visibility = smoothstep(4.0, 12.0, d.pitch);
        float2 line = (1.0 - smoothstep(0.0, 1.0, dist)) * visibility;
        float intersection = (1.0 - smoothstep(0.9, 1.9, length(dist))) * min(visibility.x, visibility.y);
        return d.color * max(intersection, 0.65 * max(line.x, line.y));
#else
        return d.color;
#endif
    }
    if (pushData.kind == 2) {
        result = pushData.color;
    } else {
        float2 uv = input.uv;
#if !defined(AXIAL_FADE)
        if (pushData.parameters.z > 0.0)
            uv = clamp(uv, pushData.parameters.xy, pushData.parameters.zw);
#endif
        float4 encoded = sourceTexture.Sample(sourceSampler, uv);
        if (pushData.kind == 0) {
            if (encoded.a == 0.0) return float4(0.0, 0.0, 0.0, 0.0);
            result = float4(decodeSrgb(saturate(encoded.rgb / encoded.a)) * encoded.a, encoded.a);
        } else {
            result = float4(decodeSrgb(encoded.rgb), 1.0);
        }
        result *= pushData.color.a;
    }
#if defined(AXIAL_FADE)
    result *= saturate(lerp(pushData.parameters.x, pushData.parameters.y, easing()));
#endif
    return result;
}
