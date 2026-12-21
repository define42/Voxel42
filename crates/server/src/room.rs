//! One serialized room per SQLite file. The database is the source of truth
//! for the world seed and the latest edit to each changed cell.
use axum::extract::ws::Utf8Bytes;
use glam::{I64Vec2, I64Vec3, Vec3};
use rusqlite::{Connection, TransactionBehavior};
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
const WORLD_VERSION: u32 = 3;
const INCOMPATIBLE_WORLD: &str =
    "Incompatible Voxel42 world. Set VOXEL42_DB to a new file to start a fresh world.";
pub const MAX_PLAYERS: usize = 32;

// Protocol 4 supports sloped terrain and uses decimal strings for coordinates beyond the browser's safe
// integer range. Packed u32 block values fit exactly in a JSON number.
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
        value: u32,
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
    value: u32,
}

// Use the same compact [x, y, z, value] representation for snapshots and events.
impl Serialize for Edit {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let [x, y, z] = coordinates(self.cell);
        (x, y, z, self.value).serialize(serializer)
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
    db.prepare("SELECT x, y, z, value FROM edits")?
        .query_map([], |row| {
            Ok(Edit {
                cell: I64Vec3::new(row.get(0)?, row.get(1)?, row.get(2)?),
                value: row.get(3)?,
            })
        })?
        .collect()
}

impl Room {
    pub fn open(path: impl AsRef<Path>, seed: u32) -> Result<Self, Box<dyn std::error::Error>> {
        let mut db = Connection::open(path)?;
        // A second process must never maintain a separate live copy of this room.
        db.execute_batch("PRAGMA locking_mode=EXCLUSIVE; PRAGMA synchronous=FULL;")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Exclusive)?;
        // Only initialize an empty database. Never modify a different format.
        let empty: bool = tx.query_row(
            "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)",
            [],
            |row| row.get(0),
        )?;
        if empty {
            tx.execute_batch(
                "CREATE TABLE world (
                    id INTEGER PRIMARY KEY CHECK(id=1), seed INTEGER NOT NULL, version INTEGER NOT NULL
                 );
                 CREATE TABLE edits (
                    x INTEGER, y INTEGER, z INTEGER, value INTEGER NOT NULL,
                    PRIMARY KEY(x,y,z)
                 ) WITHOUT ROWID;",
            )?;
            tx.execute("INSERT INTO world VALUES (1,?1,?2)", [seed, WORLD_VERSION])?;
        }
        let (seed, version): (u32, u32) = tx
            .query_row("SELECT seed, version FROM world WHERE id=1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(|error| format!("{INCOMPATIBLE_WORLD} {error}"))?;
        if version != WORLD_VERSION {
            return Err(format!(
                "{INCOMPATIBLE_WORLD} Found version {version}, expected {WORLD_VERSION}."
            )
            .into());
        }
        let mut world = World::seeded(seed);
        let edits = snapshot(&tx).map_err(|error| format!("{INCOMPATIBLE_WORLD} {error}"))?;
        for Edit { cell, value } in edits {
            if !in_bounds(cell) {
                return Err(format!("{INCOMPATIBLE_WORLD} Invalid coordinates in save.").into());
            }
            let block = Block::from_raw(value)
                .filter(|b| b.is_known())
                .ok_or_else(|| format!("{INCOMPATIBLE_WORLD} Invalid block in save."))?;
            world.set_edit(cell, block);
        }
        tx.commit()?;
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
            "type":"welcome", "protocol":4, "id":id, "seed":self.seed, "side":side,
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
            value,
            cell: target,
        } = action.kind
        else {
            return Ok(());
        };
        let block = Block::from_raw(value)
            .filter(|b| b.is_editable())
            .ok_or("Invalid block")?;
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
        // A ray can pass through the empty half of a ramp. Its cell is
        // still occupied, even when it adjoins the actual target face.
        if hit.normal == I64Vec3::ZERO
            || (!block.is_air() && self.world.solid(target))
            || target
                != if block == Block::AIR {
                    hit.block
                } else {
                    hit.block + hit.normal
                }
        {
            return Err("Block changed. Try again.");
        }
        if block != Block::AIR
            && self
                .peers
                .values()
                .any(|peer| Player::new(peer.feet).overlaps_block(target, block))
        {
            return Err("A player is in the way");
        }

        // SQLite commits the individual upsert before we mutate the cache or notify anyone.
        self.db
            .execute(
                "INSERT INTO edits(x,y,z,value) VALUES (?1,?2,?3,?4)
             ON CONFLICT(x,y,z) DO UPDATE SET value=excluded.value",
                (target.x, target.y, target.z, value),
            )
            .map_err(|error| {
                eprintln!("Cannot save block: {error}");
                "Server could not save the edit"
            })?;
        self.world.set_edit(target, block);
        let update = json!({"type":"edit","id":id,"cell": Edit { cell: target, value }});
        let _ = self.events.send((None, update.to_string().into()));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
