struct PrecipitationOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) tint: vec4f,
}

@vertex
fn precipitation_vertex(@builtin(vertex_index) vertex_id: u32,
                        @location(0) corner: vec2f,
                        @location(1) cell: vec4f) -> PrecipitationOut {
    // Both the clock and cell seed are shared by observers. Use an integer
    // number of descents and oscillations per day to hide the clock wrap.
    var h = (u32(cell.w) + vertex_id / 6u) * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    let random = vec4f(vec4u(h, h >> 8u, h >> 16u, h >> 24u) & vec4u(255u)) / 256.;
    let turn = camera.up.w;
    let precipitation = camera.weather.y + camera.weather.z;
    let snow = random.w * precipitation < camera.weather.z;
    let cycles = select(880. + floor(random.x * 285.), 68. + floor(random.x * 44.), snow);
    let fall = random.z - cycles * turn;
    // 16 divides the wrapped eye height (256). Changing the camera's
    // integer origin never shifts the layer of particles in world space.
    let y = 16. * (fract(fall - (camera.phase.y + camera.eye_time.y) / 16. + 0.5) - 0.5);
    let above = y + camera.eye_time.y - cell.y;
    let right = normalize(camera.right.xyz);
    var offset = 0.08 + 0.84 * random.xy;
    var vertical = vec3f(-0.15, 1., -0.05) * (0.117 + 0.104 * random.y);
    var width = 0.006 + 0.005 * random.x;
    var tint = vec3f(0.75,0.89,1.);
    var opacity = 0.48;
    if snow {
        let wave = 6.2831853 * (random.y + turn * (213. + floor(150. * random.z)));
        // A flake may waft within its column but never through an eave.
        offset = 0.19 + 0.62 * random.xy + 0.117 * vec2f(sin(wave), cos(wave));
        width = 0.013 + 0.027 * random.z;
        vertical = normalize(camera.up.xyz) * width;
        tint = vec3f(0.94,0.98,1.);
        opacity = 0.90;
    }
    let xz = cell.xz + offset - camera.eye_time.xz;
    let ray = vec3f(xz.x, y, xz.y);
    let d = length(ray);
    let range = smoothstep(0.55,1.7,d) * (1. - smoothstep(7.,12.,d));
    let fade = (1. - smoothstep(6.,8.,abs(y))) * smoothstep(0.,0.24,above);
    let light = mix(vec3f(0.45,0.54,0.73),vec3f(1.),camera.cycle.w);
    var pos = ray + corner.x * right * max(width, 0.0016*d) + corner.y * vertical;
    pos.y = max(pos.y, cell.y - camera.eye_time.y);
    var out: PrecipitationOut;
    out.clip = camera.view_proj * vec4f(pos, 1.);
    out.uv = corner;
    out.tint = vec4f(tint * light, opacity * min(1., precipitation) * range * fade);
    return out;
}

@fragment
fn precipitation_fragment(in: PrecipitationOut) -> @location(0) vec4f {
    let alpha = 1. - smoothstep(0.23,1.,dot(in.uv,in.uv));
    return vec4f(in.tint.rgb, in.tint.a * alpha);
}
