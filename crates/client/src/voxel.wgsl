struct Camera {
    view_proj: mat4x4f,
    eye_time: vec4f,
    front: vec4f,
    right: vec4f,
    up: vec4f,
    selected: vec4f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var pixels: sampler;

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) tile: vec2f,
    @location(2) light: vec3f,
    @location(3) ray: vec3f,
    @location(4) edge: vec3f,
}

@vertex
fn vertex(@location(0) pos: vec3f, @location(1) material: vec4i, @location(2) light: vec4f,
          @location(3) origin: vec3f) -> VertexOut {
    let uv = vec2f(material.xy) / 12.;
    let tile = vec2f(material.zw);
    var p = pos;
    var out: VertexOut;
    out.uv = uv;
    out.tile = tile;
    out.light = light.xyz * 1.275;
    out.edge = vec3f(-1.);
    if tile.y > 0. {
        // Identify the owning cell, even where an exposed neighbor shares
        // part of its boundary. All vertices of a face agree on this ID.
        let flags = u32(round(light.w * 255.));
        let high = vec3f(vec3u(flags, flags >> 1u, flags >> 2u) & vec3u(1u));
        let center = origin + floor(pos) - high + 0.5;
        if all(center == camera.selected.xyz) {
            // A clipped side can comprise two quads. Mark only its outer
            // boundaries so the shared cut never appears in the outline.
            let edges = flags >> 4u;
            out.edge = vec3f(uv, 0.5);
            if edges != 0u {
                let horizontal = select(0.5, f32(edges >> 3u), (edges & 4u) != 0u);
                let limits = vec2u(edges, edges >> 1u) & vec2u(1u);
                out.edge = vec3f(horizontal, vec2f(limits));
            }
        }
    }
    if tile.y == -1.0 {
        out.clip = vec4f(pos, 1.);
        out.ray = camera.front.xyz + pos.x*camera.right.xyz + pos.y*camera.up.xyz;
    } else {
        if tile.y == -2.0 {
            p.x += sin(camera.eye_time.w*1.6 + pos.x + pos.z*0.4) * 0.045 * (1.-uv.y);
        }
        // The CPU subtracted the eye's integer block before conversion to f32.
        // Apply its sub-block fraction last so adjacent faces stay watertight.
        out.ray = (p + origin) - camera.eye_time.xyz;
        out.clip = camera.view_proj * vec4f(out.ray, 1.);
    }
    return out;
}

fn hash(p: vec2f) -> f32 {
    let a = fract(p * vec2f(0.1031,0.11369));
    let b = a + dot(a, a.yx+19.19);
    return fract((b.x+b.y)*b.x);
}

fn noise(p: vec2f) -> f32 {
    let g = floor(p);
    let uv = smoothstep(vec2f(0.), vec2f(1.), fract(p));
    return mix(mix(hash(g),hash(g+vec2f(1.,0.)),uv.x),
               mix(hash(g+vec2f(0.,1.)),hash(g+vec2f(1.)),uv.x),uv.y);
}

const sun = vec3f(0.085,0.16,-0.9835);
const peach = vec3f(1.,0.68,0.52);

fn sky(ray: vec3f) -> vec3f {
    let altitude = ray.y;
    let d = distance(ray, sun);
    let pink = mix(peach, vec3f(0.99,0.51,0.55), smoothstep(0.01,0.26,altitude));
    var color = mix(pink, vec3f(0.30,0.29,0.64), smoothstep(0.14,0.51,altitude));
    color = mix(color, vec3f(0.26,0.29,0.55), smoothstep(0.0,0.48,-altitude));
    color += vec3f(0.32,0.24,0.065)*exp(-d*d*5.0) + vec3f(0.62,0.42,0.22)*exp(-d*10.);
    // Quantize the disc and the cloud banks in angular space for crisp pixel edges.
    let q = floor(ray*170.0)/170.;
    if distance(q, sun) < 0.071 { color = vec3f(1.0,1.0,0.85); }
    if altitude > 0.02 {
        let p = q.xz * (1.45/(q.y+0.07)) + vec2f(camera.eye_time.w * 0.018,0.);
        let mass = noise(p)*0.63 + noise(p*2.7)*0.27 + noise(p*6.)*0.10;
        let opacity = smoothstep(0.02,0.11,altitude)*smoothstep(0.07,0.2,d);
        let edge = mix(vec3f(1.0,0.72,0.58),vec3f(1.,0.93,0.72),exp(-d*2.));
        let cloud = mix(edge,vec3f(0.68,0.38,0.61),smoothstep(0.54,0.88,mass));
        if mass > 0.56 { color = mix(color,cloud,opacity*0.87); }
    }
    return color;
}

fn plant(uv: vec2f, kind: f32) -> vec3f {
    let pixel = floor(uv * 16.);
    let height = 15.-pixel.y;
    let x = pixel.x-8.;
    let bloom = kind < 3.;
    let petals = abs(x) + abs(height-11.);
    if bloom && petals < 3.5 && abs(x) < 3. {
        if petals < 1.5 { return vec3f(1.,0.62,0.09); }
        return select(vec3f(1.,0.36,0.1),vec3f(1.,0.94,0.64),kind==0.);
    }
    let stalk = floor(x - sign(x)*height*0.33);
    let blade = hash(vec2f(stalk,kind));
    if !(bloom && x==0. && height<10.) &&
       (height > blade*12. || abs(stalk) > 5. || blade < 0.37) { discard; }
    return mix(vec3f(0.065,0.32,0.24), vec3f(0.66,0.86,0.33), blade*0.4+height*0.054);
}

@fragment
fn fragment(in: VertexOut) -> @location(0) vec4f {
    let ray = normalize(in.ray);
    let dist = length(in.ray);
    var color: vec3f;
    if in.tile.y == -1. {
        color = sky(ray);
    } else {
        if in.tile.y == -3. {
            // Use the stone grain for subtle shading on explorers' dyed fabric.
            let texel = vec2f(0.,32.) + clamp(in.uv*16.,vec2f(0.01),vec2f(15.99));
            let grain = textureSampleLevel(atlas,pixels,texel/vec2f(textureDimensions(atlas)),0.).r;
            color = in.light * (0.73 + grain*0.50);
        } else if in.tile.y == -2. {
            color = plant(in.uv,in.tile.x) * in.light;
        } else {
            let at = (in.tile + clamp(in.uv,vec2f(0.002),vec2f(0.998))) * 16.;
            let uv = at / vec2f(textureDimensions(atlas));
            color = textureSampleLevel(atlas,pixels,uv,0.).rgb * in.light;
            if in.tile.y == 5. { color *= 1.0+0.1*sin(camera.eye_time.w*2.); }
            if in.edge.x > -0.5 {
                let outline = any(abs(in.edge - 0.5) > vec3f(0.478));
                color = mix(color,vec3f(1.,0.96,0.71),select(0.08,0.87,outline));
            }
        }
        let haze = mix(vec3f(0.67,0.47,0.74), peach, clamp(dot(ray,sun),0.,1.));
        let glow = pow(max(dot(ray,sun),0.),14.);
        let fog = 1.-exp(-pow(max(dist-4.,0.)*0.022,1.45));
        color = mix(color,haze, fog*0.94) + vec3f(0.22,0.096,0.016)*glow*min(dist*0.055,1.);
        // Blend the horizon before the outermost resident columns are culled.
        let edge = smoothstep(0.70,0.98,length(in.ray.xz) / camera.selected.w);
        if edge > 0. { color = mix(color,sky(ray),edge); }
    }
    // Shading is authored in display space. Only convert on an sRGB attachment.
    if camera.front.w > 0.5 {
        color = pow(max(color,vec3f(0.)), vec3f(2.2));
    }
    return vec4f(color,1.);
}
