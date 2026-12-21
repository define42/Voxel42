#[cfg(target_arch = "wasm32")]
mod game;
#[cfg(any(test, target_arch = "wasm32"))]
mod lighting;
#[cfg(any(test, target_arch = "wasm32"))]
mod mesh;
#[cfg(any(test, target_arch = "wasm32"))]
mod pbr;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(any(test, target_arch = "wasm32"))]
mod stream;
#[cfg(any(test, target_arch = "wasm32"))]
mod texture;

#[cfg(test)]
mod tests {
    #[test]
    fn validates_shader() {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        let source = include_str!("voxel.wgsl");
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        assert_eq!(super::mesh::sky().len(), 3);
    }
}
