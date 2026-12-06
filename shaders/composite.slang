[[vk::binding(0, 0)]] StructuredBuffer<uint> scene;
[[vk::binding(1, 0)]] RWStructuredBuffer<uint> output;

float2 logical_pixel(uint2 pixel) {
    uint width = scene[0];
    uint height = scene[1];
    switch (scene[13]) {
        case 1: return float2(pixel.y, width - 1 - pixel.x);
        case 2: return float2(width - 1 - pixel.x, height - 1 - pixel.y);
        case 3: return float2(height - 1 - pixel.y, pixel.x);
        case 4: return float2(width - 1 - pixel.x, pixel.y);
        case 5: return float2(height - 1 - pixel.y, width - 1 - pixel.x);
        case 6: return float2(pixel.x, height - 1 - pixel.y);
        case 7: return float2(pixel.y, pixel.x);
        default: return float2(pixel);
    }
}

float2 screen_position(uint2 pixel) {
    return float2(asint(scene[11]), asint(scene[12])) + logical_pixel(pixel) + 0.5
        - float2(asint(scene[14]), asint(scene[15]));
}

float2 world_position(float2 screen, float zoom) {
    return float2(asfloat(scene[4]), asfloat(scene[5])) + screen / zoom;
}

float3 background_color(float2 point, bool overview, float zoom) {
    float3 color = float3(0.08, 0.09, 0.12);
    if (!overview) return color;
    float2 cell = float2(scene[8], scene[9]);
    float2 edge = frac(point / cell) * cell;
    if (min(edge.x, cell.x - edge.x) < 1.0 / zoom || min(edge.y, cell.y - edge.y) < 1.0 / zoom)
        color = float3(0.17, 0.19, 0.24);
    return color;
}

bool contains_window(uint m, float2 point) {
    float2 origin = float2(asfloat(scene[m]), asfloat(scene[m + 1]));
    float2 size = float2(asfloat(scene[m + 2]), asfloat(scene[m + 3]));
    return all(point >= origin) && all(point < origin + size);
}

float4 sample_window(uint m, float2 point) {
    float2 origin = float2(asfloat(scene[m]), asfloat(scene[m + 1]));
    float2 size = float2(asfloat(scene[m + 2]), asfloat(scene[m + 3]));
    uint2 image_size = uint2(scene[m + 4], scene[m + 5]);
    uint2 pixel = uint2((point - origin) * float2(image_size) / size);
    pixel = min(pixel, image_size - 1);
    uint packed = scene[scene[m + 7] + pixel.y * scene[m + 6] + pixel.x];
    float alpha = scene[m + 8] != 0 ? 1.0 : float(packed >> 24) / 255.0;
    float3 rgb = float3((packed >> 16) & 255, (packed >> 8) & 255, packed & 255) / 255.0;
    return float4(rgb, alpha);
}

float3 over(float3 background, float4 foreground) {
    return foreground.rgb + background * (1.0 - foreground.a);
}

float3 focus_border(float3 color, uint m, float2 point, float zoom) {
    if (scene[m + 9] == 0) return color;
    float2 origin = float2(asfloat(scene[m]), asfloat(scene[m + 1]));
    float2 size = float2(asfloat(scene[m + 2]), asfloat(scene[m + 3]));
    float2 edge = min(point - origin, origin + size - point);
    return any(edge < 2.0 / zoom) ? float3(0.35, 0.72, 1.0) : color;
}

float3 windows_color(float3 background, float2 point, float zoom) {
    for (uint i = 0; i < scene[2]; i++) {
        uint m = 17 + i * 10;
        if (!contains_window(m, point)) continue;
        background = over(background, sample_window(m, point));
        background = focus_border(background, m, point, zoom);
    }
    return background;
}

float3 cursor_color(float3 background, float2 screen) {
    int2 p = int2(floor(screen)) - int2(scene[6], scene[7]);
    bool triangle = p.y >= 0 && p.y < 16 && p.x >= 0 && p.x <= p.y / 2 + 1;
    bool stem = p.x >= 5 && p.x <= 9 && p.y >= 10 && p.y < 23;
    if (!triangle && !stem) return background;
    bool white = (p.y >= 2 && p.y < 13 && p.x >= 2 && p.x < p.y / 2 - 1)
        || (p.x >= 6 && p.x <= 8 && p.y >= 13 && p.y < 21);
    return white ? float3(1.0, 1.0, 1.0) : float3(0.0, 0.0, 0.0);
}

uint bgra(float3 color) {
    uint b = uint(saturate(color.b) * 255.0);
    uint g = uint(saturate(color.g) * 255.0);
    uint r = uint(saturate(color.r) * 255.0);
    return b | (g << 8) | (r << 16) | 0xff000000;
}

float3 debug_color(uint2 pixel, uint2 extent) {
    uint short_side = min(extent.x, extent.y);
    uint band = max(1u, short_side / 16);
    uint corner = max(band * 2, short_side / 8);
    float3 color = float3(0.08, 0.09, 0.12);

    if (pixel.y < band) color = float3(1.0, 0.0, 0.0); // top: red
    if (pixel.x >= extent.x - band) color = float3(0.0, 1.0, 0.0); // right: green
    if (pixel.y >= extent.y - band) color = float3(0.0, 0.25, 1.0); // bottom: blue
    if (pixel.x < band) color = float3(1.0, 1.0, 0.0); // left: yellow

    if (pixel.x < corner && pixel.y < corner) color = float3(1.0, 0.0, 1.0); // top-left
    else if (pixel.x >= extent.x - corner && pixel.y < corner) color = float3(0.0, 1.0, 1.0); // top-right
    else if (pixel.x >= extent.x - corner && pixel.y >= extent.y - corner) color = float3(1.0, 0.5, 0.0); // bottom-right
    else if (pixel.x < corner && pixel.y >= extent.y - corner) color = float3(1.0, 1.0, 1.0); // bottom-left

    float2 from_center = float2(pixel) + 0.5 - float2(extent) * 0.5;
    float short_side_f = float(short_side);
    float head_height = max(20.0, short_side_f * 0.09);
    float stem_height = max(24.0, short_side_f * 0.12);
    float head_half_width = max(8.0, short_side_f * 0.035);
    float stem_half_width = max(2.0, short_side_f * 0.009);
    bool arrow_head = from_center.y >= -head_height
        && from_center.y < -head_height * 0.35
        && abs(from_center.x) <= (from_center.y + head_height) / (head_height * 0.65) * head_half_width;
    bool arrow_stem = from_center.y >= -head_height * 0.35
        && from_center.y <= stem_height
        && abs(from_center.x) <= stem_half_width;
    if (arrow_head || arrow_stem) color = float3(1.0, 1.0, 1.0);

    return color;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void composite(uint3 id : SV_DispatchThreadID) {
    uint2 extent = uint2(scene[0], scene[1]);
    if (any(id.xy >= extent)) return;
    if (scene[16] != 0) {
        output[id.y * extent.x + id.x] = bgra(debug_color(id.xy, extent));
        return;
    }
    bool overview = scene[10] != 0;
    float zoom = asfloat(scene[3]);
    float2 screen = screen_position(id.xy);
    float2 point = world_position(screen, zoom);
    float3 color = background_color(point, overview, zoom);
    color = windows_color(color, point, zoom);
    color = cursor_color(color, screen);
    output[id.y * extent.x + id.x] = bgra(color);
}
