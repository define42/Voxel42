//! One serialized room per SQLite file. The database is the source of truth
//! for the world seed and the latest edit to each changed cell.
use axum::extract::ws::Utf8Bytes;
use glam::{IVec2, IVec3, Vec3};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    f32::consts::{FRAC_PI_2, PI},
    path::Path,
};
use tokio::sync::broadcast;
use voxel42_world::{
    Block, SIDE, World,
    player::{Player, raycast},
    spawn,
};

const MAX_COLUMNS: usize = 64;
const REACH: f32 = 7.;
const LIMIT: i32 = 1_000_000;
pub const MAX_PLAYERS: usize = 32;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Action {
    Move {
        feet: [f32; 3],
        yaw: f32,
    },
    Edit {
        feet: [f32; 3],
        yaw: f32,
        pitch: f32,
        slot: i32,
        cell: [i32; 3],
    },
}

#[derive(Copy, Clone, Serialize)]
struct Peer {
    id: u32,
    feet: [f32; 3],
    yaw: f32,
    #[serde(skip)]
    side: bool,
}

// Player movements skip the originating client. Edits go to everyone.
type Event = (Option<u32>, Utf8Bytes);
pub struct Session {
    pub id: u32,
    pub welcome: Utf8Bytes,
    pub events: broadcast::Receiver<Event>,
}

pub struct Room {
    db: Connection,
    world: World,
    seed: u32,
    recent: VecDeque<IVec2>,
    peers: HashMap<u32, Peer>,
    next_id: u32,
    events: broadcast::Sender<Event>,
}

fn snapshot(db: &Connection) -> rusqlite::Result<Vec<[i32; 4]>> {
    db.prepare("SELECT x, y, z, slot FROM edits")?
        .query_map([], |row| {
            Ok([row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?])
        })?
        .collect()
}

fn material(slot: i32) -> Option<Block> {
    if slot == -1 {
        Some(Block::Air)
    } else {
        Block::PALETTE.get(slot as usize).copied()
    }
}

impl Room {
    pub fn open(path: impl AsRef<Path>, seed: u32) -> Result<Self, Box<dyn std::error::Error>> {
        let mut db = Connection::open(path)?;
        // A second process must never maintain a separate live copy of this room.
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA synchronous=FULL;")?;
        let tx = db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS world (
                id INTEGER PRIMARY KEY CHECK(id=1), seed INTEGER NOT NULL, version INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS edits (
                x INTEGER, y INTEGER, z INTEGER, slot INTEGER NOT NULL,
                PRIMARY KEY(x,y,z)
             ) WITHOUT ROWID;",
        )?;
        tx.execute("INSERT OR IGNORE INTO world VALUES (1,?1,1)", [seed])?;
        let (seed, version): (u32, u32) =
            tx.query_row("SELECT seed, version FROM world WHERE id=1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        if version != 1 {
            return Err("unsupported world format".into());
        }
        tx.commit()?;
        let mut world = World::seeded(seed);
        for [x, y, z, slot] in snapshot(&db)? {
            world.set_edit(
                IVec3::new(x, y, z),
                material(slot).ok_or("invalid block in save")?,
            );
        }
        Ok(Self {
            db,
            seed,
            world,
            recent: VecDeque::new(),
            peers: HashMap::new(),
            next_id: 1,
            events: broadcast::channel(2048).0,
        })
    }

    /// Retain the columns needed by recent raycasts, never the entire terrain.
    fn load_near(&mut self, p: IVec3) {
        let chunk = |x: i32| x.div_euclid(SIDE);
        let radius = 12; // Covers both the spawn search and the shorter edit ray.
        for x in chunk(p.x - radius)..=chunk(p.x + radius) {
            for z in chunk(p.z - radius)..=chunk(p.z + radius) {
                let key = IVec2::new(x, z);
                if self.world.is_loaded(key) {
                    self.recent.retain(|&old| old != key);
                } else {
                    if self.recent.len() == MAX_COLUMNS {
                        self.world.unload_column(self.recent.pop_front().unwrap());
                    }
                    self.world.load_column(key);
                }
                self.recent.push_back(key);
            }
        }
    }

    // Snapshot and subscription are in the same critical section as edit commits.
    pub fn join(&mut self) -> rusqlite::Result<Session> {
        let id = self.next_id;
        self.next_id += 1;
        let side = self.peers.values().filter(|p| !p.side).count() * 2 > self.peers.len();
        self.load_near(spawn(side).floor().as_ivec3());
        let feet = self.world.safe_spawn(side).to_array();
        let yaw = if side { PI } else { 0. };
        let welcome = json!({
            "type":"welcome", "id":id, "seed":self.seed, "side":side,
            "edits":snapshot(&self.db)?, "players":self.peers.values().collect::<Vec<_>>(),
        })
        .to_string()
        .into();
        self.peers.insert(
            id,
            Peer {
                id,
                feet,
                yaw,
                side,
            },
        );
        self.broadcast_pose(id, feet, yaw);
        Ok(Session {
            id,
            welcome,
            events: self.events.subscribe(),
        })
    }

    pub fn leave(&mut self, id: u32) {
        self.peers.remove(&id);
        let _ = self
            .events
            .send((None, json!({"type":"leave","id":id}).to_string().into()));
    }

    fn broadcast_pose(&self, id: u32, feet: [f32; 3], yaw: f32) {
        let update = json!({"type":"player","id":id,"feet":feet,"yaw":yaw});
        let _ = self.events.send((Some(id), update.to_string().into()));
    }

    pub fn apply(&mut self, id: u32, action: Action) -> Result<(), &'static str> {
        // This is a cooperative world. Clients simulate their own movement;
        // the server checks all terrain changes against current geometry.
        let (feet, yaw) = match action {
            Action::Move { feet, yaw } | Action::Edit { feet, yaw, .. } => (feet, yaw),
        };
        let pos = Vec3::from(feet);
        if !pos.is_finite()
            || pos.abs().max_element() > LIMIT as f32
            || pos.y.abs() > 140.
            || !yaw.is_finite()
            || yaw.abs() > 100.
        {
            return Err("Invalid player position");
        }
        let peer = self.peers.get_mut(&id).ok_or("Unknown player")?;
        peer.feet = feet;
        peer.yaw = yaw;
        self.broadcast_pose(id, feet, yaw);

        let Action::Edit {
            pitch, slot, cell, ..
        } = action
        else {
            return Ok(());
        };
        let block = material(slot).ok_or("Invalid material")?;
        let target = IVec3::from(cell);
        let player = Player::new(pos);
        if !(-FRAC_PI_2..=FRAC_PI_2).contains(&pitch)
            || !(-128..=128).contains(&target.y)
            || !(-LIMIT..=LIMIT).contains(&target.x)
            || !(-LIMIT..=LIMIT).contains(&target.z)
            || (target.as_vec3() + 0.5).distance(player.eye()) > REACH + 1.
        {
            return Err("Block is out of reach");
        }
        self.load_near(pos.floor().as_ivec3());
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let dir = Vec3::new(sy * cp, sp, -cy * cp);
        let hit = raycast(&self.world, player.eye(), dir, REACH).ok_or("Aim at a nearby block")?;
        if hit.normal == IVec3::ZERO
            || target
                != if block == Block::Air {
                    hit.block
                } else {
                    hit.block + hit.normal
                }
        {
            return Err("Block changed. Try again.");
        }
        if block != Block::Air
            && self
                .peers
                .values()
                .any(|peer| Player::new(peer.feet.into()).overlaps(target))
        {
            return Err("A player is in the way");
        }

        // SQLite commits the individual upsert before we mutate the cache or notify anyone.
        let edit = [target.x, target.y, target.z, slot];
        self.db
            .execute(
                "INSERT INTO edits VALUES (?1,?2,?3,?4)
             ON CONFLICT(x,y,z) DO UPDATE SET slot=excluded.slot",
                edit,
            )
            .map_err(|error| {
                eprintln!("Cannot save block: {error}");
                "Server could not save the edit"
            })?;
        self.world.set_edit(target, block);
        let update = json!({"type":"edit","id":id,"cell":edit});
        let _ = self.events.send((None, update.to_string().into()));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
