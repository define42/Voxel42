//! Wild homes belong to the unedited landscape. Both the server and the
//! browser can locate them before streaming any terrain or meeting a player.
use super::{Biome, SIDE, Terrain, WATER_LEVEL};
use crate::{HORIZONTAL_LIMIT, player::Position};
use glam::{I64Vec2, Vec3Swizzles, i64vec2, i64vec3, vec3};
use std::cell::OnceCell;

pub(crate) const REGION_SIZE: i64 = 24;
pub(crate) const REGION_OFFSET: I64Vec2 = i64vec2(12, 8);

pub(crate) fn wild_home(seed: u32, region: [i64; 2]) -> Option<(u8, Position)> {
    // An independent channel keeps one in five of the same regions for
    // every visit. Skip the expensive terrain scan in the other four.
    if !Terrain(seed)
        .hash(I64Vec2::from_array(region), 1200)
        .is_multiple_of(5)
    {
        return None;
    }
    candidate(seed, region)
}

fn candidate(seed: u32, region: [i64; 2]) -> Option<(u8, Position)> {
    // Bound the indices before multiplying. Keep the crossing empty.
    const LIMIT: i64 = HORIZONTAL_LIMIT / REGION_SIZE + 1;
    if region == [0, 0] || region.iter().any(|r| !(-LIMIT..=LIMIT).contains(r)) {
        return None;
    }
    let terrain = Terrain(seed);
    let key = I64Vec2::from_array(region);
    let origin = key * REGION_SIZE - REGION_OFFSET + (REGION_SIZE - SIDE) / 2;

    // Scan the inner 16×16 patch once for roots, boughs and outcrops.
    // Overhead canopy is fine if it leaves room for a flier underneath.
    let mut lowest = [[i64::MAX; SIDE as usize]; SIDE as usize];
    terrain.decorate(origin, |cell, _, _| {
        let d = cell.xz() - origin;
        if d.min_element() >= 0 && d.max_element() < SIDE {
            let y = &mut lowest[d.y as usize][d.x as usize];
            *y = (*y).min(cell.y);
        }
    });

    // Keep a one-cell margin around each candidate for its body.
    const WIDTH: i64 = SIDE - 2;
    for channel in 1201..=1216 {
        let n = i64::from(terrain.hash(key, channel));
        let x = 1 + n % WIDTH;
        let z = 1 + n / WIDTH % WIDTH;
        let p = origin + i64vec2(x, z);
        if p.abs().max_element() >= HORIZONTAL_LIMIT {
            continue;
        }
        // Nine cells share four rows of corners. Grading needs at most
        // three more points on either side. Sample each location only once
        // and skip the rest of the patch when the center is unsuitable.
        let patch = [const { [const { OnceCell::new() }; 10] }; 10];
        let at = |q: I64Vec2| {
            let d = q - p + 4;
            *patch[d.y as usize][d.x as usize].get_or_init(|| terrain.point(q))
        };
        let (site, ground) = terrain.surface_piece(p, at);
        let h = site.elevation;
        if ground.shape() != crate::Shape::Cube
            || h < WATER_LEVEL
            || (z - 1..=z + 1)
                .any(|j| (x - 1..=x + 1).any(|i| lowest[j as usize][i as usize] <= h + 3))
        {
            continue;
        }
        // A home needs a flat floor and a clear 3×3 footprint. Use the
        // actual graded surface, including its quarter-height corners.
        if (-1..=1).any(|dz| {
            (-1..=1).any(|dx| {
                (dx != 0 || dz != 0)
                    && terrain.surface_piece(p + i64vec2(dx, dz), at).0.elevation > h
            })
        }) {
            continue;
        }
        let favorite = match site.biome {
            Biome::Meadows | Biome::Wetlands | Biome::Coast | Biome::TropicalForest => 0,
            Biome::Desert | Biome::Savanna | Biome::AutumnForest => 1,
            Biome::Mountains | Biome::Snowlands | Biome::PineForest => 2,
        };
        // Two in three sites favor the local species. The rest keep long
        // stretches of the same biome varied.
        let kind = match ((n >> 16) % 6) as u8 {
            rare @ 0..=2 => rare,
            _ => favorite,
        };
        let feet = i64vec3(p.x, h + 1 + i64::from(kind == 2), p.y);
        return Some((kind, Position::new(feet, vec3(0.5, 0., 0.5))));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Shape, World, chunk_of, climate};
    use glam::I64Vec3;

    #[test]
    fn about_one_in_five_viable_homes_remains_at_the_same_site() {
        let mut viable = 0;
        let mut kept = 0;
        for seed in [0, 42, 2026, u32::MAX] {
            for x in -16..16 {
                for z in 8..40 {
                    let key = [x, z];
                    let site = candidate(seed, key);
                    viable += usize::from(site.is_some());
                    if let Some(home) = wild_home(seed, key) {
                        assert_eq!(site, Some(home));
                        kept += 1;
                    }
                }
            }
        }
        let fraction = kept as f32 / viable as f32;
        assert!((0.18..=0.22).contains(&fraction), "{kept} of {viable}");
        println!("Retained {kept} of {viable} viable homes on four seeds");
    }

    fn check_site(seed: u32, region: [i64; 2]) -> Biome {
        let (kind, feet) = candidate(seed, region).unwrap();
        assert!(feet.is_valid());
        let local = feet.block.xz() + REGION_OFFSET - I64Vec2::from_array(region) * REGION_SIZE;
        assert!(local.min_element() >= 5 && local.max_element() < REGION_SIZE - 5);
        let site = climate(seed, feet.block.xz());
        assert_eq!(feet.block.y, site.elevation + 1 + i64::from(kind == 2));
        let base = feet.block.with_y(site.elevation);
        let mut world = World::seeded(seed);
        for x in -1..=1 {
            for z in -1..=1 {
                let p = base + i64vec3(x, 0, z);
                world.load_column(chunk_of(p).xz());
                for y in 1..=3 {
                    let cell = world.get(p + I64Vec3::Y * y);
                    assert!(
                        !cell.is_solid() && !cell.is_water(),
                        "{seed} {region:?} {cell:?}"
                    );
                }
            }
        }
        assert!(world.solid(base));
        assert_eq!(world.get(base).shape(), Shape::Cube);
        site.biome
    }

    #[test]
    fn homes_match_generated_ground_and_clear_foliage_in_every_biome() {
        let mut seen = [false; Biome::ALL.len()];
        for region in [
            [-15, -32], // Coast
            [-2, -32],  // Snowlands
            [2, -32],   // PineForest
            [14, -32],  // Desert
            [16, -32],  // Meadows
            [-29, -31], // Savanna
            [-31, -30], // AutumnForest
            [-7, -25],  // Wetlands
            [-22, -23], // Mountains
            [-4, -19],  // TropicalForest
        ] {
            seen[check_site(42, region) as usize] = true;
        }
        assert!(seen.into_iter().all(|v| v));
        assert_ne!(candidate(0, [1, 0]), candidate(42, [1, 0]));
    }

    #[test]
    fn extreme_coordinates_stay_in_their_region_or_have_no_home() {
        let edge = HORIZONTAL_LIMIT / REGION_SIZE;
        check_site(0, [-edge, edge]);
        check_site(u32::MAX, [1 << 56, -(1 << 56)]);
        for region in [[0, 0], [i64::MAX, 0], [0, i64::MIN], [edge + 1, -edge]] {
            assert!(wild_home(42, region).is_none());
        }
    }
}
