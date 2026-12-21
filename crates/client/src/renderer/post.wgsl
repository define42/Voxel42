// Scene and bloom use linear light. Convert to display space once, at the end.
struct Settings {
    exposure: f32,
    bloom: f32,
    packed: f32,
    srgb: f32,
}

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_filter: sampler;
@group(0) @binding(2) var<uniform> settings: Settings;
@group(0) @binding(3) var detail: texture_2d<f32>;

struct Screen {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn fullscreen(@builtin(vertex_index) i: u32) -> Screen {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Screen(vec4f(uv * vec2f(2., -2.) + vec2f(-1., 1.), 0., 1.), uv);
}

// RGBM carries a shared multiplier per scene pixel on devices without
// floating-point color attachments. Always unpack before averaging pixels.
fn scene_pixel(p: vec2i) -> vec3f {
    let texel = textureLoad(source, p, 0);
    return texel.rgb * select(1., 16. * texel.a, settings.packed > 0.5);
}

// The reduced bloom buffers keep extra precision for faint halos in RGBA8.
fn store_glow(c: vec3f) -> vec4f {
    if settings.packed > 0.5 { return vec4f(sqrt(c / 16.), 1.); }
    return vec4f(c, 1.);
}

fn glow(c: vec3f) -> vec3f {
    return select(c, 16. * c * c, settings.packed > 0.5);
}

fn highlights(c: vec3f) -> vec3f {
    // Smoothly introduce bloom around unit peak intensity. Limit the energy
    // of isolated pinprick reflections to avoid flashing as the view turns.
    let peak = max(c.r, max(c.g, c.b));
    let knee = clamp(peak - 0.7, 0., 0.6);
    let excess = max(peak - 1., knee*knee / 1.2);
    return c * (min(10., excess) / max(peak, 0.0001));
}

@fragment
fn extract(in: Screen) -> @location(0) vec4f {
    let size = textureDimensions(source);
    var total = vec3f(0.);
    if settings.packed > 0.5 {
        let start = vec2i(in.clip.xy) * 4;
        for (var y = 0; y < 4; y++) {
            for (var x = 0; x < 4; x++) {
                let p = min(start + vec2i(x, y), vec2i(size) - 1);
                total += highlights(scene_pixel(p));
            }
        }
        return store_glow(total / 16.);
    }
    // Four bilinear taps integrate a 4x4 footprint on the floating-point path.
    let d = 1. / vec2f(size);
    total += highlights(textureSampleLevel(source, linear_filter, in.uv + d, 0.).rgb);
    total += highlights(textureSampleLevel(source, linear_filter, in.uv - d, 0.).rgb);
    total += highlights(textureSampleLevel(source, linear_filter, in.uv + vec2f(d.x,-d.y), 0.).rgb);
    total += highlights(textureSampleLevel(source, linear_filter, in.uv + vec2f(-d.x,d.y), 0.).rgb);
    return store_glow(total * 0.25);
}

fn corners(uv: vec2f, radius: f32) -> vec3f {
    let d = radius / vec2f(textureDimensions(source));
    let e = vec2f(d.x, -d.y);
    return 0.25 * (
        glow(textureSampleLevel(source, linear_filter, uv + d, 0.).rgb) +
        glow(textureSampleLevel(source, linear_filter, uv - d, 0.).rgb) +
        glow(textureSampleLevel(source, linear_filter, uv + e, 0.).rgb) +
        glow(textureSampleLevel(source, linear_filter, uv - e, 0.).rgb));
}

@fragment
fn reduce(in: Screen) -> @location(0) vec4f {
    let center = glow(textureSampleLevel(source, linear_filter, in.uv, 0.).rgb);
    return store_glow(mix(center, corners(in.uv, 1.5), 0.5));
}

@fragment
fn expand(in: Screen) -> @location(0) vec4f {
    let fine = glow(textureSampleLevel(detail, linear_filter, in.uv, 0.).rgb);
    return store_glow(mix(fine, corners(in.uv, 0.65), 0.62));
}

// A neutral shoulder preserves the hue of bright materials, then gradually
// bleaches the brightest glare. Shadows and midtones stay on the linear toe.
fn tone_map(c: vec3f) -> vec3f {
    let peak = max(c.r, max(c.g, c.b));
    let start = 0.64;
    if peak <= start { return c; }
    let d = 1. - start;
    let mapped = 1. - d*d / (peak - start + d);
    let saturation = 1. / (1. + 0.16 * (peak - mapped));
    return mix(vec3f(mapped), c * (mapped / peak), saturation);
}

@fragment
fn present(in: Screen) -> @location(0) vec4f {
    var c = scene_pixel(vec2i(in.clip.xy));
    if settings.bloom > 0. {
        c += settings.bloom * glow(textureSampleLevel(detail, linear_filter, in.uv, 0.).rgb);
    }
    c = tone_map(c * settings.exposure);
    if settings.srgb < 0.5 {
        c = select(12.92*c, 1.055 * pow(c, vec3f(1./2.4)) - 0.055, c > vec3f(0.0031308));
    }
    return vec4f(c, 1.);
}
