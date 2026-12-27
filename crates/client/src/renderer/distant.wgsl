struct HorizonVertex {
    @builtin(position) clip: vec4f,
    @location(0) ray: vec3f,
    @location(1) albedo: vec4f,
    @location(2) @interpolate(flat) tree: f32,
}

@vertex
fn horizon_vertex(@location(0) position: vec3f, @location(1) albedo: vec4f,
                  @location(2) local: vec4i) -> HorizonVertex {
    let xz = (position.xz + camera.horizon_origin) - camera.eye_time.xz;
    var ray = vec3f(xz.x, position.y - camera.air.z, xz.y);
    let d = length(xz);
    if local.w != 0 {
        // Fade all corners about one root to keep the crown level.
        let growth = smoothstep(camera.selected.w,camera.selected.w+20.,d)
                   * (1.-smoothstep(148.,178.,d));
        ray += vec3f(local.xyz) * (0.125*growth);
    } else {
        // Drop the inner lip under the fitted block faces to cover the seam.
        ray.y -= 10.*(1. - smoothstep(camera.selected.w-14.,camera.selected.w,d));
    }
    var clip = camera.view_proj * vec4f(ray,1.);
    // Use the last part of the depth range, ahead of the sky at 1. The
    // projection of the editable world (including water) keeps its original
    // precision. 1/w preserves the ordering of overlapping distant ridges.
    clip.z = 0.999997 * clip.w - 0.006;
    return HorizonVertex(clip,ray,albedo,f32(local.w));
}

@fragment
fn horizon_fragment(in: HorizonVertex) -> OpaquePixel {
    let dx = dpdx(in.ray);
    let dy = dpdy(in.ray);
    let area = cross(dx,dy);
    let n = normalize(select(area,-area,area.y < 0.));
    let radius = length(in.ray.xz);
    if radius < camera.selected.w - 14. || radius > camera.horizon { discard; }
    let ray = normalize(in.ray);
    let daylight = mix(vec3f(0.24,0.33,0.49),vec3f(1.),camera.cycle.w);
    let diffuse = irradiance(n,n,1.,direct_power());
    var color = in.albedo.rgb * pow(daylight,vec3f(2.2)) * diffuse;
    // Reuse the terrain's periodic grain atlas. The sample phase is fixed
    // in the world even when crossing a chunk or rebasing the camera.
    let p = in.ray + camera.eye_time.xyz + camera.phase.xyz;
    let broad = grain_noise((2.*p.xz + vec2f(-p.z,p.x) + p.y*vec2f(1.,-1.))/8. + 7.).x;
    let fine = grain_noise(2.*p.zx + vec2f(-p.x,p.z) + p.y*vec2f(-2.,-3.)).x;
    let footprint = max(length(dx),length(dy));
    let detail = 1. - smoothstep(0.13,0.65,footprint);
    let relief = (0.7*broad-0.35) + (0.45*fine-0.225)*detail;
    if in.tree > 0.5 {
        color *= 0.9 + relief;
    } else {
        // A coarse face spanning a cliff averages exposed soil with grass.
        let rock = 1. - smoothstep(0.52,0.96,n.y);
        color *= mix(vec3f(1.),vec3f(0.8,0.47,0.51),rock);
        color *= 1. + relief * (1. - in.albedo.a);
    }
    // Water is part of the distant mesh. Its grazing reflection needs no
    // additional scene copy, refraction pass or voxel traversal.
    if in.albedo.a > 0. {
        let reflection = air_horizon(reflect(ray,vec3f(0.,1.,0.)));
        color = mix(color,reflection,in.albedo.a*(0.02 + 0.98*fifth(1.-abs(ray.y))));
    }
    return opaque_pixel(color,ray,length(in.ray));
}
