@group(0) @binding(0) var<storage,read> nv12: array<u32>;
@group(0) @binding(1) var<storage,read_write> bgra: array<u32>;
var<push_constant> size: vec4u;

@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3u){
    if id.x>=size.z || id.y>=size.w {return;}
    let p=id.xy*size.xy/size.zw;
    let stride=(size.x+3)/4;
    let raw=nv12[p.y*stride+p.x/4]>>((p.x%4)*8);
    let pair=nv12[(size.y+p.y/2)*stride+p.x/4]>>((p.x%4)/2*16);
    let y=(f32(raw&255)-16.0)/219.0;
    let u=(f32(pair&255)-128.0)/224.0;
    let v=(f32((pair>>8)&255)-128.0)/224.0;
    let bgr=y+vec3f(1.8556*u,-0.187324*u-0.468124*v,1.5748*v);
    bgra[id.y*size.z+id.x]=pack4x8unorm(vec4f(bgr,1.0));
}

// Probe only, after conversion. Reduce a 64x64 grid to four words before
// overwriting the beginning of the disposable BGRA buffer.
@compute @workgroup_size(1)
fn summarize() {
    let stride=(size.x+3)/4;
    var low=vec3u(255);
    var high=vec3u(0);
    var rgb_low=vec3u(255);
    var rgb_high=vec3u(0);
    for (var i=0u;i<4096u;i++) {
        let p=vec2u(i%64,i/64)*size.xy/64;
        let y=nv12[p.y*stride+p.x/4]>>((p.x%4)*8);
        let uv=nv12[(size.y+p.y/2)*stride+p.x/4]>>((p.x%4)/2*16);
        let yuv=vec3u(y,uv,uv>>8)&vec3u(255);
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
