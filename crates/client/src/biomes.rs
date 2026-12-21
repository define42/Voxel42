//! Single-player destinations. Sample a bounded area around the landing site
//! without changing the active world, streaming meshes or writing to the save.
use glam::{I64Vec2, i64vec2};
use voxel42_world::{Biome, SIDE, WATER_LEVEL, World, climate};

pub fn destinations(seed: u32) -> [Option<I64Vec2>; Biome::ALL.len()] {
    let mut sites = [None; Biome::ALL.len()];
    let mut scores = [0; Biome::ALL.len()];
    // Visit one square ring at a time. Prefer a recognizable stretch of the
    // biome ahead of the player (north), with open water along a shore.
    // Start beyond the spawn valley. Cap even pathological searches at
    // 1,536 blocks, omitting any biome that has no dry sample in range.
    for r in 4..=64 {
        for i in -r..r {
            for p in [
                i64vec2(i, -r),
                i64vec2(r, i),
                i64vec2(-i, r),
                i64vec2(-r, -i),
            ] {
                let p = p * 24;
                let here = climate(seed, p);
                let b = here.biome as usize;
                if here.elevation < WATER_LEVEL || scores[b] == 6 {
                    continue;
                }
                let mut score = 1;
                let mut water = 0;
                for (dx, dz) in [(-12, -8), (12, -8), (0, -16), (0, -28)] {
                    let ahead = climate(seed, p + i64vec2(dx, dz));
                    score += u8::from(ahead.biome == here.biome);
                    water += u8::from(ahead.elevation < WATER_LEVEL);
                }
                score += u8::from(match here.biome {
                    Biome::Wetlands => water > 0,
                    Biome::Coast => water >= 2 && here.elevation > WATER_LEVEL,
                    Biome::Mountains => here.elevation >= 32,
                    _ => water == 0,
                });
                if score > scores[b] {
                    scores[b] = score;
                    sites[b] = Some(p);
                }
            }
        }
        if scores.iter().all(|&s| s == 6) {
            break;
        }
    }
    sites.map(|site| site.map(|p| overlook(seed, p)))
}

// Check a small patch of the actual landscape, including the tree crowns.
// A climate sample alone could drop a visitor facing the side of a trunk.
fn overlook(seed: u32, center: I64Vec2) -> I64Vec2 {
    let biome = climate(seed, center).biome;
    let mut world = World::seeded(seed);
    let mut heights = [[0; 25]; 25];
    let nw = center - i64vec2(12, 16);
    let column = |p: I64Vec2| p.div_euclid(I64Vec2::splat(SIDE));
    let lo = column(nw);
    let hi = column(nw + 24);
    for z in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            world.load_column(i64vec2(x, z));
        }
    }
    for (z, row) in heights.iter_mut().enumerate() {
        for (x, y) in row.iter_mut().enumerate() {
            let p = nw + i64vec2(x as i64, z as i64);
            *y = world.surface_y(p.x, p.y).unwrap();
        }
    }
    let mut best = (i64::MIN, center);
    for z in 8..=24 {
        for x in 4..=20 {
            let p = nw + i64vec2(x as i64, z as i64);
            let here = climate(seed, p);
            if here.biome != biome || here.elevation < WATER_LEVEL {
                continue;
            }
            let h = heights[z][x];
            // Reward a clear view over the foreground, with a slight drop
            // ahead, and water near the player in both shoreline biomes.
            let mut score = -(p - center).abs().element_sum();
            if matches!(
                biome,
                Biome::Meadows | Biome::Desert | Biome::TropicalForest
            ) && h > here.elevation
            {
                score -= 50;
            }
            for depth in [1, 2, 4, 6, 8] {
                for column in [x - depth / 2, x, x + depth / 2] {
                    let y = heights[z - depth][column];
                    score -= (y + 1 - h).clamp(0, 4) * 4;
                    if matches!(biome, Biome::Coast | Biome::Wetlands) && y < WATER_LEVEL {
                        score += if biome == Biome::Coast { 1 } else { 3 };
                    }
                }
            }
            if score > best.0 {
                best = (score, p);
            }
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_land_in_the_requested_biome() {
        for seed in [42, 0, 175, u32::MAX] {
            let sites = destinations(seed);
            assert_eq!(sites, destinations(seed));
            for (biome, site) in Biome::ALL.into_iter().zip(sites) {
                let p = site.unwrap();
                let c = climate(seed, p);
                assert_eq!(c.biome, biome);
                assert!(c.elevation >= WATER_LEVEL);
                let mut world = World::seeded(seed);
                world.load_column(p.div_euclid(I64Vec2::splat(SIDE)));
                assert!(world.surface_y(p.x, p.y).unwrap() >= c.elevation);
            }
        }
    }
}
