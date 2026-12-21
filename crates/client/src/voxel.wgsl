struct Camera {
    view_proj: mat4x4f,
    eye_time: vec4f,
    front: vec4f,
    right: vec4f,
    up: vec4f,
    selected: vec4f,
    phase: vec4f,
    sun: vec4f, // direction toward the sun and shadow enable flag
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
@group(0) @binding(3) var<uniform> materials: array<Material, 31>;
@group(0) @binding(4) var surface_atlas: texture_2d<f32>;
@group(0) @binding(5) var shadow_map: texture_depth_2d;
@group(0) @binding(6) var shadow_filter: sampler_comparison;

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
          @location(3) origin: vec3f, @location(4) grain: vec2i, @location(5) instance_light: vec4f) -> VertexOut {
    let uv = vec2f(material.xy & vec2i(15)) / 12.;
    // Only editable cells encode their mapping in the high bits of the face.
    let mapping = select(0, material.z / 4, material.w > 0);
    let tile = vec2f(f32(material.z - mapping * 4), f32(material.w));
    var p = pos;
    var out: VertexOut;
    out.uv = uv;
    out.exposure = vec2f((material.xy >> vec2u(4u)) & vec2i(15)) / 15.;
    if mapping >= cutout || tile.y == -3. {
        out.exposure = vec2f(instance_light.w, step(0.99, instance_light.w));
    }
    out.tile = vec3f(tile, f32(mapping));
    out.light = light.xyz * 1.275;
    if mapping >= cutout || tile.y == -3. {
        out.light *= instance_light.xyz * 1.275;
    }
    out.edge = vec3f(-1.);
    out.pattern = vec3f(uv, 0.);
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

const peach = vec3f(1.,0.68,0.52);

fn sky(ray: vec3f) -> vec3f {
    let sun = camera.sun.xyz;
    let high = smoothstep(0.14, 0.84, sun.y);
    let altitude = ray.y;
    let d = distance(ray, sun);
    let pink = mix(peach, vec3f(0.99,0.51,0.55), smoothstep(0.01,0.26,altitude));
    var color = mix(pink, vec3f(0.30,0.29,0.64), smoothstep(0.14,0.51,altitude));
    color = mix(color, vec3f(0.26,0.29,0.55), smoothstep(0.0,0.48,-altitude));
    let blue = mix(vec3f(0.84,0.87,0.98),vec3f(0.23,0.49,0.85),smoothstep(0.04,0.78,altitude));
    color = mix(color, blue, high);
    color += vec3f(0.32,0.24,0.065)*exp(-d*d*5.0) + vec3f(0.62,0.42,0.22)*exp(-d*10.);
    // Quantize the disc and the cloud banks in angular space for crisp pixel edges.
    let q = floor(ray*170.0)/170.;
    if distance(q, sun) < 0.071 {
        return mix(vec3f(8.,6.2,3.8), vec3f(9.,8.7,8.1), high);
    }
    if altitude > 0.02 {
        let p = q.xz * (1.45/(q.y+0.07)) + vec2f(camera.eye_time.w * 0.018,0.);
        let mass = noise(p)*0.63 + noise(p*2.7)*0.27 + noise(p*6.)*0.10;
        let opacity = smoothstep(0.02,0.11,altitude)*smoothstep(0.07,0.2,d);
        let edge = mix(vec3f(1.0,0.72,0.58),vec3f(1.,0.93,0.72),exp(-d*2.));
        let cloud = mix(edge,vec3f(0.68,0.38,0.61),smoothstep(0.54,0.88,mass));
        let daylight = mix(cloud,vec3f(1.,0.98,0.97),high*0.83);
        if mass > 0.56 { color = mix(color, daylight, opacity*0.87); }
    }
    return pow(color, vec3f(2.2));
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
    if tile.y == 1. && tile.x < 2. {
        // Side UVs measure the distance below the actual sloping turf edge.
        let depth = select(floor(16. * uv.y), 0., tile.x == 0.);
        let fringe = floor(2. + 3. * broad + 2. * fine + grit);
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
    let sun_color = mix(vec3f(1.40,0.95,0.48), vec3f(1.06,1.02,0.90), high);
    let incidence = max(0., dot(n,camera.sun.xyz));
    let diffuse = incidence + 0.28 * max(face.y,0.) * (1.-high);
    return mix(vec3f(1.), ambient, smoothstep(0.,0.74,sky)) + direct * diffuse * sun_color;
}

// GGX distribution with height-correlated Smith visibility and Schlick Fresnel.
// Here the sky is an analytic environment. It never samples nearby geometry.
fn shade(m: Material, s: Surface, light: vec3f, exposure: vec2f,
         v: vec3f, face: vec3f, n: vec3f, detail: f32, direct: f32) -> vec3f {
    let sun = camera.sun.xyz;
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
        result += mix(vec3f(0.96, 0.71, 0.43), vec3f(1.), sun.y) * (direct * nl * distribution * visibility) * fresnel;
    }
    let reflected = reflect(-v, n);
    let horizon = mix(vec3f(0.06,0.05,0.09), peach*peach, smoothstep(-0.15,0.03,reflected.y));
    let sky_tint = mix(horizon, vec3f(0.09,0.09,0.41), smoothstep(0.05,0.60,reflected.y));
    let tint = mix(sky_tint, vec3f(0.24,0.42,0.74), smoothstep(0.14,0.84,sun.y));
    let environment = mix(tint, vec3f(0.30,0.26,0.36), rough * rough);
    let fresnel = f0 + (max(vec3f(1. - rough), f0) - f0) * fifth(1. - nv);
    result += environment * fresnel * (0.42 * exposure.x * exposure.x);
    return max(result, vec3f(0.));
}

@fragment
fn fragment(in: VertexOut) -> @location(0) vec4f {
    let sun = camera.sun.xyz;
    let ray = normalize(in.ray);
    let dist = length(in.ray);
    // Take derivatives before any divergent control flow or cutout discard.
    let dx = dpdx(in.ray);
    let dy = dpdy(in.ray);
    let px = dpdx(in.pattern);
    let py = dpdy(in.pattern);
    var color: vec3f;
    if in.tile.y == -1. {
        color = sky(ray);
    } else {
        // Reconstruct each triangle's true plane, including folded caps and
        // two-sided blades. Project the pattern gradient onto that plane.
        let area = cross(dx, dy);
        let area2 = max(dot(area, area), 1e-20);
        let unit = area * inverseSqrt(area2);
        let face = select(unit, -unit, dot(unit, ray) > 0.);
        let direct = sunlight(in.ray, face, in.exposure);
        if in.tile.y == -3. {
            // Use the stone grain for subtle shading on explorers' dyed fabric.
            let texel = vec2f(0.,32.) + clamp(in.uv*16.,vec2f(0.01),vec2f(15.99));
            let grain = textureSampleLevel(atlas,pixels,texel/vec2f(textureDimensions(atlas)),0.).r;
            color = pow(in.light * (0.73 + grain*0.50), vec3f(2.2))
                  * irradiance(face, face, in.exposure.x, direct);
        } else {
            let plant = in.tile.z >= f32(cutout);
            let m = materials[u32(in.tile.y)];
            var s: Surface;
            var light = in.light;
            if in.tile.z == f32(model) {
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
                s = Surface(texel.rgb, vec3f(relief.xy, 0.), relief.z);
            }
            let gradient = (cross(dy, area) * dot(px, s.gradient)
                          + cross(area, dx) * dot(py, s.gradient)) / area2;
            let detail = 1. - smoothstep(0.03, 0.12, max(length(dx), length(dy)));
            let n = normalize(face - gradient * (m.surface.w * detail));
            color = shade(m, s, light, in.exposure, -ray, face, n, detail, direct);
            if in.edge.x > -0.5 {
                // A selected plant glows only on the visible silhouette.
                let outline = any(abs(in.edge - 0.5) > vec3f(0.478));
                let glow = select(select(0.08, 0.87, outline), 0.145, plant);
                color = mix(color, vec3f(1.,0.91,0.46), glow);
            }
        }
        // Avoid sun glare and pink horizon fog on the walls of a sealed
        // cavern. The fourth phase component carries skylight at the eye.
        let daylight = smoothstep(0.,0.9,camera.phase.w);
        let sky_haze = mix(vec3f(0.67,0.47,0.74), peach, clamp(dot(ray,sun),0.,1.));
        let tinted = mix(sky_haze, vec3f(0.75,0.83,0.97), smoothstep(0.14,0.84,sun.y));
        let haze = pow(mix(vec3f(0.026,0.033,0.065), tinted, daylight), vec3f(2.2));
        let glow = pow(max(dot(ray,sun),0.),14.);
        let fog = 1.-exp(-pow(max(dist-4.,0.)*0.022,1.45));
        color = mix(color,haze, fog*0.94) + vec3f(0.22,0.096,0.016)*glow*min(dist*0.055,1.)*daylight;
        // Blend the horizon before the outermost resident columns are culled.
        let edge = smoothstep(0.70,0.98,length(in.ray.xz) / camera.selected.w);
        if edge > 0. { color = mix(color,mix(haze,sky(ray),daylight),edge); }
    }
    // A shared multiplier retains values above 1 on WebGL implementations
    // without half-float color attachments. The post pass decodes per texel.
    if camera.front.w < 0.5 {
        let c = clamp(color, vec3f(0.), vec3f(16.));
        let m = max(1., ceil(max(c.r,max(c.g,c.b)) * (255./16.))) / 255.;
        return vec4f(c/(16.*m), m);
    }
    return vec4f(min(color, vec3f(65504.)), 1.);
}
