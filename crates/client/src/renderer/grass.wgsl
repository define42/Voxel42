// The fractional origin carries the oriented profile and grid resolution.
fn grass_offset(origin: vec3f, pos: vec3f, grain: vec2i, short: f32) -> vec3f {
    let code = vec3u(fract(origin) * 16.);
    let cell = floor(origin);
    let anchor = fract((cell + camera.phase.xyz) / 256.) * 256.;
    // Shift the root distribution within each square. Each blade shares
    // one rotation and height variation, including across both detail levels.
    let key = anchor.xz + anchor.y * vec2f(3., 7.);
    let shift = vec2f(hash(key), hash(key.yx + 5.2));
    let root = fract(vec2f(grain) / 4096. + shift);
    let q = root * f32(code.y);
    let tile_shape = profile_patch(code.x | (code.z << 4u), floor(q));
    let h = surface_height(fract(q), tile_shape);
    let foot = vec3f(root.x, h, root.y);
    let seed = hash(key + root * vec2f(5.1, 7.3));
    let angle = seed * 6.2831853;
    let c = cos(angle);
    let s = sin(angle);
    let offset = vec2f(c*pos.x - s*pos.z, s*pos.x + c*pos.z);
    let phase = (anchor.xz + root) * (6.2831853 / 256.);
    let growth = sin(dot(phase, vec2f(43., -61.))) * sin(dot(phase, vec2f(72., 29.)));
    let scale = 0.75 + 0.42 * seed + 0.31 * growth;
    let distance = length(cell + vec3f(0.5, 0.75, 0.5) - camera.eye_time.xyz);
    let fade = select(1. - smoothstep(11., 18., distance),
                      1. - smoothstep(5., 8., distance), short > 0.);
    // The tips yield to the same gusts as tree leaves. Keep the root fixed
    // and bend the knee less than the tip so blades curve as they move.
    let wind = plant_wind(anchor + foot, camera.grass_motion).xz;
    let bend = max(pos.y, 0.);
    let xz = offset + wind * (21. * bend * bend);
    let blade = vec3f(xz.x, pos.y, xz.y) * (scale * fade * step(0.015, h));
    return foot - fract(origin) + blade;
}

// A second, finer layer gives the ground between stems the same blades
// from above. Each stroke narrows to a curved tip. Only the free end
// sways. The projections wrap exactly with the 256-block terrain field.
fn straw(q: vec2f, wind: f32, pixel: f32) -> f32 {
    let v = textureLoad(surface_atlas, vec2i(floor(q)) & vec2i(31), 0);
    let uv = fract(q);
    let t = (uv.y - 0.18 * v.y - 0.04) / (0.50 + 0.26 * v.z);
    let arc = (v.x - 0.5) * 0.27 + t * (v.w - 0.5) * 0.31 + t * t * wind;
    let x = uv.x - 0.5 - arc;
    let width = (0.125 + 0.09 * v.y) * (1. - t * t);
    let d = min(width - abs(x), 2. * min(t, 1. - t));
    let coverage = smoothstep(-pixel, pixel, d);
    let edge = 1. - smoothstep(0., 0.075 + pixel, abs(d));
    return coverage * (0.36 * t + 0.22 * v.z - 0.22 + 0.28 * x) - 0.053 * edge;
}

fn thatch(p: vec3f, warp: f32, footprint: f32) -> f32 {
    let fade = 1. - smoothstep(0.007, 0.028, footprint);
    if fade <= 0. { return 0.; }
    let wind = plant_wind(p, camera.grass_motion);
    let pixel = clamp(9. * footprint, 0.008, 0.20);
    let q = p.xz + warp * vec2f(0.052, -0.035);
    let a = vec2f(17. * q.x + 9. * q.y, 3. * q.x - 6. * q.y);
    let b = vec2f(9. * q.x - 19. * q.y, -7. * q.x - 3. * q.y);
    let c = vec2f(24. * q.x - 8. * q.y, -3. * q.x - 8. * q.y);
    return fade * (straw(a, wind.x * 2.4, pixel) + straw(b, -wind.z * 4., pixel)
                        + straw(c, wind.x * 2.1, pixel));
}
