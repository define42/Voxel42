#[cfg(any(test, target_arch = "wasm32"))]
mod biomes;
#[cfg(any(test, target_arch = "wasm32"))]
mod cascade;
#[cfg(target_arch = "wasm32")]
mod game;
#[cfg(any(test, target_arch = "wasm32"))]
mod horizon;
#[cfg(any(test, target_arch = "wasm32"))]
mod lighting;
#[cfg(any(test, target_arch = "wasm32"))]
mod mesh;
#[cfg(any(test, target_arch = "wasm32"))]
mod occlusion;
#[cfg(any(test, target_arch = "wasm32"))]
mod pbr;
#[cfg(any(test, target_arch = "wasm32"))]
mod precipitation;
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

// Camera in voxel.wgsl, including the atmosphere, cascade transforms and ranges.
#[cfg(any(test, target_arch = "wasm32"))]
const CAMERA_ROWS: usize = 17 + cascade::COUNT * 4 + 1;

#[cfg(any(test, target_arch = "wasm32"))]
const WORLD_SHADER: &str = concat!(
    include_str!("voxel.wgsl"),
    "\n",
    include_str!("renderer/surfaces.wgsl"),
    "\n",
    include_str!("renderer/canopy.wgsl"),
    "\n",
    include_str!("renderer/grass.wgsl"),
    "\n",
    include_str!("renderer/finishes.wgsl"),
    "\n",
    include_str!("renderer/crystal.wgsl"),
    "\n",
    include_str!("renderer/sky.wgsl"),
    "\n",
    include_str!("renderer/air.wgsl"),
    "\n",
    include_str!("renderer/distant.wgsl"),
    "\n",
    include_str!("renderer/water.wgsl"),
    "\n",
    include_str!("renderer/precipitation.wgsl")
);

#[cfg(test)]
mod tests {
    #[test]
    fn camera_uniform_matches_world_shader() {
        let module = naga::front::wgsl::parse_str(super::WORLD_SHADER).unwrap();
        let camera = module
            .global_variables
            .iter()
            .find(|(_, var)| {
                var.binding
                    == Some(naga::ResourceBinding {
                        group: 0,
                        binding: 0,
                    })
            })
            .unwrap()
            .1;
        let naga::TypeInner::Struct { span, .. } = module.types[camera.ty].inner else {
            panic!("Expected a camera uniform struct");
        };
        assert_eq!(span as usize, super::CAMERA_ROWS * 16);
    }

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
    }

    #[test]
    fn only_plant_cutouts_can_discard_in_the_opaque_pass() {
        use naga::valid::{Capabilities, ValidationFlags, Validator};
        let module = naga::front::wgsl::parse_str(super::WORLD_SHADER).unwrap();
        let info = Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .unwrap();
        // Check the entire call graph. A discard in a shared helper can
        // inhibit early depth rejection for every pixel of terrain and sky.
        for name in ["fragment", "sky_fragment", "plant_fragment"] {
            let index = module
                .entry_points
                .iter()
                .position(|entry| entry.name == name)
                .unwrap();
            assert_eq!(
                info.get_entry_point(index).may_kill,
                name == "plant_fragment",
                "{name}"
            );
        }
    }
}
