//! Shared solo and multiplayer combat. Positions remain integer cells plus
//! offsets; only local differences are converted to floating point.
use crate::{
    World,
    player::{Player, Position, raycast_solid},
};
use glam::{Vec3, vec3};
use std::collections::BTreeMap;

mod encounters;
#[cfg(test)]
mod tests;
use encounters::{Pack, Region};

pub const HEARTS: u8 = 10;
pub const SWING: f32 = 0.45;
pub const REACH: f32 = 3.5;
pub const MAX_HEALTH: [u8; 3] = [3, 5, 4];

// Mireling, Cinderhorn, Riftwing. The flier's wings are outside its body.
const HEIGHT: [f32; 3] = [1., 1.65, 1.15];
const RADIUS: [f32; 3] = [0.6, 0.775, 0.575];

#[derive(Clone, Copy, Debug)]
pub struct Monster {
    pub id: u32,
    pub kind: u8,
    pub feet: Position,
    pub yaw: f32,
    pub health: u8,
    pub hurt: f32,
    pub attack: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Fighter {
    pub id: u32,
    pub feet: Position,
    pub hearts: u8,
    pub kills: u32,
    pub deaths: u32,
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
    serial: u32,
}

impl Combat {
    /// Only a live, unobstructed hit consumes a swing. Clients send an aim
    /// direction; the simulation chooses the target and applies the damage.
    pub fn strike(&mut self, world: &World, player: &mut Fighter, dir: Vec3) -> Option<u8> {
        if player.swing > f32::EPSILON {
            return None;
        }
        let eye = Player::new(player.feet).eye();
        let hit = *target(world, eye, dir, &self.monsters)?;
        let slot = self
            .packs
            .values_mut()
            .map(|pack| &mut pack.slots[hit.kind as usize])
            .find(|slot| slot.live.as_ref().is_some_and(|a| a.body.id == hit.id))?;
        let actor = slot.live.as_mut()?;
        player.swing = SWING;
        player.opponent = hit.id;
        player.provoked = 5.;
        actor.body.hurt = 1.;
        actor.body.health -= 1;
        if actor.body.health == 0 {
            self.monsters.retain(|m| m.id != hit.id);
            slot.live = None;
            slot.delay = 24.;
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
    'candidate: for monster in monsters {
        if monster.health == 0 || monster.kind as usize >= HEIGHT.len() {
            continue;
        }
        let delta = monster.feet.relative_to(eye.block) - eye.offset;
        let r = RADIUS[monster.kind as usize];
        let lo = delta - vec3(r, 0., r);
        let hi = delta + vec3(r, HEIGHT[monster.kind as usize], r);
        let (mut enter, mut exit) = (0.0_f32, limit);
        for axis in 0..3 {
            let d = dir[axis];
            if d.abs() < 1e-6 {
                if lo[axis] > 0. || hi[axis] < 0. {
                    continue 'candidate;
                }
            } else {
                let (a, b) = (lo[axis] / d, hi[axis] / d);
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
                if enter > exit {
                    continue 'candidate;
                }
            }
        }
        limit = enter;
        best = Some((monster, enter));
    }
    best.filter(|_| raycast_solid(world, eye, dir, limit).is_none())
}
