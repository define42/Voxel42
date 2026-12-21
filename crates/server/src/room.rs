//! One serialized room per SQLite file. The database is the source of truth
//! for the seed, changed cells, fallen monsters and respawn deadlines.
mod battle;
mod interest;
pub mod wire;
use battle::Battle;
use glam::{I64Vec2, I64Vec3, Vec3};
use interest::{Interest, View, column};
use rusqlite::{Connection, TransactionBehavior};
use std::{
    collections::{HashMap, VecDeque},
    f32::consts::{FRAC_PI_2, PI},
    path::Path,
    time::{Duration, Instant, UNIX_EPOCH},
};
use tokio::sync::mpsc;
use voxel42_world::{
    Block, SIDE, World,
    combat::Fighter,
    in_bounds,
    player::{Player, Position, raycast, raycast_water},
    spawn,
};

const MAX_COLUMNS: usize = 64;
const REACH: f32 = 7.;
const CLOCK_INTERVAL: Duration = Duration::from_secs(15);
const DAY_MS: u32 = voxel42_world::weather::DAY_SECONDS * 1000;
// Edits are relative to the generated landscape. Version 9 reshapes the
// ground in all biomes, so older edits can land above or below the surface.
pub(super) const WORLD_VERSION: u32 = 9;
const INCOMPATIBLE_WORLD: &str =
    "Incompatible Voxel42 world. Set VOXEL42_DB to a new file to start a fresh world.";

#[derive(Debug)]
pub struct Action {
    block: I64Vec3,
    feet: [f32; 3],
    yaw: f32,
    radius: u8,
    kind: Kind,
    deaths: u32,
}

#[derive(Debug)]
enum Kind {
    Move,
    Strike {
        pitch: f32,
    },
    Edit {
        pitch: f32,
        value: u32,
        cell: I64Vec3,
    },
}

struct Peer {
    id: u32,
    fighter: Fighter,
    yaw: f32,
    side: bool,
    view: View,
    positioned: bool,
    revision: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Edit {
    cell: I64Vec3,
    value: u32,
    grain: u32,
}

pub struct Session {
    pub id: u32,
    pub welcome: Vec<u8>,
    pub events: mpsc::Receiver<Vec<u8>>,
}

pub struct Room {
    db: Connection,
    world: World,
    seed: u32,
    recent: VecDeque<I64Vec2>,
    peers: HashMap<u32, Peer>,
    next_id: u32,
    interest: Interest,
    last_sync: Instant,
    battle: Battle,
}

// The day and respawn timers both continue while the server is offline.
fn unix_ms() -> u64 {
    UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() as u64
}

fn clock_ms() -> u32 {
    (unix_ms() % u64::from(DAY_MS)) as u32
}

fn snapshot(db: &Connection) -> rusqlite::Result<Vec<Edit>> {
    db.prepare("SELECT x, y, z, value, grain FROM edits")?
        .query_map([], |row| {
            Ok(Edit {
                cell: I64Vec3::new(row.get(0)?, row.get(1)?, row.get(2)?),
                value: row.get(3)?,
                grain: row.get(4)?,
            })
        })?
        .collect()
}

// One transaction covers all growth stages due this tick, or a placement
// and its related changes (e.g. joined timber, uprooted plants or water flow).
fn save(db: &mut Connection, changes: &[(I64Vec3, Block, u32)]) -> rusqlite::Result<()> {
    let tx = db.transaction()?;
    {
        let mut upsert = tx.prepare(
            "INSERT INTO edits(x,y,z,value,grain) VALUES (?1,?2,?3,?4,?5)
             ON CONFLICT(x,y,z) DO UPDATE SET value=excluded.value, grain=excluded.grain",
        )?;
        for &(cell, block, grain) in changes {
            upsert.execute((cell.x, cell.y, cell.z, block.raw(), grain))?;
        }
    }
    tx.commit()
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
                    grain INTEGER NOT NULL DEFAULT 0,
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
        for Edit { cell, value, grain } in edits {
            if !in_bounds(cell) {
                return Err(format!("{INCOMPATIBLE_WORLD} Invalid coordinates in save.").into());
            }
            let block = Block::from_raw(value)
                .filter(|b| b.is_known())
                .ok_or_else(|| format!("{INCOMPATIBLE_WORLD} Invalid block in save."))?;
            if grain != 0 && block.material() != Block::WOOD {
                return Err(
                    format!("{INCOMPATIBLE_WORLD} Unexpected grain on non-wood block.").into(),
                );
            }
            world.set_saved_edit(cell, block, grain);
        }
        let battle = Battle::open(&tx, unix_ms())?;
        tx.commit()?;
        Ok(Self {
            db,
            seed,
            world,
            recent: VecDeque::new(),
            peers: HashMap::new(),
            next_id: 1,
            interest: Interest::default(),
            last_sync: Instant::now(),
            battle,
        })
    }

    /// Raycasts keep a short LRU outside active combat areas.
    fn load_near(&mut self, p: I64Vec3) {
        let chunk = |x: i64| x.div_euclid(SIDE);
        let radius = 12; // Covers spawn search, edit rays and the flow solver's halo.
        for x in chunk(p.x - radius)..=chunk(p.x + radius) {
            for z in chunk(p.z - radius)..=chunk(p.z + radius) {
                let key = I64Vec2::new(x, z);
                if self.battle.terrain.contains(&key) {
                    continue;
                }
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

    // Snapshot and subscription share the same ordering as edit commits.
    pub fn join(&mut self, hello: wire::Hello) -> Session {
        while self.peers.contains_key(&self.next_id) {
            self.next_id = self.next_id.wrapping_add(1);
        }
        let id = self.next_id;
        self.next_id = id.wrapping_add(1);
        let side = self.peers.values().filter(|p| !p.side).count() * 2 > self.peers.len();
        self.load_near(Position::from(spawn(side)).block);
        let feet = Position::from(self.world.safe_spawn(side));
        let center = hello.visit.map_or_else(
            || column(feet.block),
            |p| p.div_euclid(I64Vec2::splat(SIDE)),
        );
        let view = View::new(center, hello.radius);
        let peer = Peer {
            id,
            fighter: Fighter::new(id, feet),
            yaw: if side { PI } else { 0. },
            side,
            view,
            // A visit starts at the surface chosen by the browser. Wait for
            // that position before showing an avatar or checking overlaps.
            positioned: hello.visit.is_none(),
            revision: 0,
        };
        let mut welcome = wire::welcome(id, self.seed, side, self.peers.len() + 1, clock_ms());
        view.snapshot(&self.world, None, &mut welcome);
        let events = self.interest.join(&peer);
        self.peers.insert(id, peer);
        Session {
            id,
            welcome,
            events,
        }
    }

    pub fn leave(&mut self, id: u32) {
        if let Some(peer) = self.peers.remove(&id) {
            self.interest.leave(&peer);
            self.battle.moved = true;
        }
    }

    pub fn flush(&mut self) {
        // All observers get the same sample, even when nobody moves.
        let clock = (self.last_sync.elapsed() >= CLOCK_INTERVAL).then(|| {
            self.last_sync = Instant::now();
            if let Err(error) = self.battle.maintain(&self.db, unix_ms()) {
                eprintln!("Cannot maintain monster death records: {error}");
            }
            clock_ms()
        });
        for id in self.interest.flush(&self.peers, clock) {
            self.leave(id);
        }
    }

    pub fn handle(&mut self, id: u32, action: Action) {
        if let Err(message) = self.apply(id, action) {
            self.interest.error(id, message);
        }
    }

    pub fn advance_growth(&mut self, elapsed_seconds: u64) -> rusqlite::Result<()> {
        let changes = self.world.advance_growth(elapsed_seconds);
        if !changes.is_empty() {
            self.commit(changes, None)?;
        }
        Ok(())
    }

    // Both game edits and server growth must commit before changing the
    // in-memory world or notifying observers. Only player edits play sounds.
    fn commit(
        &mut self,
        changes: Vec<(I64Vec3, Block, u32)>,
        action: Option<(u32, I64Vec3)>,
    ) -> rusqlite::Result<()> {
        save(&mut self.db, &changes)?;
        for (cell, block, grain) in changes {
            self.world.set_saved_edit(cell, block, grain);
            let sender = action.and_then(|(id, target)| (cell == target).then_some(id));
            self.interest.edit(
                &self.peers,
                sender,
                Edit {
                    cell,
                    value: block.raw(),
                    grain,
                },
            );
        }
        Ok(())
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
        // Ignore movement, edits and attacks already in flight at death.
        // The next input after the respawn notice carries the new life.
        if action.deaths != peer.fighter.deaths {
            return Ok(());
        }
        let aim = |pitch: f32| {
            let (sy, cy) = yaw.sin_cos();
            let (sp, cp) = pitch.sin_cos();
            Vec3::new(sy * cp, sp, -cy * cp)
        };
        if let Kind::Strike { pitch } = action.kind
            && !(-FRAC_PI_2..=FRAC_PI_2).contains(&pitch)
        {
            return Err("Invalid attack direction");
        }
        self.battle.moved |= peer.revision == 0
            || battle::terrain_bounds(peer.fighter.feet.block)
                != battle::terrain_bounds(feet.block);
        peer.fighter.feet = feet;
        peer.fighter.view = action.radius;
        peer.yaw = yaw;
        let old = peer.view;
        peer.view = View::new(column(feet.block), action.radius);
        peer.positioned = true;
        peer.revision += 1;
        self.interest.moved(&self.world, peer, old);

        if let Kind::Strike { pitch } = action.kind {
            // Damage, range, line of sight and cooldown all belong to
            // the room. No target ID or damage amount comes from the wire.
            self.load_near(feet.block);
            let fighter = &mut self.peers.get_mut(&id).unwrap().fighter;
            self.battle.sim.set_time_ms(unix_ms());
            if let Some(kind) = self.battle.sim.strike(&self.world, fighter, aim(pitch)) {
                self.interest.hit(id, kind);
                self.battle.immediate = true;
                if let Err(error) = self.battle.save_kill(&self.db) {
                    eprintln!("Cannot save monster death record: {error}");
                    return Err("Monster defeated. Retrying save of body and respawn timer.");
                }
            }
            return Ok(());
        }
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
        // Center the loaded area on the edit so water can spread across a
        // seam even when the target is at the far end of the player's reach.
        self.load_near(target);
        let previous = self.world.get(target);
        let dir = aim(pitch);
        // A scoop can only remove the first visible source or still cell.
        // Normal edits reach the riverbed through the water above it.
        let hit = if block.is_air() && previous.is_water() {
            raycast_water(&self.world, eye, dir, REACH)
        } else {
            raycast(&self.world, eye, dir, REACH)
        }
        .ok_or("Aim at a nearby block")?;
        if self.world.edit_target(hit, block) != Some(target) {
            return Err("Block changed. Try again.");
        }
        if block.is_solid()
            && self.peers.values().any(|peer| {
                peer.positioned && Player::new(peer.fighter.feet).overlaps_block(target, block)
            })
        {
            return Err("A player is in the way");
        }

        let changes = self.world.plan_edit(target, block);
        self.commit(changes, Some((id, target))).map_err(|error| {
            eprintln!("Cannot save block: {error}");
            "Server could not save the edit"
        })?;
        if block.is_air() && previous.is_mature() {
            self.interest.harvest(id, previous.id());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
