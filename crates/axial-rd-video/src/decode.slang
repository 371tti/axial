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

// The probe appends NV12 to the BGRA buffer only on the copy path.
uint sourceByte(uint offset) {
    return (bgra[offset / 4] >> (8 * (offset % 4))) & 255;
}

// Probe only. The converted image is disposable after the last sample.
[shader("compute")]
[numthreads(1, 1, 1)]
void summarize() {
    uint words, stride;
    bgra.GetDimensions(words, stride);
    uint pixels = frame.size.x * frame.size.y;
    uint pitch = (frame.size.x + 3) & ~3u;
    uint3 rawMin = 255, rawMax = 0;
    uint mismatches = 0;
    uint3 yuvMin = 255, yuvMax = 0;
    uint3 rgbMin = 255, rgbMax = 0;
    for (uint i = 0; i < 4096; ++i) {
        uint2 pixel = uint2(i % 64, i / 64) * frame.size / 64;
        uint3 yuv = uint3(readNV12(pixel));
        if (words > pixels) {
            uint y = pixels * 4 + pixel.y * pitch + pixel.x;
            uint uv = pixels * 4 + (frame.size.y + pixel.y / 2) * pitch + (pixel.x & ~1u);
            uint3 raw = uint3(sourceByte(y), sourceByte(uv), sourceByte(uv + 1));
            rawMin = min(rawMin, raw);
            rawMax = max(rawMax, raw);
            if (any(raw != yuv)) ++mismatches;
        }
        uint value = bgra[pixel.y * frame.outputSize.x + pixel.x];
        uint3 rgb = uint3(value >> 16, value >> 8, value) & 255;
        yuvMin = min(yuvMin, yuv);
        yuvMax = max(yuvMax, yuv);
        rgbMin = min(rgbMin, rgb);
        rgbMax = max(rgbMax, rgb);
    }
    bgra[0] = packBytes(yuvMin);
    bgra[1] = packBytes(yuvMax);
    bgra[2] = packBytes(rgbMin);
    bgra[3] = packBytes(rgbMax);
    bgra[4] = packBytes(rawMin);
    bgra[5] = packBytes(rawMax);
    bgra[6] = mismatches;
}
