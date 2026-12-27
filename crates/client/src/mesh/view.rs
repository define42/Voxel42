//! CPU culling in camera-relative space. The GPU uses the same translated
//! positions, keeping terrain stable far from the origin.
use super::Vertex;
use glam::{Mat4, Vec3, Vec4};
use voxel42_world::player::Position;

#[derive(Clone, Copy)]
pub struct Bounds {
    center: Vec3,
    extent: Vec3,
    underside: bool,
}

impl Bounds {
    #[cfg(target_arch = "wasm32")]
    pub fn translated(self, offset: Vec3) -> (Vec3, Vec3) {
        let center = self.center + offset;
        (center - self.extent, center + self.extent)
    }

    pub fn cube(size: f32) -> Self {
        Self {
            center: Vec3::splat(size * 0.5),
            extent: Vec3::splat(size * 0.5),
            underside: false,
        }
    }

    pub fn from_vertices(vertices: &[Vertex]) -> Self {
        let mut min = Vec3::splat(f32::MAX);
        let mut max = -min;
        for vertex in vertices {
            let p = Vec3::from_array(vertex.position);
            min = min.min(p);
            max = max.max(p);
        }
        Self {
            center: (min + max) * 0.5,
            // Include the movement of windblown plants.
            extent: (max - min) * 0.5 + 0.125,
            // A rotated block can show its bottom texture on any world face.
            underside: vertices.iter().all(|v| v.light[3] & 8 != 0),
        }
    }
}

pub struct View {
    eye: Position,
    radius: f32,
    planes: [Vec4; 6],
}

impl View {
    pub fn new(eye: Position, clip: Mat4, radius: f32) -> Self {
        let [x, y, z, w] = clip.transpose().to_cols_array_2d().map(Vec4::from_array);
        // wgpu clip space: -w <= x,y <= w and 0 <= z <= w.
        Self {
            eye,
            radius,
            planes: [w + x, w - x, w + y, w - y, z, w - z],
        }
    }

    /// Return the sorting distance and the exact same offset the GPU will use.
    /// Rebasing on the eye's integer block keeps common chunk edges bit-identical.
    pub fn visible(&self, bounds: Bounds, origin: Position) -> Option<(f32, Vec3)> {
        let offset = origin.relative_to(self.eye.block);
        self.visible_at(bounds, offset).map(|d| (d, offset))
    }

    // The distant pass shares the four side planes with the main view.
    // Its separate depth mapping extends beyond the regular far plane.
    pub fn distant(&self, origin: glam::I64Vec3, min: Vec3, max: Vec3) -> bool {
        let offset = origin.saturating_sub(self.eye.block).as_vec3() - self.eye.offset;
        self.planes[..4].iter().all(|plane| {
            let n = plane.truncate();
            let corner = Vec3::select(n.cmpge(Vec3::ZERO), max, min);
            n.dot(corner + offset) + plane.w >= 0.
        })
    }

    /// Camera-relative offsets let plant instances share their chunk's
    /// integer subtraction even near the limits of 64-bit addresses.
    pub fn visible_at(&self, bounds: Bounds, offset: Vec3) -> Option<f32> {
        let center = bounds.center + offset - self.eye.offset;
        if bounds.underside && center.y + bounds.extent.y < 0. {
            return None;
        }
        let nearest = (center.abs() - bounds.extent).max(Vec3::ZERO);
        if nearest.with_y(0.).length_squared() > self.radius * self.radius {
            return None;
        }
        for plane in self.planes {
            let normal = plane.truncate();
            if normal.dot(center) + plane.w + normal.abs().dot(bounds.extent) < 0. {
                return None;
            }
        }
        Some(nearest.length_squared())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{I64Vec3, i64vec3, vec3};

    fn at(block: I64Vec3) -> Position {
        Position {
            block,
            offset: Vec3::ZERO,
        }
    }

    #[test]
    fn plant_only_chunks_cull_at_the_chunk_and_cell_levels() {
        let eye = at(i64vec3(1 << 60, 16, -(1 << 60)));
        let view = View::new(eye, Mat4::perspective_rh(1.2, 1.5, 0.04, 100.), 32.);
        let chunk = at(eye.block + i64vec3(0, 0, -16));
        let (_, offset) = view.visible(Bounds::cube(16.), chunk).unwrap();
        let cell = Bounds::cube(1.);
        assert!(view.visible_at(cell, offset + vec3(1., 0., 1.)).is_some());
        assert!(view.visible_at(cell, offset + vec3(15., 0., 15.)).is_none());
        assert!(view.visible_at(cell, offset - Vec3::Z * 18.).is_none());
    }

    #[test]
    fn clips_against_all_six_planes_but_retains_intersecting_geometry() {
        let eye = at(i64vec3(-(1_i64 << 60), 8, 1_i64 << 60));
        let proj = Mat4::perspective_rh(90_f32.to_radians(), 1., 0.04, 100.);
        let view = View::new(eye, proj, 128.);
        let visible = |p: Vec3| {
            view.visible(
                Bounds {
                    center: p,
                    extent: Vec3::ONE,
                    underside: false,
                },
                eye,
            )
            .is_some()
        };
        let front = vec3(0., 0., -16.);
        assert!(visible(front));
        for dir in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
            assert!(visible(front + dir * 17.));
            assert!(!visible(front + dir * 19.));
        }
        assert!(!visible(Vec3::Z));
        assert!(!visible(Vec3::NEG_Z * 102.));
        assert!(visible(Vec3::ZERO));
    }

    #[test]
    fn underside_meshes_are_visible_only_from_below() {
        use crate::mesh;
        use voxel42_world::{Block, World};

        let clip = Mat4::perspective_rh(1.2, 1.5, 0.04, 200.);
        let origin = at(I64Vec3::NEG_Z * 16);
        let above = View::new(at(I64Vec3::Y * 2), clip, 32.);
        let below = View::new(at(I64Vec3::NEG_Y), clip, 32.);
        let mut world = World::default();
        // A half roll puts the block's local top texture on its underside.
        world.set(I64Vec3::ZERO, Block::new(Block::WOOD.id(), 0, 2).unwrap());
        let vertices = mesh::build(&world, I64Vec3::ZERO);
        for quad in vertices.as_chunks::<4>().0 {
            let bounds = Bounds::from_vertices(quad);
            let down = quad.iter().all(|v| v.position[1] == 0.);
            assert_eq!(down, quad[0].face() == 0);
            assert_eq!(above.visible(bounds, origin).is_none(), down);
            assert!(below.visible(bounds, origin).is_some());
        }
    }

    #[test]
    fn horizontal_radius_accepts_near_edge_of_a_partial_column() {
        let clip = Mat4::perspective_rh(1.2, 1.5, 0.04, 200.);
        let origin = at(I64Vec3::ZERO);
        let view = View::new(origin, clip, 32.);
        let near = Bounds::from_vertices(&[Vertex::new(vec3(0., 0., -32.), [0; 4], Vec3::ONE)]);
        assert!(view.visible(near, origin).is_some());
        assert!(
            view.visible(
                Bounds {
                    center: vec3(0., 0., -36.),
                    ..near
                },
                origin
            )
            .is_none()
        );
    }

    #[test]
    fn rebasing_preserves_seams_and_subblock_motion_beyond_double_precision() {
        let clip = Mat4::perspective_rh(1.2, 1.5, 0.04, 200.);
        let far = i64::MAX - 4095;
        let left = at(i64vec3(far - 16, -32768, -far));
        let right = at(left.block + I64Vec3::X * 16);
        let bounds = Bounds {
            center: Vec3::splat(8.),
            extent: Vec3::splat(8.),
            underside: false,
        };
        for x in [15, 16] {
            let eye = Position {
                block: left.block + i64vec3(x, 8, 32),
                offset: vec3(0.75, 0.62, 0.25),
            };
            let view = View::new(eye, clip, 32.);
            let (_, a) = view.visible(bounds, left).unwrap();
            let (_, b) = view.visible(bounds, right).unwrap();
            assert_eq!(a + Vec3::X * 16., b);
            assert_eq!(b.x - eye.offset.x, (16 - x) as f32 - 0.75);
            let remote = Position {
                block: left.block + i64vec3(16, 8, 16),
                offset: Vec3::X * 0.375,
            };
            let (_, offset) = view.visible(bounds, remote).unwrap();
            assert_eq!(offset.x, b.x + 0.375);
            assert!(view.visible(bounds, at(-left.block)).is_none());
        }
    }
}
