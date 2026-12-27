struct Fragment {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) ink: vec4f,
    @location(2) @interpolate(flat) params: vec4f,
    @location(3) depth: f32,
    @location(4) local: vec2f,
}

@group(0) @binding(0) var page: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

@vertex
fn vertex(@builtin(vertex_index) index:u32, @location(0) clip: vec4f, @location(1) uv: vec2f,
          @location(2) ink: vec4f, @location(3) params: vec4f) -> Fragment {
    let corner = index % 6u;
    let local = vec2f(select(-1.,1.,corner==1u || corner==2u || corner==4u),
                      select(1.,-1.,corner==2u || corner>=4u));
    return Fragment(clip,uv,ink,params,(1.-clip.w)*5.,local);
}

const DARK = vec3f(4.,6.,11.) / 255.;
const TAU = 6.283185307;

fn hash(p: vec3f) -> f32 {
    var h = fract(p*vec3f(0.1031,0.1030,0.0973));
    h += dot(h,h.yzx+33.33);
    return fract((h.x+h.y)*h.z);
}

fn noise(p: vec3f) -> f32 {
    let a = floor(p);
    let f = smoothstep(vec3f(0.),vec3f(1.),fract(p));
    return mix(
        mix(mix(hash(a),hash(a+vec3f(1,0,0)),f.x),
            mix(hash(a+vec3f(0,1,0)),hash(a+vec3f(1,1,0)),f.x),f.y),
        mix(mix(hash(a+vec3f(0,0,1)),hash(a+vec3f(1,0,1)),f.x),
            mix(hash(a+vec3f(0,1,1)),hash(a+vec3f(1,1,1)),f.x),f.y),f.z);
}

fn stroke(d: f32, pixels: f32, unit: f32) -> f32 {
    return clamp(0.5+0.5*pixels-abs(d)/unit,0.,min(pixels,1.));
}

fn ticks(angle: f32,r: f32,n: f32,pixels: f32,unit: f32) -> f32 {
    let d = (fract(angle*n+0.5)-0.5)*TAU*r/n;
    return stroke(d,pixels,unit);
}

@fragment
fn fragment(in:Fragment) -> @location(0) vec4f {
    let p = in.uv;
    let r = length(p);
    let unit = max(length(vec2f(dpdx(r),dpdy(r))),0.00001);
    let uv_size = max(fwidth(p),vec2f(0.000001));
    let silver = in.ink.rgb;
    let q = in.params;
    let fade = 0.35 + 0.65*smoothstep(-0.21,0.035,in.depth);
    let weight = in.ink.a*fade;

    if q.x < 0.5 {
        return vec4f(silver,weight*stroke(p.y,q.y,1.));
    }
    if q.x < 2.5 {
        let a = (atan2(p.y,p.x)-q.y)/TAU;
        let rim = stroke(r-1.,1.6,unit)+stroke(r-0.985,0.6,unit);
        if q.x < 1.5 {
            let count = select(144.,72.,q.w>3.);
            let opening = smoothstep(0.,unit, q.z/TAU-fract(a*3.));
            let notch = ticks(a,r,count,0.8,unit)*step(0.949,r)*step(r,0.985);
            let division = ticks(a,r,24.,1.3,unit)*step(0.939,r)*step(r,1.015);
            var detail = notch+division+0.6*stroke(r-0.947,0.65,unit);
            if q.w==1. {
                detail += stroke(r-0.89,1.,unit);
            } else {
                detail += opening*(stroke(r-0.908,1.2,unit)+stroke(r-0.895,0.7,unit));
                detail += 0.28*step(abs(r-0.967),0.016)*step(fract(a*12.),0.19);
            }
            return vec4f(silver,weight*clamp(rim+detail,0.,1.));
        }
        let marks = ticks(a,r,48.,0.9,unit)*step(0.77,r)*step(r,0.92);
        let seats = stroke(abs(r-1.)-q.w,0.8,unit);
        let line = clamp(seats+rim+marks+stroke(r-0.92,0.8,unit)+stroke(r-0.74,1.,unit)+stroke(r-0.45,0.7,unit),0.,1.);
        let mask = q.z*fade*(1.-smoothstep(0.98,1.,r));
        let alpha = mix(mask,1.,line);
        return vec4f(mix(DARK,silver*fade,line/max(alpha,0.001)),in.ink.a*alpha);
    }
    if q.x < 3.5 {
        // Orthographic projection of the terminator, independent of the crest.
        let edge = sqrt(max(0.,1.-p.y*p.y))*(1.-2.*q.y);
        let lit = smoothstep(-unit,unit,p.x-edge);
        let grain = noise(vec3f(p*7.,0.5))*0.09 + noise(vec3f(p*26.,0.))*0.045;
        let moon = mix(DARK+vec3f(0.016,0.021,0.035)*(1.-r),
                       silver*(0.64+0.23*r+grain),lit);
        let rim = stroke(r-1.,1.65,unit);
        return vec4f(mix(moon,silver,rim),1.-smoothstep(1.,1.+unit,r));
    }
    if q.x < 5.5 {
        let rgb = textureSampleLevel(page,linear_sampler,p,0.).rgb;
        let median = max(min(rgb.r,rgb.g), min(max(rgb.r,rgb.g),rgb.b));
        let pixel_range = vec2f(q.y)/vec2f(textureDimensions(page));
        let screen_range = max(1.,dot(pixel_range/uv_size,vec2f(0.5)));
        let dist = (median-0.5)*screen_range;
        let coverage = clamp(dist+0.5,0.,1.);
        if q.x > 4.5 {
            return vec4f(silver,weight*coverage);
        }
        let field = noise(vec3f(p*37.,q.w))*0.7+noise(vec3f(p*97.,q.w))*0.3;
        let d = q.z*1.22-field-0.11;
        let shine = 1.-smoothstep(0.,0.10,abs(d));
        let lunar = in.local*(0.246/0.285);
        let edge = sqrt(max(0.,1.-lunar.y*lunar.y))*(1.-2.*in.ink.a);
        let on_light = smoothstep(-0.01,0.01,lunar.x-edge);
        let intensity = mix(mix(silver,DARK,on_light),vec3f(1.),shine);
        return vec4f(intensity,coverage*smoothstep(-0.06,0.04,d));
    }
    let flare = max(0.,1.-abs(p.x*p.y)*26.)*(1.-smoothstep(0.02,1.,r));
    return vec4f(silver,weight*flare);
}
