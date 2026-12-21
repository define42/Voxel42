// Each instance carries the batch origin relative to the integer eye and
// the cascade index. Geometry is already clipped and folded by the mesher.
@group(0) @binding(0) var<uniform> light_view: array<mat4x4f, 3>;

@vertex
fn shadow(@location(0) position: vec3f, @location(1) origin: vec4f) -> @builtin(position) vec4f {
    return light_view[u32(origin.w)] * vec4f(position + origin.xyz, 1.);
}
