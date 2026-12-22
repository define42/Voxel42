use crate::{
    lighting::{LightMap, night_shade, shade},
    texture,
};
use bytemuck::{Pod, Zeroable};
use glam::{I64Vec3, IVec3, Vec3, i64vec3, vec3};
use voxel42_world::{Block, Mapping, SIDE, Shape, World, noise};

pub mod explorer;
pub mod foliage;
pub mod monster;
mod occlusion;
mod plant;
mod slope;
pub mod view;
mod water;

// Side intersections can fall at half, quarter or third tile coordinates.
const UV_SCALE: i8 = 12;
// One draw covers a whole chunk of folded ramps. Dense builds with many
// curved pieces can reuse these indices over successive vertex slices.
const MAX_QUADS: u32 = 2 + 1 + 4 * 2;
pub const INDICES_PER_DRAW: u32 = MAX_QUADS * (SIDE as u32).pow(3) * 6;

#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    position: [f32; 3],
    // UV in twelfths in the low nibbles, sky and direct sun visibility
    // in the high nibbles. Then face + 4 * mapping and atlas row.
    // Face 3 distinguishes natural bark from a sawn side (face 1).
    // Negative rows are sky (-1) and explorer fabric (-3), water (-4),
    // and creatures (-5).
    material: [i8; 4],
    // RGB lighting. Last byte holds XYZ high corner bits (0..2), downward
    // face (bit 3), and clipped side edges (bits 4..7).
    light: [u8; 4],
    // Cedar axis offset, plant motion parameters, or ground shadow radius.
    // These are mutually exclusive by material mapping.
    grain: [i16; 2],
    // Nighttime terrain lighting. Creatures use the alpha byte for wounds.
    night: [u8; 4],
}

impl Vertex {
    #[cfg(test)]
    fn face(self) -> i8 {
        self.material[2] & 3
    }

    fn uv(self) -> [i8; 2] {
        [self.material[0] & 15, self.material[1] & 15]
    }

    fn visibility(self) -> [u8; 2] {
        [self.material[0] as u8 >> 4, self.material[1] as u8 >> 4]
    }

    fn set_visibility(&mut self, values: [u8; 2]) {
        for (byte, level) in self.material.iter_mut().zip(values) {
            debug_assert!(level <= 15);
            *byte = (*byte & 15) | (level << 4) as i8;
        }
    }

    fn pack_light(light: Vec3) -> [u8; 4] {
        // The shader rescales this to support values up to 1.275.
        let [r, g, b] = (light * 200.).round().to_array();
        [r as u8, g as u8, b as u8, 0]
    }

    fn new(position: Vec3, material: [i8; 4], light: Vec3) -> Self {
        Self {
            position: position.to_array(),
            material: [
                material[0] * UV_SCALE,
                material[1] * UV_SCALE,
                material[2],
                material[3],
            ],
            light: Self::pack_light(light),
            grain: [0; 2],
            night: [0; 4],
        }
    }
}

pub fn sky() -> [Vertex; 3] {
    [[-1., -1., 1.], [3., -1., 1.], [-1., 3., 1.]]
        .map(|p| Vertex::new(Vec3::from_array(p), [0, 0, 0, -1], Vec3::ONE))
}

const CORNERS: [(i32, i32); 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];
const NORMALS: [IVec3; 6] = [
    IVec3::X,
    IVec3::NEG_X,
    IVec3::Y,
    IVec3::NEG_Y,
    IVec3::Z,
    IVec3::NEG_Z,
];

/// One shared index buffer for opaque, translucent and shadow passes.
pub fn quad_indices() -> Vec<u32> {
    (0..INDICES_PER_DRAW / 6)
        .flat_map(|i| [0, 1, 2, 0, 2, 3].map(|j| i * 4 + j))
        .collect()
}

struct CornerLight {
    sky: f32,
    direct: f32,
    rgb: Vec3,
    ao: f32,
}

/// Cache the chunks needed by face and occlusion samples. Meshing a
/// solid chunk now does 27 hash lookups instead of at least 24,576.
struct Neighbors<'a> {
    ambient_occlusion: bool,
    cells: [Option<&'a [Block]>; 27],
    sea_y: Option<i64>,
}

impl<'a> Neighbors<'a> {
    fn new(world: &'a World, key: I64Vec3) -> Self {
        Self {
            ambient_occlusion: true,
            sea_y: world
                .seed()
                .map(|_| voxel42_world::WATER_LEVEL - key.y * SIDE),
            cells: std::array::from_fn(|i| {
                let i = i as i64;
                world.chunk_blocks(key + i64vec3(i % 3, i / 9, i / 3 % 3) - I64Vec3::ONE)
            }),
        }
    }

    #[inline]
    fn get(&self, local: IVec3) -> Block {
        let side = SIDE as i32;
        let key = local.div_euclid(IVec3::splat(side));
        let p = local.rem_euclid(IVec3::splat(side));
        let slot = 13 + key.x + 3 * key.z + 9 * key.y;
        let index = p.x + side * (p.z + side * p.y);
        self.cells[slot as usize].map_or(Block::AIR, |c| c[index as usize])
    }

    // The four samples lie just outside the rendered face. Never borrow
    // light from a diagonal behind two solid edges (e.g. a sealed room).
    fn corner_light(
        &self,
        lights: &LightMap,
        outer: IVec3,
        du: IVec3,
        dv: IVec3,
        point: IVec3,
        recess: f32,
    ) -> CornerLight {
        let cells = [outer, outer + du, outer + dv, outer + du + dv];
        let blocks = cells.map(|p| self.get(p));
        let ao = if self.ambient_occlusion {
            self.accessibility(cells, blocks, point, recess)
        } else {
            1.
        };
        let closed = blocks[1].is_solid() && blocks[2].is_solid();
        // Sum integer levels so neighboring chunks give exactly the same
        // result even when they visit the four cells in a different order.
        let mut sum = [0u8; 4];
        let mut count = 0u8;
        let mut exposed = 0u8;
        for i in 0..if closed { 3 } else { 4 } {
            if !blocks[i].is_solid() {
                let levels = lights.get(cells[i]).levels();
                // Propagated skylight can brighten a cave mouth, but only
                // unattenuated sky samples contribute a direct sun highlight.
                exposed += u8::from(levels[0] == 15);
                for (channel, level) in sum.iter_mut().zip(levels) {
                    *channel += level;
                }
                count += 1;
            }
        }
        let count = count.max(1);
        let [sky, r, g, b] = sum.map(|v| f32::from(v) / f32::from(15 * count));
        CornerLight {
            sky,
            direct: f32::from(exposed) / f32::from(count),
            rgb: vec3(r, g, b),
            ao,
        }
    }
}

/// Keep every vertex relative to this chunk. Only the integer noise function
/// uses the absolute cell, so crossing a chunk boundary never invalidates a mesh.
#[cfg(test)]
pub fn build_chunk(
    world: &World,
    key: I64Vec3,
    lights: &LightMap,
) -> (Vec<Vertex>, Vec<foliage::Plant>, Vec<Vertex>) {
    build_chunk_with_ao(world, key, lights, true)
}

pub fn build_chunk_with_ao(
    world: &World,
    key: I64Vec3,
    lights: &LightMap,
    ambient_occlusion: bool,
) -> (Vec<Vertex>, Vec<foliage::Plant>, Vec<Vertex>) {
    let mut water = Vec::new();
    let mut vertices = Vec::new();
    let mut plants = Vec::new();
    let mut neighbors = Neighbors::new(world, key);
    neighbors.ambient_occlusion = ambient_occlusion;
    for (p, block) in world.blocks(key) {
        let local = (p - key * SIDE).as_ivec3();
        let wet = (block.is_water() || block.shape() != Shape::Cube)
            && neighbors.liquid(&mut water, lights, local, block);
        if block.is_water() {
            continue;
        }
        if block.is_plant() {
            plants.push(foliage::Plant::new(
                local,
                block,
                neighbors.get(local - IVec3::Y),
            ));
            continue;
        }
        // Preserve the per-cell tint only on individual tiles. Procedural
        // materials get their variation from the shared field instead.
        let tree = if block == Block::WOOD {
            world.tree_grain(p)
        } else {
            None
        };
        let (mapping, grain, tint) = match block.mapping() {
            Mapping::Individual => (0, [0; 2], 0.96 + (noise(p) % 11) as f32 * 0.008),
            Mapping::Continuous => (1, [0, i16::from(block.orientation())], 1.),
            Mapping::Connected => {
                let g = tree.unwrap_or_else(|| world.grain(p));
                (
                    2 + block.orientation() as i8,
                    [g as i16, (g >> 16) as i16],
                    1.,
                )
            }
        };
        let material = block.material();
        let row = texture::atlas_row(material);
        let slope = block.shape() != Shape::Cube;
        let mut exposed = 0u8;
        for (face, normal) in NORMALS.into_iter().enumerate() {
            let outer = local + normal;
            // A plant occupies the cell but cannot clip another mesh or
            // seal the ground below it. Keep the actual cell for contact shading.
            let occupant = neighbors.get(outer);
            let neighbor = if !occupant.is_solid() {
                Block::AIR
            } else {
                occupant
            };
            let top = normal.y == 1;
            if top
                && matches!(material, Block::GRASS | Block::DRY_GRASS)
                && !wet
                && (occupant.is_air() || occupant.is_plant())
                && block.rotate(IVec3::Y) == IVec3::Y
            {
                plants.push(foliage::Plant::turf(local, block));
            }
            // Steep and rounded pieces can occupy only part of the footprint.
            // In that case clip the horizontal interface triangle by triangle.
            let bent = normal.y != 0 && slope && top != block.inverted();
            let detailed = normal.y != 0
                && (block.shape().is_steep()
                    || (bent && block.shape().is_curved())
                    || (!bent && neighbor.shape().is_steep()));
            if !neighbor.is_air()
                && !bent
                && (neighbor.shape() == Shape::Cube
                    || (normal.y != 0 && !detailed && top != neighbor.inverted()))
            {
                continue;
            }
            let side = if normal.y == 0 && (slope || !neighbor.is_air()) {
                let side = slope::Side::between(block, neighbor, normal);
                if matches!(side, slope::Side::Hidden) {
                    continue;
                }
                side
            } else {
                slope::Side::Full
            };
            if occupant.is_air() {
                exposed |= 1 << face;
            }
            let v = if normal.y == 0 {
                IVec3::Y
            } else {
                IVec3::NEG_Z
            };
            let u = v.cross(normal);
            // Project the same world corners onto the rotated texture axes.
            // This preserves the quad diagonal and all world-space AO samples.
            let (col, tex_u, tex_v) = if block.orientation() == 0 {
                ((1 - normal.y) as i8, u, v)
            } else {
                let up = block.rotate(IVec3::Y);
                let local_y = normal.dot(up);
                let tex_v = if local_y == 0 {
                    up
                } else {
                    block.rotate(IVec3::NEG_Z)
                };
                ((1 - local_y) as i8, tex_v.cross(normal), tex_v)
            };
            let col = if col == 1 && tree.is_some() { 3 } else { col };
            let cap = bent.then(|| slope::cap_heights(block));
            let quad = std::array::from_fn(|index| {
                let (i, j) = CORNERS[index];
                let (du, dv) = (u * i, v * j);
                let corner = du + dv;
                let offset = (IVec3::ONE + normal + corner) / 2;
                let point = local + offset;
                let recess = cap.map_or(0., |h| if top { 1. - h[index] } else { h[index] });
                let CornerLight {
                    sky,
                    direct,
                    rgb,
                    ao,
                } = neighbors.corner_light(lights, outer, du, dv, point, recess);
                // Only diffuse sky and crystal light are cached here. The GPU
                // resolves sunlight and shadows on the actual triangle plane.
                let [light, night] =
                    if lights.crystal_lighting && crate::pbr::get(material).emission != [0; 3] {
                        [Vec3::splat(1.12 * tint); 2]
                    } else {
                        [shade(sky, rgb), night_shade(sky, rgb)].map(|color| color * (ao * tint))
                    };
                let mut vertex = Vertex::new(
                    point.as_vec3(),
                    [
                        (corner.dot(tex_u) > 0) as i8,
                        (corner.dot(tex_v) < 0) as i8,
                        col + mapping * 4,
                        row,
                    ],
                    light,
                );
                vertex.night = Vertex::pack_light(night);
                vertex.set_visibility([sky * ao, direct * ao].map(|v| (v * 15.).round() as u8));
                vertex.grain = if top && occupant.is_plant() && block.supports_plant() {
                    [(occupant.plant_radius() * 1000.) as i16, 0]
                } else {
                    grain
                };
                vertex.light[3] = (offset.x + offset.y * 2 + offset.z * 4) as u8
                    | (u8::from(normal == IVec3::NEG_Y) << 3);
                vertex
            });
            if detailed {
                slope::detailed_cap(&mut vertices, block, neighbor, local, top, quad);
                continue;
            }
            if let Some(heights) = cap {
                slope::cap(&mut vertices, block, quad, heights);
                continue;
            }
            side.emit(
                &mut vertices,
                quad,
                slope && matches!(material, Block::GRASS | Block::DRY_GRASS),
            );
        }
        if exposed != 0
            && material.is_foliage()
            && let Some(sprig) = foliage::Plant::sprig(local, block, exposed, noise(p))
        {
            plants.push(sprig);
        }
        if exposed != 0 && matches!(material, Block::MOSS | Block::CACTUS) {
            foliage::decorate(
                &mut plants,
                local,
                block,
                exposed,
                noise(p),
                neighbors.get(local - IVec3::Y),
            );
        }
    }
    (vertices, plants, water)
}

#[cfg(test)]
fn build(world: &World, key: I64Vec3) -> Vec<Vertex> {
    build_chunk(world, key, &LightMap::uniform(crate::lighting::Light::SKY)).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single(block: Block) -> Vec<Vertex> {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, block);
        build(&world, I64Vec3::ZERO)
    }

    fn lit_turf(world: &World, key: I64Vec3) -> [Vertex; 4] {
        let lights = LightMap::build(world, key);
        let (vertices, _, _) = build_chunk(world, key, &lights);
        let mut quad = *vertices
            .as_chunks::<4>()
            .0
            .iter()
            .find(|q| q[0].material[3] == texture::atlas_row(Block::GRASS) && q[0].face() == 0)
            .unwrap();
        // The chosen diagonal may rotate the quad. Restore the
        // SW, SE, NE, NW test order using the owning-cell high bits.
        let sw = quad.iter().position(|v| v.light[3] & 5 == 4).unwrap();
        quad.rotate_left(sw);
        quad
    }

    #[test]
    fn sky_and_sun_visibility_distinguish_scattered_light_and_open_sky() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::GRASS);
        let corner = |w: &World| lit_turf(w, I64Vec3::ZERO)[0].visibility();
        assert_eq!(corner(&world), [15, 15]);
        // Occluding one adjacent cell reduces both channels through AO.
        world.set(i64vec3(-1, 1, 1), Block::STONE);
        assert_eq!(corner(&world), [13, 13]);
        world.set(i64vec3(-1, 1, 1), Block::AIR);
        // Cover three of the four sampled columns, then the last one.
        for (x, z) in [(-1, 0), (-1, 1), (0, 1)] {
            world.set(i64vec3(x, 3, z), Block::STONE);
        }
        assert_eq!(corner(&world), [14, 4]);
        world.set(i64vec3(0, 3, 0), Block::STONE);
        assert_eq!(corner(&world), [14, 0]);
    }

    #[test]
    fn sealed_corners_exclude_diagonal_daylight_and_respond_to_crystals() {
        let mut world = World::default();
        let center = i64vec3(5, 5, 5);
        // Only the six axis neighbors are occupied. All four diagonal
        // samples around the enclosed air cell are in full sunshine.
        for normal in NORMALS {
            world.set(center + normal.as_i64vec3(), Block::STONE);
        }
        world.set(center - I64Vec3::Y, Block::GRASS);
        let ceiling = center + I64Vec3::Y;
        let floor = |w: &World| lit_turf(w, I64Vec3::ZERO).map(|v| v.light);
        let dark = floor(&world);
        for v in lit_turf(&world, I64Vec3::ZERO) {
            assert_eq!(v.light[..3], v.night[..3]);
        }
        for [r, g, b, _] in dark {
            assert!(r < g && g < b && b < 20);
        }
        world.set(ceiling, Block::CRYSTAL);
        assert_eq!(
            lit_turf(&world, I64Vec3::ZERO).map(Vertex::visibility),
            [[0, 0]; 4]
        );
        for [r, g, b, _] in floor(&world) {
            assert!(g > 90 && g > b && b > r);
        }
        for v in lit_turf(&world, I64Vec3::ZERO) {
            assert_eq!(v.light[..3], v.night[..3]);
        }
        world.set(ceiling, Block::STONE);
        assert_eq!(floor(&world), dark);
        world.set(ceiling, Block::AIR);
        assert!(floor(&world).iter().all(|v| v[0] > 60));
    }

    #[test]
    fn folded_crystals_keep_their_own_light_on_every_facet() {
        let mut world = World::default();
        let kind = Block::CRYSTAL.with_shape(Shape::LowOuter).unwrap();
        let dark = LightMap::uniform(crate::lighting::Light::DARK);
        for roll in [0, 2] {
            let crystal = kind.with_orientation(roll).unwrap();
            world.set(I64Vec3::ZERO, crystal);
            let (vertices, _, _) = build_chunk(&world, I64Vec3::ZERO, &dark);
            let glow = &vertices[0].light[..3];
            assert!(glow.iter().all(|&channel| channel > 200));
            let bright = build(&world, I64Vec3::ZERO);
            assert!(vertices.iter().all(|v| v.visibility() == [0, 0]));
            assert!(bright.iter().any(|v| v.visibility() == [15, 15]));
            for v in vertices.iter().chain(&bright) {
                assert_eq!(&v.light[..3], glow);
                assert_eq!(&v.night[..3], glow);
            }
        }
    }

    #[test]
    fn smooth_crystal_light_matches_at_both_ends_of_a_chunk_edge() {
        let mut world = World::default();
        for x in -10..=10 {
            for z in -10..=10 {
                world.set(i64vec3(x, 6, z), Block::STONE);
            }
        }
        for x in [-1, 0] {
            world.set(i64vec3(x, 1, 2), Block::GRASS);
        }
        world.set(i64vec3(-4, 2, 2), Block::CRYSTAL);
        // Top winding is SW, SE, NE, NW. Neighboring faces see the same
        // corner from opposite directions and different chunk origins.
        let [sw, se, ne, _] = lit_turf(&world, I64Vec3::NEG_X);
        let [other_sw, other_se, _, other_nw] = lit_turf(&world, I64Vec3::ZERO);
        assert_eq!(se.light[..3], other_sw.light[..3]);
        assert_eq!(ne.light[..3], other_nw.light[..3]);
        assert!(sw.light[1] > se.light[1] && se.light[1] > other_se.light[1]);
    }

    #[test]
    fn moving_shadow_casters_do_not_bake_a_direction_into_the_terrain() {
        let mut world = World::default();
        for p in [I64Vec3::ZERO, I64Vec3::NEG_X] {
            world.set(p, Block::GRASS);
        }
        let seam = |w: &World| {
            let a = lit_turf(w, I64Vec3::ZERO)[0];
            let b = lit_turf(w, I64Vec3::NEG_X)[1];
            assert_eq!(a.visibility(), b.visibility());
            (a.visibility(), a.light)
        };
        let open = seam(&world);
        for x in [-1, 0] {
            world.set(i64vec3(x, 2, -2), Block::STONE);
        }
        assert_eq!(seam(&world), open);
    }

    #[test]
    fn long_grass_is_instanced_independently_across_chunk_seams() {
        let p = i64vec3(3, SIDE - 1, 5);
        let mut world = World::default();
        world.set(p, Block::GRASS);
        let before = build(&world, I64Vec3::ZERO);
        assert_eq!(before.len(), 24);
        let grass = Block::new(Block::LONG_GRASS.id(), 3, 0).unwrap();
        let top = p + I64Vec3::Y;
        world.set(top, grass);
        let after = build(&world, I64Vec3::ZERO);
        // All six faces stay visible. Only the ground's top receives the
        // small contact shadow. No crossed blades remain in the turf mesh.
        assert_eq!(after.len(), before.len());
        for (old, new) in before.iter().zip(&after) {
            assert_eq!(old.position, new.position);
            assert_eq!(old.light, new.light);
            assert_eq!(new.grain, if new.face() == 0 { [340, 0] } else { [0; 2] });
        }
        let lights = LightMap::build(&world, I64Vec3::Y);
        let (solid, plants, _) = build_chunk(&world, I64Vec3::Y, &lights);
        assert!(solid.is_empty());
        assert_eq!(plants.len(), 1);
        assert_eq!(plants[0].offset(), vec3(3., 0., 5.));
        world.set_edit(top, Block::AIR);
        assert!(build_chunk(&world, I64Vec3::Y, &lights).1.is_empty());
        assert_eq!(
            bytemuck::cast_slice::<Vertex, u8>(&before),
            bytemuck::cast_slice::<Vertex, u8>(&build(&world, I64Vec3::ZERO))
        );
    }

    #[test]
    fn plants_take_their_appearance_from_ground_in_the_chunk_below() {
        let p = i64vec3(3, SIDE, 5);
        let mut world = World::default();
        for (kind, ground) in plant::VARIANTS {
            let mature = Block::new(kind.id(), 3, 0).unwrap();
            world.set(p - I64Vec3::Y, ground);
            world.set(p, mature);
            let lights = LightMap::build(&world, I64Vec3::Y);
            let (_, plants, _) = build_chunk(&world, I64Vec3::Y, &lights);
            let [instance] = plants.as_slice() else {
                panic!("expected one plant");
            };
            let expected = foliage::Plant::new(IVec3::ZERO, mature, ground);
            let usual = foliage::Plant::new(IVec3::ZERO, mature, Block::GRASS);
            assert_eq!(instance.model(0.), expected.model(0.));
            assert_ne!(instance.model(0.), usual.model(0.));
            assert_eq!(world.get(p), mature);
        }
    }

    #[test]
    fn wood_end_grain_and_bark_uvs_follow_all_cube_rotations() {
        let base = single(Block::WOOD);
        let mut mappings = std::collections::HashSet::new();
        for rotation in 0..24 {
            let wood = Block::new(Block::WOOD.id(), 0, rotation).unwrap();
            let rotated = single(wood);
            assert_eq!(rotated.len(), 24);
            let tile = |v: &Vertex| (v.uv(), v.face(), v.material[3]);
            mappings.insert(rotated.iter().map(tile).collect::<Vec<_>>());
            for (face, quad) in NORMALS.into_iter().zip(base.as_chunks::<4>().0) {
                let world_face = wood.rotate(face);
                let index = NORMALS.iter().position(|&n| n == world_face).unwrap();
                let world_quad = &rotated[index * 4..index * 4 + 4];
                for vertex in quad {
                    // Rotate the original cube about its center using doubled
                    // vertex positions to stay in exact integer coordinates.
                    let corner = (Vec3::from_array(vertex.position) * 2. - 1.).as_ivec3();
                    let target = (wood.rotate(corner).as_vec3() + 1.) * 0.5;
                    let actual = world_quad
                        .iter()
                        .find(|v| v.position == target.to_array())
                        .unwrap();
                    assert_eq!(tile(actual), tile(vertex));
                    assert_eq!(actual.material[2] / 4, 2 + rotation as i8);
                    assert_eq!(actual.face(), (1 - face.y) as i8);
                }
            }
        }
        assert_eq!(mappings.len(), 24);
    }

    #[test]
    fn changing_state_preserves_textures_lighting_and_occlusion() {
        let mut world = World::default();
        let p = I64Vec3::ZERO;
        // Outside the current chunk, but close enough to occlude the side,
        // and darken individual corners.
        world.set(I64Vec3::NEG_X, Block::STONE);
        world.set(i64vec3(-1, 1, 0), Block::STONE);
        world.set(i64vec3(0, 2, -2), Block::STONE);
        for kind in [Block::WOOD, Block::GRASS, Block::CRYSTAL] {
            world.set(p, kind);
            let original = build(&world, p);
            world.set(p, Block::new(kind.id(), 31, 0).unwrap());
            world.set(
                I64Vec3::NEG_X,
                Block::new(Block::STONE.id(), 31, 23).unwrap(),
            );
            let changed = build(&world, p);
            assert_eq!(
                bytemuck::cast_slice::<Vertex, u8>(&original),
                bytemuck::cast_slice::<Vertex, u8>(&changed)
            );
            world.set(p, Block::new(kind.id(), 31, 9).unwrap());
            let rotated = build(&world, p);
            let lit_face = |v: &Vertex| (v.position, v.light, v.visibility());
            assert!(
                original
                    .iter()
                    .map(lit_face)
                    .eq(rotated.iter().map(lit_face))
            );
        }
    }

    #[test]
    fn unknown_ids_never_alias_shader_special_rows_or_known_materials() {
        for id in [
            Block::COUNT as u16,
            texture::WATER_ROW as u16,
            0x0105,
            0xfffe,
            u16::MAX,
        ] {
            let vertices = single(Block::new(id, 31, 23).unwrap());
            assert_eq!(vertices.len(), 24);
            assert!(
                vertices
                    .iter()
                    .all(|v| v.material[3] == texture::atlas_row(Block::STONE))
            );
        }
    }

    #[test]
    fn hides_faces_across_chunk_boundary() {
        let mut world = World::default();
        world.set(I64Vec3::ZERO, Block::STONE);
        assert_eq!(build(&world, I64Vec3::ZERO).len(), 24);
        world.set(I64Vec3::NEG_X, Block::STONE);
        for key in [I64Vec3::ZERO, I64Vec3::NEG_X] {
            assert_eq!(build(&world, key).len(), 20);
        }
    }

    #[test]
    fn vertices_stay_chunk_local_at_opposite_world_edges() {
        let mut world = World::default();
        let far = (1_i64 << 59) - 100;
        for key in [i64vec3(far, -2048, -far), i64vec3(-far, 2047, far)] {
            let first = key * SIDE;
            world.set(first, Block::STONE);
            world.set(first - I64Vec3::X, Block::STONE);
            let vertices = build(&world, key);
            assert_eq!(vertices.len(), 20);
            assert!(
                vertices
                    .iter()
                    .all(|v| v.position.iter().all(|&x| x == 0. || x == 1.))
            );
            let adjacent = build(&world, key - I64Vec3::X);
            assert_eq!(adjacent.len(), 20);
            assert!(adjacent.iter().any(|v| v.position[0] == SIDE as f32));
        }
    }

    #[test]
    fn digging_through_a_deep_chunk_seam_exposes_the_virtual_neighbor() {
        use glam::Vec3Swizzles;
        use voxel42_world::chunk_of;

        let mut world = World::seeded(42);
        let hole = i64vec3(1 << 60, -30_007, -(1 << 60) + 4);
        let west = chunk_of(hole - I64Vec3::X);
        world.set_edit(hole, Block::AIR);
        for dx in -1..=1 {
            for dz in -1..=1 {
                world.load_column((west + i64vec3(dx, 0, dz)).xz());
            }
        }
        assert!(world.column_keys(west.xz()).any(|key| key == west));
        let wall = build(&world, west);
        assert_eq!(wall.len(), 4);
        assert!(wall.iter().all(|v| v.position[0] == SIDE as f32));
        world.set_edit(hole, Block::STONE);
        assert!(build(&world, west).is_empty());
    }

    #[test]
    fn one_quad_has_four_packed_vertices_and_two_triangles() {
        assert_eq!(size_of::<Vertex>(), 28);
        let indices = quad_indices();
        assert_eq!(indices[..12], [0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7]);
        assert_eq!(indices.len(), MAX_QUADS as usize * SIDE.pow(3) as usize * 6);
    }

    #[test]
    fn samples_match_world_at_all_chunk_corners() {
        let mut world = World::default();
        let key = i64vec3(-8, -1, 7);
        let origin = key * SIDE;
        for x in [-1, 0, SIDE - 1, SIDE] {
            for y in [-1, 0, SIDE - 1, SIDE + 4] {
                for z in [-8, 0, SIDE - 1, SIDE] {
                    let p = origin + i64vec3(x, y, z);
                    world.set(p, Block::STONE);
                    let neighbors = Neighbors::new(&world, key);
                    for offset in NORMALS.into_iter().chain([IVec3::ZERO]) {
                        let q = p + offset.as_i64vec3();
                        assert_eq!(neighbors.get((q - origin).as_ivec3()), world.get(q));
                    }
                }
            }
        }
    }
}
