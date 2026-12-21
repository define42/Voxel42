//! Shared encounters run on the room thread alongside edits. No combat
//! state is stored in the terrain database.
use super::{Fighter, I64Vec2, PI, Position, Room, column, spawn};
use std::collections::HashSet;
use voxel42_world::combat::Combat;

#[derive(Default)]
pub(super) struct Battle {
    pub sim: Combat,
    pub moved: bool,
    pub terrain: HashSet<I64Vec2>,
    pub immediate: bool,
    fighters: Vec<Fighter>,
    broadcast: bool,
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
