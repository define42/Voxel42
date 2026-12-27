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
    weather: vec4f, // cloud cover (negative hides clouds), rain, snow, fog
    grass_motion: f32,
    leaf_motion: f32,
    show_short_grass: f32,
    show_fog: f32,
    fancy_textures: f32,
    horizon: f32, // distant radius in blocks, zero for nearby terrain only
    horizon_origin: vec2f, // ring center relative to the integer eye in XZ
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
const sprig = 29;
const accent = 30;
const turf = 31;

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

// Inverse of Block::rotate. Wood grain and courses of brickwork follow
// the same 24 poses, including faces clipped by slopes.
fn to_local(d: vec3f, orientation: i32) -> vec3f {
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
        if mapping == turf {
            p = grass_offset(origin, pos, grain, tile.x);
        } else if mapping == accent {
            let anchor = fract((origin + camera.phase.xyz) / 256.) * 256.;
            let fade = 1. - smoothstep(11., 18., length(origin - camera.eye_time.xyz));
            if tile.x == 1. {
                // Shrink each group of spines about its own attachment.
                let roots = vec3i(grain.y, grain.y >> 4u, grain.y >> 8u) & vec3i(15);
                p = vec3f(roots) / 16. - 0.5 + pos * fade;
            } else {
                p = (pos + plant_wind(anchor, 1.) * (f32(grain.x) * 0.001)) * fade;
            }
        } else if mapping == sprig {
            // Unlike a garden plant, a sprig is anchored at a fractional
            // point on the crown. Its model is relative to that attachment.
            p = sprig_offset(origin, pos, grain);
        } else if mapping >= cutout {
            // Each origin is one plant's cell. The phase stays fixed when
            // the integer eye origin changes, even at very large addresses.
            let phase = fract((origin + camera.phase.xyz) / 256.) * 256.;
            let seed = fract(dot(phase, vec3f(0.173, 0.431, 0.729)));
            let angle = (seed * 2. - 1.) * (f32(grain.y) * 0.001);
            let d = pos.xz - 0.5;
            let turn = vec2f(cos(angle), sin(angle));
            let xz = vec2f(dot(d, vec2f(turn.x,-turn.y)),dot(d,turn.yx)) + 0.5;
            // Keep roots fixed. All faces of a blade bend in unison.
            // Each growth stage repeats the five atlas rows starting at flower.
            let species = (material.w - 19) % 5;
            let motion = select(1., camera.leaf_motion, species == 2); // bush
            let enabled = select(motion, camera.grass_motion, species >= 3); // wheat, long grass
            let breeze = plant_wind(phase + vec3f(xz.x, 0., xz.y), enabled).xz;
            let bent = xz + breeze * pos.y * pos.y * (f32(grain.x) * 0.032);
            p = vec3f(bent.x, pos.y, bent.y);
            out.light *= 0.953 + seed * 0.094;
        } else if mapping > 0 && camera.fancy_textures > 0. {
            // Wrap the owning cell before adding the fractional corner. This
            // keeps interpolation local even at a 255 -> 0 world seam.
            let phase = fract((origin + cell + camera.phase.xyz) / 256.) * 256.;
            out.pattern = phase + delta;
            if tile.y == 6. && grain.y != 0 {
                out.pattern = to_local(out.pattern, grain.y);
            } else if mapping >= 2 {
                let d = to_local(delta - 0.5, mapping - 2);
                let local = to_local(phase + 0.5, mapping - 2);
                // Vary grain between trees, using their shared axis as the seed.
                let axis = floor(local.xz) - vec2f(grain);
                let offset = fract(dot(axis, vec2f(23., 67.)) / 256.) * 256.;
                out.pattern = d + vec3f(f32(grain.x), local.y + offset, f32(grain.y));
            }
        }
        if mapping < sprig && all(center == camera.selected.xyz) {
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
    // Apply the eye's fractional offset last to keep chunk seams watertight.
    out.ray = (p + origin) - camera.eye_time.xyz;
    out.clip = camera.view_proj * vec4f(out.ray, 1.);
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

fn cloud_cover() -> f32 {
    return max(0., camera.weather.x);
}

// The shadow maps track whichever light is above the horizon. Both the sun
// and moon fade out before the maps switch direction at dawn and dusk.
fn direct_power() -> f32 {
    let h = camera.cycle.y;
    let power = smoothstep(0., 0.145, h) + 0.115 * smoothstep(0., 0.27, -h);
    // Apply the same transmission to shadows, specular glints and shafts.
    let w = camera.weather;
    return power * (1.-0.86*cloud_cover()) * (1.-0.86*max(w.y,w.z)) * (1.-0.82*w.w);
}

// Scattered skylight is blue-grey under rain and brighter under snow.
// Keep local emitters and the light inside sealed rooms independent.
fn sky_filter() -> vec3f {
    let w = camera.weather;
    let overcast = vec3f(1.) - vec3f(0.13,0.07,0.04) * cloud_cover();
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

// Compute the value and both partial derivatives from the same four corners.
fn interpolate_noise(t: vec2f, a: vec2f, b: vec2f) -> vec3f {
    let f = t*t*(3. - 2.*t);
    let df = 6.*t*(1. - t);
    let h = mix(a, b, f.x);
    return vec3f(mix(h.x, h.y, f.y), df.x * mix(b.x-a.x, b.y-a.y, f.y), df.y * (h.y-h.x));
}

fn ground_noise(p: vec2f, period: f32) -> vec3f {
    let cell = floor(p);
    let k = fract(vec4f(cell, cell + 1.) / period) * period;
    let a = vec2f(hash(k.xy), hash(k.xw));
    let b = vec2f(hash(k.zy), hash(k.zw));
    return interpolate_noise(fract(p), a, b);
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

// Each oriented shape occupies an 8x8 page below the material rows.
// The four channels store NW/NE/SE/SW heights and the NW high bit
// selects the diagonal shared by the two surface triangles.
struct Patch {
    h: vec4f,
    nw_se: bool,
}

fn profile_patch(code: u32, cell: vec2f) -> Patch {
    let origin = vec2i(i32(code % 6u)*8, material_rows*16 + i32(code / 6u)*8);
    let uv = (vec2f(origin) + cell + 0.5) / vec2f(textureDimensions(atlas));
    let texel = vec4u(round(textureSampleLevel(atlas,pixels,uv,0.)*255.));
    return Patch(vec4f(texel & vec4u(127u)) / 120., texel.x >= 128u);
}

fn surface_height(q: vec2f, tile_shape: Patch) -> f32 {
    let h = tile_shape.h;
    let fold = select(max(q.x + q.y - 1., 0.), min(q.x, q.y), tile_shape.nw_se);
    return h.x + (h.y-h.x)*q.x + (h.w-h.x)*q.y + (h.x-h.y+h.z-h.w)*fold;
}

struct PatchHit {
    t: f32,
    slope: vec2f,
    turf_depth: f32,
}

const miss = PatchHit(-1., vec2f(0.), 0.);

// Split at the fold, then intersect each linear span exactly. Y is the
// depth from the attachment face, including on an inverted shape.
fn patch_hit(tile_shape: Patch, start: vec3f, dir: vec3f, span: f32) -> PatchHit {
    let h = tile_shape.h;
    if all(h == vec4f(0.)) { return miss; }
    let a = start.y - surface_height(start.xz, tile_shape);
    if a <= 0. { return PatchHit(0.,vec2f(0.),-a); }
    let along = select(dir.x+dir.z,dir.x-dir.z,tile_shape.nw_se);
    let gap = select(1.-start.x-start.z,start.z-start.x,tile_shape.nw_se);
    var split = 0.;
    if abs(along) > 0.000001 { split = clamp(gap / along,0.,span); }
    let corner = start + dir*split;
    let b = corner.y - surface_height(corner.xz, tile_shape);
    var t = 0.;
    if b <= 0. {
        t = split * a / (a-b);
    } else {
        let end = start + dir*span;
        let c = end.y - surface_height(end.xz, tile_shape);
        if c > 0. { return miss; }
        t = split + (span-split) * b / (b-c);
    }
    // Differentiate the same triangle used by surface_height, reusing its
    // four heights. The fold is either max(x+z-1,0) or min(x,z).
    let q = start.xz + dir.xz*t;
    let fold = select(vec2f(step(1.,q.x+q.y)),
                      select(vec2f(0.,1.),vec2f(1.,0.),q.x < q.y),tile_shape.nw_se);
    return PatchHit(t, h.yw - h.x + (h.x-h.y+h.z-h.w)*fold, 0.);
}

fn slope_hit(voxel: vec4f, p: vec3f, d: vec3f, span: f32) -> PatchHit {
    let code = u32(round(voxel.g*255.));
    let n = round(voxel.b*255.);
    let ceiling = voxel.r > 0.5;
    let start = vec3f(p.x*n,select(p.y,1.-p.y,ceiling),p.z*n);
    let dir = vec3f(d.x*n,select(d.y,-d.y,ceiling),d.z*n);
    if n == 1. {
        return patch_hit(profile_patch(code,vec2f(0.)),start,dir,span);
    }
    // Visit only the subcells crossed by this ray, at most eight per axis.
    let stride = select(vec2f(-1.),vec2f(1.),dir.xz >= vec2f(0.));
    var cell = clamp(floor(start.xz),vec2f(0.),vec2f(n-1.));
    let inv = 1. / max(abs(dir.xz),vec2f(0.000001));
    var next = (0.5 + (cell + 0.5 - start.xz) * stride) * inv;
    var enter = 0.;
    for (var i = 0; i < 16; i++) {
        let exit = min(span,min(next.x,next.y));
        let local = start + dir*enter - vec3f(cell.x,0.,cell.y);
        var hit = patch_hit(profile_patch(code,cell),local,dir,exit-enter);
        if hit.t >= 0. {
            hit.t += enter;
            hit.slope *= n;
            return hit;
        }
        if exit >= span { break; }
        let crossed = next <= vec2f(exit);
        cell += select(vec2f(0.),stride,crossed);
        if any(cell < vec2f(0.)) || any(cell >= vec2f(n)) { break; }
        next += select(vec2f(0.),inv,crossed);
        enter = exit;
    }
    return miss;
}

// One reflected bounce. Trace voxel boundaries, including blocks behind
// the camera. Local coordinates stay small even at the edge of the world.
fn trace_blocks(origin: vec3f, dir: vec3f, sky: f32) -> vec4f {
    var cell = floor(origin);
    let stride = select(vec3f(-1.),vec3f(1.),dir >= vec3f(0.));
    let inv = 1. / max(abs(dir), vec3f(0.000001));
    var next = (0.5 + (cell + 0.5 - origin) * stride) * inv;
    var travel = 0.;
    var axis = -dir;
    var normal = vec3f(0.);
    var orientation = 0;
    var turf_depth = -1.;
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
            var hit = PatchHit(0.,vec2f(0.),-1.);
            if voxel.g > 0. {
                hit = slope_hit(voxel,
                                origin + dir*travel - cell, dir, exit-travel);
            }
            if hit.t >= 0. {
                row = u32(round(voxel.r*255.)) & 127u;
                orientation = i32(round(voxel.a*255.));
                turf_depth = hit.turf_depth;
                if hit.t > 0. {
                    // Cap UVs stay on the horizontal grid even on a steep face.
                    axis = vec3f(0.,select(1.,-1.,voxel.r > 0.5),0.);
                    normal = normalize(vec3f(-hit.slope.x,axis.y,-hit.slope.y));
                } else {
                    // A ray entering exactly at an edge crosses both cells
                    // but needs one unit face for lighting and texture axes.
                    let a = abs(axis);
                    let side = select(vec3f(0.,0.,1.),vec3f(1.,0.,0.),a.x >= a.z);
                    axis = sign(axis) * select(side,vec3f(0.,1.,0.),a.y >= max(a.x,a.z));
                    normal = axis;
                }
                travel += hit.t;
                break;
            }
        }
        let crossed = next <= vec3f(exit);
        let advance = select(vec3f(0.),stride,crossed);
        cell += advance;
        axis = -advance;
        next += select(vec3f(0.),inv,crossed);
        travel = exit;
    }
    if row == 0u { return vec4f(0.); }

    let contact = origin + dir * travel;
    // Match mesh.rs: side textures run downward; cap textures run toward +Z.
    var at = contact - cell - 0.5;
    if orientation != 0 {
        at = to_local(at,orientation);
        axis = to_local(axis,orientation);
    }
    let v = select(vec3f(0.,1.,0.),vec3f(0.,0.,-1.),axis.y != 0.);
    var uv = vec2f(dot(at,cross(v,axis)),-dot(at,v)) + 0.5;
    if axis.y == 0. && turf_depth >= 0. && (row == 1u || row == 12u) {
        uv.y = turf_depth;
    }
    let tile = vec2f(1.-axis.y,f32(row)) + clamp(uv, vec2f(0.01),vec2f(0.99));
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
fn sky_fragment(in: AirVertex) -> OpaquePixel {
    let ray = normalize(in.ray);
    return OpaquePixel(encode_scene(sky(ray) + light_shafts(ray,32.)), vec2f(1.));
}

fn opaque_pixel(color: vec3f, ray: vec3f, dist: f32) -> OpaquePixel {
    let distance = min(65535.,round(dist*128.));
    let high = floor(distance/256.);
    let bytes = vec2f(distance-high*256.,high)/255.;
    return OpaquePixel(encode_scene(aerial(color,ray,dist)), bytes);
}

fn tile_pixel(tile: vec2f, uv: vec2f) -> vec4f {
    let at = (tile + clamp(uv, vec2f(0.002), vec2f(0.998))) * 16.;
    return textureSampleLevel(atlas, pixels, at / vec2f(textureDimensions(atlas)), 0.);
}

// Only plant cutouts can discard. Keep that operation out of the solid
// and sky pipelines, and reject transparent texels before shadow sampling.
@fragment
fn plant_fragment(in: VertexOut) -> OpaquePixel {
    let dx = dpdx(in.ray);
    let dy = dpdy(in.ray);
    let footprint = max(length(dpdx(in.uv)), length(dpdy(in.uv)));
    let area = cross(dx,dy);
    let unit = area * inverseSqrt(max(dot(area,area),1e-20));
    var face = select(unit,-unit,dot(unit,in.ray) > 0.);
    var light = in.light;
    var glow = vec3f(0.);
    var s: Surface;
    if in.tile.z == f32(sprig) {
        s = sprig_surface(in.tile.xy, in.uv, footprint);
        if in.tile.x == 0. {
            glow = leaf_transmission(s.albedo, in.ray, face, in.exposure, 0.);
        }
    } else if in.tile.z == f32(model) || in.tile.z >= f32(accent) {
        if in.tile.z == f32(turf) {
            // Thin blades scatter skylight through both sides of the leaf.
            face = normalize(vec3f(face.x, 0.72 + 0.35 * face.y, face.z));
        }
        s = Surface(in.light, vec3f(0.), 0.);
        light = vec3f(1.);
    } else {
        let texel = tile_pixel(in.tile.xy, in.uv);
        if texel.a < 0.5 { discard; }
        var albedo = texel.rgb;
        if in.tile.z == f32(dry_cutout) { albedo.r = max(albedo.r, albedo.g); }
        s = Surface(albedo, vec3f(0.), 0.);
    }
    let direct = sunlight(in.ray, face, in.exposure) * direct_power();
    let m = materials[u32(in.tile.y)];
    let detail = 1. - smoothstep(0.03, 0.12, max(length(dx), length(dy)));
    var color = shade(m, s, light, in.exposure, in.ray, face, face, detail, direct) + glow;
    if in.edge.x > -0.5 { color = mix(color, vec3f(1.,0.91,0.46), 0.145); }
    return opaque_pixel(color,normalize(in.ray),length(in.ray));
}

@fragment
fn fragment(in: VertexOut) -> OpaquePixel {
    let ray = normalize(in.ray);
    let dist = length(in.ray);
    // Take derivatives before any divergent control flow.
    let dx = dpdx(in.ray);
    let dy = dpdy(in.ray);
    let px = dpdx(in.pattern);
    let py = dpdy(in.pattern);
    let footprint = max(length(px), length(py));
    var color: vec3f;
    // Reconstruct each triangle's true plane, including folded caps. Project the pattern gradient onto that plane.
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
        } else if camera.fancy_textures < 0.5 || in.tile.z == 0. {
            // Natural bark shares the pixel-art wood side tile.
            let column = select(in.tile.x, 1., in.tile.x == 3.);
            s = Surface(tile_pixel(vec2f(column, in.tile.y), in.uv).rgb, vec3f(0.), 0.);
        } else if in.tile.z >= 2. && in.tile.x == 3. {
            s = bark(in.pattern, footprint);
        } else if in.tile.z >= 2. {
            s = cedar(in.pattern, in.tile.x == 1., footprint);
        } else if in.tile.y == 5. {
            s = sun_crystal(in.pattern, face, ray, footprint);
        } else if in.tile.y == 6. {
            s = brickwork(in.pattern, in.tile.x == 1., footprint);
        } else if in.tile.y == 9. {
            s = moss(in.pattern, footprint);
        } else if in.tile.y == 16. {
            s = cactus(in.pattern, face, footprint);
        } else if foliage_row(in.tile.y) {
            s = canopy(in.pattern, in.tile.y, footprint);
            glow = leaf_transmission(s.albedo, in.ray, face, in.exposure, 1.12);
        } else {
            s = ground(in.pattern, in.tile.xy, in.uv, footprint);
        }
        if in.tile.z == 1. && in.contact > 0. {
            let d = in.uv - 0.5;
            let contact = 1. - smoothstep(0.06, min(0.5, in.contact + 0.10), length(d));
            let root = 1. - smoothstep(0.01, 0.17, length(d));
            light *= vec3f(1.) - contact*vec3f(0.44,0.32,0.18) - root*vec3f(0.23,0.24,0.19);
        }
        var gradient = (cross(dy, area) * dot(px, s.gradient)
                      + cross(area, dx) * dot(py, s.gradient)) / area2;
        // Teeth and tapered limbs map a whole page to a tiny surface.
        if creature { gradient /= max(1., length(gradient) * 0.33); }
        let detail = 1. - smoothstep(0.03, 0.12, max(length(dx), length(dy)));
        let n = normalize(face - gradient * (m.surface.w * detail));
        color = shade(m, s, light, in.exposure, in.ray, face, n, detail, direct) + glow;
        if !creature && in.edge.x > -0.5 {
            let outline = any(abs(in.edge - 0.5) > vec3f(0.478));
            let glow = select(0.08, 0.87, outline);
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
    return opaque_pixel(color,ray,dist);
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
