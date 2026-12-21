// The largest of three folded plane distances chooses the polished face
// of a cut. Its separation from the runner-up measures distance to a ridge.
// All three axes complete whole cycles across a 256-block pattern wrap.
struct CrystalCut {
    slope: vec3f,
    depth: f32,
    ridge: f32,
}

fn crystal_cut(p: vec3f, width: f32) -> CrystalCut {
    let a = vec3f(0.75, -0.625, 0.5);
    let b = vec3f(0.375, 0.75, 0.625);
    let c = vec3f(-0.75, -0.25, 0.875);
    let cell = fract(vec3f(dot(p, a), dot(p, b), dot(p, c)) + vec3f(0.15, 0.43, 0.84)) - 0.5;
    let d = abs(cell);
    let outer = max(d.x, max(d.y, d.z));
    let second = max(min(d.x, d.y), min(max(d.x, d.y), d.z));
    let w = vec3f(1.) - smoothstep(vec3f(0.), vec3f(width), vec3f(outer) - d);
    let axis = w * sign(cell) / (w.x + w.y + w.z);
    let slope = axis.x * a + axis.y * b + axis.z * c;
    return CrystalCut(slope, 0.5 - outer, outer - second);
}

fn sun_crystal(p: vec3f, face: vec3f, ray: vec3f, footprint: f32) -> Surface {
    let mean = vec3f(0.19, 0.855, 0.81);
    let detail = 1. - smoothstep(0.033, 0.10, footprint);
    if detail <= 0. { return Surface(mean, vec3f(0.), 0.); }

    let width = max(0.002, footprint);
    let cut = crystal_cut(p, width);
    let gradient = -0.47 * (cut.slope - face * dot(cut.slope, face));
    // Sample a second set of facets inside the stone. Bending the viewing
    // ray at the first face gives the inclusions parallax as the eye moves.
    let n = normalize(face - 0.20 * gradient);
    let inside = p + refract(ray, n, 0.68) * (0.18 + 0.29 * cut.depth);
    let core = crystal_cut(inside.zxy * 1.75 + 2.3, 1.75 * width);
    let scatter = dot(core.slope.yzx, ray);
    let sheen = dot(cut.slope, vec3f(-0.37, 0.68, 0.59));
    let tone = clamp(0.54 + 0.26 * sheen + 0.19 * scatter + 0.55 * cut.depth, 0., 1.);
    var color = mix(vec3f(0.04, 0.41, 0.63), vec3f(0.22, 1.05, 0.83), tone);
    let rim = 1. - smoothstep(0., 0.006 + width, cut.ridge);
    let haze = 1. - smoothstep(0., 0.12, core.ridge);
    color += vec3f(0.14, 0.095, 0.115) * haze;

    // Hairline fractures end inside a facet. The soft gleam travels along
    // those fractures while the cuts and their reflections remain anchored.
    let fine = 1. - smoothstep(0.008, 0.042, footprint);
    if fine > 0. {
        let q = vec2f(dot(inside, vec3f(9., 7., -4.)), dot(inside, vec3f(-6., 3., 10.)));
        let grain = grain_noise(q).x;
        let split = abs(core.ridge - 0.047 * grain);
        let line = (1. - smoothstep(0., 0.005 + 1.75 * width, split)) * grain;
        let phase = dot(inside, vec3f(0.625, -0.375, 0.875)) * 6.2831853;
        let flash = smoothstep(0.77, 1., sin(phase + 1.6 * camera.eye_time.w + scatter));
        color += vec3f(0.58, 0.32, 0.38) * fine * (line + rim * flash);
    }
    color += vec3f(0.42, 0.23, 0.26) * rim;
    return Surface(mix(mean, color, detail), gradient * detail, (0.55 - tone - rim) * detail);
}
