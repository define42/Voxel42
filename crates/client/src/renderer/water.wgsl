// Compiled alongside voxel.wgsl. The opaque frame and its distance map
// remain read-only while hardware depth selects the closest interface.
@group(1) @binding(0) var opaque: texture_2d<f32>;
@group(1) @binding(1) var bed: texture_2d<f32>;

fn read_scene(pixel: vec2i) -> vec3f {
    let c = textureLoad(opaque,pixel,0);
    return c.rgb * select(16.*c.a,1.,camera.front.w > 0.5);
}

fn scene_distance(p: vec2i) -> f32 {
    return dot(textureLoad(bed,p,0).rg,vec2f(255.,65280.)) / 128.;
}

// Check each tap before filtering. A foreground bank must never bleed through
// the water, and packed RGBM texels need decoding before interpolation.
fn water_tap(p: vec2i, pixel: vec2i, dist: f32) -> vec3f {
    return read_scene(select(pixel,p,scene_distance(p) > dist));
}

fn refract_scene(pixel: vec2i, offset: vec2f, dist: f32, size: vec2i) -> vec3f {
    if all(offset == vec2f(0.)) { return read_scene(pixel); }
    // Integer coordinates here refer to pixel centers.
    let p = clamp(vec2f(pixel) + offset, vec2f(0.), vec2f(size-1));
    let lo = vec2i(p);
    let hi = min(lo+1,size-1);
    let t = fract(p);
    let a = mix(water_tap(lo,pixel,dist),water_tap(vec2i(hi.x,lo.y),pixel,dist),t.x);
    let b = mix(water_tap(vec2i(lo.x,hi.y),pixel,dist),water_tap(hi,pixel,dist),t.x);
    return mix(a,b,t.y);
}

fn water_body(c: vec3f, distance_in_water: f32, light: vec3f) -> vec3f {
    // Red disappears first. A shallow edge lets the sand show through.
    let transmission = exp(-vec3f(0.61,0.245,0.145)*distance_in_water);
    let scatter = vec3f(0.009,0.245,0.325) * light;
    return mix(scatter,c,transmission);
}

fn water_light(visibility: f32, lamps: vec3f) -> vec3f {
    let sky_tint = mix(vec3f(0.09,0.18,0.29), vec3f(1.05,1.08,1.1), camera.cycle.w);
    return vec3f(0.015,0.025,0.06) + sky_tint * sky_filter() * visibility * visibility + lamps*lamps;
}

// Submerged rays share the same scatter at the eye, whether they end
// on a solid, a reflection or the far side of the visible water.
fn submerged_view(color: vec3f, distance: f32, uv: vec2f) -> vec3f {
    let light = water_light(camera.phase.w,vec3f(0.));
    let xy = uv * 2. - 1.;
    return water_body(color,distance,light) * (1.-0.075 * dot(xy,xy));
}

@vertex
fn background_vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i << 1u) & 2u),f32(i & 2u))*2.-1.,0.,1.);
}

@fragment
fn background_fragment(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let p = vec2i(pos.xy);
    if camera.right.w < 0.5 { return textureLoad(opaque,p,0); }
    let size = vec2f(textureDimensions(opaque));
    return encode_scene(submerged_view(read_scene(p),scene_distance(p),pos.xy / size));
}

struct WaterVertex {
    @builtin(position) clip: vec4f,
    @location(0) ray: vec3f,
    @location(1) local: vec3f,
    @location(2) @interpolate(flat) normal: vec3f,
    @location(3) @interpolate(flat) banks: vec4f,
    @location(4) @interpolate(flat) light: vec4f,
    @location(5) @interpolate(flat) state: f32,
    @location(6) @interpolate(flat) selected: f32,
}

@vertex
fn water_vertex(@location(0) pos: vec3f, @location(1) material: vec4i, @location(2) light: vec4f,
                @location(3) origin: vec3f, @location(4) grain: vec2i) -> WaterVertex {
    let axis = material.z / 2;
    var n = vec3f(0.);
    n[axis] = select(1.,-1.,(material.z & 1) != 0);
    let high = u32(round(light.w*255.));
    let corner = vec3f(vec3u(high,high >> 1u,high >> 2u) & vec3u(1u));
    let cell = floor(pos) - corner;
    let mask = u32(grain.x);
    let banks = vec4f(vec4u(mask,mask >> 1u,mask >> 2u,mask >> 3u) & vec4u(1u));
    let visibility = vec2f((material.xy >> vec2u(4u)) & vec2i(15));
    // A wet slope still belongs to the terrain selection pass.
    let selected = grain.y == 0 && all(origin + cell + 0.5 == camera.selected.xyz);
    let ray = (pos + origin) - camera.eye_time.xyz;
    return WaterVertex(camera.view_proj * vec4f(ray,1.), ray, pos-cell, n, banks,
                       vec4f(light.xyz * 1.275,visibility.x/15.), visibility.y, f32(selected));
}

// Integer harmonics over 256 cells match the camera's wrapped low bits.
// Coherent ripples stay anchored through rebasing and across chunk seams.
fn ripples(p: vec2f, time: f32) -> vec2f {
    let phase = p * (6.2831853/256.);
    let swell = sin(dot(phase,vec2f(37.,79.)) - time*1.54);
    let wave = cos(dot(phase,vec2f(133.,-51.)) + time*2.15 + swell*0.68);
    let ripple = sin(dot(phase,vec2f(-182.,270.)) + time*3.1 + wave);
    return vec2f(0.017,0.041)*swell + vec2f(0.027,-0.013)*wave + vec2f(-0.013,0.021)*ripple;
}

@fragment
fn water_fragment(in: WaterVertex) -> @location(0) vec4f {
    let pixel = vec2i(in.clip.xy);
    let air = camera.right.w < 0.5;
    var far = 0.;
    if air && camera.show_fog > 0.5 && camera.horizon == 0. {
        far = smoothstep(0.69,0.97,length(in.ray.xz)/camera.selected.w);
        if far >= 1. { return textureLoad(opaque,pixel,0); }
    }
    let size = vec2i(textureDimensions(opaque));
    let pos = in.ray + camera.eye_time.xyz + camera.phase.xyz;
    let ray = normalize(in.ray);
    let dist = length(in.ray);
    let top = abs(in.normal.y) > 0.5;
    let time = camera.eye_time.w;
    let surface = select(vec2f(pos.x+pos.z,pos.y),pos.xz,top);
    let flow = select(1.,1.45,in.state >= 2.);
    let uv = select(surface + vec2f(0.,time*1.4),surface,top);
    var ripple = vec2f(0.);
    if dist < 56. {
        ripple = ripples(uv,time*flow) * (1.-smoothstep(12.,56.,dist));
    }
    let face = select(in.normal,-in.normal,dot(ray,in.normal) > 0.);
    let sideways = vec3f(face.z,0.,-face.x);
    let slope = select(sideways*ripple.x + vec3f(0.,ripple.y,0.),vec3f(ripple.x,0.,ripple.y),top);
    let n = normalize(face + slope);
    let facing = clamp(dot(-ray,n),0.,1.);
    let visibility = in.light.w;
    let key = sunlight(in.ray,face,vec2f(visibility,step(0.99,visibility))) * direct_power();
    let light = water_light(visibility,in.light.xyz);
    let water = light * (0.56 + key * 0.46);
    let reflected = reflect(ray,n);
    var hit = vec4f(0.);
    if camera.volume.w > 0.5 && dist < 12. && dot(reflected,face) > 0. {
        let start = camera.volume.xyz + camera.eye_time.xyz + in.ray + face * 0.008;
        hit = trace_blocks(start,reflected,visibility);
        hit.a *= 1.-smoothstep(9.,12.,dist);
    }
    // Only shade the sky where the reflected ray can actually see it.
    var environment = vec3f(0.);
    if !air {
        environment = water * vec3f(0.012,0.19,0.27);
    } else if visibility > 0. && hit.a < 1. {
        environment = sky(reflected) * visibility * visibility;
    }
    environment = mix(environment,hit.rgb,hit.a);
    let f0 = materials[material_rows - 1].surface.z;
    var fresnel = f0 + (1.-f0)*fifth(1.-facing);
    if !air {
        // Looking up from below, rays past the critical angle stay in water.
        fresnel = mix(1.,fresnel,smoothstep(0.62,0.69,facing));
    }
    var thick = dist;
    if air { thick = max(0.,scene_distance(pixel) - dist); }
    var color = environment;
    if fresnel < 1. {
        let offset = ripple * (0.25*f32(size.y)) * min(1.,thick*0.7);
        var transmitted = refract_scene(pixel,offset,dist,size);
        if air { transmitted = water_body(transmitted,thick,water); }
        color = mix(transmitted,environment,fresnel);
    }
    let sparkle = pow(max(0.,dot(reflected,camera.sun.xyz)),540.);
    color += mix(vec3f(0.46,0.67,1.),vec3f(1.,0.87,0.6),camera.cycle.w) * (key*3.8*sparkle);
    let edge = vec4f(in.local.x,1.-in.local.x,in.local.z,1.-in.local.z);
    if top && air && dist < 28. {
        let shore = edge + (1.-in.banks);
        let width = min(min(shore.x,shore.y),min(shore.z,shore.w));
        let froth = smoothstep(0.04,0.12,0.135-width+ripple.x*0.9+ripple.y*0.35);
        let flecks = noise(floor((uv + ripple)*32.)/6.);
        let foam = max(froth,1.-smoothstep(0.,0.16,thick));
        color = mix(color,light*vec3f(0.66,0.94,1.),foam*(0.2+0.67*flecks));
    }
    if in.selected > 0.5 {
        let border = select(min(in.local.y,abs(in.local.y-0.875)),min(edge.x,edge.y),top);
        let side = select(min(edge.x,edge.y),min(edge.z,edge.w),top || abs(face.x)>0.);
        let outline = min(border,side)<0.02;
        color = mix(color,vec3f(0.96,0.94,0.54),select(0.05,0.92,outline));
    }
    if !air { return encode_scene(submerged_view(color,dist,in.clip.xy / vec2f(size))); }
    // The transmitted background already includes its own air path.
    // Apply surface haze to reflected and scattered light only.
    let coverage = 1. - (1.-fresnel)*exp(-0.245*thick);
    color = mix(color,aerial(color,ray,dist),coverage);
    if far > 0. { color = mix(color,read_scene(pixel),far); }
    return encode_scene(color);
}
