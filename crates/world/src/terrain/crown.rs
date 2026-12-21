//! Shared cedar foliage for streamed terrain and Ember Isles.
use crate::{Block, noise};
use glam::{I64Vec3, i64vec3};

/// Build the whole crown relative to the branch junction before the caller
/// clips it to the destination chunk. Even the widest lobes end four cells
/// from the trunk, inside the terrain generator's five-cell decoration halo.
pub(crate) fn foliage(
    top: I64Vec3,
    color: Block,
    compact: bool,
    put: &mut impl FnMut(I64Vec3, Block),
) {
    // Each lobe has a solid middle and a two-block bevel on either side.
    // The lower lobes follow the three limbs, with two offset tips above.
    let spread: i64 = if compact { 1 } else { 2 };
    let lobes = [
        (-spread, 0, 0),
        (spread, 0, spread),
        (0, 0, -spread),
        (-spread, 1, 0),
        (1, 1, 1),
        (spread, 1, -1),
        (-1, 2, 1),
        (0, 2, -1),
    ];
    let radius = spread + 2;
    for x in -radius..=radius {
        for z in -radius..=radius {
            let column = top + i64vec3(x, 0, z);
            // Merge overlapping lobes at their shared corners in half-block
            // units. One step inward adds half a block of leaf thickness.
            let mut layers = [[0u8; 4]; 3];
            for (cx, level, cz) in lobes {
                let (dx, dz) = (x - cx, z - cz);
                if dx.abs().max(dz.abs()) > 2 {
                    continue;
                }
                // Vary the tips without changing any shared edge heights.
                if dx.abs() == 2 && dz.abs() == 2 && !noise(column).is_multiple_of(4) {
                    continue;
                }
                for (depth, (i, j)) in
                    layers[level]
                        .iter_mut()
                        .zip([(-1, -1), (1, -1), (1, 1), (-1, 1)])
                {
                    let distance = (2 * dx + i).abs().max((2 * dz + j).abs());
                    *depth = (*depth).max((5 - distance) as u8 / 2);
                }
            }
            let occupied = |layer: &[u8; 4]| *layer != [0; 4];
            let Some(first) = layers.iter().position(occupied) else {
                continue;
            };
            let last = layers.iter().rposition(occupied).unwrap();
            let low = first as i64 - 1;
            let high = last as i64 + 1;
            // Keep the interior solid. Only the two exposed skins of the
            // crown need shaped leaves. Inverted leaves taper the underside.
            for y in low..=high {
                let p = column + I64Vec3::Y * y;
                let material = match color {
                    Block::AMBER if y == low && !noise(p).is_multiple_of(3) => Block::RED,
                    Block::RED if y == high && noise(p).is_multiple_of(4) => Block::AMBER,
                    _ => color,
                };
                let leaf = if y == low {
                    Block::from_shallow(material, layers[first], true)
                } else if y == high {
                    Block::from_shallow(material, layers[last], false)
                } else {
                    Some(material)
                };
                // A flat half-height or saddle between two tips has no single
                // matching wedge. Close the join with a full leaf block.
                put(p, leaf.unwrap_or(material));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HORIZONTAL_LIMIT, Shape};
    use std::collections::HashMap;

    #[test]
    fn colored_crowns_have_solid_centers_and_shaped_exteriors() {
        for color in [Block::AMBER, Block::RED, Block::MOSS] {
            for compact in [false, true] {
                let top = i64vec3(HORIZONTAL_LIMIT - 5, 13, -HORIZONTAL_LIMIT + 5);
                let mut leaves = HashMap::new();
                foliage(top, color, compact, &mut |p, leaf| {
                    assert!((p - top).abs().max_element() <= if compact { 3 } else { 4 });
                    if color == Block::MOSS {
                        assert_eq!(leaf.material(), color);
                    } else {
                        assert!(matches!(leaf.material(), Block::AMBER | Block::RED));
                    }
                    assert!(leaves.insert(p, leaf).is_none());
                });
                for (p, leaf) in &leaves {
                    if leaf.shape().is_shallow() {
                        let up = I64Vec3::Y;
                        let out = if leaf.inverted() { -up } else { up };
                        assert!(!leaves.contains_key(&(*p + out)));
                        assert_eq!(leaves[&(*p - out)].shape(), Shape::Cube);
                    }
                }
                for profile in [Shape::Ramp, Shape::Inner, Shape::Outer] {
                    assert!(leaves.values().any(|b| b.shape().profile() == profile));
                }
            }
        }
    }
}
