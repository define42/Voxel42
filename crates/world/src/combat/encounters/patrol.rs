//! Peaceful movement. Each resident follows its own gently bending course
//! and checks the next step against the current world, including edits.
use super::*;
use glam::Vec2;
use std::f32::consts::{FRAC_PI_3, PI, TAU};

pub(super) struct Patrol {
    course: f32,
    bend: f32,
    left: f32,
    seed: u32,
    pub(super) clearing: Option<[Vec2; 2]>,
}

impl Patrol {
    pub(super) fn new(body: Monster) -> Self {
        Self {
            course: body.yaw,
            clearing: None,
            bend: 0.,
            left: 0.,
            seed: noise(body.feet.block) ^ body.id,
        }
    }

    // Walking for longer before a fight mustn't consume combat decisions.
    fn roll(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / 16777216.
    }

    fn steer(&mut self, dt: f32) {
        self.left -= dt;
        if self.left <= 0. {
            self.left = 1.4 + 2. * self.roll();
            self.bend = (self.roll() - 0.5) * 1.35;
        }
        self.course = (self.course + self.bend * dt).rem_euclid(TAU);
    }

    fn circle_home(&mut self, home: Vec3, radius: f32, speed: f32, dt: f32) {
        self.steer(dt);
        // Lead the turn by the distance it takes to swing around. Change
        // direction gradually in open space, even on the short starter route.
        let turn_rate = 4.2;
        let edge = radius - speed / turn_rate * 1.35;
        if home.xz().length_squared() > edge * edge {
            let inward = home.x.atan2(-home.z);
            let angle = (inward - self.course + PI).rem_euclid(TAU) - PI;
            if angle.abs() > 0.86 {
                self.course += angle.clamp(-turn_rate * dt, turn_rate * dt);
            }
        }
    }
}

impl Actor {
    // Horizontal radius and speed in blocks per second.
    fn patrol_limits(&self) -> (f32, f32) {
        let kind = self.body.kind as usize;
        if region(self.home.block) == [0, 0] {
            [(4., 0.65), (6., 0.96), (8., 1.9)][kind]
        } else {
            [(12., 1.12), (16., 0.96), (24., 1.9)][kind]
        }
    }

    // The server does not load terrain out to the horizon. Wild homes have
    // a guaranteed 3x3 clearing with a flat center. For residents that have
    // moved away, keep the same support cell and stay inside the last known
    // clear footprint until the terrain becomes available again.
    pub(super) fn pace_at_distance(&mut self, world: &World, dt: f32) {
        if dt <= 0. || self.charge.is_some() {
            return;
        }
        let m = self.body;
        let feet = m.feet;
        let pos = feet.offset.xz();
        let [lo, hi] = *self.patrol.clearing.get_or_insert_with(|| {
            if feet == self.home && region(self.home.block) != [0, 0] {
                [Vec2::splat(0.1), Vec2::splat(0.9)]
            } else {
                let r = m.radius();
                let lo = (pos - r).floor() + r;
                let hi = (pos + r).ceil() - r;
                [
                    lo.max(Vec2::ZERO).min(pos),
                    hi.min(Vec2::splat(0.99999)).max(pos),
                ]
            }
        });
        self.patrol.steer(dt);
        let (s, c) = self.patrol.course.sin_cos();
        let mut step = glam::vec2(s, -c) * (dt * 0.4);
        for axis in 0..2 {
            if !(lo[axis]..=hi[axis]).contains(&(pos[axis] + step[axis])) {
                step[axis] *= -1.;
                self.patrol.course = step.x.atan2(-step.y);
            }
        }
        let dest = (pos + step).clamp(lo, hi);
        let next = Position {
            block: feet.block,
            offset: vec3(dest.x, feet.offset.y, dest.y),
        };
        // A player can leave while this resident is at the edge of its
        // patrol or returning from a chase. Keep it from drifting farther.
        if feet.block != self.home.block {
            let home = self.home.relative_to(feet.block).xz();
            let (radius, _) = self.patrol_limits();
            if dest.distance_squared(home) > pos.distance_squared(home).max(radius * radius) {
                self.patrol.course += PI;
                return;
            }
        }
        if !world.edits.is_empty()
            && (!clear_body(next, m.radius(), m.height(), |p| {
                world
                    .edited(p)
                    .is_none_or(|b| !b.is_solid() && !b.is_water())
            }) || (m.kind != 2
                && world
                    .edited(next.block - I64Vec3::Y)
                    .is_some_and(|b| !b.is_solid())))
        {
            self.patrol.course += PI;
            return;
        }
        self.body.feet = next;
        self.walker.feet = next;
        self.face_course(dt);
    }

    fn face_course(&mut self, dt: f32) {
        let turn = (self.patrol.course - self.body.yaw + PI).rem_euclid(TAU) - PI;
        self.body.yaw = (self.body.yaw + turn.clamp(-4.8 * dt, 4.8 * dt)).rem_euclid(TAU);
    }

    pub(super) fn roam(
        &mut self,
        world: &World,
        players: &[Fighter],
        observers: &[usize],
        dt: f32,
    ) -> bool {
        if dt <= 0. {
            return true;
        }
        let m = self.body;
        let kind = m.kind as usize;
        let feet = m.feet;
        let home = self.home.relative_to(feet.block) - feet.offset;
        let (radius, speed) = self.patrol_limits();
        self.patrol.circle_home(home, radius, speed, dt);
        let turn = if self.patrol.bend >= 0. {
            FRAC_PI_3
        } else {
            -FRAC_PI_3
        };
        let distance = speed * dt;
        for offset in [0., turn, -turn, 2. * turn, -2. * turn, PI] {
            let heading = self.patrol.course + offset;
            let (s, c) = heading.sin_cos();
            let step = vec3(s, 0., -c) * distance;
            // Keep the patrol bounded even while finding a way around a
            // wall. Chases can end outside this circle, so allow a way back.
            if (step - home).xz().length_squared() > home.xz().length_squared().max(radius * radius)
            {
                continue;
            }
            let mut next = Position::new(feet.block, feet.offset + step);
            if !resident(world, next.block) {
                continue;
            }
            let mut walker = None;
            if kind == 2 {
                let lift = home.y + 0.38 + 0.61 * (self.patrol.left * 1.7).sin();
                next = Position::new(
                    next.block,
                    next.offset + Vec3::Y * lift.clamp(-dt * 0.68, dt * 0.68),
                );
                let open = |p| resident(world, p) && !world.solid(p) && !world.get(p).is_water();
                if !clear_body(next, m.radius(), m.height(), open) {
                    // Glide level under a low ceiling or over a ledge.
                    next = Position::new(feet.block, feet.offset + step);
                    if !clear_body(next, m.radius(), m.height(), open) {
                        continue;
                    }
                }
            } else {
                if !footing(world, next) {
                    continue;
                }
                // Trial the actual scaled collider, including the complete
                // footprint on ramps. Don't commit a drop or slide into a wall.
                let mut trial = self.walker.clone();
                trial.step(world, step / (dt * 4.5), false, false, dt);
                let actual = trial.feet.relative_to(feet.block) - feet.offset;
                if !trial.grounded
                    || (actual - step).xz().length_squared() > 0.01 * distance * distance
                {
                    continue;
                }
                next = trial.feet;
                if !clear_body(next, m.radius(), m.height(), |p| {
                    resident(world, p) && !world.get(p).is_water()
                }) {
                    continue;
                }
                walker = Some(trial);
            }
            if !self.clear_of_players(next, players, observers) {
                continue;
            }
            if let Some(trial) = walker {
                self.walker = trial;
            }
            self.patrol.course = heading;
            self.body.feet = next;
            // The body turns into a new course instead of snapping through
            // half a revolution when it reaches a wall.
            self.face_course(dt);
            return true;
        }
        // A trapped monster is still affected by gravity, for example if
        // a player mines the block directly under its feet.
        self.move_body(world, Vec3::ZERO, None, false, dt)
    }

    fn clear_of_players(&self, next: Position, players: &[Fighter], observers: &[usize]) -> bool {
        let now = self.body.feet;
        !observers.iter().any(|&i| {
            let p = players[i].feet;
            let d = p.relative_to(next.block) - next.offset;
            d.y < self.body.height()
                && d.y > -1.8
                && d.xz().length_squared() < (self.body.radius() + 0.45).powi(2)
                && d.xz().length_squared()
                    < (p.relative_to(now.block) - now.offset)
                        .xz()
                        .length_squared()
        })
    }
}

// A large creature's rear feet can still touch land over a sheer drop.
// Check support under its center as well as running the collision solver.
fn footing(world: &World, next: Position) -> bool {
    let b = world.get(next.block);
    let floor = world.get(next.block - I64Vec3::Y);
    !b.is_water() && (b.is_solid() || (floor.is_solid() && !floor.is_water()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;

    fn patrol(kind: u8) -> Actor {
        let home = vec3(40.5, 6., 40.5).into();
        let m = Monster {
            id: 8,
            kind,
            feet: home,
            variant: 0,
            projectile: false,
            health: BASE_HEALTH[kind as usize],
            yaw: PI / 2.,
            hurt: 0.,
            attack: 0.,
        };
        Actor::new(m, 11, false)
    }

    #[test]
    fn all_six_patrol_radii_are_reachable_and_bounded_on_open_ground() {
        let mut world = World::default();
        for (center, radii) in [(0, [4., 6., 8.]), (64, [12., 16., 24.])] {
            for x in center - 26..=center + 26 {
                for z in center - 26..=center + 26 {
                    world.set(i64vec3(x, 5, z), Block::STONE);
                }
            }
            for (kind, radius) in radii.into_iter().enumerate() {
                let mut m = patrol(kind as u8).body;
                m.feet = Position::new(i64vec3(center, 6, center), vec3(0.5, 0., 0.5));
                let mut actor = Actor::new(m, 11, false);
                let mut furthest = 0f32;
                for _ in 0..1800 {
                    assert!(actor.roam(&world, &[], &[], 0.05));
                    let d = actor.body.feet.relative_to(m.feet.block) - m.feet.offset;
                    furthest = furthest.max(d.xz().length());
                }
                assert!(
                    furthest <= radius + 1e-4 && furthest >= radius * 0.85,
                    "kind {kind} at {center}: reached {furthest} of {radius}"
                );
            }
        }
    }

    #[test]
    fn ground_patrol_turns_at_water_a_wall_and_a_drop() {
        let mut world = World::default();
        for x in 37..=44 {
            for z in 38..=42 {
                world.set(i64vec3(x, 5, z), Block::STONE);
                if x == 44 {
                    world.set(i64vec3(x, 6, z), Block::WATER);
                }
                if x == 37 {
                    world.set(i64vec3(x, 6, z), Block::STONE);
                }
            }
        }
        for kind in [0, 1] {
            let mut actor = patrol(kind);
            let mut distance = 0.;
            for _ in 0..400 {
                let from = actor.body.feet;
                assert!(actor.roam(&world, &[], &[], 0.05));
                let feet = actor.body.feet;
                assert!((38..44).contains(&feet.block.x));
                assert!((38..=42).contains(&feet.block.z));
                assert_eq!((feet.block.y, feet.offset.y), (6, 0.));
                assert!(clear_body(
                    feet,
                    actor.body.radius(),
                    actor.body.height(),
                    |p| !world.solid(p) && !world.get(p).is_water()
                ));
                distance += (feet.relative_to(from.block) - from.offset).length();
            }
            assert!(distance > 15., "{distance} blocks in 20s");
        }
    }

    #[test]
    fn flight_patrol_varies_its_height_and_keeps_moving_under_a_ceiling() {
        let mut world = World::default();
        for x in 32..=47 {
            for z in 32..=47 {
                world.set(i64vec3(x, 8, z), Block::STONE);
            }
        }
        let mut actor = patrol(2);
        let mut altitude = 0f32;
        for _ in 0..300 {
            let from = actor.body.feet;
            assert!(actor.roam(&world, &[], &[], 0.05));
            let feet = actor.body.feet;
            let motion = feet.relative_to(from.block) - from.offset;
            assert!(motion.xz().length() > 0.08);
            assert!(feet.relative_to(I64Vec3::ZERO).y + actor.body.height() <= 8.);
            altitude = altitude.max((feet.relative_to(actor.home.block) - actor.home.offset).y);
        }
        assert!(altitude > 0.4);
    }

    #[test]
    fn distant_patrol_cannot_drift_out_past_the_boundary() {
        let world = World::seeded(42);
        let mut actor = patrol(2);
        let home = actor.home;
        actor.body.feet = Position::new(home.block, home.offset + Vec3::X * 23.99);
        let mut moved_inward = false;
        for _ in 0..200 {
            actor.pace_at_distance(&world, 0.05);
            let offset = actor.body.feet.relative_to(home.block) - home.offset;
            assert!(offset.xz().length() <= 24.);
            moved_inward |= offset.x < 23.98;
        }
        assert!(moved_inward);
    }

    #[test]
    fn distant_patrol_respects_edits_without_loading_the_column() {
        let mut world = World::seeded(42);
        let mut actor = patrol(0);
        actor.body.variant = 1;
        let stone = actor.home.block + I64Vec3::X;
        world.set_edit(stone, Block::STONE);
        let mut moved = false;
        for _ in 0..120 {
            actor.pace_at_distance(&world, 0.05);
            let feet = actor.body.feet;
            assert!(feet.offset.x + actor.body.radius() <= 1.);
            assert_eq!(feet.block, actor.home.block);
            moved |= (feet.offset - actor.home.offset).length() > 0.2;
        }
        assert!(moved);
        assert!(world.loaded_columns().next().is_none());
    }
}
