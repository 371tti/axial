struct Frame {
    uint2 size;
    uint2 outputSize;
};

[[vk::push_constant]] ConstantBuffer<Frame> frame;
[[vk::binding(0, 0)]] RWStructuredBuffer<uint> bgra;
[[vk::binding(1, 0)]] Texture2D<float> luma;
[[vk::binding(2, 0)]] Texture2D<float2> chroma;

float3 readNV12(uint2 pixel) {
    float y = luma.Load(int3(pixel, 0));
    float2 uv = chroma.Load(int3(pixel / 2, 0));
    return round(float3(y, uv) * 255.0);
}

uint packBytes(uint3 bytes) {
    return bytes.x | (bytes.y << 8) | (bytes.z << 16);
}

[shader("compute")]
[numthreads(8, 8, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    if (any(id.xy >= frame.outputSize)) return;

    // BT.709 limited range.
    float3 raw = readNV12(id.xy);
    float y = (raw.x - 16.0) / 219.0;
    float u = (raw.y - 128.0) / 224.0;
    float v = (raw.z - 128.0) / 224.0;
    float3 bgr = y + float3(1.8556 * u, -0.187324 * u - 0.468124 * v, 1.5748 * v);
    uint3 bytes = uint3(round(saturate(bgr) * 255.0));
    bgra[id.y * frame.outputSize.x + id.x] = packBytes(bytes) | 0xff000000;
}
