//! One serialized room per SQLite file. The database is the source of truth
//! for the world seed and the latest edit to each changed cell.
use axum::extract::ws::Utf8Bytes;
use glam::{I64Vec2, I64Vec3, Vec3};
use rusqlite::Connection;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    f32::consts::{FRAC_PI_2, PI},
    path::Path,
};
use tokio::sync::broadcast;
use voxel42_world::{
    Block, SIDE, World, in_bounds,
    player::{Player, Position, raycast},
    spawn,
};

const MAX_COLUMNS: usize = 64;
const REACH: f32 = 7.;
pub const MAX_PLAYERS: usize = 32;

// Protocol 2 carries integer coordinates as decimal strings. Browser numbers
// cannot distinguish neighboring blocks outside the safe integer range.
fn parse_cell<'de, D: Deserializer<'de>>(input: D) -> Result<I64Vec3, D::Error> {
    let [x, y, z] = <[String; 3]>::deserialize(input)?;
    let parse = |s: String| s.parse::<i64>().map_err(serde::de::Error::custom);
    Ok(I64Vec3::new(parse(x)?, parse(y)?, parse(z)?))
}

fn coordinates(p: I64Vec3) -> [String; 3] {
    p.to_array().map(|n| n.to_string())
}

#[derive(Debug, Deserialize)]
pub struct Action {
    #[serde(deserialize_with = "parse_cell")]
    block: I64Vec3,
    feet: [f32; 3],
    yaw: f32,
    #[serde(flatten)]
    kind: Kind,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Kind {
    Move,
    Edit {
        pitch: f32,
        slot: i32,
        #[serde(deserialize_with = "parse_cell")]
        cell: I64Vec3,
    },
}

struct Peer {
    id: u32,
    feet: Position,
    yaw: f32,
    side: bool,
}

impl Peer {
    fn message(&self) -> Value {
        json!({
            "type": "player", "id": self.id, "yaw": self.yaw,
            "block": coordinates(self.feet.block), "feet": self.feet.offset.to_array(),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Edit {
    cell: I64Vec3,
    slot: i32,
}

// Use the same compact [x, y, z, slot] representation for snapshots and events.
impl Serialize for Edit {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let [x, y, z] = coordinates(self.cell);
        (x, y, z, self.slot).serialize(serializer)
    }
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
    recent: VecDeque<I64Vec2>,
    peers: HashMap<u32, Peer>,
    next_id: u32,
    events: broadcast::Sender<Event>,
}

fn snapshot(db: &Connection) -> rusqlite::Result<Vec<Edit>> {
    db.prepare("SELECT x, y, z, slot FROM edits")?
        .query_map([], |row| {
            Ok(Edit {
                cell: I64Vec3::new(row.get(0)?, row.get(1)?, row.get(2)?),
                slot: row.get(3)?,
            })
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
        for Edit { cell, slot } in snapshot(&db)? {
            if !in_bounds(cell) {
                return Err("invalid coordinates in save".into());
            }
            world.set_edit(cell, material(slot).ok_or("invalid block in save")?);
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
    fn load_near(&mut self, p: I64Vec3) {
        let chunk = |x: i64| x.div_euclid(SIDE);
        let radius = 12; // Covers both the spawn search and the shorter edit ray.
        for x in chunk(p.x - radius)..=chunk(p.x + radius) {
            for z in chunk(p.z - radius)..=chunk(p.z + radius) {
                let key = I64Vec2::new(x, z);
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
        self.load_near(Position::from(spawn(side)).block);
        let feet = Position::from(self.world.safe_spawn(side));
        let yaw = if side { PI } else { 0. };
        let welcome = json!({
            "type":"welcome", "protocol":2, "id":id, "seed":self.seed, "side":side,
            "edits":snapshot(&self.db)?, "players":self.peers.values().map(Peer::message).collect::<Vec<_>>(),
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
        self.broadcast_pose(id);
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

    fn broadcast_pose(&self, id: u32) {
        let update = self.peers[&id].message();
        let _ = self.events.send((Some(id), update.to_string().into()));
    }

    pub fn apply(&mut self, id: u32, action: Action) -> Result<(), &'static str> {
        // This is a cooperative world. Clients simulate their own movement;
        // the server checks all terrain changes against current geometry.
        let feet = Position {
            block: action.block,
            offset: Vec3::from_array(action.feet),
        };
        let yaw = action.yaw;
        if !feet.is_valid() || !yaw.is_finite() || yaw.abs() > 100. {
            return Err("Invalid player position");
        }
        let peer = self.peers.get_mut(&id).ok_or("Unknown player")?;
        peer.feet = feet;
        peer.yaw = yaw;
        self.broadcast_pose(id);

        let Kind::Edit {
            pitch,
            slot,
            cell: target,
        } = action.kind
        else {
            return Ok(());
        };
        let block = material(slot).ok_or("Invalid material")?;
        let eye = Player::new(feet).eye();
        if !(-FRAC_PI_2..=FRAC_PI_2).contains(&pitch)
            || !in_bounds(target)
            || (eye.relative_to(target) - 0.5).length() > REACH + 1.
        {
            return Err("Block is out of reach");
        }
        self.load_near(feet.block);
        let (sy, cy) = yaw.sin_cos();
        let (sp, cp) = pitch.sin_cos();
        let dir = Vec3::new(sy * cp, sp, -cy * cp);
        let hit = raycast(&self.world, eye, dir, REACH).ok_or("Aim at a nearby block")?;
        if hit.normal == I64Vec3::ZERO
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
                .any(|peer| Player::new(peer.feet).overlaps(target))
        {
            return Err("A player is in the way");
        }

        // SQLite commits the individual upsert before we mutate the cache or notify anyone.
        self.db
            .execute(
                "INSERT INTO edits VALUES (?1,?2,?3,?4)
             ON CONFLICT(x,y,z) DO UPDATE SET slot=excluded.slot",
                (target.x, target.y, target.z, slot),
            )
            .map_err(|error| {
                eprintln!("Cannot save block: {error}");
                "Server could not save the edit"
            })?;
        self.world.set_edit(target, block);
        let update = json!({"type":"edit","id":id,"cell": Edit { cell: target, slot }});
        let _ = self.events.send((None, update.to_string().into()));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
