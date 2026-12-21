//! Per-connection views. All view changes, edits and flushes run in room order.
//! A movement may supersede an older movement, never an edit or a snapshot.
use super::{Edit, Peer, wire};
use glam::{I64Vec2, I64Vec3, Vec3Swizzles};
use std::collections::{HashMap, HashSet};
use tokio::sync::mpsc;
use voxel42_world::{SIDE, World, combat::Monster, player::Player};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct View {
    center: I64Vec2,
    radius: i64,
}

pub(super) fn column(p: I64Vec3) -> I64Vec2 {
    I64Vec2::new(p.x.div_euclid(SIDE), p.z.div_euclid(SIDE))
}

fn square(center: I64Vec2, radius: i64) -> impl Iterator<Item = I64Vec2> {
    (-radius..=radius)
        .flat_map(move |z| (-radius..=radius).map(move |x| center + I64Vec2::new(x, z)))
}

impl View {
    pub fn new(center: I64Vec2, radius: u8) -> Self {
        Self {
            center,
            radius: radius.into(),
        }
    }

    pub fn recentered(self, center: I64Vec2) -> Self {
        Self { center, ..self }
    }

    // The client's terrain streamer also keeps a one-column border for
    // exposed faces, so include it when subscribing to edits.
    fn watches(self, key: I64Vec2) -> bool {
        (self.center - key).abs().max_element() <= self.radius + 1
    }

    pub fn snapshot(self, world: &World, old: Option<Self>, out: &mut Vec<u8>) {
        for key in square(self.center, self.radius + 1) {
            if old.is_some_and(|view| view.watches(key)) {
                continue;
            }
            for (cell, block) in world.column_edits(key) {
                wire::snapshot(
                    out,
                    &Edit {
                        cell,
                        value: block.raw(),
                        grain: world.grain(cell),
                    },
                );
            }
        }
    }
}

// A bucket covers eight by eight terrain columns. Broad-phase queries examine
// a handful of buckets, then check each candidate's actual view.
#[derive(Default)]
struct Grid(HashMap<I64Vec2, HashSet<u32>>);

impl Grid {
    fn bucket(p: I64Vec2) -> I64Vec2 {
        p.div_euclid(I64Vec2::splat(8))
    }

    fn remove(&mut self, id: u32, center: I64Vec2) {
        let key = Self::bucket(center);
        let ids = self.0.get_mut(&key).unwrap();
        ids.remove(&id);
        if ids.is_empty() {
            self.0.remove(&key);
        }
    }

    fn insert(&mut self, id: u32, center: I64Vec2) {
        self.0.entry(Self::bucket(center)).or_default().insert(id);
    }

    fn nearby(&self, center: I64Vec2, radius: i64) -> impl Iterator<Item = u32> + '_ {
        let lo = Self::bucket(center - I64Vec2::splat(radius));
        let hi = Self::bucket(center + I64Vec2::splat(radius));
        (lo.x..=hi.x)
            .flat_map(move |x| (lo.y..=hi.y).map(move |z| I64Vec2::new(x, z)))
            .filter_map(|key| self.0.get(&key))
            .flatten()
            .copied()
    }
}

struct Sent {
    block: I64Vec3,
    revision: u64,
    sent_tick: u64,
    seen_tick: u64,
}

struct Observer {
    tx: mpsc::Sender<Vec<u8>>,
    pending: Vec<u8>,
    known: HashMap<u32, Sent>,
    population: usize,
    last_combat: Vec<u8>,
}

impl Observer {
    fn avatars(
        &mut self,
        viewer: &Peer,
        grid: &Grid,
        peers: &HashMap<u32, Peer>,
        tick: u64,
    ) -> bool {
        // At 20 ticks/s use full rate nearby, 5 Hz in the distance. Reduce
        // the rate in dense areas without dropping individual avatars.
        let stride = match self.known.len() {
            0..=32 => 1,
            33..=64 => 2,
            65..=128 => 3,
            _ => 5,
        };
        let view = viewer.view;
        let mut deferred = false;
        for id in grid.nearby(view.center, view.radius) {
            let other = &peers[&id];
            if viewer.id == id || !other.positioned || !viewer.positioned {
                continue;
            }
            let distance = (view.center - other.view.center).abs().max_element();
            let height = (viewer.fighter.feet.block.y - other.fighter.feet.block.y).abs();
            if distance > view.radius || height > (view.radius + 1) * SIDE {
                continue;
            }

            let previous = if let Some(sent) = self.known.get_mut(&id) {
                sent.seen_tick = tick;
                if sent.revision == other.revision {
                    continue;
                }
                let interval = if distance > 2 || height > 2 * SIDE {
                    stride.max(4)
                } else {
                    stride
                };
                if tick - sent.sent_tick < interval {
                    deferred = true;
                    continue;
                }
                Some(sent.block)
            } else {
                None
            };
            wire::player(
                &mut self.pending,
                id,
                other.fighter.feet,
                other.yaw,
                previous,
            );
            self.known.insert(
                id,
                Sent {
                    block: other.fighter.feet.block,
                    revision: other.revision,
                    sent_tick: tick,
                    seen_tick: tick,
                },
            );
        }
        self.known.retain(|id, sent| {
            if sent.seen_tick == tick {
                return true;
            }
            wire::leave(&mut self.pending, *id);
            false
        });
        deferred
    }

    fn send(&mut self, count: usize) -> bool {
        if self.pending.is_empty() && count == self.population {
            return !self.tx.is_closed();
        }
        self.population = count;
        let mut frame = wire::batch(count);
        frame.extend_from_slice(&self.pending);
        // Release large snapshot allocations once the player has moved on.
        if self.pending.capacity() > 64 * 1024 {
            self.pending = Vec::new();
        } else {
            self.pending.clear();
        }
        // Deltas depend on all preceding frames. Disconnect a slow reader
        // instead of silently skipping a saved edit or a movement baseline.
        self.tx.try_send(frame).is_ok()
    }
}

#[derive(Default)]
pub(super) struct Interest {
    grid: Grid,
    observers: HashMap<u32, Observer>,
    tick: u64,
    dirty: bool,
}

impl Interest {
    pub fn join(&mut self, peer: &Peer) -> mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel(16);
        self.grid.insert(peer.id, peer.view.center);
        self.observers.insert(
            peer.id,
            Observer {
                tx,
                pending: Vec::new(),
                known: HashMap::new(),
                population: self.observers.len() + 1,
                last_combat: Vec::new(),
            },
        );
        self.dirty = true;
        rx
    }

    pub fn leave(&mut self, peer: &Peer) {
        self.grid.remove(peer.id, peer.view.center);
        self.observers.remove(&peer.id);
        self.dirty = true;
    }

    pub fn moved(&mut self, world: &World, peer: &Peer, old: View) {
        self.dirty = true;
        if old != peer.view {
            if Grid::bucket(old.center) != Grid::bucket(peer.view.center) {
                self.grid.remove(peer.id, old.center);
                self.grid.insert(peer.id, peer.view.center);
            }
            let out = &mut self.observers.get_mut(&peer.id).unwrap().pending;
            peer.view.snapshot(world, Some(old), out);
        }
    }

    pub fn edit(&mut self, peers: &HashMap<u32, Peer>, sender: Option<u32>, edit: Edit) {
        let key = column(edit.cell);
        for id in self.grid.nearby(key, i64::from(wire::MAX_RADIUS) + 1) {
            if peers[&id].view.watches(key) {
                let out = &mut self.observers.get_mut(&id).unwrap().pending;
                if let Some(sender) = sender {
                    wire::edit(out, sender, &edit);
                } else {
                    wire::snapshot(out, &edit);
                }
            }
        }
    }

    pub fn hit(&mut self, id: u32, kind: u8) {
        if let Some(observer) = self.observers.get_mut(&id) {
            wire::hit(&mut observer.pending, kind);
        }
    }

    pub fn combat(&mut self, peers: &HashMap<u32, Peer>, monsters: &[Monster]) {
        // Index once per broadcast. Visitors with a longer view can see the
        // same creature before they are close enough for it to pursue them.
        let mut areas: HashMap<_, Vec<_>> = HashMap::new();
        let area = |p: I64Vec3| column(p).div_euclid(I64Vec2::splat(4));
        for monster in monsters {
            areas
                .entry(area(monster.feet.block))
                .or_default()
                .push(monster);
        }
        let mut state = Vec::new();
        for (&id, observer) in &mut self.observers {
            let viewer = &peers[&id];
            if viewer.revision == 0 {
                continue;
            }
            // Match the renderer's two-block allowance for bodies extending
            // across the view boundary. Only subtract nearby integer cells.
            let eye = Player::new(viewer.fighter.feet).eye();
            let reach = viewer.view.radius * SIDE + 2;
            let height = (viewer.view.radius + 1) * SIDE;
            let lo = area(eye.block - I64Vec3::splat(reach));
            let hi = area(eye.block + I64Vec3::splat(reach));
            let nearby = (lo.x..=hi.x)
                .flat_map(move |x| (lo.y..=hi.y).map(move |z| I64Vec2::new(x, z)))
                .filter_map(|cell| areas.get(&cell))
                .flatten()
                .copied()
                .filter(|m| {
                    let delta = m.feet.relative_to(eye.block) - eye.offset;
                    delta.y.abs() <= height as f32
                        && delta.xz().length_squared() <= (reach * reach) as f32
                });
            state.clear();
            wire::combat(&mut state, &viewer.fighter, nearby);
            if state != observer.last_combat {
                observer.pending.extend_from_slice(&state);
                std::mem::swap(&mut state, &mut observer.last_combat);
            }
        }
    }

    pub fn harvest(&mut self, id: u32, plant: u16) {
        if let Some(observer) = self.observers.get_mut(&id) {
            wire::harvest(&mut observer.pending, plant);
        }
    }

    pub fn error(&mut self, id: u32, reason: &str) {
        if let Some(observer) = self.observers.get_mut(&id) {
            wire::error(&mut observer.pending, reason);
        }
    }

    pub fn flush(&mut self, peers: &HashMap<u32, Peer>, clock: Option<u32>) -> Vec<u32> {
        self.tick += 1;
        let refresh = std::mem::take(&mut self.dirty);
        let mut dropped = Vec::new();
        for (&id, observer) in &mut self.observers {
            if refresh {
                self.dirty |= observer.avatars(&peers[&id], &self.grid, peers, self.tick);
            }
            if let Some(ms) = clock {
                wire::clock(&mut observer.pending, ms);
            }
            if !observer.send(peers.len()) {
                dropped.push(id);
            }
        }
        dropped
    }
}
