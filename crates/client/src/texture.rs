//! Pixel art shared by the world renderer and block icons.
mod garden;
pub mod skins;

use voxel42_world::Block;

pub const SIZE: usize = 16;
const WIDTH: usize = 3 * SIZE;
// Group the four garden stages by maturity, with full-size icons first.
pub const WATER_ROW: usize = Block::MATERIAL_COUNT + 4 * Block::PLANTS.len();
pub const ROWS: usize = WATER_ROW + 1;
const _: () = assert!(ROWS <= i8::MAX as usize + 1);

// Skip the original shaped block IDs and vegetation between the two
// ranges of solid materials. Only the base cubes need atlas rows.
const ID_GAP: u16 = Block::SNOW.id() - Block::SAND.id() - 1;

pub fn solid_at(row: usize) -> Block {
    let id = row as u16;
    let offset = if id > Block::SAND.id() { ID_GAP } else { 0 };
    Block::new(id + offset, 0, 0).unwrap()
}

/// GPU rows are small signed indices. Unknown block IDs share the stone
/// texture, leaving negative rows free for sky, blades and explorers.
pub fn atlas_row(block: Block) -> i8 {
    if block.is_water() {
        WATER_ROW as i8
    } else if block.is_plant() {
        let species = usize::from(block.id() - Block::FLOWER.id());
        let stage = usize::from(3 - block.state());
        (Block::MATERIAL_COUNT + stage * Block::PLANTS.len() + species) as i8
    } else if block.is_known() {
        let id = block.material().id();
        let offset = if id >= Block::SNOW.id() { ID_GAP } else { 0 };
        (id - offset) as i8
    } else {
        Block::STONE.id() as i8
    }
}

// Each digit selects a shade from dark (0) to light (5). The masks wrap at
// their edges so the same material can cover an entire wall or hillside.
type Mask = [&'static [u8; SIZE]; SIZE];

const MEADOW: Mask = [
    b"2221133222233322",
    b"2211222223322212",
    b"3233221122222112",
    b"2234421222123322",
    b"1123222233222221",
    b"2222222334221222",
    b"2332212222222322",
    b"2321112222122343",
    b"2220123322122232",
    b"1222223522232221",
    b"2222322222342111",
    b"2333222122222222",
    b"2322211222122332",
    b"2211222233223422",
    b"1222222342222221",
    b"2222332222112222",
];
const EARTH: Mask = [
    b"2332112221333222",
    b"2222212322232223",
    b"1222343222112222",
    b"1122332221001232",
    b"1222223322111332",
    b"2231123222222222",
    b"3321022133322213",
    b"4221122232221113",
    b"3222233222221222",
    b"2133234212233322",
    b"2112222212235432",
    b"2222111112223322",
    b"1342211223322222",
    b"1332222333222121",
    b"2221122222211122",
    b"2232112222232222",
];
const SLATE: Mask = [
    b"1222233322222211",
    b"2233333222222122",
    b"2244322222111222",
    b"2332221111122222",
    b"2222110222233332",
    b"2221122223344433",
    b"1112222233333321",
    b"2222233332222122",
    b"2233322222211122",
    b"3332222110122233",
    b"4222211122222334",
    b"2221222222233333",
    b"1112223333332222",
    b"2222333332222111",
    b"2223432222111222",
    b"1223322222222211",
];
const BARK: Mask = [
    b"1223312321122321",
    b"1234212331122310",
    b"1233211231133210",
    b"1233110221233210",
    b"2231120121233111",
    b"2331221121243112",
    b"3321232121232123",
    b"3321232121132133",
    b"3211233121022143",
    b"3211233221022143",
    b"2211333221123133",
    b"1211332111223112",
    b"1121342111233112",
    b"1121342111233212",
    b"1122332121233211",
    b"1122331221123321",
];
const FOLIAGE: Mask = [
    b"3321144312233112",
    b"2201332122332144",
    b"1044221124452133",
    b"1333122333311222",
    b"2221022332114311",
    b"4101232112033213",
    b"3123442121222124",
    b"2133321114421133",
    b"1122210433312322",
    b"3114312332113442",
    b"2113222211223321",
    b"1044311102332111",
    b"1332123323442144",
    b"1221145322221332",
    b"2212332121112221",
    b"4311221043322113",
];
const NEEDLES: Mask = [
    b"3421124321102321",
    b"1231242114214312",
    b"3133421311332224",
    b"4213112432132441",
    b"2321223112324120",
    b"1212421214231132",
    b"2132213431221243",
    b"4312102212413411",
    b"1122411231122132",
    b"3213223422412432",
    b"1431232111323211",
    b"1122431242131142",
    b"2321213421124431",
    b"1421312212132112",
    b"2133421042321133",
    b"1212211133212432",
];
const BROADLEAF: Mask = [
    b"2231102332111233",
    b"3211233321044212",
    b"2024432212443321",
    b"1134322123433221",
    b"2433221123322112",
    b"3322114312211234",
    b"2211344321113433",
    b"1023433210234332",
    b"1123322144233221",
    b"4122212443322114",
    b"3411013433210133",
    b"3212312332112433",
    b"2124431221024332",
    b"1234322112233321",
    b"2333221024433211",
    b"3322111243322112",
];
const FACETS: Mask = [
    b"1222233444433211",
    b"2432223344333243",
    b"3433322333334533",
    b"3434333223345332",
    b"3443433223453321",
    b"2343343224533211",
    b"2343333443322111",
    b"1233334553211100",
    b"1233345432111000",
    b"1233453322110001",
    b"1334533221211001",
    b"1345332210122101",
    b"2453322110013211",
    b"2533221110001321",
    b"2432211110000112",
    b"1222111111111111",
];

const TURF: [u32; 6] = [0x319579, 0x46aa80, 0x58ba88, 0x70ca8e, 0x9bdb8b, 0xffdf84];
const SOIL: [u32; 6] = [0x694052, 0x885051, 0xa46149, 0xb76f50, 0xc68157, 0xd9965e];
const STONE: [u32; 5] = [0x64667e, 0x767892, 0x898aa1, 0x9496ac, 0xa7a6b8];
const SAND: [u32; 5] = [0xbb764a, 0xd4965a, 0xe7ae69, 0xf0bf7a, 0xffdc99];
const SNOW: [u32; 5] = [0x9ab8da, 0xb9d3ee, 0xd7e9f8, 0xeaf6ff, 0xffffff];
const STRAW: [u32; 6] = [0x806130, 0xad8737, 0xcca34a, 0xe7bf64, 0xf8d77f, 0xffecad];
const MUD: [u32; 6] = [0x352535, 0x483035, 0x5d413e, 0x705048, 0x865f4e, 0x996c58];
const PINE: [u32; 6] = [0x102e42, 0x16434d, 0x1e5958, 0x2f726c, 0x4f897a, 0x7cae8c];
const LEAVES: [u32; 6] = [0x143e36, 0x185632, 0x247538, 0x40973e, 0x68bb49, 0xa2d659];
const CACTUS: [u32; 6] = [0x244d38, 0x366540, 0x4a854b, 0x6da356, 0x95bd5e, 0xfde5a2];
const ACACIA: [u32; 6] = [0x49401f, 0x605624, 0x827227, 0x9c9034, 0xbfb448, 0xe5ca6a];
const SANDSTONE: [u32; 5] = [0x954637, 0xb35e42, 0xce7950, 0xe39864, 0xf4be86];
const AMBER: [u32; 6] = [0xc75125, 0xe47424, 0xf89424, 0xffac27, 0xffca44, 0xffe07a];
const RED: [u32; 6] = [0xad2c42, 0xd84332, 0xe7592f, 0xf56930, 0xff8639, 0xffac51];
const MOSS: [u32; 6] = [0x174953, 0x185f5a, 0x24735a, 0x338763, 0x47a976, 0x70bf79];
const CRYSTAL: [u32; 6] = [0x147c91, 0x14b3bb, 0x0fdfd2, 0x43f4d0, 0x91fff0, 0xf1fff8];
const WOOD: [u32; 5] = [0x512d39, 0x69393b, 0x7e4037, 0x925339, 0xad673d];

// Stagger each course by half a brick. Keep the recessed mortar in the same
// place in both the pigment and the relief, including across tile boundaries.
fn brick_cell(x: usize, y: usize) -> Option<(usize, usize)> {
    let col = (x + (y / 4) * 4) % 8;
    let row = y % 4;
    (col != 7 && row != 3).then_some((col, row))
}

// Stagger the spines on raised ribs. The cap gathers those ribs around
// a bright new growth point, with the same contours in its normal map.
fn cactus(x: usize, y: usize, side: bool) -> usize {
    if side {
        return match (x % 4, (y + 3 * (x / 4)) % 8) {
            (2, 0) => 5,
            (2, 1) => 0,
            (u, _) => [1, 2, 4, 3][u],
        };
    }
    let (u, v) = (x.min(15 - x), y.min(15 - y));
    if u.min(v) >= 6 {
        5
    } else if u == v || u.max(v) == 7 {
        1
    } else {
        2 + u.min(v) / 2
    }
}

fn texels(x: usize, y: usize) -> [(Block, [u32; 3]); Block::MATERIAL_COUNT - 1] {
    let shade = |mask: &Mask| usize::from(mask[y][x] - b'0');
    let earth = SOIL[shade(&EARTH)];
    let grass = shade(&MEADOW);
    let rock = shade(&SLATE);
    let leaf = shade(&FOLIAGE);

    // Darken the turf where it hangs over the soil and casts a narrow shadow.
    let fringe = [4, 4, 5, 6, 4, 3, 3, 4, 5, 4, 4, 6, 5, 5, 3, 4][x];
    let edge = |palette: &[u32; 6], shadow| {
        if y < fringe {
            palette[grass.saturating_sub(y / 3)]
        } else if y == fringe {
            shadow
        } else if y == fringe + 1 {
            0x713e40
        } else {
            earth
        }
    };

    // Rounded, slightly off-center growth rings on the cut ends.
    let dx = x.abs_diff(7);
    let dy = y.abs_diff(8);
    let radius = (dx.max(dy) + dx.min(dy) / 3).min(8);
    let ring = [
        0x9c5037, 0xd78947, 0xb5693a, 0xde9253, 0xe8a663, 0xb87142, 0xecad66, 0x974d35, 0x69393b,
    ][radius];

    let brick = match brick_cell(x, y) {
        None => 0x774453,
        Some((0..=4, 0)) => 0xe28e5a,
        Some((6, _) | (_, 2)) => 0xa55245,
        _ if rock > 2 => 0xd57652,
        _ => 0xbd6146,
    };

    let cap = CACTUS[cactus(x, y, false)];
    [
        (Block::GRASS, [TURF[grass], edge(&TURF, 0x337560), earth]),
        (Block::STONE, [STONE[rock]; 3]),
        (Block::WOOD, [ring, WOOD[shade(&BARK)], ring]),
        (Block::AMBER, [AMBER[leaf]; 3]),
        (Block::CRYSTAL, [CRYSTAL[shade(&FACETS)]; 3]),
        (Block::BRICK, [brick; 3]),
        (Block::SOIL, [earth; 3]),
        (Block::RED, [RED[leaf]; 3]),
        (Block::MOSS, [MOSS[leaf]; 3]),
        (Block::SAND, [SAND[rock]; 3]),
        (Block::SNOW, [SNOW[rock]; 3]),
        (
            Block::DRY_GRASS,
            [STRAW[grass], edge(&STRAW, 0x87602f), earth],
        ),
        (Block::MUD, [MUD[shade(&EARTH)]; 3]),
        (Block::NEEDLES, [PINE[shade(&NEEDLES)]; 3]),
        (Block::LEAVES, [LEAVES[shade(&BROADLEAF)]; 3]),
        (Block::CACTUS, [cap, CACTUS[cactus(x, y, true)], cap]),
        (Block::ACACIA, [ACACIA[leaf]; 3]),
        (Block::SANDSTONE, [SANDSTONE[rock]; 3]),
    ]
}

// Signed tile-space height derivatives and roughness offset. Each shape
// reuses the same tile, projected into its own face plane by the shader.
fn surface(block: Block, x: usize, y: usize) -> [i16; 3] {
    let side = x / SIZE == 1;
    let x = x % SIZE;
    match block {
        Block::BRICK => match brick_cell(x, y) {
            None => [0, 0, 110],
            Some((u, v)) => {
                let bevel = |n, end| match n {
                    0 => 85,
                    n if n == end => -85,
                    _ => 0,
                };
                [bevel(u, 6), bevel(v, 2), -25]
            }
        },
        Block::CRYSTAL => {
            // Four planar facets meet at the bright diagonal ridge. Use a
            // steeper bevel around the perimeter and polish the narrow crest.
            let u = (2 * x) as i16 - (SIZE - 1) as i16;
            let v = (2 * y) as i16 - (SIZE - 1) as i16;
            let rim = (SIZE - 3) as i16;
            if FACETS[y][x] == b'5' {
                [0, 0, -100]
            } else if u.abs().max(v.abs()) >= rim {
                let bevel = |n: i16| if n.abs() >= rim { -85 * n.signum() } else { 0 };
                [bevel(u), bevel(v), 64]
            } else {
                let ridge = -57 * (u + v + 1).signum();
                let cut = -24 * (u - v).signum();
                [ridge + cut, ridge - cut, 0]
            }
        }
        Block::AMBER
        | Block::RED
        | Block::MOSS
        | Block::ACACIA
        | Block::NEEDLES
        | Block::LEAVES
        | Block::CACTUS => {
            // Take central differences within this tile, wrapping each edge.
            let height = |x: usize, y: usize| {
                let (x, y) = (x % SIZE, y % SIZE);
                let mask = match block {
                    Block::NEEDLES => &NEEDLES,
                    Block::LEAVES => &BROADLEAF,
                    Block::CACTUS => return cactus(x, y, side) as i16,
                    _ => &FOLIAGE,
                };
                i16::from(mask[y][x] - b'0')
            };
            [
                14 * (height(x + 1, y) - height(x + SIZE - 1, y)),
                14 * (height(x, y + 1) - height(x, y + SIZE - 1)),
                50 - 20 * height(x, y),
            ]
        }
        _ => [0; 3],
    }
}

/// RGBA8 companion to the solid rows of the color atlas. A byte value of 128
/// means zero slope or unchanged roughness. Continuous fields use WGSL detail.
pub fn surface_atlas() -> Vec<u8> {
    let mut image = Vec::with_capacity(Block::MATERIAL_COUNT * SIZE * WIDTH * 4);
    for row in 0..Block::MATERIAL_COUNT {
        let block = solid_at(row);
        for y in 0..SIZE {
            for x in 0..WIDTH {
                let [du, dv, roughness] = surface(block, x, y).map(|v| (128 + v) as u8);
                image.extend_from_slice(&[du, dv, roughness, 255]);
            }
        }
    }
    image
}

/// Air and continuous grass never sample their relief tiles. Reuse those
/// two rows for a periodic lattice, packing all four corners into one fetch.
pub fn cache_grain(image: &mut [u8]) {
    // Match hash() in voxel.wgsl at integer grid points.
    fn sample(x: usize, y: usize) -> u8 {
        let a = ((x % 32) as f32 * 0.1031).fract();
        let b = ((y % 32) as f32 * 0.11369).fract();
        let d = a * (b + 19.19) + b * (a + 19.19);
        let h = (((a + d) + (b + d)) * (a + d)).fract();
        (h * 255.).round() as u8
    }

    for y in 0..32 {
        for x in 0..32 {
            let i = (y * WIDTH + x) * 4;
            image[i..i + 4].copy_from_slice(&[
                sample(x, y),
                sample(x, y + 1),
                sample(x + 1, y),
                sample(x + 1, y + 1),
            ]);
        }
    }
}

/// Each material occupies one row of three RGBA8 tiles (top, side, bottom).
/// The air row is transparent. Cutout sprites follow the solid materials.
pub fn atlas() -> Vec<u8> {
    let mut image = vec![0; WIDTH * SIZE * ROWS * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            for (block, faces) in texels(x, y) {
                let row = atlas_row(block) as usize * SIZE + y;
                for (face, rgb) in faces.into_iter().enumerate() {
                    let offset = 4 * (row * WIDTH + face * SIZE + x);
                    let [_, r, g, b] = rgb.to_be_bytes();
                    image[offset..offset + 4].copy_from_slice(&[r, g, b, 255]);
                }
            }
        }
    }
    // A compact rippled tile for the water tool. The actual river uses
    // animated normals, the opaque scene and a depth-dependent tint.
    let start = WATER_ROW * WIDTH * SIZE * 4;
    for (i, pixel) in image[start..].as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y, face) = (i % SIZE, i / WIDTH, i % WIDTH / SIZE);
        let wave = (y + (x / 4 + y / 6) % 2 + 5 * face) % 7;
        let gleam = wave == 1 && (x + 3 * y) % 11 < 6;
        *pixel = match (face, y, gleam) {
            (0, _, true) => [204, 255, 255, 255],
            (0, _, _) if wave < 3 => [85, 234, 244, 255],
            (0, _, _) => [30, 188, 225, 255],
            (_, 0..=1, _) => [107, 250, 255, 255],
            (_, _, true) => [30, 184, 227, 255],
            (_, 2..=7, _) => [20, 139, 207, 255],
            _ => [23, 100, 180, 255],
        };
    }
    for kind in Block::PLANTS {
        for stage in 0..=3 {
            let block = Block::new(kind.id(), stage, 0).unwrap();
            let start = atlas_row(block) as usize * SIZE * WIDTH * 4;
            let row = &mut image[start..start + SIZE * WIDTH * 4];
            for (i, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let x = i % WIDTH;
                *pixel = garden::pixel(block, x / SIZE, x % SIZE, i / WIDTH);
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel42_world::Mapping;

    #[test]
    fn biome_materials_fill_the_rows_between_sand_and_plant_sprites() {
        let image = atlas();
        let mut tiles = std::collections::HashSet::new();
        let row_bytes = WIDTH * SIZE * 4;
        for (i, block) in [
            Block::SNOW,
            Block::DRY_GRASS,
            Block::MUD,
            Block::NEEDLES,
            Block::LEAVES,
            Block::CACTUS,
            Block::ACACIA,
            Block::SANDSTONE,
        ]
        .into_iter()
        .enumerate()
        {
            let row = atlas_row(block) as usize;
            // These are also the row numbers used by ground() in renderer/surfaces.wgsl.
            assert_eq!(row, 11 + i);
            assert_eq!(solid_at(row), block);
            assert!(tiles.insert(&image[row * row_bytes..(row + 1) * row_bytes]));
        }
        assert_eq!(atlas_row(Block::new(Block::FLOWER.id(), 3, 0).unwrap()), 19);
        assert_eq!(atlas_row(Block::SPRING) as usize, ROWS - 1);
    }

    #[test]
    fn grain_corners_match_across_the_wrap_without_overwriting_relief() {
        let mut detail = surface_atlas();
        let original = detail.clone();
        cache_grain(&mut detail);
        let pixels = detail.as_chunks::<4>().0;
        let at = |x: usize, y: usize| pixels[(y % 32) * WIDTH + x % 32];
        for y in 0..32 {
            for x in 0..32 {
                let [_, up, right, diagonal] = at(x, y);
                assert_eq!(up, at(x, y + 1)[0]);
                assert_eq!(right, at(x + 1, y)[0]);
                assert_eq!(diagonal, at(x + 1, y + 1)[0]);
            }
        }
        for row in 0..Block::MATERIAL_COUNT {
            if solid_at(row).mapping() == Mapping::Individual && !solid_at(row).is_air() {
                let range = row * WIDTH * SIZE * 4..(row + 1) * WIDTH * SIZE * 4;
                assert_eq!(detail[range.clone()], original[range]);
            }
        }
    }

    #[test]
    fn surface_tiles_align_with_individually_mapped_solids() {
        let detail = surface_atlas();
        let row_bytes = WIDTH * SIZE * 4;
        assert_eq!(detail.len(), Block::MATERIAL_COUNT * row_bytes);
        for (index, row) in detail.chunks_exact(row_bytes).enumerate() {
            let block = solid_at(index);
            assert_eq!(atlas_row(block) as usize, index);
            let pixels = row.as_chunks::<4>().0;
            let has_detail = pixels.iter().any(|p| p[..3] != [128; 3]);
            assert_eq!(
                has_detail,
                !block.is_air() && block.mapping() == Mapping::Individual
            );
            assert!(pixels.iter().all(|p| p[3] == 255 && !p.contains(&0)));
            for line in pixels.as_chunks::<WIDTH>().0 {
                let tiles = line.as_chunks::<SIZE>().0;
                assert_eq!(tiles[0], tiles[2]);
                assert_eq!(tiles[0] != tiles[1], block == Block::CACTUS);
            }
        }
    }

    #[test]
    fn brick_bevels_follow_staggered_mortar() {
        let color = atlas();
        let detail = surface_atlas();
        for y in 0..SIZE {
            for x in 0..SIZE {
                let i = ((usize::from(Block::BRICK.id()) * SIZE + y) * WIDTH + x) * 4;
                let mortar = color[i..i + 3] == [0x77, 0x44, 0x53];
                assert_eq!(mortar, detail[i + 2] > 128);
                if mortar {
                    assert_eq!(&detail[i..i + 2], &[128, 128]);
                }
            }
        }
        for (x, y) in [(0, 0), (4, 4)] {
            assert!(surface(Block::BRICK, x, y + 1)[0] > 0);
            assert!(surface(Block::BRICK, x + 6, y + 1)[0] < 0);
            assert!(surface(Block::BRICK, x + 3, y)[1] > 0);
            assert!(surface(Block::BRICK, x + 3, y + 2)[1] < 0);
        }
    }

    #[test]
    fn crystal_planes_share_a_slope_and_leaves_wrap_at_the_seams() {
        let crystal = |x, y| surface(Block::CRYSTAL, x, y);
        assert_eq!(crystal(5, 3), crystal(6, 3));
        assert!(crystal(5, 3)[0] > 0 && crystal(9, 11)[0] < 0);
        assert!(crystal(8, 7)[2] < crystal(5, 3)[2]);
        for block in [Block::AMBER, Block::RED, Block::MOSS] {
            let [du, dv, _] = surface(block, 0, 0);
            assert!(du > 0 && dv < 0);
        }
    }

    #[test]
    fn garden_and_air_allow_transparency_but_solid_tiles_do_not() {
        let image = atlas();
        let row_bytes = WIDTH * SIZE * 4;
        assert_eq!(image.len(), ROWS * row_bytes);
        assert!(image[..row_bytes].iter().all(|&v| v == 0));
        assert!(
            image[row_bytes + 3..Block::MATERIAL_COUNT * row_bytes]
                .iter()
                .step_by(4)
                .all(|&a| a == 255)
        );
        for (i, kind) in Block::PLANTS.into_iter().enumerate() {
            for stage in 0..=3 {
                let block = Block::new(kind.id(), stage, 0).unwrap();
                let row = atlas_row(block) as usize;
                assert_eq!(
                    row,
                    Block::MATERIAL_COUNT + i + usize::from(3 - stage) * Block::PLANTS.len()
                );
                for column in 0..3 {
                    let opaque = (0..SIZE)
                        .map(|y| {
                            let first = row * row_bytes + 4 * (y * WIDTH + column * SIZE);
                            image[first + 3..first + SIZE * 4]
                                .iter()
                                .step_by(4)
                                .filter(|&&a| a == 255)
                                .count()
                        })
                        .sum::<usize>();
                    assert!((1..SIZE * SIZE).contains(&opaque));
                }
            }
        }
    }

    #[test]
    fn grass_has_a_turf_edge_and_soil_base() {
        let image = atlas();
        let row = |block: Block, y: usize| {
            let start = (atlas_row(block) as usize * SIZE + y) * WIDTH * 4;
            &image[start..start + WIDTH * 4]
        };
        for block in [Block::GRASS, Block::DRY_GRASS] {
            let grass = row(block, 0);
            assert_eq!(&grass[..SIZE * 4], &grass[SIZE * 4..SIZE * 8]);
            for y in 0..SIZE {
                let bottom = 2 * SIZE * 4;
                assert_eq!(&row(block, y)[bottom..], &row(Block::SOIL, y)[bottom..]);
            }
        }
    }
}
