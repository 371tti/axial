[[vk::binding(0, 0)]] StructuredBuffer<uint> scene;
[[vk::binding(1, 0)]] RWStructuredBuffer<uint> output;

uint2 logical_pixel(uint2 pixel) {
    uint width = scene[0];
    uint height = scene[1];
    switch (scene[13]) {
        case 1: return uint2(pixel.y, width - 1 - pixel.x);
        case 2: return uint2(width - 1 - pixel.x, height - 1 - pixel.y);
        case 3: return uint2(height - 1 - pixel.y, pixel.x);
        case 4: return uint2(width - 1 - pixel.x, pixel.y);
        case 5: return uint2(height - 1 - pixel.y, width - 1 - pixel.x);
        case 6: return uint2(pixel.x, height - 1 - pixel.y);
        case 7: return uint2(pixel.y, pixel.x);
        default: return pixel;
    }
}

float2 screen_position(uint2 pixel) {
    return float2(asint(scene[11]), asint(scene[12])) + float2(logical_pixel(pixel)) + 0.5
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
        uint m = 18 + i * 10;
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

uint bgra8(uint3 color) {
    return color.b | (color.g << 8) | (color.r << 16) | 0xff000000;
}

uint3 debug_color(uint2 pixel, uint2 extent, uint frame_id) {
    uint short_side = min(extent.x, extent.y);
    uint band = max(1u, short_side / 16);
    uint corner = max(band * 2, short_side / 8);
    uint3 color = uint3(20, 22, 30);

    if (((pixel.x / 16 + pixel.y / 16) & 1) != 0) color = uint3(32, 34, 42);

    uint bars_y = corner + band;
    uint bars_height = max(1u, band);
    if (pixel.y >= bars_y && pixel.y < bars_y + bars_height) {
        uint bar = min(pixel.x * 6 / extent.x, 5u);
        switch (bar) {
            case 0: color = uint3(255, 0, 0); break;
            case 1: color = uint3(0, 255, 0); break;
            case 2: color = uint3(0, 0, 255); break;
            case 3: color = uint3(255, 255, 255); break;
            case 4: color = uint3(128, 128, 128); break;
            default: color = uint3(0, 0, 0); break;
        }
    }

    uint grayscale_y = bars_y + bars_height + max(1u, band / 4);
    uint grayscale_height = max(1u, band / 2);
    if (pixel.y >= grayscale_y && pixel.y < grayscale_y + grayscale_height) {
        uint gray = pixel.x * 255 / max(1u, extent.x - 1);
        color = uint3(gray, gray, gray);
    }

    if (pixel.x % 128 == 0) color = uint3(64, 192, 255);
    if (pixel.y % 128 == 0) color = uint3(255, 160, 64);
    if (pixel.x % 128 == 0 && pixel.y % 128 == 0) color = uint3(255, 255, 255);

    if (pixel.y < band) color = uint3(255, 0, 0); // top: red
    if (pixel.x >= extent.x - band) color = uint3(0, 255, 0); // right: green
    if (pixel.y >= extent.y - band) color = uint3(0, 64, 255); // bottom: blue
    if (pixel.x < band) color = uint3(255, 255, 0); // left: yellow

    if (pixel.x == band || pixel.y == band
        || pixel.x == extent.x - band - 1
        || pixel.y == extent.y - band - 1) color = uint3(255, 255, 255);

    if (pixel.x < corner && pixel.y < corner) color = uint3(255, 0, 255); // top-left
    else if (pixel.x >= extent.x - corner && pixel.y < corner) color = uint3(0, 255, 255); // top-right
    else if (pixel.x >= extent.x - corner && pixel.y >= extent.y - corner) color = uint3(255, 128, 0); // bottom-right
    else if (pixel.x < corner && pixel.y >= extent.y - corner) color = uint3(255, 255, 255); // bottom-left

    uint center_x = extent.x / 2;
    uint center_y = extent.y / 2;
    uint head_height = max(20u, short_side * 9 / 100);
    uint stem_height = max(24u, short_side * 12 / 100);
    uint head_half_width = max(8u, short_side * 35 / 1000);
    uint stem_half_width = max(2u, short_side * 9 / 1000);
    uint head_end = head_height * 65 / 100;
    uint dx = pixel.x > center_x ? pixel.x - center_x : center_x - pixel.x;
    int dy = int(pixel.y) - int(center_y) + int(head_height);
    bool arrow_head = dy >= 0
        && uint(dy) < head_end
        && dx * head_end <= uint(dy) * head_half_width;
    bool arrow_stem = dy >= int(head_end)
        && dy <= int(head_end + stem_height)
        && dx <= stem_half_width;
    if (arrow_head || arrow_stem) color = uint3(255, 255, 255);

    uint marker_x = center_x > 16 ? center_x - 16 : 0;
    uint marker_y = center_y + short_side / 4;
    if (pixel.y >= marker_y && pixel.y < marker_y + 8 && pixel.x >= marker_x) {
        uint bit = pixel.x - marker_x;
        if (bit < 32) color = (frame_id & (1u << bit)) == 0
            ? uint3(0, 0, 0)
            : uint3(255, 255, 255);
    }

    return color;
}

[shader("compute")]
[numthreads(8, 8, 1)]
void composite(uint3 id : SV_DispatchThreadID) {
    uint2 extent = uint2(scene[0], scene[1]);
    if (any(id.xy >= extent)) return;
    if (scene[16] != 0) {
        uint2 logical_extent = extent;
        if (scene[13] == 1 || scene[13] == 3 || scene[13] == 5 || scene[13] == 7)
            logical_extent = extent.yx;
        output[id.y * extent.x + id.x] = bgra8(debug_color(
            logical_pixel(id.xy), logical_extent, scene[17]));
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
