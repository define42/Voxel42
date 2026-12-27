//! Conservative, camera-relative occlusion for terrain. A single rectangle of
//! actual opaque faces must cover the whole candidate. Gaps between separate
//! walls, unmeshed neighbors and partially covered cells never count as cover.
use glam::{I64Vec3, Vec2, Vec3};
use voxel42_world::{Block, SIDE, Shape, World};

const N: usize = SIDE as usize;
type Rows = [u16; N];
const _: () = assert!(N == u16::BITS as usize);

// Each axis uses the next two axes as its local horizontal and vertical.
#[derive(Clone, Copy, Default)]
struct Rect {
    plane: u8,
    u: u8,
    v: u8,
    width: u8,
    height: u8,
}

impl Rect {
    fn area(self) -> usize {
        self.width as usize * self.height as usize
    }

    // ANDing consecutive rows leaves only columns filled on every row.
    fn include(&mut self, plane: usize, rows: Rows) {
        for v in 0..N - 1 {
            let mut common = rows[v];
            for (end, row) in rows.iter().enumerate().skip(v + 1) {
                common &= row;
                if common == 0 {
                    break;
                }
                let height = end + 1 - v;
                let mut runs = common;
                while runs != 0 {
                    let u = runs.trailing_zeros();
                    let width = (runs >> u).trailing_ones();
                    if width >= 2 && width as usize * height > self.area() {
                        *self = Self {
                            plane: plane as u8,
                            u: u as u8,
                            v: v as u8,
                            width: width as u8,
                            height: height as u8,
                        };
                    }
                    // Adding the lowest set bit carries through this entire run.
                    runs &= runs.wrapping_add(1 << u);
                }
            }
        }
    }
}

// One large, hole-free rectangle per face direction, rebuilt with the mesh.
#[derive(Default)]
pub struct Walls([Rect; 6]);

impl Walls {
    pub fn build(world: &World, key: I64Vec3) -> Self {
        let mut walls = Self::default();
        let Some(blocks) = world.chunk_blocks(key) else {
            return walls;
        };
        let stride = [1, N * N, N];
        for axis in 0..3 {
            let normal = I64Vec3::AXES[axis];
            let slice = |chunk: Option<&[Block]>, layer: usize| {
                let mut open = [u16::MAX; N];
                let mut opaque = [0u16; N];
                if let Some(cells) = chunk {
                    for v in 0..N {
                        let start = layer * stride[axis] + v * stride[(axis + 2) % 3];
                        for u in 0..N {
                            let b = cells[start + u * stride[(axis + 1) % 3]];
                            if b.is_solid() {
                                open[v] &= !(1 << u);
                                if b.shape() == Shape::Cube && !b.is_foliage() {
                                    opaque[v] |= 1 << u;
                                }
                            }
                        }
                    }
                }
                (open, opaque)
            };
            // Only count faces exposed by this chunk's mesh. The neighbor
            // supplies the clipping mask, never an occluder of its own.
            let (mut prev_open, _) = slice(world.chunk_blocks(key - normal), N - 1);
            let mut prev_opaque = [0; N];
            for plane in 0..=N {
                let (open, opaque) = if plane == N {
                    (slice(world.chunk_blocks(key + normal), 0).0, [0; N])
                } else {
                    slice(Some(blocks), plane)
                };
                walls.0[2 * axis].include(plane, std::array::from_fn(|i| opaque[i] & prev_open[i]));
                walls.0[2 * axis + 1]
                    .include(plane, std::array::from_fn(|i| prev_opaque[i] & open[i]));
                prev_open = open;
                prev_opaque = opaque;
            }
        }
        walls
    }
}

#[derive(Clone, Copy, Default)]
struct Cover {
    axis: usize,
    sign: f32,
    distance: f32,
    low: Vec2,
    high: Vec2,
    score: f32,
}

const LIMIT: usize = 12;

pub struct Occlusion {
    front: Vec3,
    covers: [Cover; LIMIT],
    len: usize,
}

fn tangent(v: Vec3, axis: usize) -> Vec2 {
    Vec2::new(v[(axis + 1) % 3], v[(axis + 2) % 3])
}

impl Occlusion {
    pub fn new(front: Vec3) -> Self {
        Self {
            front,
            covers: [Cover::default(); LIMIT],
            len: 0,
        }
    }

    /// The caller supplies only resident, frustum-visible meshes. Their
    /// offsets must include the fractional eye translation, as in the shader.
    pub fn add(&mut self, walls: &Walls, offset: Vec3) {
        for (face, &rect) in walls.0.iter().enumerate() {
            if rect.width == 0 {
                continue;
            }
            let axis = face / 2;
            let sign = if face % 2 == 0 { 1. } else { -1. };
            let distance = (offset[axis] + rect.plane as f32) * sign;
            // Back-facing or too close to the camera.
            if distance < 0.125 {
                continue;
            }
            let min = tangent(offset, axis) + Vec2::new(rect.u as f32, rect.v as f32);
            let size = Vec2::new(rect.width as f32, rect.height as f32);
            let range2 = distance * distance + (min + size * 0.5).length_squared();
            let score = rect.area() as f32 / range2;
            // Keep only the largest angular candidates. Losing any wall
            // can reduce the cull rate, but never hides additional geometry.
            let mut slot = self.len;
            if slot == LIMIT && score <= self.covers[LIMIT - 1].score {
                continue;
            }
            while slot > 0 && score > self.covers[slot - 1].score {
                if slot < LIMIT {
                    self.covers[slot] = self.covers[slot - 1];
                }
                slot -= 1;
            }
            // Inset the silhouette to leave a guard against raster rounding.
            self.covers[slot] = Cover {
                axis,
                sign,
                distance,
                low: (min + 0.02) / distance,
                high: (min + size - 0.02) / distance,
                score,
            };
            self.len = (self.len + 1).min(LIMIT);
        }
    }

    /// min/max are padded mesh bounds relative to the eye. Test the entire
    /// box against the four planes through the eye and the rectangle edges.
    pub fn hidden(&self, min: Vec3, max: Vec3) -> bool {
        if self.len == 0 {
            return false;
        }
        let near = self
            .front
            .dot(Vec3::select(self.front.cmpge(Vec3::ZERO), min, max));
        for wall in &self.covers[..self.len] {
            let a = wall.axis;
            let (lo, hi) = if wall.sign > 0. {
                (min[a], max[a])
            } else {
                (-max[a], -min[a])
            };
            // All rays must cross the face beyond the 0.04 camera near plane.
            // Their intersections are at least distance / hi of the way there.
            if lo <= wall.distance || near * wall.distance <= 0.06 * hi {
                continue;
            }
            if tangent(min, a)
                .cmpgt((wall.low * lo).max(wall.low * hi))
                .all()
                && tangent(max, a)
                    .cmplt((wall.high * lo).min(wall.high * hi))
                    .all()
            {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{i64vec3, vec3};
    use voxel42_world::player::Position;

    fn wall(origin: I64Vec3, axis: usize) -> World {
        let mut world = World::default();
        for u in 0..N as i64 {
            for v in 0..N as i64 {
                let p =
                    origin + I64Vec3::AXES[(axis + 1) % 3] * u + I64Vec3::AXES[(axis + 2) % 3] * v;
                world.set(p, Block::STONE);
            }
        }
        world
    }

    #[test]
    fn all_face_directions_use_exact_eye_relative_offsets_even_far_away() {
        let origin = i64vec3(1 << 60, -16, -(1 << 60));
        for axis in 0..3 {
            let world = wall(origin, axis);
            let walls = Walls::build(&world, origin / SIDE);
            for sign in [-1, 1] {
                let step = I64Vec3::AXES[axis] * sign;
                let mut eye = origin + I64Vec3::splat(8) - step * 3;
                eye[axis] -= 8;
                let eye = Position::new(eye, Vec3::splat(0.5));
                let base = Position::new(origin, Vec3::ZERO).relative_to(eye.block) - eye.offset;
                let mut c = Occlusion::new(step.as_vec3());
                c.add(&walls, base);
                let center = step.as_vec3() * 32.;
                assert!(c.hidden(center - 8.125, center + 8.125));
                assert!(!c.hidden(Vec3::splat(-1.), Vec3::ONE));
                assert!(!c.hidden(-center - 8., -center + 8.));
            }
        }
    }

    #[test]
    fn opening_a_window_or_unloading_a_wall_reveals_the_view() {
        let mut world = wall(I64Vec3::ZERO, 2);
        let covered = |world: &World| {
            let mut c = Occlusion::new(Vec3::Z);
            c.add(&Walls::build(world, I64Vec3::ZERO), vec3(-8.5, -8.5, 4.));
            c.hidden(vec3(-1., -1., 20.), vec3(1., 1., 22.))
        };
        assert!(covered(&world));
        let p = i64vec3(8, 8, 0);
        for b in [
            Block::AIR,
            Block::WATER,
            Block::LEAVES,
            Block::STONE.with_shape(Shape::Ramp).unwrap(),
        ] {
            world.set(p, b);
            assert!(!covered(&world));
        }
        world.set(p, Block::STONE);
        assert!(covered(&world));
        world.unload_column(glam::I64Vec2::ZERO);
        assert!(!covered(&world));
    }

    #[test]
    fn neighbors_clip_faces_but_never_supply_missing_geometry() {
        let mut world = wall(I64Vec3::ZERO, 2);
        for x in 0..16 {
            for y in 0..16 {
                world.set(i64vec3(x, y, -1), Block::STONE);
            }
        }
        // Only the rear chunk was submitted. Its seam has no drawable faces.
        let mut c = Occlusion::new(Vec3::Z);
        c.add(&Walls::build(&world, I64Vec3::ZERO), vec3(-8., -8., 5.));
        assert!(!c.hidden(vec3(-1., -1., 20.), vec3(1., 1., 22.)));
        c.add(&Walls::build(&world, I64Vec3::NEG_Z), vec3(-8., -8., -11.));
        assert!(c.hidden(vec3(-1., -1., 20.), vec3(1., 1., 22.)));
    }

    #[test]
    fn near_clip_inside_and_grazing_views_stay_visible() {
        let walls = Walls::build(&wall(I64Vec3::ZERO, 2), I64Vec3::ZERO);
        let hidden = |z, front| {
            let mut c = Occlusion::new(front);
            c.add(&walls, vec3(-8., -8., z));
            c.hidden(vec3(0.1, 0., 20.), vec3(0.2, 0.2, 22.))
        };
        assert!(!hidden(-0.5, Vec3::Z)); // Eye inside the wall.
        assert!(!hidden(0.02, Vec3::Z));
        assert!(!hidden(1., Vec3::X)); // Intersection behind the near plane.
        let mut c = Occlusion::new(Vec3::Z);
        c.add(&walls, vec3(-8., -8., 4.));
        assert!(!c.hidden(vec3(-1., -1., 3.), vec3(1., 1., 8.)));
        assert!(!c.hidden(vec3(14., 0., 8.), vec3(16., 1., 10.))); // Touches the edge.
        assert!(!c.hidden(vec3(-1., 30., 8.), vec3(1., 31., 10.))); // Open sky.
    }

    #[test]
    fn off_axis_boxes_must_fit_at_both_near_and_far_corners() {
        let walls = Walls::build(&wall(I64Vec3::ZERO, 2), I64Vec3::ZERO);
        let mut c = Occlusion::new(Vec3::Z);
        c.add(&walls, vec3(2., -8., 4.));
        // The wall covers 0.5 < x/z < 4.5. Both boxes below have centers
        // inside that interval, but one corner can see around the wall.
        assert!(!c.hidden(vec3(5., -1., 8.), vec3(8., 1., 12.)));
        assert!(!c.hidden(vec3(24., -1., 8.), vec3(37., 1., 12.)));
        assert!(c.hidden(vec3(7., -1., 8.), vec3(35., 1., 12.)));
    }
}
