//! Only the deadlines of defeated monsters need a database row. The world
//! seed gives each monster its original home even after a server restart.
use super::{Connection, Fighter, I64Vec2, PI, Position, Room, column, spawn, unix_ms};
use std::collections::HashSet;
use voxel42_world::combat::{Combat, HomeId, RESPAWN_MS};

#[derive(Default)]
pub(super) struct Battle {
    pub sim: Combat,
    pub moved: bool,
    pub terrain: HashSet<I64Vec2>,
    pub immediate: bool,
    fighters: Vec<Fighter>,
    broadcast: bool,
    unsaved: Vec<(HomeId, u64)>,
}

impl Battle {
    /// Called within the exclusive transaction after validating the world.
    /// Pre-existing format 7 worlds initially have no dead monsters.
    pub fn open(db: &Connection, now: u64) -> rusqlite::Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS monster_respawns (
                region_x INTEGER NOT NULL, region_z INTEGER NOT NULL,
                kind INTEGER NOT NULL, ready_ms INTEGER NOT NULL,
                PRIMARY KEY(region_x, region_z, kind)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS monster_respawn_time ON monster_respawns(ready_ms);",
        )?;
        let mut battle = Self::default();
        battle.sim.set_time_ms(now);
        battle.maintain(db, now)?;
        let mut query =
            db.prepare("SELECT region_x, region_z, kind, ready_ms FROM monster_respawns")?;
        let mut rows = query.query([])?;
        while let Some(row) = rows.next()? {
            let home = HomeId {
                x: row.get(0)?,
                z: row.get(1)?,
                kind: row.get(2)?,
            };
            let ready_ms = row.get::<_, i64>(3)? as u64;
            battle
                .sim
                .restore_cooldown(home, (ready_ms - now).min(RESPAWN_MS));
        }
        Ok(battle)
    }

    fn save(db: &Connection, home: HomeId, ready_ms: u64) -> rusqlite::Result<()> {
        db.execute(
            "INSERT INTO monster_respawns VALUES (?1,?2,?3,?4)
             ON CONFLICT(region_x,region_z,kind) DO UPDATE SET ready_ms=excluded.ready_ms",
            (home.x, home.z, home.kind, ready_ms as i64),
        )?;
        Ok(())
    }

    pub fn save_kill(&mut self, db: &Connection) -> rusqlite::Result<()> {
        if let Some((home, ready_ms)) = self.sim.take_kill()
            && let Err(error) = Self::save(db, home, ready_ms)
        {
            self.unsaved.push((home, ready_ms));
            return Err(error);
        }
        Ok(())
    }

    /// Retry failed writes on the clock interval, preserving the original
    /// deadlines. A delayed write must never start another five minutes.
    pub fn maintain(&mut self, db: &Connection, now: u64) -> rusqlite::Result<()> {
        self.unsaved.retain(|&(_, ready_ms)| ready_ms > now);
        while let Some(&(home, ready_ms)) = self.unsaved.last() {
            Self::save(db, home, ready_ms)?;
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
    /// Keep a one-column ring around each active player for creature
    /// movement and line of sight. A crowd shares one ring. Newly activated
    /// columns leave the edit LRU so a distant edit cannot evict them.
    fn encounter_terrain(&mut self) {
        let mut next = HashSet::new();
        for fighter in &self.battle.fighters {
            let center = column(fighter.feet.block);
            for z in -1..=1 {
                for x in -1..=1 {
                    next.insert(center + I64Vec2::new(x, z));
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
