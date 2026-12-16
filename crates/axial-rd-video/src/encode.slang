struct Frame {
    uint2 size;
    uint2 groups;
};

[[vk::push_constant]] ConstantBuffer<Frame> frame;
[[vk::binding(0, 0)]] RWStructuredBuffer<uint> nv12;
[[vk::binding(1, 0)]] Texture2D<float4> source;

float3 rgb(uint x, uint y) {
    return source.Load(int3(min(x, frame.size.x - 1), y, 0)).rgb;
}

float luma(float3 color) {
    return dot(color, float3(0.2126, 0.7152, 0.0722));
}

float2 chroma(float3 color) {
    return 128.0 + 112.0 * (color.br - luma(color)) / float2(0.9278, 0.7874);
}

uint packBytes(float4 values) {
    uint4 bytes = uint4(round(values));
    return bytes.x | (bytes.y << 8) | (bytes.z << 16) | (bytes.w << 24);
}

// One invocation writes two rows of four Y values and two subsampled UV pairs.
[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= frame.groups)) return;

    uint x = id.x * 4;
    uint y = id.y * 2;
    uint stride = frame.groups.x;
    float3 left = 0;
    float3 right = 0;
    for (uint row = y; row < y + 2; ++row) {
        float3 a = rgb(x, row);
        float3 b = rgb(x + 1, row);
        float3 c = rgb(x + 2, row);
        float3 d = rgb(x + 3, row);
        left += a + b;
        right += c + d;
        float4 levels = float4(luma(a), luma(b), luma(c), luma(d));
        nv12[row * stride + id.x] = packBytes(16.0 + 219.0 * levels);
    }
    float4 uv = float4(chroma(left * 0.25), chroma(right * 0.25));
    nv12[(frame.size.y + id.y) * stride + id.x] = packBytes(uv);
}
