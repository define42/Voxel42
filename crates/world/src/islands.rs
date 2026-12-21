//! A small, authored group of islands for testing the first playable client.
use super::{Block, World, noise, terrain::crown};
use glam::{I64Vec3, i64vec3};

impl World {
    pub fn islands() -> Self {
        let mut world = Self::default();
        // Distant outcrops, then the gardens within walking distance.
        for (x, y, z, r) in [
            (-46, 7, -39, 10),
            (-11, -1, -50, 13),
            (21, 2, -59, 13),
            (54, 12, -26, 11),
            (41, -6, 9, 10),
            (28, 8, 35, 12),
            (-9, 0, 45, 13),
            (-45, 9, 23, 11),
            (-26, 6, -10, 8),
            (-15, -4, 9, 6),
            (-11, 6, -25, 6),
            (31, 12, -23, 6),
            (29, 0, -6, 6),
            (-8, 1, 25, 6),
            (12, 4, 21, 5),
        ] {
            let p = i64vec3(x, y, z);
            world.island(p, r);
            world.tree(p + I64Vec3::Y, if r > 8 { 6 } else { 4 }, x % 2 == 0);
            if r > 8 {
                world.tree(p + i64vec3(4, 1, -3), 4, false);
            }
            world.outcrop(p + i64vec3(-3, 1, 1));
            world.island(p + i64vec3(-r - 3, -4, -1), 2);
        }

        world.island(i64vec3(14, 3, -10), 9);
        world.island(i64vec3(20, 19, -39), 4);
        world.tree(i64vec3(20, 20, -39), 4, true);
        world.island(i64vec3(25, 16, -38), 1);
        world.island(i64vec3(-10, 16, -40), 4);
        world.island(i64vec3(5, 6, -55), 6);
        world.island(i64vec3(2, 4, -52), 3);
        world.island(i64vec3(7, 3, -9), 5);
        world.island(i64vec3(0, 5, 12), 6);
        world.island(i64vec3(0, 4, 11), 9);
        world.island(i64vec3(5, 4, 7), 5);
        world.island(i64vec3(-5, 5, 3), 5);
        world.island(i64vec3(9, 5, 11), 4);

        // Timber footbridge with low posts and crystal lanterns.
        for z in -7..=4 {
            let y = if z < -2 { 3 } else { 4 };
            for x in 3..=6 {
                let edge = x == 3 || x == 6;
                let post = edge && (z + 6) % 4 == 0;
                let p = i64vec3(x, y, z);
                world.set(p, if edge { Block::WOOD } else { Block::SAND });
                if post {
                    world.set(p + I64Vec3::Y, Block::WOOD);
                    if z == -6 {
                        world.set(p + I64Vec3::Y * 2, Block::CRYSTAL);
                    }
                }
            }
        }
        // An old stone arch on the far side.
        for x in 11..=18 {
            for y in 4..=12 {
                let edge = (2 * x - 29_i64).abs();
                if (edge >= 5 || y >= 11 || (edge >= 3 && y >= 10)) && !(edge == 7 && y >= 11) {
                    for z in -12..=-11 {
                        let p = i64vec3(x, y, z);
                        world.set(
                            p,
                            if y == 12 {
                                Block::GRASS
                            } else if noise(p).is_multiple_of(7) {
                                Block::BRICK
                            } else {
                                Block::STONE
                            },
                        );
                    }
                }
            }
        }
        // Vines drape down one pillar.
        for (x, length) in [(12, 4), (13, 2), (17, 3)] {
            for y in 0..length {
                world.set(i64vec3(x, 12 - y, -10), Block::MOSS);
            }
        }
        world.set(i64vec3(14, 10, -11), Block::CRYSTAL);
        world.set(i64vec3(15, 10, -11), Block::CRYSTAL);
        world.tree(i64vec3(19, 4, -7), 6, true);
        world.tree(i64vec3(10, 4, -17), 3, false);
        world.tree(i64vec3(-4, 6, 0), 5, false);
        world.tree(i64vec3(-5, 5, 14), 5, true);
        world.tree(i64vec3(8, 6, 12), 6, true);
        world.outcrop(i64vec3(8, 5, 5));
        world.outcrop(i64vec3(-4, 5, 8));
        world.outcrop(i64vec3(11, 4, -5));
        let turf: Vec<_> = world
            .chunks()
            .flat_map(|key| world.blocks(key))
            .filter_map(|(p, block)| (block == Block::GRASS).then_some(p))
            .collect();
        for p in turf {
            world.wild_plant(p);
        }
        world
    }

    fn island(&mut self, center: I64Vec3, radius: i64) {
        for x in -radius..=radius {
            for z in -radius..=radius {
                let column = center + i64vec3(x, 0, z);
                let n = noise(column);
                let distance = ((x * x + z * z) as f32).sqrt() + (n % 100) as f32 / 80.0;
                let depth = (radius as f32 + 0.65 - distance) * 1.45;
                if depth < 0.0 {
                    continue;
                }
                let base = depth as i64 + 1 + (n % 3) as i64;
                for layer in 0..=base {
                    let p = column - I64Vec3::Y * layer;
                    if self.solid(p) {
                        break;
                    }
                    self.set(
                        p,
                        match layer {
                            0 => Block::GRASS,
                            1 => Block::SOIL,
                            2 if !n.is_multiple_of(4) => Block::SOIL,
                            _ if noise(p) % 21 == 1 => Block::SAND,
                            _ => Block::STONE,
                        },
                    );
                }
            }
        }
    }

    fn outcrop(&mut self, p: I64Vec3) {
        for (x, z, h) in [(0, 0, 3), (-1, 0, 1), (0, 1, 2), (1, 0, 1), (1, -1, 2)] {
            for y in 0..h {
                self.set(
                    p + i64vec3(x, y, z),
                    if y + 1 == h && z == 0 && x == 0 {
                        Block::CRYSTAL
                    } else {
                        Block::STONE
                    },
                );
            }
        }
    }

    fn tree(&mut self, root: I64Vec3, height: i64, red: bool) {
        for h in 0..height {
            let p = root + I64Vec3::Y * h;
            self.set(p, Block::WOOD);
            self.branch(p, root);
        }
        let top = root + I64Vec3::Y * height;
        for (dx, dy, dz) in [(-2, -1, 0), (2, 0, 1), (0, 0, -2), (0, 2, 0)] {
            for t in 0..=2 {
                let p = top + i64vec3(dx * t / 2, dy * t / 2 - 1, dz * t / 2);
                self.set(p, Block::WOOD);
                self.branch(p, root);
            }
        }
        let color = if red { Block::RED } else { Block::AMBER };
        crown::foliage(top, color, height < 5, &mut |p, leaf| {
            if !self.solid(p) {
                self.set(p, leaf);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Player;
    use glam::Vec3;

    #[test]
    fn island_trunks_have_bark_and_bridge_timbers_do_not() {
        let world = World::islands();
        let trunk = i64vec3(20, 20, -39);
        let bridge = i64vec3(3, 4, 0);
        assert_eq!(world.get(trunk), Block::WOOD);
        assert_eq!(world.get(bridge), Block::WOOD);
        assert_eq!(world.tree_grain(trunk), Some(0));
        assert_eq!(world.tree_grain(bridge), None);
    }

    #[test]
    fn bridge_connects_spawn_island_to_the_garden() {
        let world = World::islands();
        let mut player = Player::new(Vec3::new(4.5, 5., 4.5));
        for _ in 0..180 {
            player.step(&world, Vec3::NEG_Z, false, false, 1. / 60.);
        }
        let feet = player.feet.relative_to(I64Vec3::ZERO);
        assert!(feet.z < -8.0);
        assert_eq!(feet.y, 4.);
        assert!(player.grounded);
    }
}
