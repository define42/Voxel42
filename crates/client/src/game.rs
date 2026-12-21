use crate::{renderer::Renderer, texture};
use glam::{IVec3, Vec3, ivec3, vec3};
use voxel42_world::{
    Block, World,
    player::{Hit, Player, raycast},
};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

#[wasm_bindgen]
pub struct Game {
    world: World,
    player: Player,
    renderer: Renderer,
    yaw: f32,
    pitch: f32,
    time: f32,
}

#[wasm_bindgen]
pub fn atlas() -> Vec<u8> {
    texture::atlas()
}

#[wasm_bindgen]
pub async fn start(
    canvas: HtmlCanvasElement,
    webgl: bool,
    edits: Vec<i32>,
) -> Result<Game, JsValue> {
    console_error_panic_hook::set_once();
    let mut renderer = Renderer::new(canvas, webgl).await?;
    let mut world = World::islands();
    for edit in edits.as_chunks::<4>().0 {
        let p = ivec3(edit[0], edit[1], edit[2]);
        if p.cmpge(IVec3::splat(-128)).all()
            && p.cmple(IVec3::splat(128)).all()
            && let Some(&block) = Block::PALETTE
                .get(edit[3] as usize)
                .or_else(|| (edit[3] == -1).then_some(&Block::Air))
        {
            world.set(p, block);
        }
    }
    renderer.rebuild(&world, None);
    let mut game = Game {
        world,
        player: Player::new(Vec3::ZERO),
        renderer,
        yaw: 0.,
        pitch: 0.,
        time: 0.,
    };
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
}

#[wasm_bindgen]
impl Game {
    pub fn backend(&self) -> String {
        self.renderer.backend.into()
    }
    pub fn heading(&self) -> f32 {
        self.yaw.to_degrees()
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.renderer.resize(w, h);
    }

    pub fn respawn(&mut self) {
        self.yaw = 0.31;
        self.pitch = -0.092;
        // The player may have dug out or built over the starting point.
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

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw = (self.yaw + dx).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch - dy).clamp(-1.54, 1.54);
    }

    /// Return the exact changed cell and palette slot for the local save.
    pub fn edit(&mut self, slot: i32) -> Option<Vec<i32>> {
        let hit = self.target()?;
        let (p, b) = if slot == -1 {
            (hit.block, Block::Air)
        } else {
            let p = hit.block + hit.normal;
            if self.player.overlaps(p) || self.world.solid(p) || p.abs().max_element() > 128 {
                return None;
            }
            (p, *Block::PALETTE.get(slot as usize)?)
        };
        self.world.set(p, b);
        self.renderer.rebuild(&self.world, Some(p));
        Some(vec![p.x, p.y, p.z, slot])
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
        if self.player.feet.y < -22. {
            self.respawn();
        }
        self.renderer.draw(
            self.player.eye(),
            self.direction(),
            self.time,
            self.target().map(|h| h.block),
        )?;
        Ok(self.player.grounded)
    }
}
