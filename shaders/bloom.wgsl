// All samples are from post-occlusion surfaces. No threshold on the albedo:
// a white moon without an emissive cut stays dark in the bloom chain.
struct Screen {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn fullscreen(@builtin(vertex_index) index: u32) -> Screen {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Screen(vec4f(uv*vec2f(2.,-2.)+vec2f(-1.,1.),0.,1.),uv);
}

@group(0) @binding(0) var linear_sampler: sampler;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var near: texture_2d<f32>;
@group(0) @binding(3) var middle: texture_2d<f32>;
@group(0) @binding(4) var far: texture_2d<f32>;
@group(0) @binding(5) var wide: texture_2d<f32>;
@group(0) @binding(6) var haze: texture_2d<f32>;

fn blur(tex: texture_2d<f32>, p: vec2f, radius: f32) -> vec3f {
    let d = vec2f(radius)/vec2f(textureDimensions(tex));
    let e = vec2f(d.x,-d.y);
    return 0.25*(textureSampleLevel(tex,linear_sampler,p+d,0.).rgb
                +textureSampleLevel(tex,linear_sampler,p-d,0.).rgb
                +textureSampleLevel(tex,linear_sampler,p+e,0.).rgb
                +textureSampleLevel(tex,linear_sampler,p-e,0.).rgb);
}

@fragment
fn down(in: Screen) -> @location(0) vec4f {
    return vec4f(blur(source,in.uv,0.85),1.);
}

@fragment
fn composite(in: Screen) -> @location(0) vec4f {
    let p = in.uv;
    let ink = textureSampleLevel(source,linear_sampler,p,0.).rgb;
    let glow = 0.59*blur(near,p,0.65) + 1.05*blur(middle,p,0.70)
             + 1.54*blur(far,p,0.72) + 1.85*blur(wide,p,0.75) + 2.1*blur(haze,p,0.78);
    return vec4f(1.-(1.-ink)*exp(-glow),1.);
}
