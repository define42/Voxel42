struct Camera {
    view_proj: mat4x4f,
    eye_time: vec4f,
    front: vec4f,
    right: vec4f,
    up: vec4f, // camera vertical and continuous cloud phase
    selected: vec4f,
    phase: vec4f,
    sun: vec4f, // direction toward the active light and shadow enable flag
    cycle: vec4f, // solar direction, day fraction
    volume: vec4f, // integer eye offset inside reflection field and enable flag
    air: vec4f, // wind-relative wrapped XZ, eye height, volumetric light enabled
    weather: vec4f, // cloud cover, rain, snow, fog
    shadow_vp: array<mat4x4f, 3>,
    shadow_ranges: vec4f, // three radial splits, inverse tile size
}

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var pixels: sampler;

// Indexed by atlas row, shared with pbr::table.
struct Material {
    surface: vec4f,  // perceptual roughness, metallic, dielectric F0, relief
    emission: vec4f, // RGB emission and roughness variation
}
const material_rows = 40;
@group(0) @binding(3) var<uniform> materials: array<Material, material_rows>;
@group(0) @binding(4) var surface_atlas: texture_2d<f32>;
@group(0) @binding(5) var shadow_map: texture_depth_2d;
@group(0) @binding(6) var shadow_filter: sampler_comparison;
@group(0) @binding(7) var field: texture_2d<f32>;

// Plant templates follow the 24 cedar orientations.
const cutout = 26;
const model = 27;
const dry_cutout = 28;

struct VertexOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) tile: vec3f,
    @location(2) light: vec3f,
    @location(3) ray: vec3f,
    @location(4) edge: vec3f,
    @location(5) pattern: vec3f,
    @location(6) @interpolate(flat) contact: f32,
    @location(7) exposure: vec2f, // sky, unoccluded sun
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
          @location(3) origin: vec3f, @location(4) grain: vec2i, @location(5) instance_light: vec4f,
          @location(6) night: vec4f) -> VertexOut {
    let uv = vec2f(material.xy & vec2i(15)) / 12.;
    // Only editable cells encode their mapping in the high bits of the face.
    let mapping = select(0, material.z / 4, material.w > 0);
    let tile = vec2f(f32(material.z - mapping * 4), f32(material.w));
    var p = pos;
    var out: VertexOut;
    out.uv = uv;
    out.exposure = vec2f((material.xy >> vec2u(4u)) & vec2i(15)) / 15.;
    if mapping >= cutout || tile.y == -3. || tile.y == -5. {
        out.exposure = vec2f(instance_light.w, step(0.99, instance_light.w));
    }
    out.tile = vec3f(tile, f32(mapping));
    out.light = light.xyz * 1.275;
    if mapping >= cutout || tile.y == -3. || tile.y == -5. {
        out.light *= instance_light.xyz * 1.275;
    } else {
        out.light = mix(night.xyz * 1.275, out.light, camera.cycle.w);
    }
    out.edge = vec3f(-1.);
    out.pattern = vec3f(uv, 0.);
    out.contact = select(0., f32(grain.x) * 0.001, mapping == 1);
    if tile.y == -5. {
        // Emissive markings keep their hue after dusk. Damage supplies
        // a separate pulse, independent of the ambient light.
        if tile.x == 0. {
            out.pattern = light.xyz * light.xyz * (2.65 * f32(grain.x));
        } else {
            out.edge = night.xyz; // coat color instead of a selection outline
            out.pattern.z = night.w;
        }
        out.contact = f32(grain.y) * 0.001;
    }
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

const peach = vec3f(1.,0.68,0.52);

// The shadow maps track whichever light is above the horizon. Both the sun
// and moon fade out before the maps switch direction at dawn and dusk.
fn direct_power() -> f32 {
    let h = camera.cycle.y;
    let power = smoothstep(0., 0.145, h) + 0.115 * smoothstep(0., 0.27, -h);
    // Apply the same transmission to shadows, specular glints and shafts.
    let w = camera.weather;
    return power * (1.-0.86*w.x) * (1.-0.86*max(w.y,w.z)) * (1.-0.82*w.w);
}

// Scattered skylight is blue-grey under rain and brighter under snow.
// Keep local emitters and the light inside sealed rooms independent.
fn sky_filter() -> vec3f {
    let w = camera.weather;
    let overcast = vec3f(1.) - vec3f(0.13,0.07,0.04) * w.x;
    return overcast - vec3f(0.24,0.19,0.12) * w.y + vec3f(0.22,0.18,0.16) * w.z;
}

fn night_sky(ray: vec3f, q: vec3f) -> vec3f {
    let moon = -camera.cycle.xyz;
    let d = distance(ray, moon);
    let horizon = vec3f(0.085,0.065,0.19);
    let zenith = vec3f(0.004,0.008,0.041);
    var c = mix(horizon, zenith, smoothstep(-0.2,0.48,ray.y));
    let up = smoothstep(-0.04,0.12,moon.y);
    c += up * vec3f(0.11,0.21,0.42) * (exp(-d*d*15.) + 2.0*exp(-d*19.));
    // Angular cells keep the constellations still as the eye moves.
    let star_cell = floor(ray * 320.);
    let key = star_cell.xz + star_cell.y * vec2f(17.,31.);
    let star = smoothstep(0.997,1.,hash(key));
    let tint = mix(vec3f(0.6,0.76,1.),vec3f(1.,0.83,0.58),hash(key.yx));
    c += tint * star * (0.25 + 1.65*star) * smoothstep(0.015,0.32,ray.y);
    if distance(q,moon) < 0.065 && up > 0. {
        let local = (q - moon) * 70.;
        let rock = noise(local.xy + local.z * vec2f(0.65,0.4));
        let maria = select(1.,0.65,rock > 0.63);
        c = mix(c,vec3f(1.32,1.9,2.55) * maria,up);
    }
    return c;
}

struct Surface {
    albedo: vec3f,
    gradient: vec3f, // height derivatives in the same coordinates as the pigment
    variation: f32,
}

// Wrap the four lattice corners before hashing so the noise interpolates
// across the same 256-block boundary as the position supplied by the mesh.
// Compute the value and both partial derivatives with the same four hashes.
fn ground_noise(p: vec2f, period: f32) -> vec3f {
    let t = fract(p);
    let f = t*t*(3. - 2.*t);
    let df = 6.*t*(1. - t);
    let cell = floor(p);
    let k = fract(vec4f(cell, cell + 1.) / period) * period;
    let a = vec2f(hash(k.xy), hash(k.xw));
    let b = vec2f(hash(k.zy), hash(k.zw));
    let h = mix(a, b, f.x);
    return vec3f(mix(h.x, h.y, f.y), df.x * mix(b.x-a.x, b.y-a.y, f.y), df.y * (h.y-h.x));
}

fn ground(p: vec3f, tile: vec2f, uv: vec2f) -> Surface {
    // Sample one 3D field on a 1/16-block grid, including sloping cuts.
    // Two oblique projections keep vertical faces from stretching into stripes.
    let q = fract(floor(p * 16. + 0.004) / 4096.) * 256.;
    let b = ground_noise((2. * q.xz + vec2f(-q.z, q.x) + q.y * vec2f(1., -1.)) / 8. + 7., 32.);
    let f = ground_noise(3. * q.zx + vec2f(-q.x, q.z) + q.y * vec2f(-2., -3.) + 31., 256.);
    let broad = b.x;
    let fine = f.x;
    let db = (b.y * vec3f(2.,1.,-1.) + b.z * vec3f(1.,-1.,2.)) / 8.;
    let df = f.y * vec3f(-1.,-2.,3.) + f.z * vec3f(3.,-3.,1.);
    let relief = db + 0.26 * df;
    let grit = hash(q.xz * 16. + q.y * vec2f(11., 23.));
    let shade = floor(8. * (0.44 * broad + 0.34 * fine + 0.22 * grit) + 0.5) / 8.;

    let finish = clamp(1. - 2. * shade + 0.4 * (grit - 0.5), -1., 1.);
    if tile.y == 2. {
        // Inclined strata and thin mineral veins continue through exposed rock.
        let strata = vec3f(0.1875, 0.8125, -0.125);
        let layer = dot(q, strata) + 0.66 * broad + 0.125 * fine;
        let offset = fract(layer) - 0.46;
        let vein = abs(offset);
        let bevel = sign(offset) * (strata + 0.66 * db + 0.125 * df);
        let rock = mix(vec3f(0.30, 0.34, 0.45), vec3f(0.74, 0.76, 0.83), shade);
        if vein < 0.025 {
            let mineral = mix(vec3f(0.27, 0.57, 0.61), vec3f(0.72, 0.91, 0.88), shade);
            return Surface(mineral, 0.4 * relief, -1.);
        }
        if vein < 0.069 { return Surface(rock * 0.77, relief + bevel, 0.75); }
        return Surface(rock, relief, finish);
    }
    if tile.y == 10. {
        return Surface(mix(vec3f(0.76, 0.45, 0.28), vec3f(1., 0.89, 0.59), shade), relief, finish);
    }
    if tile.y == 11. {
        // Wind-packed snow has a soft blue cast and sparse glossy crystals.
        let drift = mix(vec3f(0.67, 0.79, 0.92), vec3f(0.99, 1., 1.), shade);
        if grit > 0.984 { return Surface(vec3f(1.), relief, -1.); }
        return Surface(drift, db + 0.09 * df, 0.24 * finish);
    }
    if tile.y == 13. {
        // Smooth, dark puddles collect in the low points of the mud.
        let wet = 1. - smoothstep(0.32, 0.48, broad + 0.13 * (fine - 0.5));
        let clay = mix(vec3f(0.24, 0.16, 0.20), vec3f(0.58, 0.41, 0.32), shade);
        return Surface(clay * (1. - 0.22 * wet), relief * (1. - 0.92 * wet),
                       mix(0.65 + 0.3 * finish, -1., wet));
    }
    if tile.y == 18. {
        // The beds of sandstone ripple through the cliff. The 256-block
        // coordinate wrap spans a whole number of layers in every axis.
        let strata = vec3f(0.0625, 1.5, 0.03125);
        let layer = fract(dot(q, strata) + 0.52 * broad + 0.04 * fine);
        let seam = abs(layer - 0.5);
        let tint = 0.66 * shade + 0.34 * floor(4. * layer) / 3.;
        let rock = mix(vec3f(0.59, 0.26, 0.20), vec3f(1., 0.76, 0.53), tint);
        let bevel = sign(layer - 0.5) * (strata + 0.52 * db + 0.04 * df);
        if seam < 0.065 { return Surface(rock * 0.81, relief + 0.6 * bevel, 0.86); }
        return Surface(rock, relief, finish);
    }
    if (tile.y == 1. || tile.y == 12.) && tile.x < 2. {
        // Side UVs measure the distance below the actual sloping turf edge.
        let depth = select(floor(16. * uv.y), 0., tile.x == 0.);
        let fringe = floor(2. + 3. * broad + 2. * fine + grit);
        if tile.y == 12. && depth <= fringe {
            let straw = mix(vec3f(0.52, 0.40, 0.15), vec3f(1., 0.90, 0.52), shade);
            let edge = select(straw * (1. - 0.052 * depth), vec3f(0.53, 0.38, 0.18), depth == fringe);
            return Surface(edge, relief, finish);
        }
        if depth < fringe {
            var grass = mix(vec3f(0.12, 0.53, 0.41), vec3f(0.53, 0.90, 0.62), shade);
            grass += vec3f(0.23, 0.04, -0.12) * smoothstep(0.57, 0.9, shade);
            if grit > 0.993 && broad > 0.55 { grass = vec3f(1., 0.87, 0.52); }
            return Surface(grass * (1. - 0.052 * depth), relief, finish);
        }
        if depth == fringe { return Surface(vec3f(0.20, 0.46, 0.38), relief, finish); }
        if depth == fringe + 1. { return Surface(vec3f(0.44, 0.24, 0.25), relief, finish); }
    }
    // Exposed soil and the earth beneath grass use the very same field.
    return Surface(mix(vec3f(0.39, 0.21, 0.27), vec3f(0.88, 0.55, 0.31), shade), relief, finish);
}

// Slice a single irregular cylinder through the entire connected structure.
// The two radial coordinates are signed distances from the original axis.
// Only the longitudinal variation repeats, every 256 blocks.
fn cedar(p: vec3f, side: bool) -> Surface {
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
    let radial = d / max(length(d), 0.001);
    let ridges = radial * (0.78 * sin(age * 6.2831853) + fibre);
    return Surface(c, vec3f(ridges.x, 0.12 * speck, ridges.y), groove - 0.6 * band);
}

fn fifth(x: f32) -> f32 {
    let square = x*x;
    return square*square*x;
}

// The three orthographic shadow maps share one depth texture. A linear
// comparison sampler filters four depths per tap, even on WebGL 2.
fn cascade_visibility(index: u32, p: vec3f, face: vec3f) -> f32 {
    let texel = camera.shadow_ranges.w;
    let world_texel = 2. * (camera.shadow_ranges[index] + 2.) * texel;
    // Bias along the geometric normal only. The microscopic grain cannot
    // change the silhouette or displace a shadow when the camera turns.
    let point = p + face * (world_texel * 0.32);
    let clip = camera.shadow_vp[index] * vec4f(point, 1.);
    let uv = clip.xy * vec2f(0.5,-0.5) + 0.5;
    let tile = vec2f(f32(index), 0.);
    let pad = vec2f(0.5 * texel);
    var lit = 0.;
    for (var i = 0u; i < 4u; i++) {
        let offset = (vec2f(f32(i & 1u),f32(i >> 1u)) - 0.5) * texel;
        let tap = clamp(uv + offset, pad, 1. - pad);
        lit += textureSampleCompareLevel(shadow_map, shadow_filter,
            (tile + tap) / vec2f(3.,1.), clip.z - 0.00001);
    }
    return lit * 0.25;
}

fn sunlight(ray: vec3f, face: vec3f, exposure: vec2f) -> f32 {
    if exposure.x <= 0. || dot(face, camera.sun.xyz) <= 0. { return 0.; }
    let distance_to_eye = length(ray);
    let ranges = camera.shadow_ranges;
    if camera.sun.w < 0.5 || distance_to_eye >= ranges.z { return exposure.y; }
    let i = select(select(0u, 1u, distance_to_eye >= ranges.x), 2u, distance_to_eye >= ranges.y);
    let p = ray + camera.eye_time.xyz;
    var lit = cascade_visibility(i, p, face);
    // Allow oblique sunlight to reach under an overhang. Reduce it with
    // depth in a cave and fall back to vertical sky outside the last map.
    let open = max(exposure.y, exposure.x * smoothstep(0.38, 0.92, exposure.x));
    let blend = smoothstep(0.86 * ranges[i], ranges[i], distance_to_eye);
    if i == 2u { return mix(open * lit, exposure.y, blend); }
    if blend > 0. { lit = mix(lit, cascade_visibility(i + 1u, p, face), blend); }
    return open * lit;
}

// The cached light includes colored emitters and diffuse sky. Only direct
// sunlight follows the moving sun and the shadow depth comparisons.
fn irradiance(face: vec3f, n: vec3f, sky: f32, direct: f32) -> vec3f {
    let high = smoothstep(0.12,0.83,camera.sun.y);
    let ambient = mix(vec3f(0.20,0.21,0.30), vec3f(0.50,0.62,0.78), face.y * 0.5 + 0.5);
    let sunlight_tint = mix(vec3f(1.40,0.95,0.48), vec3f(1.06,1.02,0.90), high);
    let sun_color = mix(vec3f(0.40,0.65,1.),sunlight_tint,camera.cycle.w);
    let incidence = max(0., dot(n,camera.sun.xyz));
    let diffuse = incidence + 0.28 * max(face.y,0.) * (1.-high);
    return mix(vec3f(1.), ambient * sky_filter(), smoothstep(0.,0.74,sky)*camera.cycle.w)
           + direct * diffuse * sun_color;
}

// Along a ray the slope height is piecewise linear. Split the interval at
// the same diagonal used by mesh/slope.rs so even thin tips can occlude it.
fn clearance(p: vec3f, h: vec4f, nw_se: bool, side: f32) -> f32 {
    let fold = select(max(p.x + p.z - 1., 0.),min(p.x,p.z),nw_se);
    let surface = h.x + (h.y-h.x)*p.x + (h.w-h.x)*p.z + (h.x-h.y+h.z-h.w)*fold;
    return (p.y - surface) * side;
}

fn slope_hit(code: u32, inverted: bool, start: vec3f, dir: vec3f, span: f32) -> f32 {
    let h = vec4f(vec4u(code,code >> 2u,code >> 4u,code >> 6u) & vec4u(3u)) * 0.5;
    let nw_se = h.x != h.z;
    let side = select(1.,-1.,inverted);
    let a = clearance(start,h,nw_se,side);
    if a <= 0. { return 0.; }
    let along = select(dir.x+dir.z,dir.x-dir.z,nw_se);
    let gap = select(1.-start.x-start.z,start.z-start.x,nw_se);
    var split = 0.;
    if abs(along) > 0.000001 { split = clamp(gap / along,0.,span); }
    let b = clearance(start + dir*split,h,nw_se,side);
    if b <= 0. { return split * a / (a-b); }
    let c = clearance(start + dir*span,h,nw_se,side);
    if c <= 0. { return split + (span-split) * b / (b-c); }
    return -1.;
}

// One reflected bounce. Trace voxel boundaries, including blocks behind
// the camera. Local coordinates stay small even at the edge of the world.
fn trace_blocks(origin: vec3f, dir: vec3f, sky: f32) -> vec4f {
    var cell = floor(origin);
    let stride = select(vec3f(-1.),vec3f(1.),dir >= vec3f(0.));
    let inv = 1. / max(abs(dir), vec3f(0.000001));
    var next = (0.5 + (cell + 0.5 - origin) * stride) * inv;
    var travel = 0.;
    var normal = -dir;
    var levels = vec2f(round(sky * 15.),0.);
    var row = 0u;
    for (var step_id = 0; step_id < 20; step_id++) {
        if travel > 10. || any(cell < vec3f(0.)) || any(cell >= vec3f(32.)) { break; }
        let exit = min(next.x,min(next.y,next.z));
        let index = vec2i(i32(cell.x),i32(cell.z + cell.y * 32.));
        let voxel = textureLoad(field,index,0);
        if voxel.r == 0. {
            levels = voxel.ba * 255.;
        } else {
            var hit = 0.;
            if voxel.g > 0. {
                hit = slope_hit(u32(round(voxel.g*255.)),voxel.r > 0.5,
                                origin + dir*travel - cell, dir, exit-travel);
            }
            if hit >= 0. {
                row = u32(round(voxel.r*255.)) & 127u;
                if hit > 0. { normal = vec3f(0.,select(1.,-1.,voxel.r > 0.5),0.); }
                travel += hit;
                break;
            }
        }
        let crossed = next <= vec3f(exit);
        let advance = select(vec3f(0.),stride,crossed);
        cell += advance;
        normal = -advance;
        next += select(vec3f(0.),inv,crossed);
        travel = exit;
    }
    if row == 0u { return vec4f(0.); }

    let contact = origin + dir * travel;
    let at = contact - cell;
    let uv = select(at.xy,at.zy,abs(normal.x) > 0.5);
    let face = select(1.,1.-normal.y,abs(normal.y) > 0.5);
    let tile = vec2f(face,f32(row)) + clamp(select(uv,at.xz,face != 1.), vec2f(0.01),vec2f(0.99));
    let pigment = textureSampleLevel(atlas,pixels,tile*16./vec2f(textureDimensions(atlas)),0.).rgb;
    let base = pow(pigment,vec3f(2.2));
    let packed = vec2u(round(levels));
    let light = vec4f(vec4u(packed.x & 15u,packed.x >> 4u,packed.y & 15u,packed.y >> 4u))/15.;
    let direct = max(0.,dot(normal,camera.sun.xyz)) * direct_power() * step(0.99,light.x);
    let ambient = mix(vec3f(0.04,0.08,0.18),vec3f(0.65,0.71,0.83),camera.cycle.w);
    let emission = materials[row].emission.rgb;
    var color = base * ((ambient * sky_filter() + direct) * light.x*light.x + light.yzw*light.yzw);
    if any(emission > vec3f(0.)) { color = base * emission * 2.2; }
    // Fade relative to the viewer, independent of the snapped field origin.
    let fade = 1. - smoothstep(7.,10.,travel);
    let range = distance(contact, camera.volume.xyz + camera.eye_time.xyz);
    return vec4f(color,fade * (1.-smoothstep(11.,14.,range)));
}

// GGX distribution with height-correlated Smith visibility and Schlick Fresnel.
fn shade(m: Material, s: Surface, light: vec3f, exposure: vec2f,
         ray: vec3f, face: vec3f, n: vec3f, detail: f32, direct: f32) -> vec3f {
    let sun = camera.sun.xyz;
    let v = -normalize(ray);
    let base = pow(max(s.albedo, vec3f(0.)), vec3f(2.2));
    let rough = clamp(m.surface.x + detail * m.emission.w * s.variation, 0.065, 1.);
    let metal = m.surface.y;
    let f0 = mix(vec3f(m.surface.z), base, metal);
    let nv = clamp(dot(n, v), 0.001, 1.);
    let nl = max(dot(n, sun), 0.);
    let baked = pow(light, vec3f(2.2));
    var result = base * baked * irradiance(face, n, exposure.x, direct) * (1. - metal) * (1. - f0);
    if any(m.emission.rgb > vec3f(0.)) {
        // Bright facets cross the bloom threshold even in a sealed cavern.
        let pulse = 1. + 0.1 * sin(camera.eye_time.w * 2.);
        result = base * m.emission.rgb * baked * (1.65 * pulse * pulse);
    }
    if nl * direct > 0. {
        let h = normalize(v + sun);
        let nh = clamp(dot(n, h), 0., 1.);
        let vh = clamp(dot(v, h), 0., 1.);
        let a2 = rough * rough * rough * rough;
        let d = (1. - nh*nh) + nh*nh*a2;
        let distribution = a2 / (3.14159265 * d*d);
        let visibility = 0.5 / max(0.00001,
            nl * sqrt(nv*nv*(1. - a2) + a2) + nv * sqrt(nl*nl*(1. - a2) + a2));
        let fresnel = f0 + (1. - f0) * fifth(1. - vh);
        let highlight = mix(vec3f(0.96, 0.71, 0.43), vec3f(1.), sun.y);
        result += mix(vec3f(0.43,0.68,1.),highlight,camera.cycle.w) * (direct * nl * distribution * visibility) * fresnel;
    }
    let reflected = reflect(-v, n);
    let horizon = mix(vec3f(0.06,0.05,0.09), peach*peach, smoothstep(-0.15,0.03,reflected.y));
    let sky_tint = mix(horizon, vec3f(0.09,0.09,0.41), smoothstep(0.05,0.60,reflected.y));
    let tint = mix(sky_tint, vec3f(0.24,0.42,0.74), smoothstep(0.14,0.84,sun.y));
    let environment = mix(tint, vec3f(0.30,0.26,0.36), rough * rough);
    let fresnel = f0 + (max(vec3f(1. - rough), f0) - f0) * fifth(1. - nv);
    let background = mix(vec3f(0.034,0.046,0.12),environment,camera.cycle.w);
    var radiance = background * sky_filter() * (0.42 * exposure.x * exposure.x);
    // The highest-reflectance finishes (slate and crystal) resolve
    // individual blocks. Matte surfaces keep the broad sky response.
    if camera.volume.w > 0.5 && m.surface.z >= 0.045 && length(ray) < 12. {
        let origin = camera.volume.xyz + camera.eye_time.xyz + ray + face * 0.006;
        let dir = reflect(-v,normalize(mix(face,n,0.32)));
        if dot(dir,face) > 0. {
            let hit = trace_blocks(origin, dir, exposure.x);
            let weight = hit.a * (1.-smoothstep(9.,12.,length(ray))) * (1.-0.74*rough*rough);
            radiance = mix(radiance,hit.rgb,weight);
        }
    }
    result += radiance * fresnel;
    return max(result, vec3f(0.));
}

// The bottom of the surface atlas holds pairs of 48x48 pages followed by
// two filtered color levels. Alpha carries emission, independent of sunlight.
struct Skin {
    pigment: vec4f,
    slope: vec2f,
    roughness: f32,
}

fn creature_surface(id: f32, uv: vec2f, footprint: f32, coat: vec3f, wounds: f32) -> Skin {
    let size = vec2f(textureDimensions(surface_atlas));
    let origin = vec2f(0.,size.y - id * 108.);
    let p = clamp(uv,vec2f(0.001),vec2f(0.999));
    let fine = (origin + p*48.) / size;
    let pebble = textureSampleLevel(surface_atlas,pixels,fine,0.);
    let relief = textureSampleLevel(surface_atlas,pixels,fine + vec2f(0.,48.)/size,0.);
    let middle = textureSampleLevel(surface_atlas,pixels,(origin + vec2f(0.,96.) + p*12.)/size,0.);
    let coarse = textureSampleLevel(surface_atlas,pixels,(origin + vec2f(12.,96.) + p*3.)/size,0.);
    let blend = smoothstep(0.019,0.065,footprint);
    var color = mix(mix(pebble,middle,blend),coarse,smoothstep(0.08,0.25,footprint));
    if any(coat > vec3f(0.)) {
        // Remap the texture's value, keeping grooves dark, raised scales
        // saturated and the hottest parts of the veins almost white.
        let value = max(color.r, max(color.g, color.b));
        let dye = coat * (0.07 + 1.12 * value);
        color = vec4f(mix(dye, vec3f(1.), 0.33 * color.a * value), color.a);
    }
    let cut = smoothstep(0.5,0.8, relief.a + wounds*0.46) * min(1.,4.*wounds) * (1.-blend);
    let blood = mix(vec3f(0.28,0.008,0.04),vec3f(1.,0.12,0.14),relief.a);
    color = mix(color,vec4f(blood,0.),cut);
    let rough = mix(mix(relief.b,0.26,cut),0.56,blend);
    return Skin(color, (relief.rg * 255. - 128.) / 127. * (1.-blend), rough);
}

// WebGL cannot load a hardware depth texture with WGSL textureLoad.
// Record distance in 1/128-block units, leaving HDR alpha free for RGBM.
struct OpaquePixel {
    @location(0) color: vec4f,
    @location(1) distance_bytes: vec2f,
}

@fragment
fn fragment(in: VertexOut) -> OpaquePixel {
    let ray = normalize(in.ray);
    let dist = length(in.ray);
    // Take derivatives before any divergent control flow or cutout discard.
    let dx = dpdx(in.ray);
    let dy = dpdy(in.ray);
    let px = dpdx(in.pattern);
    let py = dpdy(in.pattern);
    var color: vec3f;
    if in.tile.y == -1. {
        color = sky(ray) + light_shafts(ray,32.);
    } else {
        // Reconstruct each triangle's true plane, including folded caps and
        // two-sided blades. Project the pattern gradient onto that plane.
        let area = cross(dx, dy);
        let area2 = max(dot(area, area), 1e-20);
        let unit = area * inverseSqrt(area2);
        let face = select(unit, -unit, dot(unit, ray) > 0.);
        let direct = sunlight(in.ray, face, in.exposure) * direct_power();
        if in.tile.y == -3. {
            // Use the stone grain for subtle shading on explorers' dyed fabric.
            let texel = vec2f(0.,32.) + clamp(in.uv*16.,vec2f(0.01),vec2f(15.99));
            let grain = textureSampleLevel(atlas,pixels,texel/vec2f(textureDimensions(atlas)),0.).r;
            color = pow(in.light * (0.73 + grain*0.50), vec3f(2.2))
                  * irradiance(face, face, in.exposure.x, direct);
        } else if in.tile.y == -5. && in.tile.x == 0. {
            color = pow(in.light, vec3f(2.2)) * irradiance(face,face,in.exposure.x,direct) + in.pattern;
        } else {
            let plant = in.tile.z >= f32(cutout);
            let creature = in.tile.y == -5.;
            var m = materials[u32(max(0., in.tile.y))];
            var s: Surface;
            var light = in.light;
            var glow = vec3f(0.);
            if creature {
                let skin = creature_surface(in.tile.x,in.uv,max(length(px.xy),length(py.xy)),in.edge,in.pattern.z);
                m = Material(vec4f(skin.roughness,0.,0.038,0.12),vec4f(0.));
                s = Surface(skin.pigment.rgb,vec3f(skin.slope,0.),0.);
                let pulse = 1.65 + 0.28 * sin(camera.eye_time.w * 3.8);
                if in.contact >= 0. {
                    glow = skin.pigment.rgb * skin.pigment.rgb * (pulse * skin.pigment.a);
                }
            } else if in.tile.z == f32(model) {
                s = Surface(in.light, vec3f(0.), 0.);
                light = vec3f(1.);
            } else if in.tile.z >= 2. && !plant {
                s = cedar(in.pattern, in.tile.x == 1.);
            } else if in.tile.z == 1. {
                s = ground(in.pattern, in.tile.xy, in.uv);
                if in.contact > 0. {
                    let d = in.uv - 0.5;
                    let contact = 1. - smoothstep(0.06, min(0.5, in.contact + 0.10), length(d));
                    let root = 1. - smoothstep(0.01, 0.17, length(d));
                    light *= vec3f(1.) - contact*vec3f(0.44,0.32,0.18) - root*vec3f(0.23,0.24,0.19);
                }
            } else {
                let at = (in.tile.xy + clamp(in.uv, vec2f(0.002), vec2f(0.998))) * 16.;
                let texel = textureSampleLevel(atlas, pixels, at / vec2f(textureDimensions(atlas)), 0.);
                if texel.a < 0.5 { discard; }
                var relief = vec3f(0.);
                if !plant {
                    let uv = at / vec2f(textureDimensions(surface_atlas));
                    relief = (255. * textureSampleLevel(surface_atlas, pixels, uv, 0.).rgb - 128.) / 127.;
                }
                // Lift green foliage to straw or olive with the instance's
                // model tint. Retain the red berries and brown stems.
                var albedo = texel.rgb;
                if in.tile.z == f32(dry_cutout) { albedo.r = max(albedo.r, albedo.g); }
                s = Surface(albedo, vec3f(relief.xy, 0.), relief.z);
            }
            var gradient = (cross(dy, area) * dot(px, s.gradient)
                          + cross(area, dx) * dot(py, s.gradient)) / area2;
            // Teeth and tapered limbs map a whole page to a tiny surface.
            if creature { gradient /= max(1., length(gradient) * 0.33); }
            let detail = 1. - smoothstep(0.03, 0.12, max(length(dx), length(dy)));
            let n = normalize(face - gradient * (m.surface.w * detail));
            color = shade(m, s, light, in.exposure, in.ray, face, n, detail, direct) + glow;
            if !creature && in.edge.x > -0.5 {
                // A selected plant glows only on the visible silhouette.
                let outline = any(abs(in.edge - 0.5) > vec3f(0.478));
                let glow = select(select(0.08, 0.87, outline), 0.145, plant);
                color = mix(color, vec3f(1.,0.91,0.46), glow);
            }
        }
        if in.tile.y == -5. {
            if in.contact < 0. {
                let grey = dot(color,vec3f(0.21,0.72,0.07));
                color = mix(color, vec3f(grey), 0.3) * 0.62;
            } else {
                color = mix(color, vec3f(2.4,0.12,0.05), in.contact);
            }
        }
        color = aerial(color,ray,dist);
    }
    let distance = select(min(65535.,round(dist*128.)),65535.,in.tile.y == -1.);
    let high = floor(distance/256.);
    return OpaquePixel(encode_scene(color),vec2f(distance-high*256.,high)/255.);
}

fn encode_scene(color: vec3f) -> vec4f {
    // A shared multiplier retains values above 1 on WebGL implementations
    // without half-float color attachments. The post pass decodes per texel.
    if camera.front.w < 0.5 {
        let c = clamp(color, vec3f(0.), vec3f(16.));
        let m = max(1., ceil(max(c.r,max(c.g,c.b)) * (255./16.))) / 255.;
        return vec4f(c/(16.*m), m);
    }
    return vec4f(min(color, vec3f(65504.)), 1.);
}
