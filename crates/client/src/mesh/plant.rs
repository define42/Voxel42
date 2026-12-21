//! Shared plant meshes. Every species is modelled in blocks, with its roots
//! at the origin. Both detail levels use the same growth and selection bounds.
use super::{Vertex, texture};
use glam::{Vec3, vec3};
use std::f32::consts::TAU;
use voxel42_world::Block;

mod bush;
mod flower;
mod grass;
mod mushroom;
mod wheat;

const ROOT: Vec3 = vec3(0.5, 0., 0.5);
const MAPPING: i8 = 27;

// Ground-dependent appearances reuse the plant's growth, harvest and
// collision data. Store them once after the ordinary garden models.
pub(super) const VARIANTS: [(Block, Block); 3] = [
    (Block::LONG_GRASS, Block::MUD),
    (Block::LONG_GRASS, Block::DRY_GRASS),
    (Block::BUSH, Block::DRY_GRASS),
];

pub(super) fn appearances() -> impl Iterator<Item = (Block, Block)> {
    Block::PLANTS
        .into_iter()
        .map(|kind| (kind, Block::GRASS))
        .chain(VARIANTS)
}

struct Model {
    vertices: Vec<Vertex>,
    scale: Vec3,
    height: f32,
    row: i8,
    simplified: bool,
}

/// Called once per species, stage and detail level, independently of the
/// number of plants on screen. Rotation and wind are applied per instance.
pub(super) fn build(b: Block, ground: Block, simplified: bool) -> Vec<Vertex> {
    let full = Block::new(b.id(), 3, 0).unwrap();
    let w = b.plant_radius() / full.plant_radius();
    let mut m = Model {
        vertices: Vec::new(),
        scale: vec3(w, b.plant_height() / full.plant_height(), w),
        height: full.plant_height(),
        row: texture::atlas_row(b),
        simplified,
    };
    let stage = b.state();
    match b.kind() {
        Block::FLOWER => flower::model(&mut m, stage),
        Block::MUSHROOM => mushroom::model(&mut m, stage),
        Block::BUSH if ground == Block::DRY_GRASS => bush::scrub(&mut m, stage),
        Block::BUSH => bush::model(&mut m, stage),
        Block::CROP => wheat::model(&mut m, stage),
        Block::LONG_GRASS if ground == Block::MUD => grass::reeds(&mut m, stage),
        Block::LONG_GRASS => grass::model(&mut m, stage, ground == Block::DRY_GRASS),
        _ => unreachable!("expected a plant"),
    }
    m.vertices
}

fn radial(angle: f32) -> Vec3 {
    vec3(angle.cos(), 0., angle.sin())
}

fn angle(i: usize, sides: usize) -> f32 {
    TAU * (i % sides) as f32 / sides as f32
}

impl Model {
    fn face(&mut self, verts: [Vec3; 4], normal: Vec3, color: u32) {
        let n = normal.normalize_or_zero();
        // A little more skylight reaches upward-facing leaves. Directional
        // lighting is evaluated after the plant turns and bends in the breeze.
        let light = 0.94 + 0.10 * n.y.max(0.);
        let rgb = vec3(
            (color >> 16) as f32,
            ((color >> 8) & 255) as f32,
            (color & 255) as f32,
        ) / 255.;
        for v in verts {
            // The denser lower leaves shade the stems at every growth stage.
            let y = v.y / self.height;
            let ao = (0.61 + 0.39 * (y * 3.2).min(1.)) * (0.94 + y * 0.09);
            self.vertices.push(Vertex::new(
                ROOT + v * self.scale,
                [0, 0, MAPPING * 4, self.row],
                rgb * light * ao,
            ));
        }
    }

    // Leaves are visible from both sides. Light the upward side of the fold.
    fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3, color: u32) {
        let n = (c - a).cross(d - b);
        self.face([a, b, c, d], if n.y < 0. { -n } else { n }, color);
    }

    fn tube(&mut self, a: Vec3, b: Vec3, r0: f32, r1: f32, sides: usize, color: u32) {
        let (u, v) = (b - a).normalize().any_orthonormal_pair();
        let point = |i| {
            let (s, c) = angle(i, sides).sin_cos();
            u * c + v * s
        };
        // At ground level every point on the base should touch the soil.
        let root = |d: Vec3| {
            if a.y == 0. {
                a + d.with_y(0.) * r0
            } else {
                a + d * r0
            }
        };
        for i in 0..sides {
            let (j, k) = (point(i), point(i + 1));
            self.face([root(j), root(k), b + k * r1, b + j * r1], j + k, color);
        }
    }

    // Join opposite tips across the waist of a single ring. This takes
    // just one quad per side for small fruit, buds and distant foliage.
    fn diamond(&mut self, center: Vec3, radii: Vec3, sides: usize, color: u32) {
        let tip = Vec3::Y * radii.y;
        for i in 0..sides {
            let a = radial(angle(i, sides));
            let b = radial(angle(i + 1, sides));
            self.face(
                [
                    center + a * radii,
                    center + tip,
                    center + b * radii,
                    center - tip,
                ],
                a + b + Vec3::Y,
                color,
            );
        }
    }

    // Use even sides so adjacent pairs of cap triangles share a quad.
    fn orb(&mut self, center: Vec3, radii: Vec3, sides: usize, color: u32) {
        debug_assert!(sides.is_multiple_of(2));
        for sign in [-1., 1.] {
            let tip = center + Vec3::Y * radii.y * sign;
            let waist = |i| center + radii * radial(angle(i, sides));
            let shoulder = |i| {
                center
                    + radii
                        * (radial(angle(i, sides)) + Vec3::Y * sign)
                        * std::f32::consts::FRAC_1_SQRT_2
            };
            for i in 0..sides {
                let p = [waist(i), waist(i + 1), shoulder(i + 1), shoulder(i)];
                let n = (p[0] + p[2] - 2. * center) / (radii * radii);
                self.face(p, n, color);
            }
            for i in (0..sides).step_by(2) {
                let n = (tip + shoulder(i + 1) - 2. * center) / (radii * radii);
                self.face(
                    [tip, shoulder(i), shoulder(i + 1), shoulder(i + 2)],
                    n,
                    color,
                );
            }
        }
    }

    fn leaf(&mut self, base: Vec3, tip: Vec3, width: f32, color: u32) {
        let side = (tip - base).cross(Vec3::Y).normalize() * width;
        let mid = base.lerp(tip, 0.48);
        if self.simplified {
            self.quad(base, mid + side, tip, mid - side, color);
            return;
        }
        let ridge = mid + Vec3::Y * width * 0.76;
        let edge = base.lerp(tip, 0.32) + Vec3::Y * width * 0.25;
        let far = base.lerp(tip, 0.70) + Vec3::Y * width * 0.23;
        for d in [side, -side] {
            self.quad(base, edge + d, far + d * 0.8, ridge, color);
        }
        self.quad(ridge, far + side * 0.8, tip, far - side * 0.8, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_levels_stay_rooted_and_inside_the_hit_box_at_any_yaw() {
        for (kind, ground) in appearances() {
            for stage in 0..=3 {
                let b = Block::new(kind.id(), stage, 0).unwrap();
                for simplified in [false, true] {
                    let vertices = build(b, ground, simplified);
                    let mut top = 0f32;
                    let mut bottom = 1f32;
                    for v in vertices {
                        let p = Vec3::from_array(v.position) - ROOT;
                        assert!(p.is_finite());
                        // A radial bound also holds when the shader turns the model.
                        assert!(p.with_y(0.).length() <= b.plant_radius());
                        top = top.max(p.y);
                        bottom = bottom.min(p.y);
                    }
                    assert_eq!(bottom, 0.);
                    assert!((0.89 * b.plant_height()..=b.plant_height()).contains(&top));
                }
            }
        }
    }

    #[test]
    fn every_quad_draws_two_triangles_within_the_model_budget() {
        for (kind, ground) in appearances() {
            for stage in 0..=3 {
                let b = Block::new(kind.id(), stage, 0).unwrap();
                let near = build(b, ground, false);
                let medium = build(b, ground, true);
                let grass = kind == Block::LONG_GRASS;
                assert!(near.len() <= 4 * if grass { 35 } else { 350 });
                assert!(medium.len() <= 4 * if grass { 12 } else { 40 });
                assert!(medium.len() < near.len());
                for model in [near, medium] {
                    let (quads, tail) = model.as_chunks::<4>();
                    assert!(tail.is_empty());
                    for quad in quads {
                        let [a, b, c, d] = quad.map(|v| Vec3::from_array(v.position));
                        for (v, w) in [(b, c), (c, d)] {
                            assert!((v - a).cross(w - a).length() > 1e-6);
                        }
                    }
                }
            }
        }
    }
}
