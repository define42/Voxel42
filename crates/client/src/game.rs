mod battle;

use crate::{
    lighting::affects_light,
    pbr,
    renderer::Renderer,
    stream::{Stream, prepare_spawn},
    sun, texture,
};
use glam::{I64Vec2, I64Vec3, Vec3, Vec3Swizzles, i64vec3, vec3};
use voxel42_world::{
    Block, Mapping, SIDE, Shape, World, chunk_of, in_bounds,
    player::{Hit, Player, Position, in_water, raycast, raycast_water},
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
    battle: Option<battle::Battle>,
    side: bool,
    renderer: Renderer,
    clock: Performance,
    cycle: sun::Clock,
    yaw: f32,
    pitch: f32,
    time: f32,
    target_plant: u32,
    water_tool: bool,
    swim_up: bool,
    dive: bool,
}

#[wasm_bindgen]
pub fn atlas() -> Vec<u8> {
    texture::atlas()
}

/// Inventory slot to material ID. Keep the HUD and edit proposals on the
/// same registry even when IDs move independently of the toolbar.
#[wasm_bindgen]
pub fn palette() -> Vec<u16> {
    Block::PALETTE.map(Block::id).to_vec()
}

/// North-facing samples for the browser's isometric shape previews.
#[wasm_bindgen]
pub fn shape_preview(code: u32) -> Vec<f32> {
    let Some(block) = u8::try_from(code)
        .ok()
        .and_then(Shape::from_code)
        .and_then(|shape| Block::STONE.with_shape(shape))
    else {
        return Vec::new();
    };
    (0..81)
        .map(|i| block.thickness((i % 9) as f32 / 8., (i / 9) as f32 / 8.))
        .collect()
}

// A save/replication tuple uses the spare high word of its i64 lane for
// grain. The actual voxel (and every placement request) remains a u32.
fn decode_edit(p: I64Vec3, value: i64) -> Option<(Block, u32)> {
    if !in_bounds(p) {
        return None;
    }
    let block = Block::from_raw(value as u32).filter(|b| b.is_known())?;
    let grain = (value >> 32) as u32;
    (grain == 0 || block.mapping() == Mapping::Connected).then_some((block, grain))
}

#[wasm_bindgen]
pub async fn start(
    canvas: HtmlCanvasElement,
    webgl: bool,
    edits: Vec<i64>,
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
    for &[x, y, z, value] in edits.as_chunks::<4>().0 {
        let p = i64vec3(x, y, z);
        if let Some((b, grain)) = decode_edit(p, value) {
            world.set_saved_edit(p, b, grain);
        }
    }
    if seed.is_none() {
        for column in world.loaded_columns() {
            renderer.update_column(&world, column);
        }
    }
    let mut game = Game {
        world,
        renderer,
        clock,
        cycle: sun::Clock::default(),
        stream: seed.map(|_| Stream::default()),
        radius: 0,
        player: Player::new(Vec3::ZERO),
        battle: None,
        side,
        yaw: 0.,
        pitch: 0.,
        time: 0.,
        target_plant: 0,
        water_tool: false,
        swim_up: false,
        dive: false,
    };
    game.set_distance(distance);
    game.respawn();
    Ok(game)
}

impl Game {
    fn commit_local(&mut self, changes: Vec<(I64Vec3, Block, u32)>) -> Vec<i64> {
        let edits: Vec<_> = changes
            .into_iter()
            .flat_map(|(cell, b, grain)| {
                let record = i64::from(b.raw()) | (i64::from(grain) << 32);
                [cell.x, cell.y, cell.z, record]
            })
            .collect();
        if !edits.is_empty() {
            self.apply_batch(&edits);
        }
        edits
    }

    fn direction(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        vec3(sy * cp, sp, -cy * cp)
    }

    fn target(&self) -> Option<Hit> {
        if self.aimed_monster().is_some() {
            return None;
        }
        if self.water_tool
            && let Some(water) = self.water_target()
        {
            return Some(water);
        }
        self.solid_target()
    }

    fn water_target(&self) -> Option<Hit> {
        raycast_water(&self.world, self.player.eye(), self.direction(), 7.)
    }

    fn solid_target(&self) -> Option<Hit> {
        raycast(&self.world, self.player.eye(), self.direction(), 7.)
    }

    fn surface(&self, x: i64, z: i64) -> Option<Player> {
        let y = self.world.surface_y(x, z)?;
        Some(Player::standing_on(&self.world, i64vec3(x, y, z)))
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
        if initial {
            // Load all nine columns and their borders before sharing a light solve.
            let columns: Vec<_> = std::iter::from_fn(|| stream.next(&mut self.world))
                .take(9)
                .collect();
            self.renderer.update_columns(&self.world, &columns);
            return;
        }
        let deadline = self.clock.now() + 3.;
        while let Some(column) = stream.next(&mut self.world) {
            self.renderer.update_column(&self.world, column);
            if self.clock.now() >= deadline {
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
    /// Freeze the local light for the graphics menu and reproducible captures.
    pub fn set_sun(&mut self, azimuth: f32, elevation: f32) {
        if azimuth.is_finite() && elevation.is_finite() {
            self.cycle
                .preview(Some(sun::Sky::fixed(azimuth, elevation)));
        }
    }
    pub fn follow_sun(&mut self) {
        self.cycle.preview(None);
    }
    pub fn preview_weather(&mut self, kind: &str) {
        self.cycle.preview_weather(kind);
    }
    pub fn set_fixed_daylight(&mut self, hour: u8) {
        self.cycle.set_fixed_daylight(hour);
    }
    pub fn set_time_of_day(&mut self, phase: f64) {
        if phase.is_finite() {
            self.cycle.preview(Some(sun::Sky::at(phase)));
        }
    }
    pub fn sync_clock(&mut self, seconds: f64) {
        self.cycle.sync(seconds, self.clock.now());
    }
    pub fn time_of_day(&self) -> f64 {
        self.cycle.sky(self.clock.now()).phase
    }
    pub fn set_reflections(&mut self, enabled: bool) {
        self.renderer.reflections = enabled;
    }
    pub fn set_fancy_textures(&mut self, enabled: bool) {
        self.renderer.fancy_textures = enabled;
    }
    pub fn set_terrain_lighting(
        &mut self,
        ambient_occlusion: bool,
        leaf_transmission: bool,
        terrain_shading: bool,
        crystal_lighting: bool,
    ) {
        let options = crate::lighting::LightingOptions {
            leaf_transmission: terrain_shading && leaf_transmission,
            uniform_sky: !terrain_shading,
            disable_crystals: !crystal_lighting,
        };
        self.renderer.set_terrain_lighting(
            &self.world,
            terrain_shading && ambient_occlusion,
            options,
        );
    }
    pub fn set_clouds(&mut self, visible: bool) {
        self.renderer.show_clouds = visible;
    }
    pub fn set_fog(&mut self, visible: bool) {
        self.renderer.show_fog = visible;
    }
    pub fn set_short_grass(&mut self, visible: bool) {
        self.renderer.show_short_grass = visible;
    }
    pub fn set_vegetation_animation(&mut self, grass: bool, leaves: bool) {
        self.renderer.animate_grass = grass;
        self.renderer.animate_leaves = leaves;
    }
    pub fn set_antialias(&mut self, enabled: bool) {
        self.renderer.antialias = enabled;
    }
    pub fn set_horizon(&mut self, blocks: i32) {
        self.renderer.horizon = match blocks {
            0 | 256 | 512 | 1024 => blocks,
            _ => 512,
        };
    }
    pub fn set_occlusion(&mut self, enabled: bool) {
        self.renderer.occlusion = enabled;
    }
    pub fn set_volumetrics(&mut self, enabled: bool) {
        self.renderer.volumetrics = enabled;
    }
    pub fn set_effects(&mut self, bloom: bool, shadows: bool, exposure: f32) {
        self.renderer.bloom = bloom;
        self.renderer.cast_shadows = shadows;
        if exposure.is_finite() {
            self.renderer.exposure = exposure.clamp(0.25, 4.);
        }
    }
    pub fn lighting_info(&self) -> String {
        self.renderer
            .lighting_info(self.cycle.sky(self.clock.now()))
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
        let [chunks, visible, triangles, horizon, hidden] = self.renderer.stats();
        let [sky, red, green, blue] = self.renderer.eye_light.levels().map(u32::from);
        vec![
            chunks,
            visible,
            triangles,
            self.stream.as_ref().map_or(0, Stream::pending) as u32,
            sky,
            red,
            green,
            blue,
            horizon,
            hidden,
        ]
    }

    // wasm-bindgen transports i64 arrays as BigInt64Array. Keep fractional
    // motion and angles separate so JS never rounds an absolute address.
    pub fn block(&self) -> Vec<i64> {
        self.player.feet.block.to_array().to_vec()
    }

    /// Return the unedited landscape at the player's exact horizontal cell.
    pub fn climate(&self) -> Option<Vec<i32>> {
        let p = self.player.feet.block;
        let c = voxel42_world::climate(self.world.seed()?, I64Vec2::new(p.x, p.z));
        Some(vec![
            c.biome as i32,
            c.temperature as i32,
            c.humidity as i32,
            c.elevation as i32,
            c.continentalness as i32,
            c.erosion as i32,
        ])
    }

    /// Flatten [biome, X, Z] triples without narrowing world coordinates.
    pub fn biome_sites(&self) -> Vec<i64> {
        let Some(seed) = self.world.seed() else {
            return Vec::new();
        };
        crate::biomes::destinations(seed)
            .into_iter()
            .enumerate()
            .filter_map(|(i, site)| site.map(|p| [i as i64, p.x, p.y]))
            .flatten()
            .collect()
    }

    pub fn pose(&self) -> Vec<f32> {
        let p = self.player.feet.offset;
        vec![p.x, p.y, p.z, self.yaw, self.pitch]
    }

    pub fn set_players(&mut self, ids: &[u32], blocks: &[i64], poses: &[f32]) {
        let players: Vec<_> = ids
            .iter()
            .zip(blocks.as_chunks::<3>().0)
            .zip(poses.as_chunks::<4>().0)
            .map(|((&id, &block), &[x, y, z, yaw])| {
                (
                    id,
                    Position::new(I64Vec3::from_array(block), vec3(x, y, z)),
                    yaw,
                )
            })
            .collect();
        self.renderer.set_players(&players);
    }

    /// Start a seeded-world visit on top of the selected column, including
    /// any saved construction. R still returns to the original landing site.
    pub fn visit(&mut self, x: i64, z: i64) -> bool {
        let p = i64vec3(x, 0, z);
        if self.stream.is_none() || !in_bounds(p) {
            return false;
        }
        prepare_spawn(&mut self.world, Position::new(p, Vec3::ZERO));
        if let Some(player) = self.surface(x, z) {
            self.player = player;
            self.stream_terrain(true);
            return true;
        }
        self.stream_terrain(false);
        false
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
                if let Some(player) = self.surface(x, 10) {
                    self.player = player;
                    return;
                }
            }
            self.player = Player::new(vec3(4.5, 8., 3.5));
        }
    }

    pub fn set_water_tool(&mut self, selected: bool) {
        self.water_tool = selected;
    }

    /// Keep held swimming controls separate from a single jump on land.
    pub fn swim(&mut self, rise: bool, dive: bool) {
        self.swim_up = rise;
        self.dive = dive;
    }

    pub fn water_level(&self) -> u8 {
        if in_water(&self.world, self.player.eye()) {
            2
        } else {
            u8::from(in_water(&self.world, self.player.feet))
        }
    }

    pub fn target_info(&self) -> Option<Vec<u32>> {
        let block = self.world.get(self.target()?.block);
        let material = pbr::get(block);
        Some(vec![
            block.id().into(),
            block.state().into(),
            block.orientation().into(),
            block.shape() as u32,
            (100. * material.roughness).round() as u32,
            (100. * material.metallic).round() as u32,
        ])
    }

    /// Convert a hotbar action into [x, y, z, packed block] before saving or sending it.
    pub fn propose(&self, slot: i32, state: u32, orientation: u32, shape: u32) -> Option<Vec<i64>> {
        let hit = if slot == -2 {
            self.water_target()?
        } else {
            self.solid_target()?
        };
        let block = if slot == -1 || slot == -2 {
            Block::AIR
        } else {
            let kind = Block::PALETTE.get(usize::try_from(slot).ok()?)?;
            let state = if kind.is_water() {
                Block::SPRING.state()
            } else {
                state.try_into().ok()?
            };
            Block::shaped(
                kind.id(),
                state,
                orientation.try_into().ok()?,
                Shape::from_code(shape.try_into().ok()?)?,
            )?
        };
        let p = self.world.edit_target(hit, block)?;
        if self.player.overlaps_block(p, block) {
            return None;
        }
        Some(vec![p.x, p.y, p.z, i64::from(block.raw())])
    }

    /// The plant under the crosshair during the last rendered frame.
    pub fn target_plant(&self) -> u32 {
        self.target_plant
    }

    /// Solo worlds advance while open. Online clients only apply server updates.
    pub fn grow(&mut self, seconds: u32) -> Vec<i64> {
        let changes = self.world.advance_growth(u64::from(seconds));
        self.commit_local(changes)
    }

    /// Local placement. Return the complete batch to persist in one transaction.
    /// Online clients instead receive the server's batch after it commits.
    pub fn apply(&mut self, x: i64, y: i64, z: i64, value: u32) -> Vec<i64> {
        let p = i64vec3(x, y, z);
        let Some((block, _)) = decode_edit(p, i64::from(value)) else {
            return Vec::new();
        };
        let changes = self.world.plan_edit(p, block);
        self.commit_local(changes)
    }

    /// Apply a subscription snapshot or live changes in order. Only the final
    /// state of a cell should affect collision and meshing for this frame.
    pub fn apply_batch(&mut self, edits: &[i64]) {
        let mut changed = Vec::new();
        let mut light_changes = Vec::new();
        for &[x, y, z, value] in edits.as_chunks::<4>().0 {
            let p = i64vec3(x, y, z);
            let Some((b, grain)) = decode_edit(p, value) else {
                continue;
            };
            let old = self.world.get(p);
            // A snapshot can replace generated bark with identical wood
            // and axis coordinates. The side faces still need to be rebuilt.
            let different = old != b
                || self.world.grain(p) != grain
                || (old == Block::WOOD && self.world.tree_grain(p).is_some());
            self.world.set_saved_edit(p, b, grain);
            let key = chunk_of(p);
            if different && self.world.is_loaded(I64Vec2::new(key.x, key.z)) {
                changed.push(p);
                if affects_light(old, b) {
                    light_changes.push(p);
                }
            }
        }
        self.renderer
            .rebuild(&self.world, &changed, &light_changes, self.stream.is_some());
        // An incoming edit can intersect a moving player on a slow link.
        if changed
            .iter()
            .any(|&p| self.player.overlaps_block(p, self.world.get(p)))
        {
            self.respawn();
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
        self.cycle.advance(seconds);
        let rise = jump || (self.swim_up && self.water_level() != 0);
        self.player
            .swim_step(&self.world, motion, rise, self.dive, sprint, dt);
        let feet = self.player.feet;
        // Keep quick recovery from a fall off the hand-built floating islands.
        let below_isles = self.stream.is_none()
            && self
                .world
                .chunks()
                .all(|key| feet.block.y < (key.y - 3) * SIDE);
        if !feet.is_valid() || below_isles {
            self.respawn();
        }
        self.stream_terrain(false);
        self.update_combat(seconds);
        let selected = self.target().map(|hit| hit.block);
        self.target_plant = selected
            .map(|p| self.world.get(p))
            .filter(|b| b.is_plant())
            .map_or(0, Block::raw);
        let now = self.clock.now();
        self.renderer.weather =
            self.cycle
                .weather(self.world.seed(), self.player.feet.block.xz(), now);
        self.renderer.draw(
            &self.world,
            self.player.eye(),
            self.direction(),
            self.time,
            self.cycle.sky(now),
            selected,
        )?;
        Ok(self.player.grounded)
    }
}
