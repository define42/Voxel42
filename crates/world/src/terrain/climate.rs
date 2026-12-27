//! Shared climate and terrain fields for version 10. The sampled fields drive
//! relief continuously. Local climate also biases the smaller landforms.
use super::{Terrain, WATER_LEVEL, mix, ramp};
use crate::{Block, HORIZONTAL_LIMIT};
use glam::I64Vec2;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Biome {
    Meadows,
    AutumnForest,
    PineForest,
    Desert,
    Savanna,
    Mountains,
    Snowlands,
    Wetlands,
    TropicalForest,
    Coast,
}

impl Biome {
    pub const ALL: [Self; 10] = [
        Self::Meadows,
        Self::AutumnForest,
        Self::PineForest,
        Self::Desert,
        Self::Savanna,
        Self::Mountains,
        Self::Snowlands,
        Self::Wetlands,
        Self::TropicalForest,
        Self::Coast,
    ];
}

/// All climate indices are normalized to 0..=100. Elevation is the top
/// terrain cell, before water, tree crowns, surface features or edits.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Climate {
    pub biome: Biome,
    pub temperature: i64,
    pub humidity: i64,
    pub elevation: i64,
    pub continentalness: i64,
    pub erosion: i64,
}

/// Inspect the initial landscape without generating or loading a column.
pub fn climate(seed: u32, p: I64Vec2) -> Climate {
    let edge = I64Vec2::splat(HORIZONTAL_LIMIT);
    Terrain(seed).climate(p.clamp(-edge, edge))
}

/// One terrain lattice sample for distant scenery. Unlike `climate`, this
/// skips neighboring samples, slope fitting and small surface features.
pub fn terrain_point(seed: u32, p: I64Vec2) -> Climate {
    let edge = I64Vec2::splat(HORIZONTAL_LIMIT);
    let point = Terrain(seed).point(p.clamp(-edge, edge));
    point.at(point.elevation)
}

#[derive(Clone, Copy)]
pub(super) struct Point {
    pub elevation: i64,
    pub gentle: bool,
    pub wide: bool,
    temperature: i64,
    humidity: i64,
    continent: i64,
    erosion: i64,
}

impl Point {
    /// Apply lapse cooling to the actual high corner of a slope.
    pub fn at(self, elevation: i64) -> Climate {
        let scale = |v: i64| (v * 100 + 128) / 256;
        let mut climate = Climate {
            biome: Biome::Meadows,
            elevation,
            temperature: scale((self.temperature - 3 * (elevation - 10).max(0)).max(0)),
            humidity: scale(self.humidity),
            continentalness: scale(self.continent),
            erosion: scale(self.erosion),
        };
        climate.biome = climate.classify(0);
        climate
    }
}

impl Climate {
    fn classify(self, variation: i64) -> Biome {
        let heat = self.temperature + variation;
        let moisture = self.humidity - variation;
        if self.continentalness < 29 + variation {
            Biome::Coast
        } else if self.elevation >= 19 + variation / 2 {
            Biome::Mountains
        } else if heat < 25 {
            Biome::Snowlands
        } else if moisture >= 62 && self.erosion >= 50 && self.elevation <= 6 {
            Biome::Wetlands
        } else if heat >= 60 && moisture < 36 {
            Biome::Desert
        } else if heat >= 58 && moisture < 52 {
            Biome::Savanna
        } else if heat >= 62 && moisture >= 57 {
            Biome::TropicalForest
        } else if heat < 42 {
            Biome::PineForest
        } else if moisture >= 49 {
            Biome::AutumnForest
        } else {
            Biome::Meadows
        }
    }
}

impl Terrain {
    pub(super) fn climate(&self, p: I64Vec2) -> Climate {
        self.surface_at(p).0
    }

    pub(super) fn point(&self, p: I64Vec2) -> Point {
        let distance = p.x.abs().max((p.y - 4).abs());
        let wild = ramp(distance, 40, 96);
        // Keep the crossing, river exits and the first hills clear on every seed.
        let field = |coarse, fine, valley| {
            if wild == 0 {
                return valley;
            }
            let v = 3 * self.sample(p, coarse) + self.sample(p, fine);
            mix(valley, (128 + v / 6).clamp(0, 256), wild)
        };
        // Each noise period selects its own stable coordinate hash channel.
        let temperature = field(224, 72, 132);
        let humidity = field(191, 59, 111);
        let continent = field(251, 85, 144);
        let erosion = field(137, 53, 155);
        let mut elevation = if wild < 256 { self.height(p) } else { 0 };
        let mut gentle = false;
        let mut wide = false;
        if wild != 0 {
            let broad = self.sample(p, 48);
            // Erosion softens broad hills and sheltered shores. Keep the
            // detailed height field on exposed ridges and around spawn.
            gentle = wild >= 128 && (continent < 76 || erosion + broad / 2 >= 136);
            let detail = self.sample(p, 16);
            let rock = self.sample(p, 8);
            // Long, weathered slopes are common on sheltered shores and
            // open plains. Exposed ridges retain more of their roughness.
            wide = wild >= 128 && erosion + rock / 2 + (92 - continent).max(0) >= 148;
            let hills = 8 + (broad * 5 + detail * 2 + rock) / 256;
            // Keep sheltered shorelines low. Rocky headlands rise faster
            // than open beaches as continentalness increases.
            let inland = ramp(continent, 49, 104);
            let rugged = 256 - ramp(erosion, 25, 129);
            let headland = ramp(continent, 50, 76) * rugged / 256;
            let shore = WATER_LEVEL + 1 + (continent - 54) / 8 + detail / 151 + 8 * headland / 256;
            let mut land = mix(shore, hills, inland);
            let uplift = ramp(continent, 93, 189) * rugged / 256;
            let ridge = 256 - (broad + detail / 3).abs().min(256);
            land += (18 * ridge + 19 * 256 + rock * 3) * uplift / 65536;

            // Sweep a ridge across the hot dry plains. Reduce X before
            // multiplication so dune crests continue beyond 2^53.
            let dry = ramp(temperature, 134, 174) * (256 - ramp(humidity, 78, 111)) / 256;
            let wave = (p.x.rem_euclid(32) * 16 + broad / 2 + detail / 5).rem_euclid(512);
            let crest = 256 - (wave - 256).abs();
            let dunes = 6 + (crest * crest * 8 / 65536) + broad / 90;
            let plains = inland * (256 - uplift) / 256;
            land = mix(land, dunes, dry * plains / 256);

            // Waterlogged basins oscillate around the water line to form
            // winding channels amongst walkable islands of mud and turf.
            let wet = ramp(humidity, 132, 174) * ramp(erosion, 95, 155) / 256;
            let bog = WATER_LEVEL + (detail * 2 + broad + rock / 2).div_euclid(233);
            land = mix(land, bog, wet * plains / 256);
            elevation = mix(elevation, land, wild);
        }
        Point {
            temperature,
            humidity,
            continent,
            erosion,
            elevation,
            gentle,
            wide,
        }
    }

    pub(super) fn ground(&self, p: I64Vec2, climate: Climate) -> Block {
        let y = climate.elevation;
        // Jitter material boundaries by a few climate points, never height.
        let roll = self.hash(p, 673);
        let patch = self.sample(p, 6);
        let variation = patch / 80 + i64::from(roll % 3) - 1;
        match climate.classify(variation) {
            Biome::Wetlands if y <= WATER_LEVEL + 1 || patch > -45 => Block::MUD,
            _ if y <= WATER_LEVEL => Block::SAND,
            Biome::Coast if y >= WATER_LEVEL + 4 => Block::STONE,
            Biome::Coast => Block::SAND,
            Biome::Desert if patch > 193 => Block::DRY_GRASS,
            Biome::Desert if y >= 12 && patch < -85 => Block::SANDSTONE,
            Biome::Desert => Block::SAND,
            Biome::Savanna => Block::DRY_GRASS,
            Biome::Mountains if climate.temperature < 17 || y >= 34 + patch / 80 => Block::SNOW,
            Biome::Mountains => Block::STONE,
            Biome::Snowlands => Block::SNOW,
            _ => Block::GRASS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SIDE, World};
    use glam::{i64vec2, i64vec3};

    #[test]
    fn every_biome_has_dry_ground_within_exploring_distance() {
        for seed in [42, 0, u32::MAX] {
            let terrain = Terrain(seed);
            let mut found = [0; Biome::ALL.len()];
            let mut surfaces = Vec::new();
            for z in (-1024..=1024).step_by(31) {
                for x in (-1024..=1024).step_by(31) {
                    let p = i64vec2(x, z);
                    let c = climate(seed, p);
                    for v in [c.temperature, c.humidity, c.continentalness, c.erosion] {
                        assert!((0..=100).contains(&v));
                    }
                    if c.elevation > WATER_LEVEL {
                        found[c.biome as usize] += 1;
                        surfaces.push((c.biome, terrain.ground(p, c)));
                    }
                }
            }
            for b in Biome::ALL {
                assert!(found[b as usize] > 10, "{seed} {b:?}");
            }
            for pair in [
                (Biome::Desert, Block::SAND),
                (Biome::Desert, Block::DRY_GRASS),
                (Biome::Savanna, Block::DRY_GRASS),
                (Biome::Snowlands, Block::SNOW),
                (Biome::Mountains, Block::STONE),
                (Biome::Mountains, Block::SNOW),
                (Biome::Wetlands, Block::MUD),
                (Biome::Coast, Block::SAND),
                (Biome::Coast, Block::STONE),
            ] {
                assert!(surfaces.contains(&pair), "{seed} {pair:?}");
            }
        }
    }

    #[test]
    fn climate_matches_visible_terrain_across_column_seams() {
        let mut world = World::seeded(42);
        let seed = world.seed().unwrap();
        for column in [
            i64vec2(-6, 0),
            i64vec2(11, 0),
            i64vec2(2, -8),
            i64vec2(1 << 52, -(1 << 55)),
        ] {
            let seam = column * SIDE;
            world.load_column(column);
            world.load_column(column - I64Vec2::X);
            for z in seam.y..seam.y + SIDE {
                let left = climate(seed, i64vec2(seam.x - 1, z));
                let right = climate(seed, i64vec2(seam.x, z));
                assert!(left.humidity.abs_diff(right.humidity) <= 3);
                assert!(left.continentalness.abs_diff(right.continentalness) <= 3);
                assert!(left.erosion.abs_diff(right.erosion) <= 3);
                for (x, c) in [(seam.x - 1, left), (seam.x, right)] {
                    let p = i64vec3(x, c.elevation, z);
                    let block = world.get(p).material();
                    // A trunk or outcrop can replace a slope, but never a full cube.
                    if !matches!(
                        block,
                        Block::WOOD | Block::CACTUS | Block::STONE | Block::SANDSTONE
                    ) {
                        assert_eq!(block, Terrain(seed).ground(i64vec2(x, z), c), "{p}");
                    }
                    assert!(world.solid(p));
                }
            }
        }
    }
}
