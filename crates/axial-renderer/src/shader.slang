struct PushConstants {
    float4 rect;
    float4 uv01;
    float4 uv23;
    float4 color;
    float4 viewportTime;
    float4 parameters;
    uint kind;
};

[[vk::push_constant]] ConstantBuffer<PushConstants> pushData;
[[vk::binding(0, 0)]] Texture2D<float4> sourceTexture;
[[vk::binding(1, 0)]] SamplerState sourceSampler;

struct VertexOutput {
    float4 position : SV_Position;
    float2 uv : TEXCOORD0;
};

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
    float2 pixel = pushData.rect.xy + points[vertexID] * pushData.rect.zw;
    VertexOutput output;
    output.position = float4(
        2.0 * pixel.x / pushData.viewportTime.x - 1.0,
        2.0 * pixel.y / pushData.viewportTime.y - 1.0,
        0.0,
        1.0
    );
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
    if (pushData.kind == 2) {
        result = pushData.color;
    } else {
        float4 encoded = sourceTexture.Sample(sourceSampler, input.uv);
        if (pushData.kind == 0) {
            if (encoded.a == 0.0) return float4(0.0, 0.0, 0.0, 0.0);
            result = float4(decodeSrgb(saturate(encoded.rgb / encoded.a)) * encoded.a, encoded.a);
        } else {
            result = float4(decodeSrgb(encoded.rgb), 1.0);
        }
    }
#if defined(AXIAL_PULSE)
    result *= clamp(pushData.parameters.x, 0.0, 1.0);
#endif
    return result;
}
