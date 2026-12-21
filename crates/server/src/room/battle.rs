//! Keep a defeated monster's pose and deadline together until it respawns.
//! The world seed still determines where living monsters start.
use super::{Connection, Fighter, I64Vec2, I64Vec3, PI, Position, Room, column, spawn, unix_ms};
use std::collections::HashSet;
use voxel42_world::combat::{CHASE_RADIUS, Combat, Death, HomeId, RESPAWN_MS};

// Include the widest body and one movement step beyond the chase radius.
// Expand in blocks first, so only players near a seam need an extra column.
pub(super) fn terrain_bounds(block: I64Vec3) -> (I64Vec2, I64Vec2) {
    let reach = I64Vec3::splat(CHASE_RADIUS.ceil() as i64 + 2);
    (column(block - reach), column(block + reach))
}

#[derive(Default)]
pub(super) struct Battle {
    pub sim: Combat,
    pub moved: bool,
    pub terrain: HashSet<I64Vec2>,
    pub immediate: bool,
    fighters: Vec<Fighter>,
    broadcast: bool,
    unsaved: Vec<Death>,
}

impl Battle {
    /// Called within the exclusive transaction after validating the world.
    pub fn open(db: &Connection, now: u64) -> rusqlite::Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS monster_respawns (
                region_x INTEGER NOT NULL, region_z INTEGER NOT NULL,
                kind INTEGER NOT NULL, ready_ms INTEGER NOT NULL,
                death_pose BLOB,
                PRIMARY KEY(region_x, region_z, kind)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS monster_respawn_time ON monster_respawns(ready_ms);",
        )?;
        // Earlier worlds have deadlines but no record of where a monster fell.
        if !db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('monster_respawns')
                           WHERE name='death_pose')",
            [],
            |r| r.get::<_, bool>(0),
        )? {
            db.execute_batch("ALTER TABLE monster_respawns ADD COLUMN death_pose BLOB")?;
        }
        let mut battle = Self::default();
        battle.sim.set_time_ms(now);
        battle.maintain(db, now)?;
        let mut query = db.prepare(
            "SELECT region_x, region_z, kind, ready_ms, death_pose FROM monster_respawns",
        )?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let home = HomeId {
                x: row.get(0)?,
                z: row.get(1)?,
                kind: row.get(2)?,
            };
            let ready_ms: i64 = row.get(3)?;
            if let Some(pose) = row.get::<_, Option<[u8; 64]>>(4)? {
                let mut packed = [0; 12];
                packed[..4].copy_from_slice(&[home.x, home.z, i64::from(home.kind), ready_ms]);
                for (field, bytes) in packed[4..].iter_mut().zip(pose.as_chunks::<8>().0) {
                    *field = i64::from_le_bytes(*bytes);
                }
                if let Some(death) = Death::unpack(packed) {
                    battle.sim.restore_death(death);
                    continue;
                }
            }
            battle
                .sim
                .restore_cooldown(home, (ready_ms as u64 - now).min(RESPAWN_MS));
        }
        Ok(battle)
    }

    fn save(db: &Connection, death: Death) -> rusqlite::Result<()> {
        // Keep the first four fields searchable. Store the remaining pose
        // fields in the same order as the solo save, preserving 64-bit cells.
        let packed = death.pack();
        let pose: [[u8; 8]; 8] = std::array::from_fn(|i| packed[i + 4].to_le_bytes());
        db.execute(
            "INSERT INTO monster_respawns(region_x,region_z,kind,ready_ms,death_pose)
             VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(region_x,region_z,kind) DO UPDATE SET
               ready_ms=excluded.ready_ms, death_pose=excluded.death_pose",
            (
                packed[0],
                packed[1],
                packed[2],
                packed[3],
                pose.as_flattened(),
            ),
        )?;
        Ok(())
    }

    pub fn save_kill(&mut self, db: &Connection) -> rusqlite::Result<()> {
        if let Some(death) = self.sim.take_kill()
            && let Err(error) = Self::save(db, death)
        {
            self.unsaved.push(death);
            return Err(error);
        }
        Ok(())
    }

    /// Retry failed writes on the clock interval, preserving the original
    /// deadlines. A delayed write must never start another five minutes.
    pub fn maintain(&mut self, db: &Connection, now: u64) -> rusqlite::Result<()> {
        self.unsaved.retain(|death| death.ready_ms > now);
        while let Some(&death) = self.unsaved.last() {
            Self::save(db, death)?;
            self.unsaved.pop();
        }
        db.execute(
            "DELETE FROM monster_respawns WHERE ready_ms<=?1",
            [now as i64],
        )?;
        Ok(())
    }
}

impl Room {
    /// Keep terrain for nearby creatures independent of client view distance.
    /// Share overlapping areas and remove them from the edit cache so a
    /// distant edit cannot evict terrain under a moving monster.
    fn encounter_terrain(&mut self) {
        let areas: HashSet<_> = self
            .battle
            .fighters
            .iter()
            .map(|fighter| terrain_bounds(fighter.feet.block))
            .collect();
        let mut next = HashSet::new();
        for (lo, hi) in areas {
            for z in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    next.insert(I64Vec2::new(x, z));
                }
            }
        }
        self.recent.retain(|key| !next.contains(key));
        for &key in self.battle.terrain.difference(&next) {
            self.world.unload_column(key);
        }
        for &key in next.difference(&self.battle.terrain) {
            self.world.load_column(key);
        }
        self.battle.terrain = next;
    }

    pub fn advance_combat(&mut self, dt: f32) {
        // Wait for the first pose. Someone still downloading the game
        // cannot defend themselves and a visit may begin far from spawn.
        self.battle.fighters.clear();
        self.battle.fighters.extend(
            self.peers
                .values()
                .filter(|p| p.revision != 0)
                .map(|p| p.fighter),
        );
        if std::mem::take(&mut self.battle.moved) {
            self.encounter_terrain();
        }
        self.battle.sim.set_time_ms(unix_ms());
        self.battle
            .sim
            .step(&self.world, &mut self.battle.fighters, dt);
        for i in 0..self.battle.fighters.len() {
            let fighter = self.battle.fighters[i];
            let peer = self.peers.get_mut(&fighter.id).unwrap();
            let died = fighter.deaths != peer.fighter.deaths;
            self.battle.immediate |= died || fighter.hearts != peer.fighter.hearts;
            peer.fighter = fighter;
            if died {
                self.respawn(fighter.id);
            }
        }
        self.battle.broadcast = !self.battle.broadcast;
        if self.battle.broadcast || self.battle.immediate {
            self.interest.combat(&self.peers, &self.battle.sim.monsters);
            self.battle.immediate = false;
        }
    }

    fn respawn(&mut self, id: u32) {
        let side = self.peers[&id].side;
        self.load_near(Position::from(spawn(side)).block);
        let peer = self.peers.get_mut(&id).unwrap();
        peer.fighter.feet = Position::from(self.world.safe_spawn(side));
        peer.yaw = if side { PI } else { 0. };
        peer.revision += 1;
        let old = peer.view;
        peer.view = old.recentered(column(peer.fighter.feet.block));
        // Enqueue the spawn terrain before the change in death count.
        self.interest.moved(&self.world, peer, old);
        self.battle.moved = true;
    }
}
