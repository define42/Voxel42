//! Low outcrops, sediment shelves and erosion cuts on level stretches.
//! A single seeded choice describes a whole formation, including its
//! corners. No placement depends on a generated neighbor or its edits.
use super::{CORNERS, Climate, Point, Terrain, slope};
use crate::{Biome, Block, Shape};
use glam::{I64Vec2, i64vec2};

impl Terrain {
    pub(super) fn landform(
        &self,
        p: I64Vec2,
        nw: Point,
        at: impl Fn(I64Vec2) -> Point,
    ) -> Option<(Climate, Block)> {
        let local = p & I64Vec2::splat(3);
        let origin = p - local;
        if origin.x.abs().max((origin.y - 4).abs()) < 72 {
            return None;
        }
        let bits = self.hash(origin / 4, 715);
        if bits % 100 >= 36 {
            return None;
        }
        let center = at(origin + 2);
        let base = center.elevation;
        let biome = center.at(base).biome;
        // A stone shelf can cut into a shoulder of a mountain by one
        // block. On softer ground only dress an already level patch.
        let tolerance = i64::from(biome == Biome::Mountains);
        if CORNERS
            .iter()
            .any(|d| (at(origin + *d * 4).elevation - base).abs() > tolerance)
        {
            return None;
        }
        use Biome::*;
        use Shape::*;
        // Every biome has the full palette. Favor different processes
        // locally, from wind-carved sand to stony uplands and wet gullies.
        let kind = match (bits >> 8) % 12 {
            0 => RoundRamp,
            1 => CoveRamp,
            2 => SCurveRamp,
            3 => SteepHighRamp,
            4 => Dome,
            5 => Bowl,
            6 => HalfSlab,
            7 => Wave,
            8 => Saddle,
            _ => match biome {
                Meadows | AutumnForest => SCurveRamp,
                PineForest | Mountains => SteepHighRamp,
                Snowlands | TropicalForest => RoundRamp,
                Coast | Wetlands => Bowl,
                Savanna => HalfSlab,
                Desert => Wave,
            },
        };
        let details = bits >> 12;
        let x = 1 + i64::from(details & 1);
        let z = 1 + i64::from(details >> 1 & 1);
        let (u, v, facing) = if details & 4 == 0 {
            (local.x - x, local.y - z, 0)
        } else {
            (local.y - z, local.x - x, 4)
        };
        let make = |height, shape, orientation| {
            let site = nw.at(height);
            let block = self
                .ground(p, site)
                .with_shape(shape)?
                .with_orientation(orientation)?;
            Some((site, block))
        };
        match kind {
            // A connected set of high vertices gives the cap its own
            // irregular outline. Keep the four outer edges at base level.
            RoundRamp | CoveRamp | SCurveRamp | SteepHighRamp => {
                let raised = |d: I64Vec2| {
                    let delta = (local + d - 2).abs();
                    if delta.max_element() > 1 {
                        return 0;
                    }
                    let i = (local + d - 1).dot(i64vec2(1, 3));
                    u8::from(delta.element_sum() < 2 || details & (8 << i) != 0)
                };
                let mask = CORNERS.map(raised);
                let rise = if kind == SteepHighRamp { 2 } else { 1 };
                let site = nw.at(base + rise);
                let material = self.ground(p, site);
                if mask == [1; 4] {
                    return Some((site, material));
                }
                let mut top = slope(material, mask, kind)?;
                if top.shape() == RoundOuter && details & 4096 != 0 {
                    top = top.with_shape(RoundCorner)?;
                }
                Some((site, top))
            }
            // Short crests run along the barrel axis. A single stone
            // instead uses a cap with a level foot on all four sides.
            Dome if v == 0 => match details & 8 {
                0 if u == 0 => make(base + 1, Dome, facing),
                8 if u.abs() <= 1 => make(base + 1, Barrel, facing),
                _ => None,
            },
            // Hollow out the current layer. A vault joins two channels
            // at their crossing, with the same arc on every open end.
            Bowl if details & 8 == 0 && u == 0 && v == 0 => make(base, Bowl, facing),
            Bowl if details & 8 != 0 => match (u, v) {
                (0, 0) => make(base, Vault, facing),
                (_, 0) | (0, _) => make(base, Channel, if v == 0 { facing } else { 4 - facing }),
                _ => None,
            },
            HalfSlab | Wave | Saddle => {
                // Three contour levels form a walkable terrace. Wind
                // ripples and saddles meet the shelf at half height.
                let shape = match (kind, u.abs() + v.abs()) {
                    (HalfSlab, 0) => ThreeQuarterSlab,
                    (Wave, _) if u == 0 && v.abs() <= 1 => Wave,
                    (Saddle, 0) => Saddle,
                    (_, 0 | 1) => HalfSlab,
                    (_, 2) => QuarterSlab,
                    _ => return None,
                };
                make(base + 1, shape, facing)
            }
            _ => None,
        }
    }
}
