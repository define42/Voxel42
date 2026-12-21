//! Sun-space orthographic projections. Each map surrounds the camera in all
//! directions, so rotating the view never moves the shadow texel grid.
use glam::{I64Vec3, Mat4, Vec3};

pub const COUNT: usize = 3;
pub const TILE: u32 = 512;
pub type Uniforms = [[f32; 4]; COUNT * 4 + 1];

pub struct Cascades {
    pub clips: [Mat4; COUNT],
    splits: [f32; COUNT],
}

// Project the integer origin onto one shadow texture axis, keeping only
// the signed fractional texel. Fixed-point wrapping arithmetic preserves
// the phase even when the origin is too large for adjacent f64 coordinates.
// Adding this translation cancels the subtexel part of a camera rebase.
fn texel_phase(origin: I64Vec3, axis: Vec3) -> f32 {
    const HALF_TILE: f32 = TILE as f32 / 2.;
    const UNIT: f32 = (1_u64 << 32) as f32;
    let mut phase = 0_i32;
    for (block, component) in origin.to_array().into_iter().zip(axis.to_array()) {
        let step = (component * HALF_TILE * UNIT) as i64 as i32;
        phase = phase.wrapping_add(step.wrapping_mul(block as i32));
    }
    phase as f32 / (UNIT * HALF_TILE)
}

impl Cascades {
    pub fn new(origin: I64Vec3, sun: Vec3, radius: f32) -> Self {
        let sun = sun.normalize_or(Vec3::Y);
        let up = if sun.y.abs() < 0.999 {
            Vec3::Y
        } else {
            Vec3::Z
        };
        let light = Mat4::look_to_rh(Vec3::ZERO, -sun, up);
        let splits = [10., (radius * 0.5 + 4.).clamp(20., 32.), radius.min(96.)];
        let clips = splits.map(|split| {
            // Reserve room for fractional eye movement and texel snapping.
            // Depth extends well beyond the receiver region toward the sun
            // to include high and off-screen occluders. Smaller z is nearer it.
            let r = split + 2.;
            let mut clip = Mat4::orthographic_rh(-r, r, -r, r, -256., 256.) * light;
            clip.w_axis.x = texel_phase(origin, clip.row(0).truncate());
            clip.w_axis.y = texel_phase(origin, clip.row(1).truncate());
            clip
        });
        Self { clips, splits }
    }

    /// The depth pass consumes just the matrices. The world shader also
    /// needs the receiver radii and the width of one texel within a tile.
    pub fn uniforms(&self) -> Uniforms {
        let mut data = [[0.; 4]; COUNT * 4 + 1];
        for (columns, clip) in data.as_chunks_mut::<4>().0.iter_mut().zip(self.clips) {
            *columns = clip.to_cols_array_2d();
        }
        let [near, middle, far] = self.splits;
        data[COUNT * 4] = [near, middle, far, 1. / TILE as f32];
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::view::{Bounds, View};
    use glam::{i64vec3, vec3};
    use voxel42_world::player::Position;

    #[test]
    fn projections_cover_overlapping_receiver_ranges_and_sort_toward_the_sun() {
        for sun in [Vec3::Y, vec3(0.085, 0.16, -0.9835).normalize(), Vec3::X] {
            for radius in (32..=128).step_by(16) {
                let maps = Cascades::new(i64vec3(-800, 22, 117), sun, radius as f32);
                let data = maps.uniforms();
                let [a, b, c, texel] = data[12];
                assert!(0. < a && a < b && b < c && c <= radius as f32);
                assert_eq!(texel, 1. / 512.);
                for (i, split) in [a, b, c].into_iter().enumerate() {
                    let clip = maps.clips[i];
                    assert_eq!(data[i * 4..i * 4 + 4], clip.to_cols_array_2d());
                    let center = clip.transform_point3(Vec3::ZERO);
                    let caster = clip.transform_point3(sun * 150.);
                    assert!((0.0..center.z).contains(&caster.z));
                    assert!(center.truncate().abs_diff_eq(caster.truncate(), 1e-5));
                    for row in [0, 1] {
                        let axis = clip.row(row).truncate().normalize();
                        for side in [-1., 1.] {
                            let p = axis * (side * split) + Vec3::splat(0.999);
                            let ndc = clip.transform_point3(p);
                            assert!(ndc.truncate().abs().max_element() < 1.);
                            assert!((0.0..1.0).contains(&ndc.z));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn rebasing_keeps_texels_aligned_even_at_extreme_coordinates() {
        let sun = vec3(0.31, 0.87, -0.39);
        let far = i64::MAX - 4095;
        for x in [0, -8192, i64::from(i32::MAX), far, -far] {
            let origin = i64vec3(x, 100, -x);
            let d = i64vec3(3, -1, 7);
            let a = Cascades::new(origin, sun, 128.);
            let b = Cascades::new(origin + d, sun, 128.);
            let p = vec3(0.25, 4.5, 6.123);
            for (old, new) in a.clips.into_iter().zip(b.clips) {
                let delta = old.transform_point3(p) - new.transform_point3(p - d.as_vec3());
                let pixels = delta.truncate() * (TILE as f32 * 0.5);
                assert!(pixels.abs_diff_eq(pixels.round(), 0.0001));
            }
        }
    }

    #[test]
    fn a_caster_outside_the_camera_view_can_reach_the_near_map() {
        let eye = Position::default();
        let sun = vec3(0., 0.5, 1.).normalize();
        let caster = Bounds::cube(1.);
        let offset = sun * 32.;
        let camera = View::new(eye, Mat4::perspective_rh(1.2, 1., 0.04, 100.), 32.);
        assert!(camera.visible_at(caster, offset).is_none());
        let shadow = Cascades::new(eye.block, sun, 32.);
        let view = View::new(eye, shadow.clips[0], f32::INFINITY);
        assert!(view.visible_at(caster, offset).is_some());
        assert!(view.visible_at(caster, offset + Vec3::X * 20.).is_none());
        assert!(view.visible_at(caster, sun * 300.).is_none());
    }
}
