mod behavior;
mod patrol;
#[cfg(test)]
mod reach_tests;
use super::*;
use crate::{
    SIDE, chunk_of, in_bounds, noise, spawn,
    terrain::habitat::{REGION_OFFSET, REGION_SIZE, wild_home},
};
use behavior::Mind;
pub(super) use behavior::Shot;
use glam::{I64Vec2, I64Vec3, Vec3Swizzles, i64vec3};
use patrol::Patrol;
use std::collections::BTreeSet;

pub(super) type Region = [i64; 2];

pub(super) fn region(p: I64Vec3) -> Region {
    (p.xz() + REGION_OFFSET)
        .div_euclid(I64Vec2::splat(REGION_SIZE))
        .to_array()
}

// Include every possible home of an actor or a player it is chasing.
// Compute the exact region range in integer space, even at distant cells.
pub(super) fn nearby_homes(p: I64Vec3) -> impl Iterator<Item = Region> {
    let reach = I64Vec3::splat(CHASE_RADIUS as i64);
    let [x0, z0] = region(p - reach);
    let [x1, z1] = region(p + reach);
    (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| [x, z]))
}

pub(super) struct Pack {
    pub slots: Vec<Slot>,
}

pub(super) struct Slot {
    pub id: HomeId,
    resident: Monster,
    pub live: Option<Actor>,
}

impl Pack {
    fn new(world: &World, key: Region) -> Self {
        let [x, z] = key;
        let mut slots = Vec::new();
        let mut add = |kind: u8, home: Position| {
            let id = HomeId { x, z, kind };
            let mut resident = Monster {
                id: 0,
                kind,
                feet: home,
                variant: appearance(world.seed(), id),
                projectile: false,
                yaw: (noise(home.block) % 360) as f32 * std::f32::consts::PI / 180.,
                health: 0,
                hurt: 0.,
                attack: 0.,
            };
            resident.health = resident.max_health();
            slots.push(Slot {
                id,
                resident,
                live: None,
            })
        };
        if key == [0, 0] {
            // Fixed landmarks at the two original crossings.
            let sites = if world.seed().is_some() {
                [
                    vec3(2.35, 6., 7.85),
                    vec3(2.5, 6., 0.5),
                    vec3(-2.5, 7.15, 5.5),
                ]
            } else {
                [
                    vec3(2.35, 6., 7.85),
                    vec3(-1.5, 6., 5.5),
                    vec3(4.5, 7.15, 2.5),
                ]
            };
            for (kind, site) in sites.into_iter().enumerate() {
                add(kind as u8, site.into());
            }
        } else if let Some(seed) = world.seed() {
            if let Some((kind, home)) = wild_home(seed, key) {
                add(kind, home);
            }
        } else {
            // Ember Isles' authored outcrops have no procedural climate.
            for (kind, p) in [
                (0, vec3(-25.5, 7., -11.5)),
                (1, vec3(14.5, 4., -9.5)),
                (2, vec3(-8.5, 8., -24.5)),
                (0, vec3(-8.5, 1., 43.5)),
                (1, vec3(28.5, 9., 33.5)),
                (2, vec3(43.5, -4., 9.5)),
            ] {
                let home = Position::from(p);
                if region(home.block) == key {
                    add(kind, home);
                }
            }
        }
        Self { slots }
    }
}

// A home always produces the same creature, even if visited in a different
// order. The three residents at the crossing are deliberately different.
fn appearance(seed: Option<u32>, id: HomeId) -> u8 {
    if [id.x, id.z] == [0, 0] {
        return [0, 2, 5][id.kind as usize];
    }
    let salt = i64::from(seed.unwrap_or(0)) * 4 + i64::from(id.kind);
    let roll = noise(i64vec3(id.x, salt, id.z));
    let size = match roll % 10 {
        0..=1 => 1,
        2..=5 => 0,
        6..=8 => 2,
        _ => 3,
    };
    size | (((roll >> 8) as u8 & 7) << 2)
}

pub(super) struct Actor {
    mind: Mind,
    patrol: Patrol,
    pub body: Monster,
    home: Position,
    walker: Player,
    recovery: f32,
    charge: Option<(Vec3, f32)>,
}

impl Combat {
    // Keep home sites out to the terrain horizon. Recompute the union only
    // when a player crosses a region boundary or changes viewing distance.
    fn stream(&mut self, world: &World, views: BTreeMap<Region, u8>) {
        if self.views == views {
            return;
        }
        let mut visible = BTreeSet::new();
        for (&[x, z], &view) in &views {
            let reach = i64::from(view.clamp(2, 8)) * SIDE + 2;
            let radius = (reach + REGION_SIZE - 1) / REGION_SIZE;
            for a in x - radius..=x + radius {
                for b in z - radius..=z + radius {
                    visible.insert([a, b]);
                }
            }
        }
        for &key in &visible {
            self.packs
                .entry(key)
                .or_insert_with(|| Pack::new(world, key));
        }
        // A chase can carry a resident into a visible region from a home
        // outside the horizon. Keep that actor until its body also leaves.
        self.packs.retain(|key, pack| {
            visible.contains(key)
                || pack.slots.iter().any(|slot| {
                    slot.live
                        .as_ref()
                        .is_some_and(|actor| visible.contains(&region(actor.body.feet.block)))
                })
        });
        self.views = views;
    }

    /// Keep a cheap pose for visible distant residents. Only nearby players
    /// need collision, line of sight or moving AI. The server never needs to
    /// generate the full terrain of a distant home.
    pub fn step(&mut self, world: &World, players: &mut [Fighter], dt: f32) {
        let dt = dt.clamp(0., 0.1);
        if !self.external_clock {
            self.now_ms = self.now_ms.saturating_add((dt * 1000.).round() as u64);
        }
        self.cooldowns.retain(|_, until| *until > self.now_ms);
        // Index players by the homes that can interact with them.
        let mut nearby = BTreeMap::<Region, Vec<usize>>::new();
        let mut views = BTreeMap::<Region, u8>::new();
        for (i, player) in players.iter_mut().enumerate() {
            player.swing = (player.swing - dt).max(0.);
            player.immunity = (player.immunity - dt).max(0.);
            player.provoked = (player.provoked - dt).max(0.);
            let key = region(player.feet.block);
            for home in nearby_homes(player.feet.block) {
                nearby.entry(home).or_default().push(i);
            }
            let view = views.entry(key).or_default();
            *view = (*view).max(player.view);
        }
        self.stream(world, views);
        self.monsters.clear();
        self.shots.retain_mut(|shot| {
            let key = region(shot.body.feet.block);
            nearby
                .get(&key)
                .is_some_and(|observers| shot.step(world, players, observers, dt))
        });
        for (key, pack) in &mut self.packs {
            let observers = nearby.get(key).map_or(&[][..], Vec::as_slice);
            for slot in &mut pack.slots {
                if slot.live.is_none() {
                    if self.cooldowns.contains_key(&slot.id)
                        || !can_spawn(world, slot, players, observers)
                    {
                        continue;
                    }
                    self.serial = self.serial.wrapping_add(1);
                    // Publish the exact home first, even if a player is
                    // already close enough for a chase on the next tick.
                    let body = Monster {
                        id: self.serial,
                        ..slot.resident
                    };
                    let seed = self.now_ms
                        ^ (u64::from(noise(body.feet.block)) << 32)
                        ^ u64::from(self.serial);
                    // Let a new player learn to strike on the first nearby
                    // Mireling. Subsequent encounters use the full set of tactics.
                    let starter = slot.id == FIRST_MIRELING && !self.met_mireling;
                    self.met_mireling |= starter;
                    let actor = Actor::new(body, seed, starter);
                    self.monsters.push(actor.body);
                    slot.live = Some(actor);
                    continue;
                }
                let actor = slot.live.as_mut().unwrap();
                // Proximity and terrain activation follow the creature even
                // after it leaves its home region.
                let observers = nearby
                    .get(&region(actor.body.feet.block))
                    .map_or(&[][..], Vec::as_slice);
                let active = (!observers.is_empty() || world.seed().is_none())
                    && resident(world, actor.body.feet.block);
                if !active {
                    actor.pace_at_distance(world, dt);
                } else if !actor.tick(
                    world,
                    players,
                    observers,
                    dt,
                    &mut self.shots,
                    &mut self.serial,
                ) {
                    self.cooldowns
                        .insert(slot.id, self.now_ms.saturating_add(RESPAWN_MS));
                    slot.live = None;
                    continue;
                }
                self.monsters.push(actor.body);
            }
        }
        self.monsters
            .extend(self.shots.iter().map(|shot| shot.body));
        self.show_corpses();
    }
}

fn resident(world: &World, p: I64Vec3) -> bool {
    in_bounds(p) && world.is_loaded(chunk_of(p).xz())
}

// Sites are immutable. If a builder blocks the spawn or removes the floor,
// try the very same site later. Saved edits are available after eviction.
fn can_spawn(world: &World, slot: &Slot, players: &[Fighter], observers: &[usize]) -> bool {
    let body = slot.resident;
    let p = body.feet.block;
    if observers.iter().any(|&i| {
        let d = players[i].feet.relative_to(p) - body.feet.offset;
        d.xz().abs().max_element() < body.radius() + 0.3 && d.y < body.height() && d.y > -1.8
    }) {
        return false;
    }
    if world.seed().is_none() && !resident(world, p) {
        return false;
    }
    let block = |point| {
        if resident(world, point) {
            Some(world.get(point))
        } else {
            world.edited(point)
        }
    };
    if slot.id.kind != 2 && block(p - I64Vec3::Y).is_some_and(|b| !b.is_solid()) {
        return false;
    }
    clear_body(body.feet, body.radius(), body.height(), |cell| {
        !block(cell).is_some_and(|b| b.is_solid() || b.is_water())
    })
}

fn sanctuary(feet: Position) -> bool {
    [false, true].into_iter().any(|side| {
        let delta = feet.relative_to(I64Vec3::ZERO) - spawn(side);
        delta.length_squared() <= 3.5 * 3.5
    })
}

impl Actor {
    fn new(body: Monster, seed: u64, starter: bool) -> Self {
        Self {
            mind: Mind::new(seed, starter),
            patrol: Patrol::new(body),
            body,
            home: body.feet,
            walker: Player::with_dimensions(body.feet, body.radius(), body.height()),
            recovery: 0.75,
            charge: None,
        }
    }
}

// Check the central body against walls and ceilings, leaving wings free.
fn clear_body(feet: Position, r: f32, height: f32, clear: impl Fn(I64Vec3) -> bool) -> bool {
    let lo = (feet.offset - vec3(r, 0., r)).floor().as_i64vec3();
    let hi = (feet.offset + vec3(r, height, r)).ceil().as_i64vec3();
    (lo.x..hi.x)
        .all(|x| (lo.z..hi.z).all(|z| (lo.y..hi.y).all(|y| clear(feet.block + i64vec3(x, y, z)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_species_can_have_all_sizes_and_colors() {
        for kind in 0..3 {
            let mut found = [false; 32];
            for x in -512..512 {
                let id = HomeId { x, z: 23, kind };
                let variant = appearance(Some(42), id);
                found[variant as usize] = true;
            }
            assert!(found.into_iter().all(|v| v));
        }
    }
}
