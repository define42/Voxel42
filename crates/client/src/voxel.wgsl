struct Camera {
    view_proj: mat4x4f,
    eye_time: vec4f,
    front: vec4f,
    right: vec4f,
    up: vec4f,
    selected: vec4f,
    phase: vec4f,
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var pixels: sampler;

// Plant templates follow the 24 cedar orientations.
const cutout = 26;
const model = 27;

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) tile: vec3f,
    @location(2) light: vec3f,
    @location(3) ray: vec3f,
    @location(4) edge: vec3f,
    @location(5) pattern: vec3f,
    @location(6) @interpolate(flat) contact: f32,
}

// Inverse of Block::rotate. Each of the 24 poses has its own local Y axis
// and orientation of the cross-section, including faces clipped by slopes.
fn to_wood(d: vec3f, orientation: i32) -> vec3f {
    var p = d;
    switch orientation / 4 {
        case 1: { p = vec3f(d.z, d.y, -d.x); }
        case 2: { p = vec3f(-d.x, d.y, -d.z); }
        case 3: { p = vec3f(-d.z, d.y, d.x); }
        case 4: { p = vec3f(d.x, d.z, -d.y); }
        case 5: { p = vec3f(d.x, -d.z, d.y); }
        default: {}
    }
    switch orientation % 4 {
        case 1: { return vec3f(p.y, -p.x, p.z); }
        case 2: { return vec3f(-p.x, -p.y, p.z); }
        case 3: { return vec3f(-p.y, p.x, p.z); }
        default: { return p; }
    }
}

@vertex
fn vertex(@location(0) pos: vec3f, @location(1) material: vec4i, @location(2) light: vec4f,
          @location(3) origin: vec3f, @location(4) grain: vec2i, @location(5) instance_light: vec4f) -> VertexOut {
    let uv = vec2f(material.xy) / 12.;
    // Only editable cells encode their mapping in the high bits of the face.
    let mapping = select(0, material.z / 4, material.w > 0);
    let tile = vec2f(f32(material.z - mapping * 4), f32(material.w));
    var p = pos;
    var out: VertexOut;
    out.uv = uv;
    out.tile = vec3f(tile, f32(mapping));
    out.light = light.xyz * 1.275;
    if mapping >= cutout || tile.y == -3. {
        out.light *= instance_light.xyz * 1.275;
    }
    out.edge = vec3f(-1.);
    out.pattern = vec3f(0.);
    out.contact = select(0., f32(grain.x) * 0.001, mapping == 1);
    if tile.y > 0. {
        // Identify the owning cell, even where an exposed neighbor shares
        // part of its boundary. All vertices of a face agree on this ID.
        let flags = u32(round(light.w * 255.));
        let high = vec3f(vec3u(flags, flags >> 1u, flags >> 2u) & vec3u(1u));
        let cell = floor(pos) - high;
        let center = origin + cell + 0.5;
        let delta = pos - cell;
        if mapping >= cutout {
            // Each origin is one plant's cell. The phase stays fixed when
            // the integer eye origin changes, even at very large addresses.
            let phase = fract((origin + camera.phase.xyz) / 256.) * 256.;
            let seed = fract(dot(phase, vec3f(0.173, 0.431, 0.729)));
            let angle = (seed * 2. - 1.) * (f32(grain.y) * 0.001);
            let d = pos.xz - 0.5;
            let turn = vec2f(cos(angle), sin(angle));
            let xz = vec2f(dot(d, vec2f(turn.x,-turn.y)),dot(d,turn.yx)) + 0.5;
            // Keep roots fixed. All faces of a blade bend in unison.
            let breeze = sin(camera.eye_time.w*1.65 + dot(phase.xz, vec2f(0.54,0.28)));
            let sway = breeze * pos.y * pos.y * (f32(grain.x)*0.001);
            p = vec3f(xz.x + sway, pos.y, xz.y + sway * 0.36);
            out.light *= 0.953 + seed * 0.094;
        } else if mapping > 0 {
            // Wrap the owning cell before adding the fractional corner. This
            // keeps interpolation local even at a 255 -> 0 world seam.
            let phase = fract((origin + cell + camera.phase.xyz) / 256.) * 256.;
            out.pattern = phase + delta;
            if mapping >= 2 {
                let d = to_wood(delta - 0.5, mapping - 2);
                let local = to_wood(phase + 0.5, mapping - 2);
                // Vary grain between trees, using their shared axis as the seed.
                let axis = floor(local.xz) - vec2f(grain);
                let offset = fract(dot(axis, vec2f(23., 67.)) / 256.) * 256.;
                out.pattern = d + vec3f(f32(grain.x), local.y + offset, f32(grain.y));
            }
        }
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

// Wrap the four lattice corners before hashing so the noise interpolates
// across the same 256-block boundary as the position supplied by the mesh.
fn ground_noise(p: vec2f, period: f32) -> f32 {
    let f = smoothstep(vec2f(0.), vec2f(1.), fract(p));
    let cell = floor(p);
    let k = fract(vec4f(cell, cell + 1.) / period) * period;
    return mix(mix(hash(k.xy), hash(k.zy), f.x),
               mix(hash(k.xw), hash(k.zw), f.x), f.y);
}

fn ground(p: vec3f, tile: vec2f, uv: vec2f) -> vec3f {
    // Sample one 3D field on a 1/16-block grid, including sloping cuts.
    // Two oblique projections keep vertical faces from stretching into stripes.
    let q = fract(floor(p * 16. + 0.004) / 4096.) * 256.;
    let broad = ground_noise((2. * q.xz + vec2f(-q.z, q.x) + q.y * vec2f(1., -1.)) / 8. + 7., 32.);
    let fine = ground_noise(3. * q.zx + vec2f(-q.x, q.z) + q.y * vec2f(-2., -3.) + 31., 256.);
    let grit = hash(q.xz * 16. + q.y * vec2f(11., 23.));
    let shade = floor(8. * (0.44 * broad + 0.34 * fine + 0.22 * grit) + 0.5) / 8.;

    if tile.y == 2. {
        // Inclined strata and thin mineral veins continue through exposed rock.
        let layer = dot(q, vec3f(0.1875, 0.8125, -0.125)) + 0.66 * broad + 0.125 * fine;
        let vein = abs(fract(layer) - 0.46);
        let rock = mix(vec3f(0.30, 0.34, 0.45), vec3f(0.74, 0.76, 0.83), shade);
        if vein < 0.025 {
            return mix(vec3f(0.27, 0.57, 0.61), vec3f(0.72, 0.91, 0.88), shade);
        }
        return rock * select(1., 0.77, vein < 0.069);
    }
    if tile.y == 10. {
        return mix(vec3f(0.76, 0.45, 0.28), vec3f(1., 0.89, 0.59), shade);
    }
    if tile.y == 1. && tile.x < 2. {
        // Side UVs measure the distance below the actual sloping turf edge.
        let depth = select(floor(16. * uv.y), 0., tile.x == 0.);
        let fringe = floor(2. + 3. * broad + 2. * fine + grit);
        if depth < fringe {
            var grass = mix(vec3f(0.12, 0.53, 0.41), vec3f(0.53, 0.90, 0.62), shade);
            grass += vec3f(0.23, 0.04, -0.12) * smoothstep(0.57, 0.9, shade);
            if grit > 0.993 && broad > 0.55 { grass = vec3f(1., 0.87, 0.52); }
            return grass * (1. - 0.052 * depth);
        }
        if depth == fringe { return vec3f(0.20, 0.46, 0.38); }
        if depth == fringe + 1. { return vec3f(0.44, 0.24, 0.25); }
    }
    // Exposed soil and the earth beneath grass use the very same field.
    return mix(vec3f(0.39, 0.21, 0.27), vec3f(0.88, 0.55, 0.31), shade);
}

// Slice a single irregular cylinder through the entire connected structure.
// The two radial coordinates are signed distances from the original axis.
// Only the longitudinal variation repeats, every 256 blocks.
fn cedar(p: vec3f, side: bool) -> vec3f {
    let v = floor(p * 48. + 0.004) / 48.;
    let angle = v.y * (6.2831853 / 256.);
    let drift = vec2f(sin(angle * 17.), cos(angle * 11.));
    let d = v.xz + drift * 0.042;
    let warp = noise(d * 2.4 + 0.31 * drift) - 0.5;
    let fibre = noise(d * 18. + drift) - 0.5;
    let radius = length(d * vec2f(0.985, 1.034));
    let growth = 6.5 * (radius + 0.133 * warp + 0.018 * fibre);
    let age = fract(growth + 0.12 * sin(growth * 0.83));
    let band = smoothstep(0.04, 0.26, age) * (1. - smoothstep(0.80, 0.99, age));
    let groove = 1. - smoothstep(0.03, 0.16, min(age, 1. - age));
    let speck = hash(v.xz * 48. + floor(fract(v.y / 256.) * 1024.)) - 0.5;
    var c = mix(vec3f(0.53, 0.21, 0.085), vec3f(0.965, 0.62, 0.31),
                0.32 + 0.52 * band + 0.18 * warp + 0.10 * sin(growth * 1.37));
    c -= groove * vec3f(0.10, 0.075, 0.043);
    c += vec3f(0.17, 0.12, 0.085) * (fibre + 0.52 * speck);
    c = mix(vec3f(0.49, 0.19, 0.075), c, smoothstep(0.02, 0.08, radius));
    if side {
        c = c * (0.87 + 0.43 * fibre) - vec3f(0.035, 0.054, 0.035);
    }
    return c;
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
        } else {
            let plant = in.tile.z >= f32(cutout);
            if in.tile.z == f32(model) {
                color = in.light;
            } else if in.tile.z >= 2. && !plant {
                color = cedar(in.pattern, in.tile.x == 1.) * in.light;
            } else if in.tile.z == 1. {
                color = ground(in.pattern, in.tile.xy, in.uv) * in.light;
                if in.contact > 0. {
                    let d = in.uv - 0.5;
                    let shade = 1. - smoothstep(0.06, min(0.5, in.contact + 0.10), length(d));
                    let root = 1. - smoothstep(0.01, 0.17, length(d));
                    color *= vec3f(1.) - shade*vec3f(0.44,0.32,0.18) - root*vec3f(0.23,0.24,0.19);
                }
            } else {
                let at = (in.tile.xy + clamp(in.uv, vec2f(0.002), vec2f(0.998))) * 16.;
                let texel = textureSampleLevel(atlas, pixels, at / vec2f(textureDimensions(atlas)), 0.);
                if texel.a < 0.5 { discard; }
                color = texel.rgb * in.light;
            }
            if in.tile.y == 5. { color *= 1.0+0.1*sin(camera.eye_time.w*2.); }
            if in.edge.x > -0.5 {
                // A selected plant glows only on the visible silhouette.
                let outline = any(abs(in.edge - 0.5) > vec3f(0.478));
                let glow = select(select(0.08, 0.87, outline), 0.145, plant);
                color = mix(color, vec3f(1.,0.96,0.71), glow);
            }
        }
        // Avoid sun glare and pink horizon fog on the walls of a sealed
        // cavern. The fourth phase component carries skylight at the eye.
        let daylight = smoothstep(0.,0.9,camera.phase.w);
        let sky_haze = mix(vec3f(0.67,0.47,0.74), peach, clamp(dot(ray,sun),0.,1.));
        let haze = mix(vec3f(0.026,0.033,0.065), sky_haze, daylight);
        let glow = pow(max(dot(ray,sun),0.),14.);
        let fog = 1.-exp(-pow(max(dist-4.,0.)*0.022,1.45));
        color = mix(color,haze, fog*0.94) + vec3f(0.22,0.096,0.016)*glow*min(dist*0.055,1.)*daylight;
        // Blend the horizon before the outermost resident columns are culled.
        let edge = smoothstep(0.70,0.98,length(in.ray.xz) / camera.selected.w);
        if edge > 0. { color = mix(color,mix(haze,sky(ray),daylight),edge); }
    }
    // Shading is authored in display space. Only convert on an sRGB attachment.
    if camera.front.w > 0.5 {
        color = pow(max(color,vec3f(0.)), vec3f(2.2));
    }
    return vec4f(color,1.);
}
