// The same world shader is used for the integration pass, opaque geometry
// and water. Only the latter two entry points sample the integrated light.
@group(0) @binding(8) var sunlit_air: texture_2d<f32>;
@group(0) @binding(9) var air_filter: sampler;

struct AirVertex {
    @builtin(position) clip: vec4f,
    @location(0) ray: vec3f,
}

@vertex
fn air_vertex(@builtin(vertex_index) i: u32) -> AirVertex {
    let xy = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2. - 1.;
    let ray = camera.front.xyz + xy.x * camera.right.xyz + xy.y * camera.up.xyz;
    // The same triangle fills uncovered pixels at the far plane in the sky pass.
    return AirVertex(vec4f(xy,1.,1.),ray);
}

// A low mist layer thins with altitude, leaving a little suspended haze.
fn air_density(height: f32) -> f32 {
    return 0.18 + 0.82 * exp2(-max(height - 6.,0.) / 26.);
}

const air_start = vec4f(0.,4.,10.,19.);
const air_length = vec4f(4.,6.,9.,13.);

@fragment
fn air_fragment(in: AirVertex) -> @location(0) vec4f {
    let ray = normalize(in.ray);
    // Stratify the samples, with a fixed offset per ray to soften the steps
    // of a moving shadow without adding frame-to-frame noise.
    let jitter = fract(52.982 * fract(dot(in.clip.xy,vec2f(0.06711056,0.00583715))));
    var result = vec4f(0.);
    for (var band = 0u; band < 4u; band++) {
        var energy = 0.;
        for (var i = 0u; i < 8u; i++) {
            let d = air_start[band] + air_length[band] * ((f32(i)+jitter) / 8.);
            let p = camera.eye_time.xyz + ray * d;
            let cascade = select(select(0u,1u,d >= camera.shadow_ranges.x),2u,d >= camera.shadow_ranges.y);
            let clip = camera.shadow_vp[cascade] * vec4f(p,1.);
            let uv = clip.xy * vec2f(0.5,-0.5) + 0.5;
            let atlas_uv = (vec2f(f32(cascade),0.) + uv) / vec2f(3.,1.);
            let visible = textureSampleCompareLevel(shadow_map,shadow_filter,atlas_uv,clip.z);
            let density = air_density(camera.air.z + ray.y*d);
            energy += visible * density * exp(-0.035*d);
        }
        result[band] = energy * 0.125;
    }
    return result;
}

// Integrate only as far as the visible surface. No full-resolution depth
// sampling or screen-space blur across a foreground silhouette is needed.
fn light_shafts(ray: vec3f, dist: f32) -> vec3f {
    if camera.air.w < 0.5 { return vec3f(0.); }
    let clip = camera.view_proj * vec4f(ray,0.);
    let uv = clip.xy / clip.w * vec2f(0.5,-0.5) + 0.5;
    let light = textureSampleLevel(sunlit_air,air_filter,uv,0.);
    let lengths = clamp(vec4f(dist) - air_start,vec4f(0.),air_length);
    let path = dot(light,lengths) * smoothstep(0.,0.65,camera.phase.w);
    // Forward scattering by suspended droplets. The moon uses the same
    // geometry with cooler, much weaker illumination.
    let mu = clamp(dot(ray,camera.sun.xyz),-1.,1.);
    let g = 0.81;
    let inv = inverseSqrt(1.+g*g-2.*g*mu);
    let phase = (1.-g*g)*inv*inv*inv;
    let high = smoothstep(0.08,0.65,camera.sun.y);
    let warm = mix(vec3f(1.,0.52,0.21),vec3f(1.,0.95,0.84),high);
    let tint = mix(vec3f(0.41,0.64,1.),warm,camera.cycle.w);
    return tint * direct_power() * (0.0005 + 0.0018*phase) * path;
}

fn aerial(color: vec3f, ray: vec3f, dist: f32) -> vec3f {
    if camera.right.w > 0.5 { return color; }
    if camera.show_fog < 0.5 { return color + light_shafts(ray,dist); }
    // Approximate optical depth through the height-varying air column.
    let open = smoothstep(0.,0.9,camera.phase.w);
    let step_y = ray.y * dist * 0.5;
    let density = (air_density(camera.air.z) + 4.*air_density(camera.air.z + step_y)
                   + air_density(camera.air.z + step_y*2.)) / 6.;
    // Precipitation hangs in the air even on ridges. Fog pools in valleys.
    // Exclude the first few blocks and sheltered spaces from weather haze.
    let w = camera.weather;
    let extinction = (0.016*w.y + 0.027*w.z) * mix(0.62,1.,density) + 0.068*w.w*density;
    let local = select(dist,min(dist,20.),camera.horizon > 0.);
    var optical = max(local-3.,0.) * mix(0.009,0.023,smoothstep(5.,54.,local));
    // Keep local contrast. Over long sightlines use a thin background haze
    // plus a denser foreground layer, without weakening rain or mist.
    if camera.horizon > 0. && dist > 20. {
        let tail = dist - local;
        optical += 0.55*(1.-exp(-0.020*tail)) + 0.0024*tail;
    }
    let depth = optical * density + max(dist-3.,0.) * extinction * open;
    let haze = mix(vec3f(0.0003,0.0006,0.0024),air_horizon(ray),open);
    var result = mix(haze,color,exp(-depth));
    // Match the exact background before the final visible columns end.
    let edge = smoothstep(0.70,0.98,length(ray.xz)*dist / max(camera.selected.w,camera.horizon));
    if edge > 0. { result = mix(result,mix(haze,sky(ray),open),edge); }
    return result + light_shafts(ray,dist);
}
