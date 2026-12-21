use super::*;
use crate::{
    SIDE, chunk_of, in_bounds, noise, spawn,
    terrain::habitat::{REGION_OFFSET, REGION_SIZE, wild_home},
};
use glam::{I64Vec2, I64Vec3, Vec3Swizzles, i64vec3};

pub(super) type Region = [i64; 2];

pub(super) fn region(p: I64Vec3) -> Region {
    (p.xz() + REGION_OFFSET)
        .div_euclid(I64Vec2::splat(REGION_SIZE))
        .to_array()
}

pub(super) struct Pack {
    pub slots: Vec<Slot>,
    visible: bool,
}

pub(super) struct Slot {
    pub id: HomeId,
    home: Position,
    pub live: Option<Actor>,
}

impl Pack {
    fn new(world: &World, key: Region) -> Self {
        let [x, z] = key;
        let mut slots = Vec::new();
        let mut add = |kind, home| {
            slots.push(Slot {
                id: HomeId { x, z, kind },
                home,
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
        Self {
            slots,
            visible: true,
        }
    }
}

pub(super) struct Actor {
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
        for (&[x, z], &view) in &views {
            let reach = i64::from(view.clamp(2, 8)) * SIDE + 2;
            let radius = (reach + REGION_SIZE - 1) / REGION_SIZE;
            for a in x - radius..=x + radius {
                for b in z - radius..=z + radius {
                    let key = [a, b];
                    self.packs
                        .entry(key)
                        .or_insert_with(|| Pack::new(world, key))
                        .visible = true;
                }
            }
        }
        self.packs
            .retain(|_, pack| std::mem::take(&mut pack.visible));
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
        // Distribute players to the nine regions that could interact with
        // them, rather than scanning the horizon for every player.
        let mut nearby = BTreeMap::<Region, Vec<usize>>::new();
        let mut views = BTreeMap::<Region, u8>::new();
        for (i, player) in players.iter_mut().enumerate() {
            player.swing = (player.swing - dt).max(0.);
            player.immunity = (player.immunity - dt).max(0.);
            player.provoked = (player.provoked - dt).max(0.);
            let key = region(player.feet.block);
            let [x, z] = key;
            for a in x - 1..=x + 1 {
                for b in z - 1..=z + 1 {
                    nearby.entry([a, b]).or_default().push(i);
                }
            }
            let view = views.entry(key).or_default();
            *view = (*view).max(player.view);
        }
        self.stream(world, views);
        self.monsters.clear();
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
                    let actor = Actor::new(self.serial, slot.id.kind as usize, slot.home);
                    self.monsters.push(actor.body);
                    slot.live = Some(actor);
                    continue;
                }
                let actor = slot.live.as_mut().unwrap();
                if !observers.is_empty()
                    && resident(world, actor.body.feet.block)
                    && !actor.tick(world, players, observers, dt)
                {
                    self.cooldowns
                        .insert(slot.id, self.now_ms.saturating_add(RESPAWN_MS));
                    slot.live = None;
                    continue;
                }
                self.monsters.push(actor.body);
            }
        }
    }
}

fn resident(world: &World, p: I64Vec3) -> bool {
    in_bounds(p) && world.is_loaded(chunk_of(p).xz())
}

// Sites are immutable. If a builder blocks the spawn or removes the floor,
// try the very same site later. Saved edits are available after eviction.
fn can_spawn(world: &World, slot: &Slot, players: &[Fighter], observers: &[usize]) -> bool {
    let p = slot.home.block;
    let kind = slot.id.kind as usize;
    if observers.iter().any(|&i| {
        let d = players[i].feet.relative_to(p) - slot.home.offset;
        d.xz().abs().max_element() < RADIUS[kind] + 0.3 && d.y < HEIGHT[kind] && d.y > -1.8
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
    clear_body(slot.home, kind, |cell| {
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
    fn new(id: u32, kind: usize, feet: Position) -> Self {
        Self {
            body: Monster {
                id,
                kind: kind as u8,
                feet,
                yaw: (noise(feet.block) % 360) as f32 * std::f32::consts::PI / 180.,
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
            // Break pursuit before a monster can be dragged away from
            // its home indefinitely and disappear in front of the player.
            let from_home = player.feet.relative_to(self.home.block) - self.home.offset;
            if dist >= best
                || from_home.length_squared() > 14. * 14.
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
            if next != feet
                && resident(world, next.block)
                && clear_body(next, 2, |p| !world.solid(p))
            {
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
fn clear_body(feet: Position, kind: usize, clear: impl Fn(I64Vec3) -> bool) -> bool {
    let r = RADIUS[kind];
    let lo = (feet.offset - vec3(r, 0., r)).floor().as_i64vec3();
    let hi = (feet.offset + vec3(r, HEIGHT[kind], r)).ceil().as_i64vec3();
    (lo.x..hi.x)
        .all(|x| (lo.z..hi.z).all(|z| (lo.y..hi.y).all(|y| clear(feet.block + i64vec3(x, y, z)))))
}
