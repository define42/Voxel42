//! The death site and the home are independent. The corpse shares the
//! original respawn deadline, so neither clock pauses when a region unloads.
use super::{
    BASE_HEALTH, Combat, HomeId, Monster, Position, RESPAWN_MS, World, encounters::region,
};
use glam::{Vec3, i64vec3, vec3};

pub const CORPSE_MS: u64 = 120_000;

#[derive(Clone, Copy, Debug)]
pub struct Death {
    pub home: HomeId,
    pub ready_ms: u64,
    pub body: Monster,
}

impl Death {
    // Keep integer cells and exact float bits for round trips through both
    // IndexedDB and SQLite. A new simulation assigns fresh render IDs.
    pub fn pack(self) -> [i64; 12] {
        let p = self.body.feet;
        let [dx, dy, dz, yaw] =
            [p.offset.x, p.offset.y, p.offset.z, self.body.yaw].map(|f| i64::from(f.to_bits()));
        [
            self.home.x,
            self.home.z,
            i64::from(self.home.kind),
            self.ready_ms as i64,
            p.block.x,
            p.block.y,
            p.block.z,
            dx,
            dy,
            dz,
            yaw,
            i64::from(self.body.variant),
        ]
    }

    pub fn unpack(data: [i64; 12]) -> Option<Self> {
        let [x, z, kind, ready, bx, by, bz, dx, dy, dz, angle, variant] = data;
        let kind = u8::try_from(kind).ok()?;
        let variant = u8::try_from(variant).ok()?;
        let [dx, dy, dz, yaw] = [dx, dy, dz, angle].map(|n| f32::from_bits(n as u32));
        let feet = Position {
            block: i64vec3(bx, by, bz),
            offset: vec3(dx, dy, dz),
        };
        if kind as usize >= BASE_HEALTH.len()
            || variant >= 32
            || !feet.is_valid()
            || !yaw.is_finite()
        {
            return None;
        }
        Some(Self {
            home: HomeId { x, z, kind },
            ready_ms: u64::try_from(ready).ok()?,
            body: Monster {
                id: 0,
                kind,
                variant,
                projectile: false,
                feet,
                yaw,
                health: 0,
                hurt: 0.,
                attack: 0.,
            },
        })
    }

    fn disappears(self) -> u64 {
        self.ready_ms.saturating_sub(RESPAWN_MS - CORPSE_MS)
    }
}

pub(super) struct Corpse {
    pub death: Death,
    fall_height: f32,
}

impl Corpse {
    pub fn fall(world: &World, mut body: Monster, home: HomeId, now: u64) -> Self {
        let start = body.feet;
        // A diving Riftwing or leaping Mireling settles onto the ground
        // below it. On a slope, evaluate the actual surface at its center.
        for y in (crate::MIN_Y..=start.block.y).rev() {
            let at = start.block.with_y(y);
            let block = world.get(at);
            let surface = if block.is_water() {
                world.water_height(at)
            } else if block.is_solid() {
                block.surface_height(start.offset.x, start.offset.z)
            } else {
                continue;
            };
            let feet = Position::new(at, start.offset.with_y(surface));
            if feet.is_valid() {
                body.feet = feet;
            }
            break;
        }
        body.attack = 0.;
        body.hurt = 0.;
        let fall_height = (start.relative_to(body.feet.block).y - body.feet.offset.y).max(0.);
        Self {
            death: Death {
                body,
                home,
                ready_ms: now.saturating_add(RESPAWN_MS),
            },
            fall_height,
        }
    }

    pub fn pose(&self, now: u64) -> Monster {
        let age = now.saturating_sub(self.death.ready_ms.saturating_sub(RESPAWN_MS)) as f32 * 0.001;
        let mut m = self.death.body;
        // The hurt channel is free on dead creatures and encodes collapse.
        m.hurt = (1. - age / 0.6).max(0.);
        let above_ground = (self.fall_height - 12. * age * age).max(0.);
        if above_ground > 0. {
            m.feet = Position::new(m.feet.block, m.feet.offset + Vec3::Y * above_ground);
        }
        m
    }
}

impl Combat {
    pub fn restore_death(&mut self, mut death: Death) {
        let remaining = death.ready_ms.saturating_sub(self.now_ms).min(RESPAWN_MS);
        if remaining == 0 || super::encounters::inside_spawn(death.body.feet, death.body.radius()) {
            return;
        }
        self.restore_cooldown(death.home, remaining);
        death.ready_ms = self.now_ms.saturating_add(remaining);
        if death.disappears() > self.now_ms {
            self.serial = self.serial.wrapping_add(1);
            death.body.id = self.serial;
            self.corpses.insert(
                death.home,
                Corpse {
                    death,
                    fall_height: 0.,
                },
            );
        }
    }

    pub(super) fn show_corpses(&mut self) {
        self.corpses.retain(|_, corpse| {
            if corpse.death.disappears() <= self.now_ms {
                return false;
            }
            if self
                .packs
                .contains_key(&region(corpse.death.body.feet.block))
            {
                self.monsters.push(corpse.pose(self.now_ms));
            }
            true
        });
    }
}
