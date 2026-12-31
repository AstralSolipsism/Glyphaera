struct Fragment {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) ink: vec4f,
    @location(2) @interpolate(flat) params: vec4f,
    @location(3) depth: f32,
    @location(4) local: vec2f,
    @location(5) @interpolate(flat) visibility: f32,
}

@group(0) @binding(0) var page: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;

@vertex
fn vertex(@location(0) clip: vec4f, @location(1) uv: vec2f,
          @location(2) ink: vec4f, @location(3) params: vec4f, @location(4) local: vec2f,
          @location(5) visibility: f32) -> Fragment {
    return Fragment(clip,uv,ink,params,(1.-clip.w)*5.,local,visibility);
}

const DARK = vec3f(4.,6.,11.) / 255.;
const TAU = 6.283185307;
const WATCH = 9.;
const LUNATION = 10.;
const INTAGLIO = 11.;
const CORONA = 12.;
const CREST = 13.;
const FEATHER = 17.;
const SWIFT = 18.;
const REGION = 19.;
const PLATE = 20.;
const BEAM = 21.;
const REVERSE = 22.;
const CARVED = 23.;
const TRACK = 24.;
const ROUND = 25.;
const ICE = vec3f(0.17,0.56,1.);
const GOLD = vec3f(1.,0.54,0.13);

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

// Signed distance to the union of a circular rim and its rectangular teeth.
// Express tangential distances in the same units as radial distances.
fn gear(a: f32, r: f32, count: f32, height: f32, unit: f32, tangent: f32) -> f32 {
    let tooth = (abs(fract(a*count)-0.5)-0.23)*TAU*r/count;
    let edge = min((r-1.)/unit, max(tooth/tangent,(r-1.-height)/unit));
    return stroke(edge,1.1,1.);
}

fn weave(a: f32, r: f32, unit: f32) -> f32 {
    let phase = a * 12. * TAU;
    let delta = 0.042 * sin(phase);
    let over = select(-delta,delta,cos(phase)>0.);
    let top = abs(r-0.804-over);
    let under = abs(r-0.804+over);
    // Only the underpass loses coverage. No dark matte at intersections.
    let gap = smoothstep(0.012+unit,0.012+3.*unit,top);
    return max(stroke(top-0.009,1.25,unit),gap*stroke(under-0.009,0.8,unit));
}

// Silver strokes over smoked glass. Only the engraving loses brightness
// at the rear; the glass attenuates fragments already behind it.
fn engraved(silver: vec3f, line: f32, backing: f32, opacity: f32) -> vec4f {
    let alpha = mix(backing,1.,line);
    return vec4f(mix(DARK,silver,line/max(alpha,0.001)),opacity*alpha);
}

// Local coordinates stay attached to the authored SVG, even as the
// moon tilts. The alpha distance field restricts light to its selected cuts.
fn engraving_light(kind: f32, xy: vec2f, seconds: f32) -> f32 {
    if kind == CREST {
        return 0.5 + 0.5*cos(seconds*1.55);
    }
    if kind == CREST+1. {
        // Both banks of primaries catch light from the shoulder to the tip.
        let feather = (abs(xy.x)-0.35)*2.8 - xy.y*1.55;
        let gleam = 0.5 + 0.5*cos(seconds*1.76-feather);
        return gleam*gleam*gleam;
    }
    if kind == CREST+2. {
        // The five swifts form an arc across the upper half of the nest.
        let bearing = atan2(xy.x,xy.y+0.1);
        let gleam = 0.5 + 0.5*cos(seconds*1.48-1.52*bearing);
        return gleam*gleam*gleam;
    }
    return 0.5 + 0.5*cos(seconds*1.22);
}

// Both targets use identical source alpha, so a foreground seal masks
// radiance from the rear rings exactly as it masks their visible strokes.
var<private> emission: vec3f;
struct Paint {
    @location(0) ink: vec4f,
    @location(1) light: vec4f,
}

@fragment
fn fragment(in:Fragment) -> Paint {
    // Material alpha can encode wash or lunar phase. Fade only the final
    // coverage, shared by both source-alpha blends.
    var ink = shade(in);
    ink.a *= in.visibility;
    return Paint(ink,vec4f(emission,ink.a));
}

fn shade(in:Fragment) -> vec4f {
    let p = in.uv;
    let r = length(p);
    let unit = max(length(vec2f(dpdx(r),dpdy(r))),0.00001);
    let tangent_dir = vec2f(-p.y,p.x)/max(r,0.0001);
    let tangent = max(length(vec2f(dot(dpdx(p),tangent_dir),dot(dpdy(p),tangent_dir))),0.00001);
    let local_pixel = max(fwidth(in.local.y),0.001);
    let uv_size = max(fwidth(p),vec2f(0.000001));
    let silver = in.ink.rgb;
    let q = in.params;
    // All fragments must reach the derivatives before any material returns.
    var region_edge = r-1.;
    let region = q.x == REGION || q.x == REVERSE || q.x == CARVED;
    if region && q.w > 0. {
        region_edge = max(region_edge,q.w-length(p-q.yz));
    }
    let region_pixel = max(length(vec2f(dpdx(region_edge),dpdy(region_edge))),0.00001);
    let fade = 0.35 + 0.65*smoothstep(-0.21,0.035,in.depth);
    let weight = in.ink.a*fade;

    if q.x < 0.5 {
        emission = mix(ICE,GOLD,q.w)*q.z;
        return vec4f(silver,weight*stroke(p.y,q.y,1.));
    }
    if q.x == ROUND {
        let d = length(vec2f(max(abs(p.x)-q.z,0.),p.y));
        return vec4f(silver,weight*stroke(d,q.y,1.));
    }
    if q.x == BEAM {
        return vec4f(DARK,in.ink.a);
    }
    if q.x == PLATE {
        if q.w > 0. {
            let rim = stroke(r-1.,1.8,unit);
            let axis = vec2f(-sin(q.y),cos(q.y));
            let gap = dot(p,axis)-r*cos(q.w);
            return vec4f(silver,weight*rim*(1.-smoothstep(-tangent,tangent,gap)));
        }
        // Closed faces use q.y for the bore. Ink and emission share this mask.
        let edge = select(r-1.,max(r-1.,q.y-r),q.y>0.);
        let inside = 1.-smoothstep(-unit,0.,edge);
        let rim = stroke(edge,1.8,unit);
        return engraved(silver*fade,max(rim,q.z*inside),inside,in.ink.a);
    }
    if q.x == TRACK {
        // q.y is the depth of the graduated rim, q.z the script channel.
        let depth = 1.-r;
        let a = atan2(p.y,p.x)/TAU;
        let wall = max(stroke(depth,3.6,unit),stroke(depth-q.y,1.25,unit));
        let guard = stroke(depth-q.y-q.z,1.,unit);
        let major = ticks(a,r,q.w,1.65,tangent);
        let minor = ticks(a,r,5.*q.w,0.9,tangent);
        let bars = max(major,minor*0.75*step(depth,q.y*0.5));
        let scale = smoothstep(2.,7.,q.y/unit);
        let bead = vec2f((fract(a*q.w+0.5)-0.5)*TAU*r/q.w,depth-q.y*0.78);
        let pearl = 1.-smoothstep(0.11*q.y,0.11*q.y+unit,length(bead));
        let marks = max(pearl,bars*step(0.,depth)*step(depth,q.y*0.78));
        return vec4f(silver,weight*max(wall,max(guard*0.75,marks*scale)));
    }
    if region {
        // Difference of two discs in outer-radius units. The missing area
        // contributes neither pigment nor an opaque background.
        let rim = stroke(region_edge,1.85,region_pixel);
        let inside = 1.-smoothstep(-region_pixel,0.,region_edge);
        if q.x == CARVED {
            // Both contours stay inside the difference. Keep the tips solid.
            let depth = -region_edge;
            let bevel = stroke(depth-0.047,1.6,region_pixel);
            let field = smoothstep(0.073,0.073+region_pixel,depth);
            let rail = stroke(depth-0.102,1.2,region_pixel);
            let rays = ticks(atan2(p.y,p.x)/TAU,r,96.,1.,tangent);
            let hatch = rays*smoothstep(0.3,0.7,r)*(1.-smoothstep(0.14,0.21,depth));
            let cut = field*(0.90-0.65*max(rail,hatch));
            return vec4f(mix(silver*fade,DARK,max(rim,max(bevel,cut))),inside);
        }
        if q.x == REVERSE {
            return vec4f(mix(silver*fade,DARK,rim),inside);
        }
        let wash = inside*in.ink.a;
        return vec4f(silver,fade*max(rim,wash));
    }
    if q.x == CORONA {
        // A narrow leading edge and a fading arc in the disc's own plane.
        // The original arc already includes its own soft skirt. Only its
        // leading stroke and the moving point feed the wider bloom.
        let head = q.yz;
        let ahead = dot(p,vec2f(-head.y,head.x));
        let tail = smoothstep(-0.65,0.98,dot(p,head))*(1.-smoothstep(0.,0.18,ahead));
        let offset = (r-1.)/q.w;
        let halo = exp2(-2.5*offset*offset);
        let glint = exp2(-8.*dot(p-head,p-head));
        let line = stroke(r-1.,3.,unit);
        let glow = (0.48*halo+line)*tail+0.69*glint*halo;
        emission = ICE*(0.16+0.28*line+0.11*glint);
        let tint = mix(silver*silver,vec3f(1.),max(line,glint));
        return vec4f(tint,weight*min(glow,1.));
    }
    if q.x == LUNATION {
        // Complete eight-phase cycles meet across the atan2 seam.
        let turns = (atan2(p.y,p.x)-q.y)/TAU;
        let cell = turns*q.z;
        let size = 1./q.z;
        let offset = r-0.945;
        let pos = vec2f((fract(cell+0.5)-0.5)*TAU*r*size,offset);
        let edge = max(unit,tangent);
        let phase = round(cell)*TAU/8.;
        let radius = min(0.037,size*0.78);
        let coin = length(pos)-radius;
        let limb = cos(phase)*sqrt(max(0.,radius*radius-pos.y*pos.y));
        let cut = limb-select(-pos.x,pos.x,sin(phase)>0.);
        let moon = max(stroke(coin,0.8,edge),1.-smoothstep(-0.5*edge,0.5*edge,max(coin,cut)));
        let gap = length(vec2f(abs(pos.x)-TAU*0.5*r*size,offset));
        let bead = 1.-smoothstep(0.,edge,gap-size*0.13);
        let rim = max(stroke(r-1.,3.8,unit),stroke(r-0.89,1.7,unit));
        let backing = 1.-smoothstep(0.06,0.06+unit,abs(r-0.95));
        // Two swifts bracketing slot 5, three centred opposite at 21.
        let slot = abs(fract((round(cell)-5.)/32.+0.5)-0.5)*32.;
        let span = select(16.-slot,slot,slot<8.);
        let occupied = span==3. || slot==16.;
        let open = select(0.,q.w,occupied);
        let line = max(rim,max(moon*(1.-open),bead));
        let trail = q.w*(1.-smoothstep(1.,5.,span))*rim;
        emission = ICE*trail*0.62;
        return engraved(mix(silver,ICE,0.62*trail)*fade,line,backing,in.ink.a);
    }
    if q.x < 2.5 || q.x == WATCH {
        let a = (atan2(p.y,p.x)-q.y)/TAU;
        let rim = max(stroke(r-1.,1.7,unit),stroke(r-0.985,0.6,unit));
        if q.x < 1.5 {
            let count = select(144.,72.,q.w>3.);
            let notch = ticks(a,r,count,0.8,tangent)*step(0.949,r)*step(r,0.985);
            let division = ticks(a,r,24.,1.3,tangent)*step(0.939,r)*step(r,1.015);
            var detail = notch+division+0.6*stroke(r-0.947,0.65,unit);
            if q.w==1. {
                detail += stroke(r-0.89,1.,unit);
                let line = clamp(rim+detail,0.,1.);
                let backing = q.z*(1.-smoothstep(0.055,0.055+unit,abs(r-0.945)));
                return engraved(silver*fade,line,backing,in.ink.a);
            }
            let opening = smoothstep(0.,unit, q.z/TAU-fract(a*3.));
            detail += opening*(stroke(r-0.908,1.2,unit)+stroke(r-0.895,0.7,unit));
            detail += 0.28*step(abs(r-0.967),0.016)*step(fract(a*12.),0.19);
            if q.w==0. {
                detail += gear(a,r,96.,0.024,unit,tangent);
                let band = 1.-smoothstep(0.025,0.025+unit,abs(r-0.968));
                let cell = max(ticks(a,r,72.,1.,tangent),stroke(r-0.962,0.7,unit));
                let inverse = step(fract(a*9.),0.25);
                let grid = mix(cell,1.-cell,inverse);
                detail = mix(detail,grid,band);
            } else if q.w==3. {
                detail += weave(a,r,unit);
            } else if q.w==4. {
                let axis = vec2f(cos(q.y),sin(q.y))*0.244;
                detail += stroke(length(p-axis)-0.53,0.85,unit)
                        + stroke(length(p+axis)-0.53,0.85,unit);
            }
            return vec4f(silver,weight*clamp(rim+detail,0.,1.));
        }
        if q.w==0. {
            let rim_only = stroke(r-0.96,1.,unit);
            let backing = q.z*(1.-smoothstep(0.85,0.96,r));
            return engraved(silver*fade,rim_only,backing,in.ink.a);
        }
        let seats = stroke(abs(r-1.)-q.w,0.8,unit);
        var detail = stroke(r-0.86,0.9,unit);
        if q.x == WATCH {
            let marks = ticks(a,r,48.,0.9,tangent)*step(0.77,r)*step(r,0.92);
            detail = gear(a,r,32.,0.052,unit,tangent)+marks+stroke(r-0.92,0.8,unit)+stroke(r-0.74,1.,unit);
        }
        let line = clamp(seats+rim+detail,0.,1.);
        let mask = q.z*(1.-smoothstep(0.98,1.,r));
        return engraved(silver*fade,line,mask,in.ink.a);
    }
    if q.x < 3.5 {
        // Orthographic projection of the terminator, independent of the crest.
        let edge = sqrt(max(0.,1.-p.y*p.y))*(1.-2.*q.y);
        let lit = smoothstep(-unit,unit,p.x-edge);
        let grain = noise(vec3f(p*7.,0.5))*0.09 + noise(vec3f(p*26.,0.))*0.045;
        let moon = mix(DARK+vec3f(0.016,0.021,0.035)*(1.-r),
                       silver*(0.64+0.23*r+grain),lit);
        let rim = stroke(r-1.,1.65-0.55*q.z,unit);
        let frost = q.z*exp2(-56.*abs(r-1.))*(0.16+0.09*cos(q.w*1.9));
        emission = ICE * (0.19+q.z*(0.48+0.29*cos(q.w*1.55)))*rim;
        return vec4f(mix(moon,silver,rim)+frost*vec3f(0.55,0.8,1.),1.-smoothstep(1.,1.+unit,r));
    }
    if q.x == 7. {
        let local = in.local;
        let angle = (atan2(local.y,local.x)-q.z)/TAU;
        let annulus = smoothstep(0.39,0.45,length(local))*(1.-smoothstep(0.72,0.76,length(local)));
        let sector = smoothstep(0.,0.025,0.32-abs(fract(angle*3.)-0.5));
        let center = p-local*vec2f(0.5,-0.5)*q.w;
        let texel = center + (fract(local*q.y)-0.5)*q.w;
        let alpha = textureSampleLevel(page,linear_sampler,texel,0.).a;
        return vec4f(silver,weight*alpha*annulus*sector);
    }
    if q.x != 6. {
        let sample = textureSampleLevel(page,linear_sampler,p,0.);
        let rgb = sample.rgb;
        let median = max(min(rgb.r,rgb.g), min(max(rgb.r,rgb.g),rgb.b));
        let pixel_range = vec2f(abs(q.y))/vec2f(textureDimensions(page));
        let screen_range = max(1.,dot(pixel_range/uv_size,vec2f(0.5)));
        let dist = (select(median,rgb.r,q.x==8. || q.y<0.)-0.5)*screen_range;
        let coverage = clamp(dist+0.5,0.,1.);
        if q.x == FEATHER {
            let cross = abs(in.local.y);
            let pixel = local_pixel;
            let vane = stroke(cross-0.88,1.2,pixel);
            let spine = stroke(cross,1.1,pixel);
            let pulse = 0.5+0.5*cos(q.z-0.0375*in.local.x);
            let glint = pulse*pulse*pulse;
            let filigree = max(vane,max(0.76*coverage,spine));
            let alpha = mix(coverage,0.17+0.83*filigree,q.w);
            emission = ICE*q.w*(0.12+0.52*glint)*filigree;
            let ice = mix(vec3f(0.24,0.40,0.60),vec3f(0.72,0.95,1.),glint);
            return vec4f(mix(silver,ice*(0.42+0.58*filigree),q.w),weight*alpha);
        }
        if q.x == SWIFT {
            let body = (sample.a-0.5)*screen_range;
            // The adjacent two birds share this atlas cell. Keep only the
            // central swift's tapered silhouette, down to its forked tail.
            let taper = 0.5+0.5*in.local.x;
            let wing = 1.-smoothstep(max(0.30,0.61+0.54*in.local.y),max(0.31,0.62+0.54*in.local.y),taper);
            let fill = clamp(body+0.5,0.,1.)*wing;
            let edge = 1.-smoothstep(0.,1.2,abs(body));
            emission = ICE*(0.28+0.70*q.z+0.14*edge);
            return vec4f(mix(vec3f(0.36,0.67,0.97),vec3f(0.98,1.,1.),max(q.z,edge)),weight*fill);
        }
        if q.x == INTAGLIO {
            let disk = 1.-smoothstep(0.95,1.,length(in.local));
            emission = mix(ICE,GOLD,q.w)*q.z*(1.-coverage);
            return vec4f(mix(silver*max(fade,1.65*q.z),DARK,coverage),disk*in.ink.a);
        }
        if q.x < CREST {
            let hue = mix(ICE,GOLD,q.w);
            emission = hue*q.z;
            return vec4f(mix(silver,hue,q.z),weight*coverage);
        }
        let field = noise(vec3f(p*37.,q.w))*0.7+noise(vec3f(p*97.,q.w))*0.3;
        let d = q.z*1.22-field-0.11;
        let shine = 1.-smoothstep(0.,0.10,abs(d));
        let lunar = in.local*(0.246/0.285);
        let edge = sqrt(max(0.,1.-lunar.y*lunar.y))*(1.-2.*in.ink.a);
        let on_light = smoothstep(-0.01,0.01,lunar.x-edge);
        let mask = smoothstep(-0.5,0.5,(sample.a-0.5)*screen_range);
        let glow = engraving_light(q.x,in.local,q.w*4.)*mask;
        let hue = select(ICE,GOLD,q.x==CREST+3.);
        emission = hue*(0.09*mask+0.82*glow+0.36*shine);
        if q.x == CREST { emission += ICE*(0.15*mask+0.32*glow); }
        let cut = mix(silver*(1.-0.24*mask),DARK,on_light);
        let enamel = select(vec3f(0.12,0.43,0.68),vec3f(0.70,0.48,0.18),q.x==CREST+3.);
        let lit = mix(vec3f(0.91,0.98,1.),enamel,on_light);
        let intensity = mix(mix(cut,lit,glow),vec3f(1.),shine);
        return vec4f(intensity,coverage*smoothstep(-0.06,0.04,d));
    }
    let diamond = max(abs(p.x),abs(p.y)) + 8.*min(abs(p.x),abs(p.y));
    let ray = 1.-smoothstep(0.8,1.+unit,diamond);
    let halo = 0.6*max(0.,1.-abs(p.x*p.y)*26.)*(1.-smoothstep(0.02,1.,r));
    let peak = 0.5*(q.y+q.z);
    emission = mix(ICE,GOLD,q.y)*(0.51+0.48*peak);
    let warmth = mix(silver,vec3f(1.,0.92,0.71),peak*ray);
    return vec4f(warmth,weight*max(ray,halo));
}
