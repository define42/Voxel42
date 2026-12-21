// Linear radiance shared by the distant terrain, the open sky and reflected
// rays. Keep the low-frequency horizon free of stars, clouds and solar glare.
fn air_horizon(ray: vec3f) -> vec3f {
    let sun = camera.cycle.xyz;
    let sunward = 0.5 + 0.5 * dot(ray, sun);
    let dawn = mix(vec3f(0.46,0.22,0.47), vec3f(1.34,0.56,0.22), sunward * sunward);
    let day = mix(dawn, vec3f(0.58,0.77,1.04), smoothstep(0.10,0.63,sun.y));
    return mix(vec3f(0.071,0.060,0.17), day, camera.cycle.w);
}

fn clear_day(ray: vec3f, mu: f32, high: f32) -> vec3f {
    // Approximate a curved atmosphere with a finite grazing path. Short
    // wavelengths scatter most, leaving a warm direct beam at low elevations.
    let up = max(ray.y, 0.);
    let view_mass = inverseSqrt(up * up + 0.017);
    let altitude = max(camera.cycle.y, 0.);
    let sun_mass = inverseSqrt(altitude * altitude + 0.003);
    let molecules = vec3f(0.038,0.104,0.252);
    let aerosol = 0.014;
    let extinction = molecules + aerosol;
    let intercepted = 1. - exp(-extinction * view_mass);
    let beam = exp(-extinction * (0.72 * sun_mass));

    // Rayleigh and forward-peaked Henyey-Greenstein phase functions, both
    // normalized to a mean of one. Use the same optical path for both.
    let rayleigh = 0.75 * (1. + mu * mu);
    let g = 0.78;
    let inv = inverseSqrt(1. + g * g - 2. * g * mu);
    let mie = (1. - g * g) * inv * inv * inv;
    let scatter = intercepted * (molecules * rayleigh + aerosol * mie) / extinction;
    // High air still catches blue light when the lower sky turns rose.
    let twilight = mix(vec3f(0.055,0.036,0.16), vec3f(0.51,0.105,0.16),
                       exp(-8. * (up - 0.20) * (up - 0.20)));
    let radiance = scatter * beam * 1.68 + twilight * (1. - high);
    return mix(air_horizon(ray),radiance,smoothstep(0.,0.46,up));
}

fn cloud_layer(ray: vec3f, high: f32, background: vec3f) -> vec3f {
    // Intersect a drifting cloud deck. Blend it into haze near the horizon,
    // where tiny changes of viewing angle cover hundreds of blocks.
    let height = 88. - clamp(camera.air.z,-48.,64.);
    let p = fract((camera.air.xy + ray.xz * (height / ray.y)) / 1024.) * 16.;
    // Integer frequency ratios and periodic lattice corners keep both value
    // and slope continuous when the camera wraps at 1,024 blocks.
    let billow = ground_noise(p + 7.,16.);
    // Drift smaller features at different speeds to reshape each cloud.
    let shear = vec2f(16. * camera.up.w,0.);
    let curl = ground_noise(p * 3. + vec2f(7.,9.) - shear,16.);
    let detail = ground_noise(p * 7. + vec2f(3.,15.) - shear.yx,16.);
    let mass = 0.61 * billow.x + 0.27 * curl.x + 0.12 * detail.x;
    let opacity = smoothstep(0.51,0.608,mass) * smoothstep(0.045,0.22,ray.y);
    if opacity <= 0. { return background; }

    // Reuse the analytic noise gradients to light billows from the side
    // facing the sun or moon. The thickest cores have shaded undersides.
    let gradient = 0.61 * billow.yz + 0.81 * curl.yz + 0.84 * detail.yz;
    let normal = normalize(vec3f(-gradient.x,0.34,-gradient.y));
    let light = camera.sun.xyz;
    let facing = max(dot(normal,light),0.);
    let rim = 1. - smoothstep(0.52,0.69,mass);
    let silver = exp(10. * (dot(ray,light) - 1.));
    let shade = mix(vec3f(0.20,0.085,0.21),vec3f(0.35,0.47,0.68),high);
    let lit = mix(vec3f(1.55,0.66,0.30),vec3f(1.31,1.33,1.32),high);
    let sunlight = mix(shade,lit,0.13 + 0.50 * facing + 0.44 * rim)
                 + lit * silver * (0.19 + 1.8 * rim);
    let moonlight = vec3f(0.048,0.073,0.16) * (0.23 + 0.49 * facing + rim * (0.43 + silver));
    return mix(background,mix(moonlight,sunlight,camera.cycle.w),opacity * 0.94);
}

fn sky(ray: vec3f) -> vec3f {
    let sun = camera.cycle.xyz;
    let daylight = camera.cycle.w;
    let high = smoothstep(0.10,0.63,sun.y);
    let q = floor(ray * 170.) / 170.;
    var c = vec3f(0.);
    if daylight < 1. { c = night_sky(ray,q); }
    if daylight > 0. {
        let mu = clamp(dot(ray,sun),-1.,1.);
        var day = clear_day(ray,mu,high);
        day += mix(vec3f(1.40,0.61,0.22),vec3f(0.78,0.83,0.90),high) * exp(22. * (mu - 1.));
        if distance(q,sun) < 0.071 && ray.y > -0.02 {
            day = mix(vec3f(8.,5.6,2.8),vec3f(9.,8.7,8.1),high);
        }
        c = mix(c,day,daylight);
    }
    if ray.y > 0.045 { c = cloud_layer(ray,high,c); }
    return c;
}
