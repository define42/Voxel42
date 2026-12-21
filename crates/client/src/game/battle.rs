//! Solo runs the same 20 Hz simulation as a room. Remote clients only
//! present snapshots, so an interpolated pose never awards damage or kills.
use super::{Game, I64Vec3, Position, vec3, wasm_bindgen};
use voxel42_world::combat::{self, BASE_HEALTH, Combat, Death, Fighter, HomeId, Monster};
use web_sys::js_sys::Date;

pub(super) struct Battle {
    simulation: Combat,
    fighter: Fighter,
    online: bool,
    elapsed: f32,
    killed: Option<Death>,
}

impl Game {
    pub(super) fn update_combat(&mut self, seconds: f32) {
        let Some(battle) = &mut self.battle else {
            return;
        };
        let mut died = false;
        if !battle.online {
            let fighter = &mut battle.fighter;
            fighter.feet = self.player.feet;
            fighter.view = self.radius as u8;
            let deaths = fighter.deaths;
            // Deadlines continue while away, but we don't play back attacks
            // that could have happened while the tab was in the background.
            battle.simulation.set_time_ms(Date::now() as u64);
            battle.elapsed += seconds.clamp(0., 0.25);
            while battle.elapsed >= 0.05 {
                battle.elapsed -= 0.05;
                battle
                    .simulation
                    .step(&self.world, std::slice::from_mut(fighter), 0.05);
                if fighter.deaths != deaths {
                    battle.elapsed = 0.;
                    died = true;
                    break;
                }
            }
        }
        self.renderer.set_monsters(&battle.simulation.monsters);
        if died {
            self.respawn();
        }
    }

    pub(super) fn aimed_monster(&self) -> Option<(&Monster, f32)> {
        combat::aim(
            &self.world,
            self.player.eye(),
            self.direction(),
            &self.battle.as_ref()?.simulation.monsters,
            10.,
        )
    }
}

#[wasm_bindgen]
impl Game {
    /// Start after selecting the visit location and before accepting any
    /// snapshots. Standalone rendering tools can still inspect an empty scene.
    pub fn enable_combat(&mut self, online: bool) {
        self.battle = Some(Battle {
            simulation: Combat::default(),
            fighter: Fighter::new(1, self.player.feet),
            online,
            elapsed: 0.,
            killed: None,
        });
    }

    /// Saved deadlines use exact region coordinates, scoped to this world.
    pub fn restore_respawns(&mut self, records: &[i64]) {
        let Some(battle) = self.battle.as_mut().filter(|b| !b.online) else {
            return;
        };
        let now = Date::now() as u64;
        battle.simulation.set_time_ms(now);
        for &record in records.as_chunks::<12>().0 {
            if let Some(death) = Death::unpack(record) {
                battle.simulation.restore_death(death);
            } else if let [x, z, kind, ready, .., -1] = record
                && let (Ok(kind), Ok(ready)) = (u8::try_from(kind), u64::try_from(ready))
            {
                // Older saves only recorded the home and its deadline.
                battle
                    .simulation
                    .restore_cooldown(HomeId { x, z, kind }, ready.saturating_sub(now));
            }
        }
    }

    pub fn take_respawn(&mut self) -> Option<Vec<i64>> {
        Some(self.battle.as_mut()?.killed.take()?.pack().to_vec())
    }

    /// The room supplies the full nearby set. Keep block addresses out of
    /// the float pose array, just as for other explorers.
    pub fn set_combat(
        &mut self,
        hearts: u8,
        kills: u32,
        deaths: u32,
        ids: &[u32],
        blocks: &[i64],
        poses: &[f32],
    ) {
        let Some(battle) = &mut self.battle else {
            return;
        };
        if !battle.online || deaths < battle.fighter.deaths {
            return;
        }
        let died = deaths != battle.fighter.deaths;
        battle.fighter.hearts = hearts;
        battle.fighter.kills = kills;
        battle.fighter.deaths = deaths;
        let monsters = &mut battle.simulation.monsters;
        monsters.clear();
        for ((&id, &block), &[x, y, z, yaw, kind, health, hurt, attack, flags]) in ids
            .iter()
            .zip(blocks.as_chunks::<3>().0)
            .zip(poses.as_chunks::<9>().0)
        {
            let kind = kind as u8;
            let feet = Position::new(I64Vec3::from_array(block), vec3(x, y, z));
            if feet.is_valid() && (kind as usize) < BASE_HEALTH.len() && health >= 0. {
                monsters.push(Monster {
                    id,
                    kind,
                    variant: flags as u8 & 31,
                    projectile: flags as u8 & 32 != 0,
                    feet,
                    yaw,
                    health: health as u8,
                    hurt,
                    attack,
                });
            }
        }
        if died {
            self.respawn();
        }
    }

    pub fn swing_ms(&self) -> f32 {
        combat::SWING * 1000.
    }

    /// Nearest voices, including creatures behind the listener. The same
    /// poses drive local and networked audio. Pitch never reverses stereo.
    pub fn hear_monsters(&self) -> Vec<f32> {
        let Some(battle) = &self.battle else {
            return Vec::new();
        };
        let (s, c) = self.yaw.sin_cos();
        let feet = self.player.feet;
        let mut voices = Vec::new();
        for m in &battle.simulation.monsters {
            let d = m.feet.relative_to(feet.block) - feet.offset;
            let squared = d.length_squared();
            if m.projectile || m.health == 0 || squared > 18. * 18. {
                continue;
            }
            let pan = (d.x * c + d.z * s) / d.with_y(0.).length().max(0.5);
            voices.push([
                m.id as f32,
                f32::from(m.kind),
                squared.sqrt(),
                pan.clamp(-1., 1.),
                m.attack,
                m.hurt,
            ]);
        }
        voices.sort_unstable_by(|a, b| a[2].total_cmp(&b[2]));
        voices.truncate(8);
        voices.into_flattened()
    }

    /// A solo strike returns the species hit, or undefined on a miss.
    pub fn strike(&mut self) -> Option<u8> {
        let dir = self.direction();
        let battle = self.battle.as_mut()?;
        if battle.online {
            return None;
        }
        battle.fighter.feet = self.player.feet;
        battle.simulation.set_time_ms(Date::now() as u64);
        let kind = battle
            .simulation
            .strike(&self.world, &mut battle.fighter, dir)?;
        battle.killed = battle.simulation.take_kill();
        Some(kind)
    }

    /// Personal stats followed by the target's species, health, maximum
    /// health, reach flag and size. Species zero in this array means no target.
    pub fn combat_info(&self) -> Vec<u32> {
        let Some(battle) = &self.battle else {
            return Vec::new();
        };
        let f = &battle.fighter;
        let mut values = vec![u32::from(f.hearts), f.kills, f.deaths, 0, 0, 0, 0, 0];
        if let Some((m, distance)) = self.aimed_monster() {
            values[3] = 1 + u32::from(m.kind);
            values[4] = u32::from(m.health);
            values[5] = u32::from(m.max_health());
            values[6] = u32::from(distance <= combat::REACH);
            values[7] = u32::from(m.variant & 3);
        }
        values
    }
}
