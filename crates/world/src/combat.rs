//! Shared solo and multiplayer combat. Positions remain integer cells plus
//! offsets; only local differences are converted to floating point.
use crate::{
    World,
    player::{Player, Position, raycast_solid},
};
use glam::{Vec3, vec3};
use std::collections::BTreeMap;

mod encounters;
mod remains;
use remains::Corpse;
pub use remains::{CORPSE_MS, Death};
#[cfg(test)]
mod tests;
use encounters::{Pack, Region};

pub const HEARTS: u8 = 10;
pub const SWING: f32 = 0.45;
pub const REACH: f32 = 3.5;
/// Health of a regular-sized monster, before applying its size.
pub const BASE_HEALTH: [u8; 3] = [3, 5, 4];
pub const RESPAWN_MS: u64 = 5 * 60 * 1000;

/// Persistent identity of a home in a world. A monster's transient render
/// ID and current position both change during play.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HomeId {
    pub x: i64,
    pub z: i64,
    pub kind: u8,
}

const FIRST_MIRELING: HomeId = HomeId {
    x: 0,
    z: 0,
    kind: 0,
};

// Mireling, Cinderhorn, Riftwing. The flier's wings are outside its body.
const HEIGHT: [f32; 3] = [1., 1.65, 1.15];
const RADIUS: [f32; 3] = [0.6, 0.775, 0.575];

#[derive(Clone, Copy, Debug)]
pub struct Monster {
    pub id: u32,
    pub kind: u8,
    /// Two size bits followed by three palette bits.
    pub variant: u8,
    pub projectile: bool,
    pub feet: Position,
    pub yaw: f32,
    pub health: u8,
    pub hurt: f32,
    pub attack: f32,
}

impl Monster {
    pub fn scale(self) -> f32 {
        [1., 0.78, 1.2, 1.4][(self.variant & 3) as usize]
    }

    pub fn height(self) -> f32 {
        HEIGHT[self.kind as usize] * self.scale()
    }

    pub fn radius(self) -> f32 {
        RADIUS[self.kind as usize] * self.scale()
    }

    pub fn max_health(self) -> u8 {
        let base = BASE_HEALTH[self.kind as usize];
        match self.variant & 3 {
            1 => base - 1,
            2 => (3 * base).div_ceil(2),
            3 => 2 * base,
            _ => base,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Fighter {
    pub id: u32,
    pub feet: Position,
    pub hearts: u8,
    pub kills: u32,
    pub deaths: u32,
    pub view: u8,
    swing: f32,
    immunity: f32,
    opponent: u32,
    provoked: f32,
}

impl Fighter {
    pub fn new(id: u32, feet: Position) -> Self {
        Self {
            id,
            feet,
            hearts: HEARTS,
            kills: 0,
            deaths: 0,
            view: 2,
            swing: 0.,
            immunity: 2.,
            opponent: 0,
            provoked: 0.,
        }
    }

    fn wound(&mut self, damage: u8) {
        if self.immunity > 0. {
            return;
        }
        self.hearts = self.hearts.saturating_sub(damage);
        self.immunity = 0.78;
        if self.hearts == 0 {
            self.deaths = self.deaths.saturating_add(1);
            self.hearts = HEARTS;
            self.immunity = 4.;
            self.provoked = 0.;
            self.swing = 0.;
        }
    }
}

#[derive(Default)]
pub struct Combat {
    pub monsters: Vec<Monster>,
    packs: BTreeMap<Region, Pack>,
    views: BTreeMap<Region, u8>,
    cooldowns: BTreeMap<HomeId, u64>,
    corpses: BTreeMap<HomeId, Corpse>,
    shots: Vec<encounters::Shot>,
    last_kill: Option<Death>,
    now_ms: u64,
    external_clock: bool,
    serial: u32,
    met_mireling: bool,
}

impl Combat {
    /// Respawns follow real elapsed time, independent of AI rate, background
    /// tabs and which parts of the world are being simulated.
    pub fn set_time_ms(&mut self, now: u64) {
        self.external_clock = true;
        self.now_ms = self.now_ms.max(now);
    }

    pub fn restore_cooldown(&mut self, home: HomeId, remaining_ms: u64) {
        if remaining_ms > 0 && (home.kind as usize) < BASE_HEALTH.len() {
            self.met_mireling |= home == FIRST_MIRELING;
            self.cooldowns.insert(
                home,
                self.now_ms.saturating_add(remaining_ms.min(RESPAWN_MS)),
            );
        }
    }

    /// Consume immediately after a successful strike to save the body and deadline.
    pub fn take_kill(&mut self) -> Option<Death> {
        self.last_kill.take()
    }

    /// Only a live, unobstructed hit consumes a swing. Clients send an aim
    /// direction; the simulation chooses the target and applies the damage.
    pub fn strike(&mut self, world: &World, player: &mut Fighter, dir: Vec3) -> Option<u8> {
        if player.swing > f32::EPSILON {
            return None;
        }
        let eye = Player::new(player.feet).eye();
        let hit = *target(world, eye, dir, &self.monsters)?;
        // A live creature never travels more than one region from its home.
        let [x, z] = encounters::region(hit.feet.block);
        let slot = (x - 1..=x + 1)
            .flat_map(|a| (z - 1..=z + 1).map(move |b| [a, b]))
            .find_map(|key| {
                self.packs
                    .get(&key)?
                    .slots
                    .iter()
                    .position(|slot| slot.live.as_ref().is_some_and(|a| a.body.id == hit.id))
                    .map(|index| (key, index))
            })?;
        let slot = &mut self.packs.get_mut(&slot.0)?.slots[slot.1];
        let actor = slot.live.as_mut()?;
        player.swing = SWING;
        player.opponent = hit.id;
        player.provoked = 5.;
        actor.body.hurt = 1.;
        actor.body.health -= 1;
        if actor.body.health == 0 {
            let corpse = Corpse::fall(world, actor.body, slot.id, self.now_ms);
            slot.live = None;
            self.cooldowns.insert(slot.id, corpse.death.ready_ms);
            self.last_kill = Some(corpse.death);
            if let Some(view) = self.monsters.iter_mut().find(|m| m.id == hit.id) {
                *view = corpse.pose(self.now_ms);
            }
            self.corpses.insert(slot.id, corpse);
            player.kills = player.kills.saturating_add(1);
        } else if let Some(view) = self.monsters.iter_mut().find(|m| m.id == hit.id) {
            *view = actor.body;
        }
        Some(hit.kind)
    }
}

pub fn target<'a>(
    world: &World,
    eye: Position,
    dir: Vec3,
    monsters: &'a [Monster],
) -> Option<&'a Monster> {
    aim(world, eye, dir, monsters, REACH).map(|(monster, _)| monster)
}

/// Return the closest visible body and its distance along the ray. The HUD
/// uses the distance to show melee reach without a second terrain raycast.
pub fn aim<'a>(
    world: &World,
    eye: Position,
    dir: Vec3,
    monsters: &'a [Monster],
    reach: f32,
) -> Option<(&'a Monster, f32)> {
    let dir = dir.try_normalize()?;
    if !reach.is_finite() || reach < 0. {
        return None;
    }
    let mut best = None;
    let mut limit = reach;
    for monster in monsters {
        if monster.projectile || monster.health == 0 || monster.kind as usize >= HEIGHT.len() {
            continue;
        }
        let delta = monster.feet.relative_to(eye.block) - eye.offset;
        let r = monster.radius();
        let lo = delta - vec3(r, 0., r);
        let hi = delta + vec3(r, monster.height(), r);
        let Some(enter) = ray_box(dir, limit, lo, hi) else {
            continue;
        };
        limit = enter;
        best = Some((monster, enter));
    }
    best.filter(|_| raycast_solid(world, eye, dir, limit).is_none())
}

// Ray starts at the origin. Express the box relative to it to preserve
// sub-block precision even at distant world coordinates.
fn ray_box(dir: Vec3, limit: f32, lo: Vec3, hi: Vec3) -> Option<f32> {
    let (mut enter, mut exit) = (0.0_f32, limit);
    for axis in 0..3 {
        let d = dir[axis];
        if d.abs() < 1e-6 {
            if lo[axis] > 0. || hi[axis] < 0. {
                return None;
            }
        } else {
            let (a, b) = (lo[axis] / d, hi[axis] / d);
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return None;
            }
        }
    }
    Some(enter)
}
