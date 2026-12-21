use super::*;
use crate::{chunk_of, in_bounds, noise, spawn};
use glam::{I64Vec3, Vec3Swizzles, i64vec3};

// One encounter belongs to a region, regardless of how many players share
// it. Align the initial region with both riverbanks.
pub(super) type Region = [i64; 2];

fn region(p: I64Vec3) -> Region {
    [(p.x + 12).div_euclid(24), (p.z + 8).div_euclid(24)]
}

pub(super) struct Pack {
    origin: I64Vec3,
    pub slots: [Slot; 3],
}

#[derive(Default)]
pub(super) struct Slot {
    pub live: Option<Actor>,
    pub delay: f32,
}

pub(super) struct Actor {
    pub body: Monster,
    home: Position,
    walker: Player,
    recovery: f32,
    charge: Option<(Vec3, f32)>,
}

impl Combat {
    /// Advance once per simulation tick. The caller handles the actual
    /// return to spawn when a fighter's cumulative death counter increases.
    pub fn step(&mut self, world: &World, players: &mut [Fighter], dt: f32) {
        let dt = dt.clamp(0., 0.1);
        let mut nearby = BTreeMap::<Region, Vec<usize>>::new();
        for (i, player) in players.iter_mut().enumerate() {
            player.swing = (player.swing - dt).max(0.);
            player.immunity = (player.immunity - dt).max(0.);
            player.provoked = (player.provoked - dt).max(0.);
            nearby.entry(region(player.feet.block)).or_default().push(i);
        }
        for (&key, group) in &nearby {
            self.packs.entry(key).or_insert_with(|| {
                let first = group
                    .iter()
                    .map(|&i| players[i])
                    .min_by_key(|p| p.id)
                    .unwrap();
                Pack {
                    origin: first.feet.block,
                    slots: Default::default(),
                }
            });
        }
        self.monsters.clear();
        let mut observers = Vec::new();
        self.packs.retain(|&[x, z], pack| {
            observers.clear();
            for a in x - 1..=x + 1 {
                for b in z - 1..=z + 1 {
                    if let Some(group) = nearby.get(&[a, b]) {
                        observers.extend_from_slice(group);
                    }
                }
            }
            let active = nearby.contains_key(&[x, z]);
            for (kind, slot) in pack.slots.iter_mut().enumerate() {
                slot.delay = (slot.delay - dt).max(0.);
                if slot.live.is_none() && slot.delay == 0. && active {
                    let Some(feet) = start(world, [x, z], pack.origin, kind) else {
                        slot.delay = 1.;
                        continue;
                    };
                    self.serial = self.serial.wrapping_add(1);
                    slot.live = Some(Actor::new(self.serial, kind, feet));
                }
                if let Some(actor) = &mut slot.live
                    && !observers.is_empty()
                    && resident(world, actor.body.feet.block)
                {
                    if actor.tick(world, players, &observers, dt) {
                        self.monsters.push(actor.body);
                    } else {
                        slot.live = None;
                        slot.delay = 5.;
                    }
                }
            }
            !observers.is_empty() || pack.slots.iter().any(|slot| slot.delay > 0.)
        });
    }
}

fn resident(world: &World, p: I64Vec3) -> bool {
    in_bounds(p) && world.is_loaded(chunk_of(p).xz())
}

// Place the starter trio beside the crossing. Out in the wild, choose
// sites in a ring outside detection range, varying the angle with the seed.
fn start(world: &World, region: Region, origin: I64Vec3, kind: usize) -> Option<Position> {
    if region == [0, 0] {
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
        let spot: Position = sites[kind].into();
        if resident(world, spot.block)
            && !world.solid(spot.block)
            && !world.solid(spot.block + I64Vec3::Y)
        {
            return Some(spot);
        }
    }
    let roll = noise(origin.with_y(i64::from(world.seed().unwrap_or_default())));
    for attempt in 0..8 {
        let angle = ((roll % 360) as f32).to_radians()
            + kind as f32 * std::f32::consts::TAU / 3.
            + (attempt as f32 - 3.5) * 0.21;
        let (s, c) = angle.sin_cos();
        let x = origin.x + (s * 10.).round() as i64;
        let z = origin.z + (c * 10.).round() as i64;
        if !resident(world, i64vec3(x, 0, z)) {
            continue;
        }
        let Some(y) = world.surface_y(x, z) else {
            continue;
        };
        let feet = i64vec3(x, y + 1, z);
        if feet.y.abs_diff(origin.y) > 5 || world.get(feet).is_water() {
            continue;
        }
        let offset = vec3(0.5, if kind == 2 { 1. } else { 0. }, 0.5);
        let site = Position::new(feet, offset);
        if site.is_valid() {
            return Some(site);
        }
    }
    None
}

fn sanctuary(feet: Position) -> bool {
    [false, true].into_iter().any(|side| {
        let delta = feet.relative_to(I64Vec3::ZERO) - spawn(side);
        delta.length_squared() <= 3.5 * 3.5
    })
}

impl Actor {
    fn new(id: u32, kind: usize, feet: Position) -> Self {
        Self {
            body: Monster {
                id,
                kind: kind as u8,
                feet,
                yaw: 0.,
                health: MAX_HEALTH[kind],
                hurt: 0.,
                attack: 0.,
            },
            home: feet,
            walker: Player::new(feet),
            recovery: 0.75,
            charge: None,
        }
    }

    fn tick(
        &mut self,
        world: &World,
        players: &mut [Fighter],
        observers: &[usize],
        dt: f32,
    ) -> bool {
        let kind = self.body.kind as usize;
        let feet = self.body.feet;
        self.body.attack = (self.body.attack - dt * 3.).max(0.);
        self.body.hurt = (self.body.hurt - dt * 4.).max(0.);
        self.recovery = (self.recovery - dt).max(0.);
        let chest = Position::new(feet.block, feet.offset + Vec3::Y * HEIGHT[kind] * 0.6);
        let mut look = None;
        let mut focus = None;
        let mut nearest = 16. * 16.;
        let mut best = f32::INFINITY;
        for &i in observers {
            let player = players[i];
            let delta = player.feet.relative_to(feet.block) - feet.offset;
            let dist = delta.length_squared();
            if dist < nearest {
                nearest = dist;
                look = Some(delta);
            }
            let range = [5., 6., 7.][kind];
            let angry = player.provoked > 0. && player.opponent == self.body.id;
            if dist >= best
                || dist > range * range
                || player.immunity > 1.
                || (!angry && sanctuary(player.feet))
            {
                continue;
            }
            best = dist;
            focus = Some(i);
        }
        let mut delta = self.home.relative_to(feet.block) - feet.offset;
        let mut stop = 0.;
        if let Some(i) = focus {
            let torso = players[i].feet.relative_to(chest.block) + Vec3::Y * 0.9 - chest.offset;
            if raycast_solid(world, chest, torso, torso.length()).is_none() {
                delta = players[i].feet.relative_to(feet.block) - feet.offset;
                look = Some(delta);
                stop = [1.8, 1.9, 1.8][kind];
                let distance = delta.xz().length();
                if distance < stop + 0.3 && torso.y.abs() <= 1.45 {
                    self.charge = None;
                    if self.recovery == 0. && players[i].immunity == 0. {
                        players[i].wound([1, 2, 1][kind]);
                        self.body.attack = 1.;
                        self.recovery = [1.2, 1.65, 1.05][kind];
                    }
                } else if kind == 1 && distance > 3. && self.charge.is_none() && self.recovery == 0.
                {
                    self.charge = Some((delta.with_y(0.).normalize(), 1.1));
                }
                if kind == 2 {
                    delta.y += 0.95;
                }
            }
        }
        let horizontal = delta.with_y(0.);
        // Back away if a player ran into us, even at exactly coincident feet.
        let mut walk =
            horizontal.try_normalize().unwrap_or(Vec3::NEG_Z) * (horizontal.length() - stop);
        let mut sprint = false;
        // Cinderhorn lowers its head for half a second, then rushes straight
        // ahead. Locking its course gives a sidestep time to work.
        if let Some((heading, remaining)) = self.charge {
            look = Some(heading);
            sprint = remaining <= 0.6;
            self.body.attack = ((1.1 - remaining) * 2.).clamp(0., 1.);
            walk = if sprint { heading } else { Vec3::ZERO };
            if remaining <= dt {
                self.charge = None;
                self.recovery = 0.8;
            } else {
                self.charge = Some((heading, remaining - dt));
            }
        }
        if let Some(dir) = look {
            self.body.yaw = dir.x.atan2(-dir.z);
        }
        let next = self.advance(world, walk.with_y(delta.y), sprint, dt);
        self.body.feet = next;
        next.is_valid()
            && (next.relative_to(self.home.block) - self.home.offset).length_squared() < 24. * 24.
    }

    fn advance(&mut self, world: &World, direction: Vec3, sprint: bool, dt: f32) -> Position {
        let feet = self.body.feet;
        if self.body.kind == 2 {
            let motion = direction.clamp_length_max(2.65 * dt);
            let next = Position::new(feet.block, feet.offset + motion);
            if next != feet && resident(world, next.block) && clear_flight(world, next) {
                return next;
            }
            return feet;
        }
        let walk = direction.with_y(0.);
        let frog = self.body.kind == 0;
        let hop = frog && self.walker.grounded && walk.length() > 2.25;
        let speed = if frog { 2.45 } else { 3.6 };
        let motion = if sprint {
            walk
        } else {
            (walk / dt.max(1e-4)).clamp_length_max(speed) / 4.5
        };
        self.walker.step(world, motion, hop, sprint, dt);
        self.walker.feet
    }
}

// Check the central body against walls and ceilings, leaving wings free.
fn clear_flight(world: &World, feet: Position) -> bool {
    let r = RADIUS[2];
    let lo = (feet.offset - vec3(r, 0., r)).floor().as_i64vec3();
    let hi = (feet.offset + vec3(r, HEIGHT[2], r)).ceil().as_i64vec3();
    (lo.x..hi.x).all(|x| {
        (lo.z..hi.z).all(|z| (lo.y..hi.y).all(|y| !world.solid(feet.block + i64vec3(x, y, z))))
    })
}
