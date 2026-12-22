// The mesh supplies a continuous position that wraps every 256 blocks.
// Use whole cycles across that span, even on rotated faces and sloping cuts.
// A footprint is the width in blocks covered by one screen pixel.
struct Field {
    value: f32,
    slope: vec3f,
}

// The first 32x32 texels hold noise corners packed by texture::surface_atlas.
fn grain_noise(p: vec2f) -> vec3f {
    let corners = textureLoad(surface_atlas, vec2i(floor(p)) & vec2i(31), 0);
    return interpolate_noise(fract(p), corners.xy, corners.zw);
}

// Fade unresolved grain to its mean (zero) and skip sampling at distance.
// The two projections give each exposed face a different cut of the same field.
fn grain_field(p: vec3f, u: vec3f, v: vec3f, offset: vec2f, scale: f32, fade: f32) -> Field {
    if fade <= 0. {
        return Field(0., vec3f(0.));
    }
    let g = grain_noise(vec2f(dot(p, u), dot(p, v)) + offset);
    return Field((g.x - 0.5) * fade, (g.y * u + g.z * v) * (fade / scale));
}

fn slate(p: vec3f, broad: Field, fine: Field, footprint: f32) -> Surface {
    // Beds of slate rise obliquely through the rock.
    let strata = vec3f(0.1875, 0.8125, -0.125);
    let layer = dot(p, strata) + 0.66 * broad.value + 0.125 * fine.value;
    let normal = strata + 0.66 * broad.slope + 0.125 * fine.slope;
    let chips = 1. - smoothstep(0.012, 0.042, footprint);
    var ridge = 0.;
    var split = vec3f(0.);
    if chips > 0. {
        // Across a 256-block wrap, 22 * layer advances by a multiple of
        // 32 on every axis. Repeat the flake lattice at that interval.
        let crosscut = vec3f(8., -3., 9.);
        let flake = grain_noise(vec2f(22. * layer, dot(p, crosscut) + 1.8 * fine.value));
        ridge = (flake.x - 0.5) * chips;
        split = (flake.y * normal + flake.z * (crosscut + 1.8 * fine.slope) / 22.) * chips;
    }
    let mineral_grain = grain_field(p, vec3f(-34., 63., 51.), vec3f(57., 62., -33.),
        vec2f(2.3, -1.7) * ridge, 84., 1. - smoothstep(0.004, 0.016, footprint));
    let fleck = mineral_grain.value;
    let facets = mineral_grain.slope;

    // Thin bands split the host rock into subtly different blue greys.
    let bedding = vec3f(1.0625, 6.25, -0.5);
    let slip = dot(p, bedding) + 1.52 * broad.value + 0.34 * fine.value + 0.47 * ridge + 0.19 * fleck;
    let slope = bedding + 1.52 * broad.slope + 0.34 * fine.slope + 10.34 * split + 15.96 * facets;
    let slip_width = clamp(0.45 * footprint * length(slope), 0.016, 0.27);
    let fold = fract(slip) - 0.5;
    let shadow = chips * (1. - smoothstep(0., 0.033 + slip_width, abs(fold)));
    let band = smoothstep(-slip_width, slip_width, fold) - (fold + 0.5);
    let shale = 0.48 + 0.34 * (broad.value - 0.5) + 0.19 * (fine.value - 0.5)
              + 0.33 * ridge + 0.265 * fleck + 0.12 * chips * band;
    let tint = mix(vec3f(0.265, 0.316, 0.414), vec3f(0.765, 0.797, 0.874), shale);

    // Filter the bright mineral seam separately from its darker edges.
    let offset = fract(layer + 0.034 * ridge + 0.011 * fleck) - 0.46;
    let width = clamp(0.72 * footprint, 0.0015, 0.042);
    let line = 0.009 + 0.011 * fine.value + 0.012 * ridge + 0.008 * fleck;
    let visible = 1. - smoothstep(0.013, 0.074, footprint);
    let seam = visible * (1. - smoothstep(line - width, line + width, abs(offset)));
    let wall = visible * (1. - smoothstep(line, line + 0.031 + width, abs(offset)));
    let rock = tint * (1. - 0.34 * wall - 0.092 * shadow);
    let mineral = mix(vec3f(0.125, 0.36, 0.48), vec3f(0.73, 0.96, 0.93),
        clamp(0.08 + 0.72 * fine.value + 0.53 * ridge + 0.80 * fleck, 0., 1.));
    let micro = 0.48 * (broad.slope + 0.26 * fine.slope) + 0.73 * split + 0.94 * facets;
    let bevel = sign(offset) * (wall - seam) * (normal + 0.62 * split + 0.49 * facets);
    let cut = sign(fold) * shadow * slope / 13.;
    let finish = clamp(1. - 2. * shale + 0.5 * ridge + 0.64 * fleck, -1., 1.);
    return Surface(mix(rock, mineral, seam), micro * (1. - 0.45 * seam) + 1.6 * bevel + cut,
                   mix(finish, -1., seam));
}

fn sandstone(p: vec3f, broad: Field, fine: Field, grain: Field, footprint: f32) -> Surface {
    // Dark orange beds and lighter fine laminations cross the same cut.
    let strata = vec3f(0.0625, 1.5, 0.03125);
    let bed = dot(p, strata) + 0.52 * broad.value + 0.04 * fine.value + 0.012 * grain.value;
    let slope = strata + 0.52 * broad.slope + 0.04 * fine.slope + 0.27 * grain.slope;
    let width = clamp(footprint * length(slope) * 0.5, 0.004, 0.15);
    let seam = fract(bed) - 0.5;
    let crease = (1. - smoothstep(0.01 - width, 0.05 + width, abs(seam)))
               * (1. - smoothstep(0.06, 0.22, footprint));
    let band = sin(6.2831853 * (bed * 7. + 0.35 * fine.value + 0.14 * grain.value))
             * (1. - smoothstep(0.012, 0.06, footprint));
    let shade = 0.40 * broad.value + 0.22 * fine.value + 0.38 * abs(2. * seam)
              + 0.06 * band + 0.19 * grain.value;
    let pigment = mix(vec3f(0.59, 0.26, 0.20), vec3f(1., 0.76, 0.53), shade);
    let relief = slope * (0.18 * band + 0.60 * sign(seam) * crease) + 0.58 * grain.slope;
    return Surface(pigment * (1. - 0.22 * crease), relief, 1. - 2. * shade);
}

fn ground(p: vec3f, tile: vec2f, uv: vec2f, footprint: f32) -> Surface {
    // Broad color patches and smaller folds share their gradients with
    // the lighting calculation. No snapping of coordinates or brightness.
    let b = grain_noise((2. * p.xz + vec2f(-p.z, p.x) + p.y * vec2f(1., -1.)) / 8. + 7.);
    let f = ground_noise(3. * p.zx + vec2f(-p.x, p.z) + p.y * vec2f(-2., -3.) + 31., 256.);
    let broad = Field(b.x, (b.y * vec3f(2., 1., -1.) + b.z * vec3f(1., -1., 2.)) / 8.);
    let fine = Field(f.x, f.y * vec3f(-1., -2., 3.) + f.z * vec3f(3., -3., 1.));
    if tile.y == 2. { return slate(p, broad, fine, footprint); }

    let grain = grain_field(p, vec3f(17., -11., 9.), vec3f(-8., 14., 19.),
        vec2f(1.7, -1.3) * fine.value, 23., 1. - smoothstep(0.013, 0.051, footprint));
    if tile.y == 18. { return sandstone(p, broad, fine, grain, footprint); }

    // Grass and its exposed soil share one directional grain so the
    // earth continues into a neighbouring soil block below the fringe.
    let grassy = tile.y == 1. || tile.y == 12.;
    let speck = grain_field(p, vec3f(55., -7., 33.),
        select(vec3f(-35., 54., 37.), vec3f(-9., 16., 12.), grassy || tile.y == 7.),
        vec2f(2.6, -1.8) * grain.value, 66., 1. - smoothstep(0.004, 0.017, footprint));
    let shade = 0.5 + 0.42 * (b.x - 0.5) + 0.28 * (f.x - 0.5)
              + 0.28 * grain.value + 0.21 * speck.value;
    let finish = clamp(1. - 2. * shade + 0.38 * speck.value, -1., 1.);
    let relief = broad.slope + 0.16 * fine.slope + 0.60 * grain.slope + 0.45 * speck.slope;
    if tile.y == 10. {
        // Wind ripples warp around shallow depressions in the sand.
        let wind = vec3f(3.5, 1., 1.25);
        let phase = 6.2831853 * (dot(p, wind) + 1.1 * b.x + 0.18 * f.x);
        let ripples = 1. - smoothstep(0.05, 0.15, footprint);
        let sand = mix(vec3f(0.76, 0.45, 0.28), vec3f(1., 0.89, 0.59),
            shade + ripples * 0.065 * sin(phase));
        let slope = wind + 1.1 * broad.slope + 0.18 * fine.slope;
        return Surface(sand, 0.72 * relief + 0.12 * slope * ripples * cos(phase), finish);
    }
    if tile.y == 11. {
        // Wind-packed snow has a soft blue cast and sparse glossy crystals.
        let ice = smoothstep(0.33, 0.46, speck.value + 0.19 * grain.value);
        let snow = mix(vec3f(0.67, 0.79, 0.92), vec3f(0.99, 1., 1.), shade);
        return Surface(mix(snow, vec3f(1.), ice), 0.48 * relief, mix(0.24 * finish, -1., ice));
    }
    if tile.y == 13. {
        // Smooth, dark puddles collect in the low points of the mud.
        let wet = 1. - smoothstep(0.32, 0.48, b.x + 0.13 * (f.x - 0.5) + 0.03 * grain.value);
        let clay = mix(vec3f(0.24, 0.16, 0.20), vec3f(0.58, 0.41, 0.32), shade);
        return Surface(clay * (1. - 0.22 * wet), relief * (1. - 0.92 * wet),
                       mix(0.65 + 0.30 * finish, -1., wet));
    }

    // Soil continues under both kinds of turf. Side UVs measure depth
    // from the actual sloping edge, even on a partially exposed side.
    let pebble = smoothstep(0.24, 0.38, grain.value + 0.16 * speck.value);
    let earth = mix(vec3f(0.39, 0.21, 0.27), vec3f(0.88, 0.55, 0.31), shade);
    let soil = earth + vec3f(0.054, 0.066, 0.069) * pebble;
    if grassy && tile.x < 2. {
        let depth = select(uv.y, 0., tile.x == 0.);
        let fringe = 0.12 + 0.18 * b.x + 0.12 * f.x + 0.10 * grain.value + 0.09 * speck.value;
        let width = clamp(footprint, 0.009, 0.09);
        let cover = 1. - smoothstep(fringe - width, fringe + width, depth);
        let blade = smoothstep(0.15, 0.43, speck.value + 0.32 * grain.value);
        var grass = mix(vec3f(0.12, 0.53, 0.41), vec3f(0.53, 0.90, 0.62), shade);
        grass += vec3f(0.20, 0.05, -0.10) * smoothstep(0.57, 0.86, shade);
        if tile.y == 12. {
            grass = mix(vec3f(0.52, 0.40, 0.15), vec3f(1., 0.90, 0.52), shade);
        }
        grass += vec3f(0.12, 0.076, 0.009) * blade;
        if tile.x == 0. && camera.show_short_grass > 0. {
            let stems = thatch(p, fine.value, footprint);
            grass += vec3f(0.68, 0.52, 0.19) * stems;
        }
        let root = 1. - smoothstep(0., 0.08 + width, abs(depth - fringe));
        let color = mix(soil, grass * (1. - 0.78 * depth), cover) * (1. - 0.19 * root);
        return Surface(color, relief + cover * 0.28 * speck.slope, finish);
    }
    return Surface(soil, relief, finish);
}

// Slice a single irregular cylinder through the entire connected structure.
// The two radial coordinates are signed distances from the original axis.
// Only the longitudinal variation repeats, every 256 blocks.
fn cedar(p: vec3f, side: bool, footprint: f32) -> Surface {
    let angle = fract(p.y / 256.) * 6.2831853;
    let drift = vec2f(sin(angle * 17.), cos(angle * 11.));
    let d = p.xz + drift * 0.042;
    let warp = noise(d * 2.4 + 0.31 * drift) - 0.5;
    let radius = length(d * vec2f(0.985, 1.034));

    // The local Y axis follows the trunk through every rotation. Integer
    // axial frequencies keep the fine fibres continuous at the 256-block wrap.
    var fibre = 0.;
    var pores = vec3f(0.);
    if footprint < 0.055 {
        fibre = (noise(d * 18. + drift) - 0.5) * (1. - smoothstep(0.014, 0.055, footprint));
        if footprint < 0.016 {
            let at = 61. * d + 22. * vec2f(d.y, -d.x) + vec2f(2., -3.) * p.y
                   + vec2f(0.82, -0.63) * fibre;
            let grain = grain_noise(at) - vec3f(0.5, 0., 0.);
            pores = grain * (1. - smoothstep(0.004, 0.016, footprint));
        }
    }

    // Fade latewood and the narrow grooves to their mean coverage
    // as rings shrink below a pixel, including on oblique cuts.
    let growth = 6.5 * (radius + 0.133 * warp + 0.018 * fibre);
    let age = fract(growth + 0.12 * sin(growth * 0.83));
    let rings = 1. - smoothstep(0.018, 0.078, footprint);
    let band = mix(0.74, smoothstep(0.04, 0.26, age) * (1. - smoothstep(0.80, 0.99, age)), rings);
    let groove = mix(0.19, 1. - smoothstep(0.03, 0.16, min(age, 1. - age)), rings);
    var c = mix(vec3f(0.53, 0.21, 0.085), vec3f(0.965, 0.62, 0.31),
                0.32 + 0.52 * band + 0.18 * warp + 0.10 * sin(growth * 1.37));
    c -= groove * vec3f(0.10, 0.075, 0.043);
    c += vec3f(0.17, 0.12, 0.085) * (fibre + 0.64 * pores.x);
    c = mix(vec3f(0.49, 0.19, 0.075), c, smoothstep(0.02, 0.08, radius));
    if side {
        c = c * (0.87 + 0.37 * fibre + 0.16 * pores.x) - vec3f(0.035, 0.054, 0.035);
    }

    let radial = d / max(length(d), 0.001);
    let ridges = radial * (0.78 * rings * sin(age * 6.2831853) + fibre);
    let grain_slope = pores.y * vec3f(61., 2., 22.) + pores.z * vec3f(-22., -3., 61.);
    let relief = vec3f(ridges.x, 0., ridges.y) + 0.007 * grain_slope;
    return Surface(c, relief, groove - 0.6 * band - 0.25 * pores.x);
}
