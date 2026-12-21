//! CPU culling in camera-relative space. The GPU uses the same translated
//! positions, keeping terrain stable far from the origin.
use super::Vertex;
use glam::{Mat4, Vec3, Vec4};

#[derive(Clone, Copy)]
pub struct Bounds {
    center: Vec3,
    extent: Vec3,
    underside: bool,
}

impl Bounds {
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
            // Include the movement of windblown plants and rounding at large coordinates.
            extent: (max - min) * 0.5 + 0.125,
            // Most deep chunks expose only the bottom of the landscape. Atlas
            // column 2 is reserved for downward-facing block faces.
            underside: vertices
                .iter()
                .all(|v| v.material[2] == 2 && v.material[3] > 0),
        }
    }
}

pub struct View {
    eye: Vec3,
    radius: f32,
    planes: [Vec4; 6],
}

impl View {
    pub fn new(eye: Vec3, clip: Mat4, radius: f32) -> Self {
        let [x, y, z, w] = clip.transpose().to_cols_array_2d().map(Vec4::from_array);
        // wgpu clip space: -w <= x,y <= w and 0 <= z <= w.
        Self {
            eye,
            radius,
            planes: [w + x, w - x, w + y, w - y, z, w - z],
        }
    }

    /// Nearest distance squared for front-to-back sorting, or None if hidden.
    pub fn visible(&self, bounds: Bounds) -> Option<f32> {
        let center = bounds.center - self.eye;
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
    use glam::vec3;

    #[test]
    fn clips_against_all_six_planes_but_retains_intersecting_geometry() {
        let eye = vec3(-125_000., 8., 135_000.);
        let proj = Mat4::perspective_rh(90_f32.to_radians(), 1., 0.04, 100.);
        let view = View::new(eye, proj, 128.);
        let visible = |p: Vec3| {
            view.visible(Bounds {
                center: eye + p,
                extent: Vec3::ONE,
                underside: false,
            })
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
        let clip = Mat4::perspective_rh(1.2, 1.5, 0.04, 200.);
        let bounds =
            Bounds::from_vertices(&[Vertex::new(vec3(0., 0., -16.), [1, 1, 2, 2], Vec3::ONE)]);
        assert!(View::new(Vec3::Y, clip, 32.).visible(bounds).is_none());
        assert!(View::new(Vec3::NEG_Y, clip, 32.).visible(bounds).is_some());
    }

    #[test]
    fn horizontal_radius_accepts_near_edge_of_a_partial_column() {
        let clip = Mat4::perspective_rh(1.2, 1.5, 0.04, 200.);
        let view = View::new(Vec3::ZERO, clip, 32.);
        let near = Bounds::from_vertices(&[Vertex::new(vec3(0., 0., -32.), [0; 4], Vec3::ONE)]);
        assert!(view.visible(near).is_some());
        assert!(
            view.visible(Bounds {
                center: vec3(0., 0., -36.),
                ..near
            })
            .is_none()
        );
    }
}
