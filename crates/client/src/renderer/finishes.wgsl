// World-aligned finishes. The 32-cell grain lattice must tile across the
// mesh's 256-block wrap, including rotated brick axes and vertical seams.
fn brickwork(p: vec3f, side: bool, footprint: f32) -> Surface {
    // Two bricks per block and four courses. Continuing a course around
    // a corner gives it the same clay and mortar on both sides.
    let u = select(vec3f(1., 0., 0.), vec3f(1., 0., 1.), side);
    let v = select(vec3f(0., 0., 1.), vec3f(0., 1., 0.), side);
    let wall = vec2f(dot(p, u), dot(p, v));
    let course = 4. * wall.y;
    let grid = vec2f(2. * wall.x + fract(0.5 * floor(course)) + 0.25, course);
    let fired = textureLoad(surface_atlas, vec2i(floor(grid)) & vec2i(31), 0);
    let coarse = grain_noise(6. * wall);
    let pits = grain_field(p, u * 35. - v * 13., v * 37. + u * 11.,
                           vec2f(1.3, -1.7) * coarse.x, 38., 1. - smoothstep(0.01, 0.034, footprint));
    let grit = grain_field(p, u * 98. + v * 18., v * 89. - u * 23.,
                           vec2f(pits.value), 96., 1. - smoothstep(0.003, 0.014, footprint));
    // Signed distance to a rounded rectangle. Worn edges expose the mortar.
    let local = (fract(grid) - 0.5) * vec2f(0.5, 0.25);
    let radius = 0.014 + 0.017 * fired.y;
    let q = abs(local) - vec2f(0.25, 0.125) + 0.013 + radius;
    let d = max(q, vec2f(0.));
    let dist = length(d);
    let erosion = 0.008 * pits.value + 0.005 * grit.value + 0.014 * (coarse.x - 0.36);
    let depth = radius - (dist + min(max(q.x, q.y), 0.)) - erosion;
    let width = clamp(0.62 * footprint, 0.0007, 0.011);
    let brick = smoothstep(-width, width, depth);
    let bevel = 1. - smoothstep(0., 0.015 + width, abs(depth - 0.006));
    let edge = -sign(local) * d / max(dist, 0.001);
    let slope = (edge.x * u + edge.y * v) * (1.72 * bevel);
    let pores = 0.56 * pits.slope + 0.39 * grit.slope;
    let mottling = 0.14 * pits.value + 0.16 * grit.value + 0.13 * (coarse.x - 0.5);
    let warm = mix(vec3f(0.545, 0.206, 0.17), vec3f(0.95, 0.54, 0.34), fired.x);
    var clay = warm + vec3f(0.07, 0.09, 0.13) * (fired.z - 0.5) + mottling;
    let fine = 1. - smoothstep(0.007, 0.028, footprint);
    if fired.w > 0.68 && fine > 0. {
        // A short branching fracture starting at one end of the brick.
        let chip = local.x + 0.31 * (fired.y - 0.5) + local.y * (0.25 + 0.62 * fired.z)
                 + 0.017 * pits.value + 0.063 * (coarse.x - 0.5);
        let fork = min(abs(chip), abs(chip + max(0., local.y) * 0.54));
        let crack = (1. - smoothstep(0.0007, 0.0025 + width, fork)) * smoothstep(-0.08, 0.09, local.y);
        clay *= 1. - 0.71 * crack * fine;
    }
    let mortar = vec3f(0.47, 0.313, 0.29) + mottling;
    let color = mix(mortar, clay, brick) * (1. - 0.23 * bevel * (1. - brick));
    let resolved = 1. - smoothstep(0.02, 0.105, footprint);
    return Surface(mix(vec3f(0.705, 0.369, 0.26), color, resolved), slope + pores,
                   mix(0.86, 0.42 - fired.z, brick) * resolved);
}

fn moss(p: vec3f, footprint: f32) -> Surface {
    // Broad cushions with tufts that grow down the sides of hanging vines.
    let pad = grain_noise(vec2f(1.5 * p.x + p.z, 1.5 * p.z - p.x + p.y));
    let clump = grain_field(p, vec3f(8., -3., 6.), vec3f(-5., 7., 9.),
                            vec2f(0.85, 1.32) * pad.x, 12., 1. - smoothstep(0.04, 0.11, footprint));
    let tuft = grain_field(p, vec3f(31., -4., 25.), vec3f(-28., 12., 32.),
                           vec2f(1.41, -0.83) * clump.value, 41., 1. - smoothstep(0.012, 0.04, footprint));
    let fuzz = grain_field(p, vec3f(109., 6., 47.), vec3f(-41., 23., 88.),
                           vec2f(2.1, -1.2) * tuft.value, 105., 1. - smoothstep(0.003, 0.016, footprint));
    let height = 0.41 * pad.x + 0.42 * clump.value + 0.39 * tuft.value + 0.26 * fuzz.value;
    let damp = 1. - smoothstep(-0.03, 0.16, height);
    let leaf = clamp(0.24 + height, 0., 1.);
    let tips = smoothstep(0.23, 0.50, fuzz.value + 0.33 * tuft.value);
    let velvet = mix(vec3f(0.068, 0.29, 0.24), vec3f(0.39, 0.76, 0.36), leaf);
    let pigment = mix(velvet + vec3f(0.25, 0.17, 0.025) * tips, vec3f(0.064, 0.263, 0.25), 0.61 * damp);
    let relief = clump.slope * 0.95 + tuft.slope * 1.31 + fuzz.slope * 0.8;
    return Surface(pigment, relief * (1. - 0.74 * damp), 0.15 - 1.15 * damp);
}

fn cactus(p: vec3f, face: vec3f, footprint: f32) -> Surface {
    let speckle = grain_noise(vec2f(p.x + p.z, p.y + p.x * 0.5 - p.z * 0.5) * 3.);
    let skin = grain_field(p, vec3f(35., -13., 23.), vec3f(-19., 34., 33.),
                           vec2f(speckle.x), 48., 1. - smoothstep(0.01, 0.04, footprint));
    let hue = 0.38 * (speckle.x - 0.5) + 0.24 * skin.value;
    let detail = 1. - smoothstep(0.038, 0.18, footprint);
    var ridge = 0.;
    var slope = vec3f(0.);
    var bud = 0.;
    if abs(face.y) > 0.5 {
        // Rounded ribs converge into a pale star on each cut end.
        let q = fract(p.xz) - 0.5;
        let r = length(q);
        let angle = atan2(q.y, q.x + 0.00001);
        let lobe = 8. * angle + 0.24 * sin(7. * r);
        ridge = 0.28 * cos(lobe) + 0.40 - 0.92 * r;
        slope = vec3f(-q.y, 0., q.x) * (2.1 * sin(lobe)) - vec3f(q.x, 0., q.y);
        bud = (1. - smoothstep(0.042, 0.176, r)) * 0.78;
    } else {
        // The procedural pads and 3D needles share four ribs and two
        // staggered tiers per block, even where a column crosses Y = 0.
        let u = select(vec3f(1., 0., 0.), vec3f(0., 0., 1.), abs(face.x) > 0.5);
        let rib = 4. * dot(p, u);
        let x = fract(rib) - 0.5;
        let y = fract(2. * p.y - fract(0.5 * floor(rib)) + 0.25) - 0.5;
        let r = length(vec2f(x, 1.76 * y));
        ridge = 0.29 * cos(6.2831853 * x) - 0.12 * smoothstep(0.36, 0.50, abs(x));
        slope = -u * sin(6.2831853 * x);
        bud = (1. - smoothstep(0.045, 0.127 + footprint, r))
            * (1. - smoothstep(0.025, 0.087, footprint));
    }
    let shade = clamp(0.53 + hue + ridge * detail, 0., 1.);
    let color = mix(vec3f(0.105, 0.296, 0.228), vec3f(0.506, 0.729, 0.323), shade);
    return Surface(mix(color, vec3f(0.96, 0.80, 0.37), bud * detail),
                   slope * detail + 0.21 * skin.slope, 0.47 - shade);
}

// The trunk's local XZ plane is shared by all wood with the same axis.
// Long split plates turn around knots. Only natural side faces use bark.
fn bark(p: vec3f, footprint: f32) -> Surface {
    let around = vec3f(1., 0., 1.);
    let up = vec3f(0., 1., 0.);
    let wall = vec2f(dot(p, around), p.y);
    let wood = grain_noise(vec2f(2. * p.x - p.z, 1.5 * p.z + 0.75 * p.y));
    let weather = grain_noise(wall * vec2f(3., 1.5) + 1.35 * wood.x);
    let spot = wall * vec2f(1., 0.75) + vec2f(0.5, 0.125);
    let seed = textureLoad(surface_atlas, vec2i(floor(spot)) & vec2i(31), 0);
    let delta = fract(spot) - 0.5 + (seed.xy - 0.5) * 0.43;
    let r = length(delta);
    let knot = (1. - smoothstep(0.04, 0.27, r)) * smoothstep(0.50, 0.76, seed.z);
    let warp = 1.13 * wood.x + 0.49 * weather.x + 5.3 * knot * delta.x;
    let plate = grain_noise(wall * vec2f(8., 1.875) + vec2f(warp, 0.26 * wood.x));
    let strip = grain_field(p, 26. * around, 4. * up, vec2f(3.2 * warp + 0.72 * plate.x, 0.),
                            26., 1. - smoothstep(0.017, 0.059, footprint));
    let fibre = grain_field(p, 91. * around, 13. * up, vec2f(10. * warp + 1.4 * strip.value, 0.),
                            91., 1. - smoothstep(0.005, 0.018, footprint));
    let trench = 1. - smoothstep(0.08, 0.34, plate.x + 0.23 * strip.value);
    let split = 1. - smoothstep(-0.43, -0.22, strip.value + 0.13 * fibre.value);
    // Thin splits interrupt the larger plates. A lighter lip catches the
    // light on one side of each fissure, and the wood darkens at its base.
    let fine = 1. - smoothstep(0.007, 0.04, footprint);
    let groove = fract(9. * wall.x + warp + 0.19 * strip.value + 0.07 * fibre.value) - 0.5;
    let width = clamp(5. * footprint, 0.008, 0.14);
    let broken = smoothstep(0.13, 0.48, weather.x + 0.32 * strip.value) * fine;
    let crack = (1. - smoothstep(0.006, 0.026 + width, abs(groove))) * broken;
    let lip = (1. - smoothstep(0., 0.045 + width, abs(groove - 0.071))) * broken;
    let rings = sin(r * 139. + 2. * plate.x) * (1. - smoothstep(0.008, 0.046, footprint));
    let tone = 0.17 + 0.24 * wood.x + 0.36 * plate.x + 0.24 * strip.value + 0.26 * fibre.value
             - 0.22 * trench - 0.27 * split;
    let pigment = mix(vec3f(0.223, 0.095, 0.094), vec3f(0.79, 0.485, 0.254), clamp(tone, 0., 1.))
                * (1. - 0.64 * crack + 0.26 * lip);
    let heart = vec3f(0.49, 0.235, 0.098) * (0.50 + 0.53 * smoothstep(0.019, 0.079, r) + 0.18 * rings);
    let lichen = smoothstep(0.78, 0.93, weather.x + 0.27 * fibre.value - 0.14 * trench);
    let velvet = vec3f(0.28, 0.36, 0.164) * (0.68 + tone + 0.46 * fibre.value);
    let bark_color = mix(mix(pigment, heart, knot), velvet, lichen);
    let relief = around * (plate.y + 1.4 * (lip - crack)) + up * (0.24 * plate.z)
               + 0.88 * strip.slope + 0.64 * fibre.slope;
    let curl = (around * delta.x + up * delta.y) * (6. * rings);
    return Surface(bark_color, mix(relief, curl, knot), 0.42 + 0.42 * trench);
}
