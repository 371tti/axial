// Each invocation owns four adjacent pixels on two rows and two UV pairs.
@group(0) @binding(0) var<storage,read_write> nv12: array<u32>;
@group(0) @binding(1) var source: texture_2d<f32>;
var<push_constant> size: vec4u;

fn rgb(x:u32,y:u32) -> vec3f {
    return textureLoad(source, vec2i(i32(min(x,size.x-1)),i32(y)),0).rgb;
}
fn luma(c:vec3f) -> f32 {
    return dot(c,vec3f(0.2126,0.7152,0.0722));
}
fn chroma(c:vec3f) -> vec2f {
    return (128.0 + 112.0*(c.br-luma(c))/vec2f(0.9278,0.7874))/255.0;
}
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) id:vec3u){
    let x=id.x*4;
    let y=id.y*2;
    if x>=size.x || y>=size.y { return; }
    let stride=(size.x+3)/4;
    var a=vec3f(0.);
    var b=vec3f(0.);
    for (var row=0u;row<2;row++){
        let c0=rgb(x,y+row);
        let c1=rgb(x+1,y+row);
        let c2=rgb(x+2,y+row);
        let c3=rgb(x+3,y+row);
        a+=c0+c1;
        b+=c2+c3;
        let yy=vec4f(luma(c0),luma(c1),luma(c2),luma(c3));
        nv12[(y+row)*stride+id.x]=pack4x8unorm((16.0+219.0*yy)/255.0);
    }
    nv12[(size.y+id.y)*stride+id.x]=pack4x8unorm(vec4f(chroma(a*0.25),chroma(b*0.25)));
}
