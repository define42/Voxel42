use crate::{
    renderer::Renderer,
    stream::{Stream, prepare_spawn},
    texture,
};
use glam::{IVec3, Vec3, ivec3, vec3};
use voxel42_world::{
    Block, World, chunk_of,
    player::{Hit, Player, raycast},
    spawn,
};
use wasm_bindgen::prelude::*;
use web_sys::{HtmlCanvasElement, Performance};

#[wasm_bindgen]
pub struct Game {
    world: World,
    stream: Option<Stream>,
    radius: i32,
    player: Player,
    side: bool,
    renderer: Renderer,
    clock: Performance,
    yaw: f32,
    pitch: f32,
    time: f32,
}

#[wasm_bindgen]
pub fn atlas() -> Vec<u8> {
    texture::atlas()
}

fn decode_edit(p: IVec3, slot: i32) -> Option<Block> {
    let limits = ivec3(1_000_000, 128, 1_000_000);
    if p.cmplt(-limits).any() || p.cmpgt(limits).any() {
        return None;
    }
    match slot {
        -1 => Some(Block::Air),
        _ => Block::PALETTE.get(slot as usize).copied(),
    }
}

#[wasm_bindgen]
pub async fn start(
    canvas: HtmlCanvasElement,
    webgl: bool,
    edits: Vec<i32>,
    seed: Option<u32>,
    side: bool,
    distance: i32,
) -> Result<Game, JsValue> {
    console_error_panic_hook::set_once();
    let clock = web_sys::window()
        .and_then(|w| w.performance())
        .ok_or("Missing browser clock")?;
    let mut renderer = Renderer::new(canvas, webgl).await?;
    let mut world = seed.map_or_else(World::islands, World::seeded);
    for &[x, y, z, slot] in edits.as_chunks::<4>().0 {
        let p = ivec3(x, y, z);
        if let Some(b) = decode_edit(p, slot) {
            world.set_edit(p, b);
        }
    }
    if seed.is_none() {
        renderer.rebuild(&world, None);
    }
    let mut game = Game {
        world,
        renderer,
        clock,
        stream: seed.map(|_| Stream::default()),
        radius: 0,
        player: Player::new(Vec3::ZERO),
        side,
        yaw: 0.,
        pitch: 0.,
        time: 0.,
    };
    game.set_distance(distance);
    game.respawn();
    Ok(game)
}

impl Game {
    fn direction(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        vec3(sy * cp, sp, -cy * cp)
    }

    fn target(&self) -> Option<Hit> {
        raycast(&self.world, self.player.eye(), self.direction(), 7.)
    }

    fn stream_terrain(&mut self, initial: bool) {
        let Some(stream) = self.stream.as_mut() else {
            return;
        };
        for key in stream.plan(&mut self.world, self.player.feet, self.radius) {
            self.renderer.remove_column(key);
        }
        if stream.pending() == 0 {
            return;
        }
        // Only the immediate neighborhood blocks startup. Fill the horizon
        // over subsequent frames, always completing at least one column.
        let deadline = self.clock.now() + 3.;
        let mut built = 0;
        while let Some(column) = stream.next(&mut self.world) {
            self.renderer.update_column(&self.world, column);
            built += 1;
            if (initial && built >= 9) || (!initial && self.clock.now() >= deadline) {
                break;
            }
        }
    }
}

#[wasm_bindgen]
impl Game {
    pub fn backend(&self) -> String {
        self.renderer.backend.into()
    }
    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy).clamp(-1.54, 1.54);
    }
    pub fn heading(&self) -> f32 {
        self.yaw.to_degrees()
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.renderer.resize(w, h);
    }

    pub fn set_distance(&mut self, radius: i32) {
        self.radius = radius.clamp(2, 8);
        self.renderer.set_distance(self.radius);
    }

    pub fn stats(&self) -> Vec<u32> {
        let [chunks, visible, triangles] = self.renderer.stats();
        vec![
            chunks,
            visible,
            triangles,
            self.stream.as_ref().map_or(0, Stream::pending) as u32,
        ]
    }

    pub fn pose(&self) -> Vec<f32> {
        let p = self.player.feet;
        vec![p.x, p.y, p.z, self.yaw, self.pitch]
    }

    pub fn set_players(&mut self, poses: &[f32]) {
        let players: Vec<_> = poses
            .as_chunks::<5>()
            .0
            .iter()
            .map(|&[id, x, y, z, yaw]| (id as u32, vec3(x, y, z), yaw))
            .collect();
        self.renderer.set_players(&players);
    }

    pub fn respawn(&mut self) {
        if self.stream.is_some() {
            self.yaw = if self.side { std::f32::consts::PI } else { 0. };
            self.pitch = -0.18;
            prepare_spawn(&mut self.world, spawn(self.side));
            self.player = Player::new(self.world.safe_spawn(self.side));
            self.stream_terrain(true);
        } else {
            self.yaw = 0.31;
            self.pitch = -0.092;
            for x in [0, 1, -1, 2, -2, 3, -3, 4, -4] {
                if let Some(y) = (-12..=128)
                    .rev()
                    .find(|&y| self.world.solid(ivec3(x, y, 10)))
                {
                    self.player = Player::new(vec3(x as f32 + 0.5, (y + 1) as f32, 10.5));
                    return;
                }
            }
            self.player = Player::new(vec3(4.5, 8., 3.5));
        }
    }

    /// Online edits only become visible once the server accepts and commits them.
    pub fn propose(&self, slot: i32) -> Option<Vec<i32>> {
        let hit = self.target()?;
        let p = if slot == -1 {
            hit.block
        } else {
            let p = hit.block + hit.normal;
            if self.player.overlaps(p) || self.world.solid(p) {
                return None;
            }
            p
        };
        decode_edit(p, slot)?;
        Some(vec![p.x, p.y, p.z, slot])
    }

    pub fn apply(&mut self, x: i32, y: i32, z: i32, slot: i32) {
        let p = ivec3(x, y, z);
        let Some(b) = decode_edit(p, slot) else {
            return;
        };
        self.world.set_edit(p, b);
        let key = chunk_of(p);
        if self.world.is_loaded(glam::IVec2::new(key.x, key.z)) {
            self.renderer.rebuild(&self.world, Some(p));
            // An incoming edit can intersect a moving player on a slow link.
            if b != Block::Air && self.player.overlaps(p) {
                self.respawn();
            }
        }
    }

    pub fn frame(
        &mut self,
        seconds: f32,
        forward: f32,
        sideways: f32,
        jump: bool,
        sprint: bool,
    ) -> Result<bool, JsValue> {
        let dt = seconds.clamp(0., 0.1);
        let (s, c) = self.yaw.sin_cos();
        let motion = vec3(s, 0., -c) * forward + vec3(c, 0., s) * sideways;
        self.time += dt;
        self.player.step(&self.world, motion, jump, sprint, dt);
        if self.player.feet.y < -64. || self.player.feet.abs().max_element() > 999_990. {
            self.respawn();
        }
        self.stream_terrain(false);
        self.renderer.draw(
            self.player.eye(),
            self.direction(),
            self.time,
            self.target().map(|h| h.block),
        )?;
        Ok(self.player.grounded)
    }
}
