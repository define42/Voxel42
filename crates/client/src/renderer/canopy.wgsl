// Atlas rows follow texture::atlas_row, including the second set of biome
// materials. The old masks remain available for icons and reflection hits.
fn foliage_row(row: f32) -> bool {
    return row == 4. || row == 8. || row == 14. || row == 15. || row == 17.;
}

fn leaf_color(row: f32, t: f32) -> vec3f {
    var dark = vec3f(0.045, 0.225, 0.183);
    var middle = vec3f(0.198, 0.557, 0.222);
    var tip = vec3f(0.675, 0.897, 0.342);
    if row == 4. {
        dark = vec3f(0.565, 0.165, 0.095);
        middle = vec3f(0.99, 0.572, 0.088);
        tip = vec3f(1., 0.90, 0.41);
    } else if row == 8. {
        dark = vec3f(0.42, 0.066, 0.173);
        middle = vec3f(0.88, 0.212, 0.175);
        tip = vec3f(1., 0.645, 0.256);
    } else if row == 14. {
        dark = vec3f(0.037, 0.133, 0.173);
        middle = vec3f(0.152, 0.432, 0.359);
        tip = vec3f(0.541, 0.768, 0.588);
    } else if row == 17. {
        dark = vec3f(0.240, 0.224, 0.083);
        middle = vec3f(0.59, 0.545, 0.129);
        tip = vec3f(0.921, 0.832, 0.397);
    }
    let shade = clamp(t, 0., 1.);
    return mix(dark, middle, min(2. * shade, 1.)) + (tip - middle) * max(2. * shade - 1., 0.);
}

// Both waves make whole turns over the 256-block pattern wrap. Sprig tips
// follow the same wind as the pigment below them. The solid shell stays put.
fn plant_wind(p: vec3f, enabled: f32) -> vec3f {
    if enabled == 0. { return vec3f(0.); }
    let a = p * (6.2831853 / 256.);
    let time = camera.eye_time.w;
    let gust = sin(1.65 * time + dot(a, vec3f(22., 3., 11.)));
    let flutter = sin(3.21 * time + dot(a, vec3f(47., -19., -27.)));
    let strength = 1. + 0.55 * max(camera.weather.y, camera.weather.z);
    return strength * (vec3f(0.031, 0.008, 0.014) * gust + vec3f(0.008, -0.009, -0.005) * flutter);
}

fn sprig_offset(origin: vec3f, pos: vec3f, grain: vec2i) -> vec3f {
    let anchor = fract((origin + camera.phase.xyz) / 256.) * 256.;
    let axis = select(vec3f(0.), vec3f(1.), vec3i(abs(grain.y)) == vec3i(1, 2, 3));
    let seed = hash(anchor.xz + anchor.y * vec2f(3., 7.));
    let turn = seed * 6.2831853;
    let along = axis * dot(pos, axis);
    let rotated = along + (pos - along) * cos(turn) + cross(axis, pos) * sin(turn);
    let fade = 1. - smoothstep(11., 18., length(origin - camera.eye_time.xyz));
    return (rotated * (0.88 + 0.20 * seed) + plant_wind(anchor, camera.vegetation.y) * (f32(grain.x) * 0.001)) * fade;
}

fn sprig_surface(tile: vec2f, uv: vec2f, footprint: f32) -> Surface {
    if tile.x == 1. {
        return Surface(vec3f(0.355, 0.206, 0.102), vec3f(0.), 0.8);
    }
    let bend = abs(uv.x - 0.5);
    let vein = (1. - smoothstep(0., 0.045 + footprint, bend)) * (1. - smoothstep(0.035, 0.16, footprint));
    let t = 0.44 + 0.30 * uv.y - 0.15 * bend + 0.16 * vein;
    return Surface(leaf_color(tile.y, t), vec3f(0.), 1. - 2. * t);
}

// A back-facing sun can illuminate a thin edge of the crown. Compare a
// point toward the sun against the existing cascades. Deep crowns and solid
// obstructions still block the light. Free-standing sprigs have no thickness.
fn leaf_transmission(pigment: vec3f, ray: vec3f, face: vec3f, exposure: vec2f, depth: f32) -> vec3f {
    let sun = camera.sun.xyz;
    let back = -dot(sun, face);
    if back <= 0. || exposure.x <= 0. || camera.cycle.w <= 0. { return vec3f(0.); }
    let through = sunlight(ray + sun * depth, -face, exposure);
    let alignment = max(0., dot(normalize(ray), sun));
    let scatter = back * (0.34 + 0.66 * alignment * alignment);
    let energy = through * scatter * direct_power() * camera.cycle.w;
    return pigment * pigment * vec3f(0.85, 0.65, 0.28) * energy;
}

// Each layer cuts the same world on a different oblique plane. The shape
// fits inside its jittered cell. Lower layers show through between blades.
fn leaf_layer(under: Field, p: vec3f, row: f32, u: vec3f, v: vec3f,
              density: f32, footprint: f32, light: f32) -> Field {
    let size = footprint * density;
    if size >= 0.26 { return under; }
    let plane = vec2f(dot(p, u), dot(p, v)) * density;
    // Stagger the layers. Both the blade and its filter vanish at row edges.
    let q = plane + vec2f(fract(0.5 * floor(plane.y)), 0.);
    let seed = textureLoad(surface_atlas, vec2i(floor(q)) & vec2i(31), 0);
    let cell = fract(q) - 0.5;
    let offset = cell + (seed.xy - 0.5) * 0.18;
    let a = (seed.z - 0.5) * 2.86;
    let along = vec2f(sin(a), cos(a));
    let across = vec2f(along.y, -along.x);
    let extent = 0.335 + 0.094 * seed.w;
    let y = dot(offset, along) / extent;
    let x = dot(offset, across) / (extent * (0.56 + 0.27 * seed.x));
    let r = abs(x);
    let width = clamp(2.5 * size, 0.009, 0.42);
    var edge = 1. - y*y - (0.48 * r + 0.52 * x*x);
    let stem = 1. - smoothstep(0.01, 0.056 + width, r);
    var vein = stem;
    var depth = 1. - r;
    if row == 14. || row == 17. {
        // Pine sprays carry long slender needles. Acacia has paired,
        // oval leaflets on a shorter stem.
        let pine = row == 14.;
        let t = y - r * select(0.28, 0.71, pine);
        let phase = fract(t * select(2.65, 3.75, pine) + 0.5) - 0.5;
        let taper = 1. - t*t - 0.9 * r;
        let oval = 1. - 4.7 * phase*phase - 3.6 * (r - 0.54) * (r - 0.54);
        let spray = select(min(oval, 1. - t*t - 0.37 * r), min(0.27 - abs(phase), taper), pine);
        edge = min(1. - y*y - 0.4 * x*x, max(0.06 - r, spray));
        depth = r - abs(phase) + select(0., 0.53, pine);
    } else {
        let rib = abs(fract(3.2 * y - 1.45 * r + 0.5) - 0.5);
        let fine = 1. - smoothstep(0.008, 0.06, size);
        vein += 0.54 * (1. - smoothstep(0.01, 0.095 + width, rib)) * (1. - r) * fine;
        if row == 4. || row == 8. {
            edge += (0.07 - rib * 0.28) * r;
        }
    }
    // Keep the filter and the dark edge inside the cell even on oblique
    // cuts, where a pixel can cover a sizeable fraction of a leaf.
    let interior = 1. - smoothstep(0.43, 0.5, max(abs(cell.x), abs(cell.y)));
    let fade = interior * (1. - smoothstep(0.055, 0.26, size));
    let mask = smoothstep(-width, width, edge) * fade;
    let shade = light + 0.37 * (seed.y - 0.5) + 0.11 * depth + 0.105 * y
              + 0.14 * vein - 0.065 * x;
    let fold = (across.x * u + across.y * v) * (0.83 * x - 0.17 * sign(x) * stem);
    let slope = fold + (along.x * u + along.y * v) * (0.34 * y - 0.15);
    let rim = (1. - smoothstep(width, 0.18 + width, abs(edge))) * select(1., 0.56, row == 14.);
    return Field(mix(under.value, shade, mask) - 0.079 * rim * fade, mix(under.slope, slope, mask));
}

fn canopy(point: vec3f, row: f32, footprint: f32) -> Surface {
    let p = point - plant_wind(point, camera.vegetation.y) * (1. - smoothstep(0.045, 0.15, footprint));
    let shade = grain_noise(p.xz + vec2f(0.5, -0.75) * p.y);
    let dapple = grain_noise(vec2f(3. * p.x + 4. * p.z, 4. * p.y - 2. * p.x + p.z));
    let broad = 0.42 * (shade.x - 0.5);
    let base = 0.425 + 0.36 * (dapple.x - 0.5);
    let under = Field(base, vec3f(dapple.y, dapple.z, dapple.y) * 0.28);
    let freq = select(4., 5., row == 17.);
    let warped = p + vec3f(0.064, 0.042, -0.057) * (shade.x - 0.5)
                   + vec3f(0.023, -0.035, 0.029) * (dapple.x - 0.5);
    let low = leaf_layer(under, warped, row, vec3f(0.75, -0.5, 1.), vec3f(-0.875, 1., 0.25),
                         6., footprint, 0.375);
    let mid = leaf_layer(low, warped, row, vec3f(0.75, 0., 1.), vec3f(-0.875, 0.875, 0.375),
                         5., footprint, 0.465);
    let crown = leaf_layer(mid, warped, row, vec3f(1., 0., -0.75), vec3f(0.375, 0.875, 0.875),
                           freq, footprint, 0.555);
    let tint = crown.value + broad;
    return Surface(leaf_color(row, tint), crown.slope, clamp(1. - 2. * tint, -1., 1.));
}
