struct Params { width: u32, height: u32, pitch: u32, _pad: u32 };
@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var<storage, read_write> y_plane: array<u32>;
@group(0) @binding(2) var<storage, read_write> uv_plane: array<u32>;
@group(0) @binding(3) var<uniform> p: Params;

fn channel(px: u32, shift: u32) -> f32 { return f32((px >> shift) & 255u); }
fn yval(px: u32) -> u32 {
    let b = channel(px, 0u); let g = channel(px, 8u); let r = channel(px, 16u);
    return u32(clamp(round(16.0 + (0.182586 * r + 0.614231 * g + 0.062007 * b)), 16.0, 235.0));
}
fn uval(px: u32) -> f32 {
    return 128.0 - 0.100644 * channel(px,16u) - 0.338572 * channel(px,8u) + 0.439216 * channel(px,0u);
}
fn vval(px: u32) -> f32 {
    return 128.0 + 0.439216 * channel(px,16u) - 0.398942 * channel(px,8u) - 0.040274 * channel(px,0u);
}
@compute @workgroup_size(8, 4, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let gx = id.x; let gy = id.y;
    let x = gx * 4u; let y = gy * 2u;
    if (x >= p.width || y >= p.height) { return; }
    let a = src[y * p.width + x];
    let b = src[y * p.width + min(x + 1u, p.width - 1u)];
    let c = src[y * p.width + min(x + 2u, p.width - 1u)];
    let d = src[y * p.width + min(x + 3u, p.width - 1u)];
    let ya = yval(a); let yb = yval(b); let yc = yval(c); let yd = yval(d);
    y_plane[y * p.pitch + gx] = ya | (yb << 8u) | (yc << 16u) | (yd << 24u);
    if (y + 1u < p.height) {
        let e = src[(y+1u)*p.width+x]; let f = src[(y+1u)*p.width+min(x+1u,p.width-1u)];
        let g = src[(y+1u)*p.width+min(x+2u,p.width-1u)]; let h = src[(y+1u)*p.width+min(x+3u,p.width-1u)];
        let packed = yval(e) | (yval(f)<<8u) | (yval(g)<<16u) | (yval(h)<<24u);
        y_plane[(y+1u)*p.pitch+gx] = packed;
        let u0 = round((uval(a)+uval(b)+uval(e)+uval(f))*0.25);
        let v0 = round((vval(a)+vval(b)+vval(e)+vval(f))*0.25);
        let u1 = round((uval(c)+uval(d)+uval(g)+uval(h))*0.25);
        let v1 = round((vval(c)+vval(d)+vval(g)+vval(h))*0.25);
        uv_plane[(y/2u)*p.pitch+gx] = u32(clamp(u0,16.0,240.0)) | (u32(clamp(v0,16.0,240.0))<<8u) | (u32(clamp(u1,16.0,240.0))<<16u) | (u32(clamp(v1,16.0,240.0))<<24u);
    }
}
