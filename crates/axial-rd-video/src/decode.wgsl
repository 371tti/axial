@group(0) @binding(0) var<storage,read_write> bgra: array<u32>;
@group(0) @binding(1) var luma: texture_2d<f32>;
@group(0) @binding(2) var chroma: texture_2d<f32>;
var<push_constant> size: vec4u;

fn nv12(p: vec2u) -> vec3f {
    let y = textureLoad(luma, vec2i(p), 0).r;
    let uv = textureLoad(chroma, vec2i(p / 2), 0).rg;
    return round(vec3f(y, uv) * 255.0);
}

@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3u){
    if id.x>=size.z || id.y>=size.w {return;}
    let raw=nv12(id.xy);
    let y=(raw.x-16.0)/219.0;
    let u=(raw.y-128.0)/224.0;
    let v=(raw.z-128.0)/224.0;
    let bgr=y+vec3f(1.8556*u,-0.187324*u-0.468124*v,1.5748*v);
    bgra[id.y*size.z+id.x]=pack4x8unorm(vec4f(bgr,1.0));
}

// Probe only, after conversion. Reduce a 64x64 grid to four words before
// overwriting the beginning of the disposable BGRA buffer.
@compute @workgroup_size(1)
fn summarize() {
    var low=vec3u(255);
    var high=vec3u(0);
    var rgb_low=vec3u(255);
    var rgb_high=vec3u(0);
    for (var i=0u;i<4096u;i++) {
        let p=vec2u(i%64,i/64)*size.xy/64;
        let yuv=vec3u(nv12(p));
        let pixel=bgra[p.y*size.x+p.x];
        let rgb=vec3u(pixel>>16,pixel>>8,pixel)&vec3u(255);
        low=min(low,yuv);
        high=max(high,yuv);
        rgb_low=min(rgb_low,rgb);
        rgb_high=max(rgb_high,rgb);
    }
    bgra[0]=low.x | (low.y<<8) | (low.z<<16);
    bgra[1]=high.x | (high.y<<8) | (high.z<<16);
    bgra[2]=rgb_low.x | (rgb_low.y<<8) | (rgb_low.z<<16);
    bgra[3]=rgb_high.x | (rgb_high.y<<8) | (rgb_high.z<<16);
}
