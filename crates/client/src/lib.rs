#[cfg(any(test, target_arch = "wasm32"))]
mod cascade;
#[cfg(target_arch = "wasm32")]
mod game;
#[cfg(any(test, target_arch = "wasm32"))]
mod lighting;
#[cfg(any(test, target_arch = "wasm32"))]
mod mesh;
#[cfg(any(test, target_arch = "wasm32"))]
mod pbr;
#[cfg(any(test, target_arch = "wasm32"))]
mod reflections;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(any(test, target_arch = "wasm32"))]
mod stream;
#[cfg(any(test, target_arch = "wasm32"))]
mod sun;
#[cfg(any(test, target_arch = "wasm32"))]
mod texture;

#[cfg(any(test, target_arch = "wasm32"))]
const WORLD_SHADER: &str = concat!(
    include_str!("voxel.wgsl"),
    "\n",
    include_str!("renderer/water.wgsl")
);

#[cfg(test)]
mod tests {
    #[test]
    fn validates_shader() {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        for source in [
            super::WORLD_SHADER,
            include_str!("renderer/shadow.wgsl"),
            include_str!("renderer/post.wgsl"),
        ] {
            let module = naga::front::wgsl::parse_str(source)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
            Validator::new(ValidationFlags::all(), Capabilities::empty())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        }
        assert_eq!(super::mesh::sky().len(), 3);
    }
}
