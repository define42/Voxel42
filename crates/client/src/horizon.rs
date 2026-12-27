//! Distant, read-only terrain sampled from the seeded landscape. Each ring
//! doubles its spacing. Fine and coarse cells share indices at their seam.
use bytemuck::{Pod, Zeroable};
use glam::{I64Vec2, IVec2, Vec2, Vec3, Vec3Swizzles, ivec2};
use std::collections::HashMap;
use voxel42_world::{Biome, Block, SIDE, WATER_LEVEL, distant_tree, noise, terrain_point};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: [u8; 4],
    // Tree vertices share a root position. XYZ stores the offset from it
    // in eighths of a block, W distinguishes trees from terrain.
    pub local: [i8; 4],
}

impl Vertex {
    fn sample(seed: u32, p: I64Vec2) -> Self {
        let c = terrain_point(seed, p);
        // Linear albedos approximate the filtered terrain materials. Keep
        // water flat and reserve alpha for the water/land blend at shores.
        let (height, color) = if c.elevation < WATER_LEVEL {
            (WATER_LEVEL as f32 + 0.875, [10, 55, 72, 255])
        } else {
            let rgb = match c.biome {
                _ if c.elevation == WATER_LEVEL => [182, 111, 47],
                Biome::Mountains if c.temperature < 17 || c.elevation >= 34 => [192, 212, 238],
                Biome::Mountains => [61, 71, 96],
                Biome::Snowlands => [192, 212, 238],
                Biome::Coast if c.elevation >= WATER_LEVEL + 4 => [70, 81, 102],
                Biome::Coast | Biome::Desert => [182, 111, 47],
                Biome::Wetlands => [42, 48, 23],
                Biome::Savanna => [139, 94, 24],
                Biome::AutumnForest => [78, 93, 30],
                Biome::PineForest => [20, 72, 43],
                Biome::TropicalForest => [19, 97, 49],
                Biome::Meadows => [39, 130, 55],
            };
            (c.elevation as f32 + 1., [rgb[0], rgb[1], rgb[2], 0])
        };
        Self {
            position: [0., height, 0.],
            color,
            local: [0; 4],
        }
    }
}

// 18 steps on either side leave at least 17 after snapping to the coarser
// grid. The last ring covers far + half a chunk even at the smallest setting.
const N: usize = 36;
const WIDTH: usize = N + 1;
const NONE: u16 = u16::MAX;
const TREES: usize = 850;
const TREE_VERTICES: usize = 13;
const TREE_INDICES: [u16; 42] = [
    0, 1, 2, 0, 3, 4, // trunk
    5, 6, 7, 5, 7, 8, 9, 11, 10, 9, 12, 11, // base and top
    5, 9, 10, 5, 10, 6, 6, 10, 11, 6, 11, 7, 7, 11, 12, 7, 12, 8, 8, 12, 9, 8, 9, 5,
];
const _: () = assert!(6 * WIDTH * WIDTH + TREE_VERTICES * TREES < NONE as usize);

#[derive(Clone, Copy, Default)]
pub struct Sector {
    pub min: Vec3,
    pub max: Vec3,
    pub end: u32,
}

#[derive(Default)]
pub struct Horizon {
    pub origin: I64Vec2,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
    settings: Option<(u32, i32, i32)>,
    // Local XZ coordinates avoid losing bits in large worlds. This table
    // doubles as the previous chunk's sample cache when the camera moves.
    lookup: HashMap<IVec2, u16>,
}

impl Horizon {
    /// Partition once per mesh change, in angular order so consecutive
    /// visible sectors can still share a draw. Triangles straddling a
    /// boundary contribute all three vertices to the chosen sector's box.
    pub fn partition(&mut self) -> [Sector; 8] {
        let mut bins: [Vec<u16>; 8] = Default::default();
        for tri in self.indices.chunks_exact(3) {
            let [x, _, z] = self.vertices[usize::from(tri[0])].position;
            let mut slot = usize::from(x.abs() > z.abs());
            if z < 0. {
                slot = 3 - slot;
            }
            if x < 0. {
                slot = 7 - slot;
            }
            bins[slot].extend_from_slice(tri);
        }
        self.indices.clear();
        bins.map(|bin| {
            let mut min = Vec3::splat(f32::MAX);
            let mut max = -min;
            for &i in &bin {
                let vertex = self.vertices[usize::from(i)];
                let base = Vec3::from_array(vertex.position);
                let [x, y, z, _] = vertex.local.map(f32::from);
                let tip = base + Vec3::new(x, y, z) * 0.125;
                min = min.min(base).min(tip);
                max = max.max(base).max(tip);
            }
            self.indices.extend_from_slice(&bin);
            // Cover the dropped inner lip and both endpoints of the tree fade.
            Sector {
                min: min - Vec3::Y * 10. - 0.125,
                max: max + 0.125,
                end: self.indices.len() as u32,
            }
        })
    }

    pub fn update(&mut self, seed: u32, eye: I64Vec2, near: i32, far: i32) -> bool {
        let origin = eye.div_euclid(I64Vec2::splat(SIDE)) * SIDE + SIDE / 2;
        let settings = Some((seed, near, far));
        if self.settings == settings && self.origin == origin {
            return false;
        }
        let delta = origin.saturating_sub(self.origin);
        let reuse = self.settings.is_some_and(|s| s.0 == seed)
            && delta.max_element() < 4096
            && delta.min_element() > -4096;
        let mut lookup = HashMap::with_capacity(self.lookup.len().max(4096));
        let mut vertices = Vec::with_capacity(lookup.capacity());
        self.indices.clear();

        // Allow for the entire eye chunk (maximum displacement sqrt(128))
        // plus the 14-block transition. Leave the exact cutoff to the shader.
        let hole = (near - 26).max(0);
        let mut inner: Option<(IVec2, IVec2)> = None;
        let mut step = if near <= 32 {
            2
        } else if near <= 64 {
            4
        } else {
            8
        };
        while step <= far / 16 {
            // Snap in integer world space. Only the remainder is small enough
            // to cast to i32 at either limit of the playable coordinate range.
            let phase = origin
                .rem_euclid(I64Vec2::splat(i64::from(2 * step)))
                .as_ivec2();
            let center = step - (phase + step).rem_euclid(IVec2::splat(2 * step));
            let extent = N as i32 / 2 * step;
            let lo = center - extent;
            let hi = center + extent;
            let mut ids = [NONE; WIDTH * WIDTH];
            for z in 0..=N {
                for x in 0..=N {
                    let p = lo + ivec2(x as i32, z as i32) * step;
                    if let Some((a, b)) = inner
                        && p.cmpgt(a).all()
                        && p.cmplt(b).all()
                    {
                        continue;
                    }
                    let id = *lookup.entry(p).or_insert_with(|| {
                        let old = if reuse {
                            self.lookup.get(&(p + delta.as_ivec2()))
                        } else {
                            None
                        };
                        let mut v = match old {
                            Some(&id) => self.vertices[usize::from(id)],
                            None => Vertex::sample(seed, origin.saturating_add(p.as_i64vec2())),
                        };
                        v.position[0] = p.x as f32;
                        v.position[2] = p.y as f32;
                        let id = vertices.len() as u16;
                        vertices.push(v);
                        id
                    });
                    ids[z * WIDTH + x] = id;
                }
            }
            for z in 0..N {
                for x in 0..N {
                    let i = z * WIDTH + x;
                    let mut quad = [ids[i], ids[i + WIDTH], ids[i + WIDTH + 1], ids[i + 1]];
                    if quad.contains(&NONE) {
                        continue;
                    }
                    let p = lo + ivec2(x as i32, z as i32) * step;
                    let q = p + step;
                    if inner.is_none() && p.abs().max(q.abs()).length_squared() < hole * hole {
                        continue;
                    }
                    // A coarse cell can border at most one edge of the inner
                    // square. Split that edge at the fine grid's existing tip.
                    if let Some((a, b)) = inner {
                        let edge = if p.x == b.x {
                            Some(0)
                        } else if q.y == a.y {
                            Some(1)
                        } else if q.x == a.x {
                            Some(2)
                        } else if p.y == b.y {
                            Some(3)
                        } else {
                            None
                        };
                        if let Some(edge) = edge {
                            let mid = p + [ivec2(0, 1), ivec2(1, 2), ivec2(2, 1), ivec2(1, 0)]
                                [edge]
                                * (step / 2);
                            if let Some(&m) = lookup.get(&mid) {
                                quad.rotate_left(edge);
                                let [a, b, c, d] = quad;
                                self.indices.extend([a, m, d, m, b, c, m, c, d]);
                                continue;
                            }
                        }
                    }
                    let [a, b, c, d] = quad;
                    self.indices.extend([a, b, c, a, c, d]);
                }
            }
            inner = Some((lo, hi));
            step *= 2;
        }
        // Each square seam adds 4 * (N/2) triangles. Keep u16 uploads 4-byte aligned.
        debug_assert!(self.indices.len().is_multiple_of(2));
        self.origin = origin;
        self.settings = settings;
        self.lookup = lookup;
        self.vertices = vertices;
        self.trees(seed, near);
        true
    }

    fn trees(&mut self, seed: u32, near: i32) {
        // At most one tree per 8x8 feature cell. Bound the total cost even
        // inside a dense jungle, retaining the nearest silhouettes first.
        let mut trees = Vec::new();
        for z in -24..24 {
            for x in -24..24 {
                let grid = ivec2(x, z);
                let d = (grid * 8 + 4).length_squared();
                if d < (near + 6).pow(2) || d > 198 * 198 {
                    continue;
                }
                let Some((root, h, leaf)) = distant_tree(seed, self.origin / 8 + grid.as_i64vec2())
                else {
                    continue;
                };
                let p = (root.xz() - self.origin).as_ivec2();
                let d = (p.as_vec2() + 0.5).length_squared() as i32;
                if ((near + 12).pow(2)..=192 * 192).contains(&d) {
                    trees.push((d, p, h, leaf, noise(root)));
                }
            }
        }
        if trees.len() > TREES {
            trees.select_nth_unstable_by_key(TREES, |t| t.0);
            trees.truncate(TREES);
        }
        self.vertices.reserve(trees.len() * 10);
        self.indices.reserve(trees.len() * 24);
        for (_, p, h, leaf, variation) in trees {
            if let Some(y) = self.ground(p) {
                self.tree(p.as_vec2() + 0.5, y, h as f32, leaf, variation);
            }
        }
    }

    // Follow the triangulated terrain rather than floating over a ridge
    // simplified by a coarser ring. A submerged footprint gets no tree.
    fn ground(&self, p: IVec2) -> Option<f32> {
        for step in [2, 4, 8, 16] {
            let phase = self
                .origin
                .rem_euclid(I64Vec2::splat(i64::from(step)))
                .as_ivec2();
            let local = (p + phase).rem_euclid(IVec2::splat(step));
            let uv = (local.as_vec2() + 0.5) / step as f32;
            let a = p - local;
            let b = a + if uv.x > uv.y { IVec2::X } else { IVec2::Y } * step;
            let [Some(a), Some(b), Some(c)] =
                [a, b, a + step].map(|q| self.lookup.get(&q).map(|&i| self.vertices[i as usize]))
            else {
                continue;
            };
            let mix = |x, y, z| {
                (1. - uv.max_element()) * x + (uv.x - uv.y).abs() * y + uv.min_element() * z
            };
            if mix(a.color[3] as f32, b.color[3] as f32, c.color[3] as f32) > 127. {
                return None;
            }
            return Some(mix(a.position[1], b.position[1], c.position[1]));
        }
        None
    }

    // Two crossed trunk faces and a tapered block for the crown. Broadleaf
    // trees retain a wide flat top, while pines narrow toward the tip.
    fn tree(&mut self, p: Vec2, y: f32, h: f32, leaf: Block, variation: u32) {
        let start = self.vertices.len() as u16;
        let mut vertex = |offset: Vec2, height: f32, rgb: [u8; 3]| {
            self.vertices.push(Vertex {
                position: [p.x, y, p.y],
                color: [rgb[0], rgb[1], rgb[2], 0],
                local: [
                    (offset.x * 8.).round() as i8,
                    (height * 8.).round() as i8,
                    (offset.y * 8.).round() as i8,
                    1,
                ],
            });
        };
        let (rgb, radius, middle, top) = match leaf {
            Block::NEEDLES => ([9, 47, 32], 3.7, h - 3., h + 2.),
            Block::SNOW => ([49, 87, 82], 3.7, h - 3., h + 2.),
            Block::RED => ([150, 17, 11], 4.8, h + 1., h + 4.),
            Block::AMBER => ([192, 69, 8], 4.8, h + 1., h + 4.),
            Block::ACACIA => ([80, 74, 7], 5., h + 0.5, h + 2.),
            _ => ([15, 71, 16], 4.6, h, h + 3.),
        };
        let bark = [44, 19, 8];
        vertex(Vec2::ZERO, middle, bark);
        for offset in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            vertex(offset * 0.85, -2., bark);
        }
        let conifer = matches!(leaf, Block::NEEDLES | Block::SNOW);
        let width = radius * (0.57 + (variation & 15) as f32 * 0.008);
        let bottom = (middle - 1.8).max(0.5);
        let tip = if leaf == Block::SNOW {
            [182, 208, 222]
        } else {
            rgb.map(|c| c + c / 6)
        };
        let corners = [
            Vec2::NEG_ONE,
            Vec2::new(1., -1.),
            Vec2::ONE,
            Vec2::new(-1., 1.),
        ];
        for offset in corners {
            vertex(offset * width, bottom, rgb.map(|c| c / 2));
        }
        for offset in corners {
            vertex(offset * width * if conifer { 0.22 } else { 0.85 }, top, tip);
        }
        self.indices.extend(TREE_INDICES.map(|i| start + i));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::i64vec2;
    use voxel42_world::HORIZONTAL_LIMIT;

    #[test]
    fn sectors_preserve_every_triangle_and_cull_behind_the_camera() {
        use crate::mesh::view::View;
        use glam::{Mat4, i64vec3};
        use voxel42_world::player::Position;

        let p = i64vec2(1 << 60, -(1 << 60));
        let mut mesh = Horizon::default();
        mesh.update(42, p, 64, 512);
        let triangles = |mesh: &Horizon| {
            let mut list = mesh.indices.as_chunks::<3>().0.to_vec();
            list.sort_unstable();
            list
        };
        let before = triangles(&mesh);
        let sectors = mesh.partition();
        assert_eq!(before, triangles(&mesh));
        assert_eq!(sectors.last().unwrap().end as usize, mesh.indices.len());
        let origin = i64vec3(mesh.origin.x, 0, mesh.origin.y);
        let eye = Position::new(origin, Vec3::Y * 16.);
        let projection = Mat4::perspective_rh(68_f32.to_radians(), 16. / 9., 0.04, 320.);
        for front in [Vec3::Z, Vec3::NEG_Z, Vec3::X, Vec3::NEG_X] {
            let view = View::new(
                eye,
                projection * Mat4::look_to_rh(Vec3::ZERO, front, Vec3::Y),
                64.,
            );
            let shown = sectors
                .iter()
                .filter(|s| view.distant(origin, s.min, s.max))
                .count();
            assert!((1..8).contains(&shown));
            let distant = front * 450. + Vec3::Y * 16.;
            assert!(view.distant(origin, distant - 1., distant + 1.));
        }
    }

    #[test]
    fn rings_share_every_interior_edge_and_cover_the_entire_eye_chunk() {
        let mut mesh = Horizon::default();
        for (near, far) in [(32, 1024), (64, 512), (80, 256), (128, 256)] {
            mesh.update(42, i64vec2(-24, 55), near, far);
            assert!(mesh.lookup.len() < 10_000);
            assert!(mesh.indices.len().is_multiple_of(6));
            let mut edges = HashMap::new();
            let xz = |i: u16| {
                let [x, _, z] = mesh.vertices[usize::from(i)].position;
                ivec2(x as i32, z as i32)
            };
            for &[a, b, c] in mesh.indices.as_chunks::<3>().0 {
                if usize::from(a) >= mesh.lookup.len() {
                    break;
                }
                let (u, v) = (xz(b) - xz(a), xz(c) - xz(a));
                assert!(u.y * v.x > u.x * v.y);
                for (i, j) in [(a, b), (b, c), (c, a)] {
                    *edges.entry((i.min(j), i.max(j))).or_insert(0) += 1;
                }
            }
            // Only edges entirely inside the overlap, or outside the far
            // radius for every eye in the chunk, may have a single neighbor.
            for ((a, b), count) in edges {
                if count == 2 {
                    continue;
                }
                assert_eq!(count, 1);
                let (a, b) = (xz(a), xz(b));
                let inner = a.length_squared().max(b.length_squared()) < (near - 25).pow(2);
                let outer = a.abs().min(b.abs()).max_element() >= far + 8;
                assert!(inner || outer, "open edge {a} to {b}");
            }
        }
    }

    #[test]
    fn tree_silhouettes_stay_bounded_and_match_fresh_samples_after_moving() {
        let mut mesh = Horizon::default();
        for p in [i64vec2(0, 0), i64vec2(16, -16), i64vec2(-16, -32)] {
            mesh.update(42, p, 64, 512);
            let mut fresh = Horizon::default();
            fresh.update(42, p, 64, 512);
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&mesh.vertices),
                bytemuck::cast_slice::<_, u8>(&fresh.vertices)
            );
            let n = mesh.lookup.len();
            let trees = &mesh.vertices[n..];
            assert!(!trees.is_empty() && trees.len().is_multiple_of(TREE_VERTICES));
            let count = trees.len() / TREE_VERTICES * TREE_INDICES.len();
            let indices = &mesh.indices[mesh.indices.len() - count..];
            assert!(indices.len() / 3 < 12_000);
            assert!(
                indices
                    .iter()
                    .all(|&i| (n..mesh.vertices.len()).contains(&usize::from(i)))
            );
            for tree in trees.chunks_exact(TREE_VERTICES) {
                let [x, _, z] = tree[0].position;
                let distance = Vec2::new(x, z).length();
                assert!((76.0..=192.0).contains(&distance));
                assert!(
                    tree.iter()
                        .all(|v| v.position == tree[0].position && v.local[3] == 1)
                );
                let ground = mesh.ground(Vec2::new(x, z).floor().as_ivec2()).unwrap();
                assert_eq!(tree[0].position[1], ground);
                assert!(tree[1].local[1] < 0);
                assert!(tree[9].local[1] > 0);
            }
        }
    }

    #[test]
    fn chunk_cache_preserves_world_samples_and_survives_extreme_teleports() {
        let mut mesh = Horizon::default();
        let p = i64vec2(1 << 60, -(1 << 60));
        assert!(mesh.update(42, p, 64, 512));
        assert!(!mesh.update(42, p + 15, 64, 512));
        let old = mesh.lookup.clone();
        let old_vertices = mesh.vertices.clone();
        assert!(mesh.update(42, p + I64Vec2::X * 16, 64, 512));
        let mut shared = 0;
        for (&q, &i) in &mesh.lookup {
            if let Some(&j) = old.get(&(q + IVec2::X * 16)) {
                let (a, b) = (mesh.vertices[i as usize], old_vertices[j as usize]);
                assert_eq!((a.position[1], a.color), (b.position[1], b.color));
                shared += 1;
            }
        }
        assert!(shared * 4 > 3 * old.len());
        assert!(mesh.update(17, p + I64Vec2::X * 16, 64, 512));
        assert!(mesh.update(17, p + I64Vec2::X * 16, 64, 1024));
        for edge in [HORIZONTAL_LIMIT, -HORIZONTAL_LIMIT] {
            assert!(mesh.update(17, i64vec2(edge, -edge), 64, 1024));
            assert!(
                mesh.vertices
                    .iter()
                    .all(|v| v.position.iter().all(|n| n.is_finite()))
            );
        }
    }
}
