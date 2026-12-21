//! CPU terrain includes a one-column border around active meshes. This lets
//! the mesher sample neighbors across seams without ever drawing a cut face.
use glam::{IVec2, Vec3, Vec3Swizzles};
use std::collections::{HashSet, VecDeque};
use voxel42_world::{SIDE, World};

pub struct Stream {
    center: IVec2,
    radius: i32,
    ready: HashSet<IVec2>,
    queue: VecDeque<IVec2>,
}

impl Default for Stream {
    fn default() -> Self {
        Self {
            center: IVec2::ZERO,
            radius: 0,
            ready: HashSet::new(),
            queue: VecDeque::new(),
        }
    }
}

fn column(pos: Vec3) -> IVec2 {
    (pos.xz() / SIDE as f32).floor().as_ivec2()
}

fn neighbors(center: IVec2, radius: i32) -> impl Iterator<Item = IVec2> {
    (-radius..=radius).flat_map(move |z| (-radius..=radius).map(move |x| center + IVec2::new(x, z)))
}

/// Ensure the ground under a player is ready immediately, even after respawn.
pub fn prepare_spawn(world: &mut World, pos: Vec3) {
    for key in neighbors(column(pos), 1) {
        world.load_column(key);
    }
}

impl Stream {
    pub fn pending(&self) -> usize {
        self.queue.len()
    }

    /// Replan only when a chunk boundary is crossed or the draw distance changes.
    pub fn plan(&mut self, world: &mut World, pos: Vec3, radius: i32) -> Vec<IVec2> {
        let center = column(pos);
        if self.radius == radius && self.center == center {
            return Vec::new();
        }
        self.radius = radius;
        self.center = center;
        let inside = |p: IVec2| (p - center).abs().max_element() <= radius;
        let mut removed = Vec::new();
        self.ready.retain(|&key| {
            if inside(key) {
                true
            } else {
                removed.push(key);
                false
            }
        });
        let expired: Vec<_> = world
            .loaded_columns()
            .filter(|&p| (p - center).abs().max_element() > radius + 1)
            .collect();
        for key in expired {
            world.unload_column(key);
        }
        self.queue = neighbors(center, radius)
            .filter(|p| !self.ready.contains(p))
            .collect();
        self.queue
            .make_contiguous()
            .sort_by_key(|p| (*p - center).length_squared());
        removed
    }

    /// Each mesh is built exactly once while resident, except for block edits.
    pub fn next(&mut self, world: &mut World) -> Option<IVec2> {
        let key = self.queue.pop_front()?;
        for p in neighbors(key, 1) {
            if !world.is_loaded(p) {
                world.load_column(p);
            }
        }
        self.ready.insert(key);
        Some(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;
    use voxel42_world::Block;

    #[test]
    fn border_is_complete_and_memory_bounded_when_revisiting() {
        let mut world = World::seeded(42);
        let mut stream = Stream::default();
        prepare_spawn(&mut world, Vec3::ZERO);
        for x in [0., -0.5, 65., 4096., 0.] {
            let p = Vec3::new(x, 6., 0.);
            stream.plan(&mut world, p, 2);
            while let Some(key) = stream.next(&mut world) {
                assert!(neighbors(key, 1).all(|p| world.is_loaded(p)));
            }
            assert_eq!(stream.ready.len(), 25);
            assert_eq!(world.loaded_columns().count(), 49);
            assert_eq!(stream.pending(), 0);
            if x == 0. {
                world.set_edit(IVec3::new(0, 7, 0), Block::Crystal);
            }
        }
        assert_eq!(world.get(IVec3::new(0, 7, 0)), Block::Crystal);
    }

    #[test]
    fn reprioritizes_unfinished_queue_after_teleport_and_distance_change() {
        let mut world = World::seeded(123);
        let mut stream = Stream::default();
        prepare_spawn(&mut world, Vec3::ZERO);
        stream.plan(&mut world, Vec3::ZERO, 8);
        assert_eq!(stream.next(&mut world), Some(IVec2::ZERO));
        assert_eq!(stream.plan(&mut world, Vec3::X * -17., 2).len(), 0);
        assert_eq!(stream.pending(), 24);
        assert_eq!(stream.next(&mut world), Some(IVec2::new(-2, 0)));
        assert_eq!(stream.plan(&mut world, Vec3::Z * 300., 2).len(), 2);
        assert_eq!(stream.next(&mut world), Some(IVec2::new(0, 18)));
    }
}
