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
