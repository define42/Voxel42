use super::*;

const WINDUP: f32 = 0.65;

#[derive(Clone, Copy)]
enum Mode {
    Roam,
    Watch(f32),
    Pursue,
    Aim(Vec3, f32),
    Flee(Vec3, f32),
    Return(f32),
}

pub(super) struct Mind {
    seed: u64,
    mode: Mode,
    range: f32,
    target: Option<u32>,
    ranged: bool,
}

impl Mind {
    pub(super) fn new(seed: u64) -> Self {
        let mut mind = Self {
            seed,
            mode: Mode::Roam,
            range: 0.,
            target: None,
            ranged: false,
        };
        mind.plan();
        mind
    }

    // Only draw on decisions. Ticking faster, or another creature joining
    // the simulation, shouldn't change a monster's sequence of choices.
    fn roll(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.seed >> 40) as f32 / 16_777_216.
    }

    fn plan(&mut self) {
        self.target = None;
        self.ranged = self.roll() < 0.45;
        self.range = if self.ranged {
            8. + self.roll() * 4.
        } else {
            self.roll() * 10.
        };
    }

    fn watching(&mut self, dt: f32, hurt: bool) -> bool {
        if matches!(self.mode, Mode::Roam) {
            self.mode = if self.roll() < 0.27 {
                Mode::Watch(0.55 + self.roll() * 1.25)
            } else {
                Mode::Pursue
            };
        }
        if let Mode::Watch(left) = self.mode {
            if left > dt && !hurt {
                self.mode = Mode::Watch(left - dt);
                return true;
            }
            self.mode = Mode::Pursue;
        }
        false
    }

    fn after_strike(&mut self, toward: Vec3, wounded: bool) {
        let fear = if wounded { 0.55 } else { 0.26 };
        if self.roll() < fear {
            let away = (-toward).with_y(0.).try_normalize().unwrap_or(Vec3::Z);
            self.mode = Mode::Flee(away, 0.9 + self.roll() * 0.7);
        } else {
            self.mode = Mode::Pursue;
            self.ranged = self.roll() < 0.45;
        }
    }
}

/// A shot flies along the line selected at the beginning of the windup.
/// It survives its shooter and never tracks or reacquires a player.
pub(in crate::combat) struct Shot {
    pub(in crate::combat) body: Monster,
    dir: Vec3,
    left: f32,
}

impl Shot {
    fn new(owner: Monster, id: u32, feet: Position, dir: Vec3) -> Self {
        Self {
            body: Monster {
                id,
                feet,
                yaw: dir.x.atan2(-dir.z),
                health: 1,
                projectile: true,
                // On shots this channel carries vertical direction for rendering.
                hurt: dir.y * 0.5 + 0.5,
                attack: 0.,
                ..owner
            },
            dir,
            left: 14.,
        }
    }

    pub(in crate::combat) fn step(
        &mut self,
        world: &World,
        players: &mut [Fighter],
        observers: &[usize],
        dt: f32,
    ) -> bool {
        let speed = [7.5, 9., 11.][self.body.kind as usize];
        let mut distance = self.left.min(dt * speed);
        let origin = self.body.feet;
        let mut hit = None;
        // Sweep to first impact, even on a tick long enough to cross a
        // player's entire body. Test cover up to that impact, not beyond it.
        for &i in observers {
            let delta = players[i].feet.relative_to(origin.block) - origin.offset;
            if delta.length_squared() > (distance + 2.2).powi(2) {
                continue;
            }
            let lo = delta - vec3(0.4, 0.1, 0.4);
            let hi = delta + vec3(0.4, 1.9, 0.4);
            if let Some(enter) = ray_box(self.dir, distance, lo, hi) {
                distance = enter;
                hit = Some(i);
            }
        }
        if !resident(world, origin.block)
            || raycast_solid(world, origin, self.dir, distance).is_some()
        {
            return false;
        }
        if let Some(i) = hit {
            let player = &mut players[i];
            if !inside_spawn(player.feet, 0.) {
                player.wound(1);
            }
            return false;
        }
        self.left -= distance;
        self.body.feet = Position::new(origin.block, origin.offset + self.dir * distance);
        self.left > 0. && !inside_spawn(self.body.feet, 0.) && resident(world, self.body.feet.block)
    }
}

impl Actor {
    #[cfg(test)]
    pub(in crate::combat) fn force_pursuit(&mut self) {
        self.mind = Mind {
            mode: Mode::Pursue,
            ranged: false,
            ..Mind::new(1)
        };
    }

    pub(super) fn tick(
        &mut self,
        world: &World,
        players: &mut [Fighter],
        observers: &[usize],
        dt: f32,
        shots: &mut Vec<Shot>,
        serial: &mut u32,
    ) -> bool {
        self.patrol.clearing = None;
        let kind = self.body.kind as usize;
        let feet = self.body.feet;
        self.body.attack = (self.body.attack - dt * 3.).max(0.);
        self.body.hurt = (self.body.hurt - dt * 4.).max(0.);
        self.recovery = (self.recovery - dt).max(0.);
        let chest = Position::new(feet.block, feet.offset + Vec3::Y * self.body.height() * 0.6);
        let home = self.home.relative_to(feet.block) - feet.offset;
        let wounded = self.body.health * 2 <= self.body.max_health();
        // These actions are committed. A dodge or new target can't redirect them.
        match self.mind.mode {
            Mode::Aim(dir, left) => {
                self.body.attack = (1. - (left - dt) / WINDUP).min(1.);
                if left <= dt {
                    *serial = serial.wrapping_add(1);
                    shots.push(Shot::new(self.body, *serial, chest, dir));
                    self.recovery = [1.5, 1.9, 1.35][kind];
                    self.mind.after_strike(dir, wounded);
                } else {
                    self.mind.mode = Mode::Aim(dir, left - dt);
                }
                return self.move_body(world, Vec3::ZERO, Some(dir), false, dt);
            }
            Mode::Flee(away, left) => {
                // Turn toward home at the boundary, keeping that heading
                // for the rest of the retreat to avoid pacing over the line.
                let escape = if home.xz().length_squared() > (CHASE_RADIUS - 1.).powi(2) {
                    home.with_y(0.).normalize()
                } else {
                    away
                };
                let escape = self.escape_route(world, escape);
                self.mind.mode = if escape == Vec3::ZERO {
                    Mode::Return(1.)
                } else if left > dt {
                    Mode::Flee(escape, left - dt)
                } else if self.mind.roll() < 0.6 {
                    self.mind.ranged = self.mind.roll() < 0.4;
                    Mode::Pursue
                } else {
                    Mode::Return(2. + self.mind.roll() * 2.)
                };
                return self.move_body(world, escape * 0.65, Some(escape), true, dt);
            }
            Mode::Return(left) => {
                self.mind.mode = if left > dt {
                    Mode::Return(left - dt)
                } else {
                    self.mind.plan();
                    Mode::Roam
                };
                return self.move_body(world, home, Some(home), false, dt);
            }
            _ => {}
        }

        let focus = self.notice(players, observers);
        let visible = focus.and_then(|i| {
            let torso = players[i].feet.relative_to(chest.block) + Vec3::Y * 0.9 - chest.offset;
            raycast_solid(world, chest, torso, torso.length())
                .is_none()
                .then_some((i, torso))
        });
        let mut look = None;
        let mut delta = home;
        let mut stop = 0.;
        if let Some((i, torso)) = visible {
            self.mind.target = Some(players[i].id);
            delta = players[i].feet.relative_to(feet.block) - feet.offset;
            look = Some(delta);
            if self.mind.watching(dt, self.body.hurt > 0.) {
                return self.move_body(world, Vec3::ZERO, look, false, dt);
            }
            stop = [1.8, 1.9, 1.8][kind] + 0.5 * (self.body.scale() - 1.);
            let distance = delta.xz().length();
            if distance < stop + 0.3 && torso.y.abs() <= 1.45 {
                self.charge = None;
                if self.recovery == 0. && players[i].immunity == 0. {
                    players[i].wound([1, 2, 1][kind]);
                    self.body.attack = 1.;
                    self.recovery = [1.2, 1.65, 1.05][kind];
                    self.mind.after_strike(delta, wounded);
                }
            } else if self.charge.is_none() && self.mind.ranged && (4.5..=12.).contains(&distance) {
                if self.recovery == 0. {
                    self.mind.mode = Mode::Aim(torso.normalize(), WINDUP);
                }
                return self.move_body(world, Vec3::ZERO, look, false, dt);
            } else if kind == 1 && distance > 3. && self.charge.is_none() && self.recovery == 0. {
                self.charge = Some((delta.with_y(0.).normalize(), 1.1));
            }
            if kind == 2 {
                delta.y += 0.95;
            }
        } else if self.charge.is_none() {
            if !matches!(self.mind.mode, Mode::Roam) {
                self.mind.plan();
                self.mind.mode = Mode::Roam;
            }
            return self.roam(world, players, observers, dt);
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
        self.move_body(world, walk.with_y(delta.y), look, sprint, dt)
    }

    // Limit expensive sight tests to one per tick.
    fn notice(&self, players: &[Fighter], observers: &[usize]) -> Option<usize> {
        let feet = self.body.feet;
        let mut focus = None;
        let mut best = f32::INFINITY;
        let range = self.mind.range.max([5., 6., 7.][self.body.kind as usize]);
        for &i in observers {
            let player = players[i];
            let delta = player.feet.relative_to(feet.block) - feet.offset;
            let dist = delta.length_squared();
            // Only a player already spotted can draw the monster into a long
            // chase. A stranger at the same distance still needs to get closer.
            let sight = if self.mind.target == Some(player.id) {
                CHASE_RADIUS
            } else {
                range
            };
            let from_home = player.feet.relative_to(self.home.block) - self.home.offset;
            if dist >= best
                || dist > sight * sight
                || player.immunity > 1.
                || from_home.xz().length_squared() > CHASE_RADIUS * CHASE_RADIUS
                || inside_spawn(player.feet, 0.)
            {
                continue;
            }
            best = dist;
            focus = Some(i);
        }
        focus
    }

    // A scared ground creature can turn along a bank instead of running
    // off a cliff or stranding itself in the river. Try both sides before
    // giving up. The full body is still swept by the movement code.
    fn escape_route(&self, world: &World, away: Vec3) -> Vec3 {
        if self.body.kind == 2 {
            return away;
        }
        let feet = self.body.feet;
        let side = vec3(-away.z, 0., away.x);
        for heading in [away, side, -side] {
            let ahead = Position::new(
                feet.block,
                feet.offset + heading * (self.body.radius() + 0.55),
            );
            let ground = world.get(ahead.block - I64Vec3::Y);
            if ground.is_solid() && !ground.is_water() && !world.solid(ahead.block) {
                return heading;
            }
        }
        Vec3::ZERO
    }

    pub(super) fn move_body(
        &mut self,
        world: &World,
        direction: Vec3,
        look: Option<Vec3>,
        sprint: bool,
        dt: f32,
    ) -> bool {
        if let Some(dir) = look {
            self.body.yaw = dir.x.atan2(-dir.z);
        }
        let previous = self.walker.clone();
        let mut next = self.advance(world, direction, sprint, dt);
        let offset = next.relative_to(self.home.block) - self.home.offset;
        if offset.xz().length_squared() > CHASE_RADIUS * CHASE_RADIUS
            || inside_spawn(next, self.body.radius())
        {
            // A committed charge or a dodge can overshoot the target. Stop
            // at the last legal step and turn back without losing this actor.
            self.walker = previous;
            self.charge = None;
            self.mind.mode = Mode::Return(1.);
            next = self.advance(world, Vec3::ZERO, false, dt);
        }
        self.body.feet = next;
        next.is_valid() && offset.y.abs() <= CHASE_RADIUS
    }

    fn advance(&mut self, world: &World, direction: Vec3, sprint: bool, dt: f32) -> Position {
        let feet = self.body.feet;
        if self.body.kind == 2 {
            let speed = if sprint { 4.8 } else { 2.65 };
            let motion = direction.clamp_length_max(speed * dt);
            let next = Position::new(feet.block, feet.offset + motion);
            if next != feet
                && resident(world, next.block)
                && clear_body(next, self.body.radius(), self.body.height(), |p| {
                    !world.solid(p)
                })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Block;

    const DT: f32 = 0.05;

    fn encounter(seed: u64, distance: f32) -> (World, Actor, Fighter) {
        let mut world = World::default();
        for x in 30..=56 {
            for z in 39..=43 {
                world.set(i64vec3(x, 5, z), Block::STONE);
            }
        }
        let body = Monster {
            id: 7,
            kind: 0,
            variant: 8,
            projectile: false,
            health: 3,
            feet: vec3(40.5, 6., 40.5).into(),
            yaw: 0.,
            hurt: 0.,
            attack: 0.,
        };
        let mut actor = Actor::new(body, seed);
        actor.recovery = 0.;
        let mut fighter = Fighter::new(1, vec3(40.5 + distance, 6., 40.5).into());
        fighter.immunity = 0.;
        (world, actor, fighter)
    }

    #[test]
    fn shots_give_warning_lock_aim_and_stop_at_new_cover() {
        for (dodge, wall) in [(false, false), (true, false), (false, true)] {
            let (mut world, mut actor, fighter) = encounter(0, 8.);
            let mut players = [fighter];
            let mut shots = Vec::new();
            let mut serial = actor.body.id;
            for _ in 0..10 {
                actor.tick(&world, &mut players, &[0], DT, &mut shots, &mut serial);
            }
            assert!(shots.is_empty());
            assert!(actor.body.attack > 0.5);
            assert_eq!(actor.body.feet, actor.home);
            if dodge {
                players[0].feet.block.z += 2;
            }
            for _ in 0..5 {
                actor.tick(&world, &mut players, &[0], DT, &mut shots, &mut serial);
            }
            let mut shot = shots.pop().unwrap();
            assert!(shot.body.projectile);
            assert_eq!(shot.body.variant, actor.body.variant);
            assert_eq!(shot.body.id, 8);
            assert_eq!(players[0].hearts, HEARTS);
            if wall {
                world.set(i64vec3(44, 6, 40), Block::STONE);
            }
            for _ in 0..20 {
                if !shot.step(&world, &mut players, &[0], 0.1) {
                    break;
                }
            }
            assert_eq!(
                players[0].hearts,
                if dodge || wall { HEARTS } else { HEARTS - 1 }
            );
        }
    }

    #[test]
    fn a_fast_shot_only_hits_the_first_player_and_respects_spawn_protection() {
        let (mut world, actor, mut near) = encounter(0, 0.65);
        let owner = Monster {
            kind: 2,
            ..actor.body
        };
        let mut far = near;
        far.id = 2;
        far.feet = vec3(41.95, 6., 40.5).into();
        let mut players = [far, near];
        let start = vec3(40.5, 6.9, 40.5).into();
        let mut shot = Shot::new(owner, 8, start, Vec3::X);
        assert!(!shot.step(&world, &mut players, &[0, 1], 0.1));
        assert_eq!(players.map(|p| p.hearts), [HEARTS, HEARTS - 1]);

        near.feet = spawn(false).into();
        world.set(near.feet.block - I64Vec3::Y, Block::STONE);
        let start = (spawn(false) + vec3(1., 0.9, 0.)).into();
        let mut shot = Shot::new(owner, 9, start, Vec3::NEG_X);
        let mut protected = [near];
        assert!(!shot.step(&world, &mut protected, &[0], 0.1));
        assert_eq!(protected[0].hearts, HEARTS);

        // A shot entering the safe zone disappears even on an empty bank.
        let edge = spawn(false) + Vec3::X * SPAWN_RADIUS;
        world.set(Position::from(edge).block - I64Vec3::Y, Block::STONE);
        let start = (edge + vec3(0.5, 0.9, 0.)).into();
        let mut incoming = Shot::new(owner, 10, start, Vec3::NEG_X);
        assert!(!incoming.step(&world, &mut [], &[], 0.1));
    }

    #[test]
    fn a_wary_monster_waits_then_strikes() {
        let (world, mut actor, fighter) = encounter(11, 2.);
        let mut players = [fighter];
        let mut shots = Vec::new();
        let mut serial = actor.body.id;
        for tick in 1..=20 {
            actor.tick(&world, &mut players, &[0], DT, &mut shots, &mut serial);
            if tick <= 10 {
                assert_eq!(actor.body.feet, actor.home);
                assert_eq!(players[0].hearts, HEARTS);
            }
        }
        assert_eq!(players[0].hearts, HEARTS - 1);
    }

    #[test]
    fn fleeing_on_a_bank_turns_instead_of_running_over_the_edge() {
        let (mut world, actor, _) = encounter(8, 2.);
        let away = Vec3::NEG_X;
        assert_eq!(actor.escape_route(&world, away), away);
        world.set(i64vec3(39, 5, 40), Block::WATER);
        let turn = actor.escape_route(&world, away);
        assert_eq!(turn.z.abs(), 1.);
        for z in [39, 41] {
            world.set(i64vec3(40, 5, z), Block::AIR);
        }
        assert_eq!(actor.escape_route(&world, away), Vec3::ZERO);
    }

    #[test]
    fn a_frightened_monster_bites_flees_and_may_regain_courage() {
        let (world, mut actor, fighter) = encounter(8, 2.);
        let mut players = [fighter];
        let mut shots = Vec::new();
        let mut serial = actor.body.id;
        for tick in 1..=100 {
            players[0].immunity = (players[0].immunity - DT).max(0.);
            actor.tick(&world, &mut players, &[0], DT, &mut shots, &mut serial);
            if tick == 20 {
                assert!(actor.body.feet.block.x < actor.home.block.x - 3);
                assert_eq!(players[0].hearts, HEARTS - 1);
            }
        }
        assert!(players[0].hearts <= HEARTS - 2);
    }
}
