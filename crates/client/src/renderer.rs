mod air;
mod distant;
mod monsters;
mod post;
mod precipitation;
mod shadows;
mod water;

use crate::{
    CAMERA_ROWS,
    lighting::{Light, LightMap, Lighting, LightingOptions, night_shade},
    mesh::{
        self, Vertex, foliage,
        view::{Bounds, View},
    },
    occlusion::{Occlusion, Walls},
    pbr, reflections, sun, texture,
};
use glam::{I64Vec2, I64Vec3, Mat4, Vec3, i64vec3};
use std::collections::{HashMap, HashSet};
use voxel42_world::{
    SIDE, World, chunk_of,
    combat::Monster,
    player::{Position, in_water},
    weather::Weather,
};
use web_sys::HtmlCanvasElement;
use wgpu::{
    util::{BufferInitDescriptor, DeviceExt},
    *,
};

// wgpu's WebGL backend needs the web display as well as a canvas surface.
#[derive(Debug)]
struct WebDisplay;
impl rwh::HasDisplayHandle for WebDisplay {
    fn display_handle(&self) -> Result<rwh::DisplayHandle<'_>, rwh::HandleError> {
        Ok(rwh::DisplayHandle::web())
    }
}

const DEPTH: TextureFormat = TextureFormat::Depth24Plus;
// Terrain colors are baked into its existing vertices. Shared plant and
// explorer meshes carry light in the same instance upload as their position.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Origin {
    position: [f32; 3],
    light: [u8; 4],
}

impl Origin {
    fn new(position: Vec3, light: Light, daylight: f32) -> Self {
        let night = night_shade(f32::from(light.sky()) / 15., light.rgb());
        Self {
            position: position.to_array(),
            light: (night.lerp(light.color(), daylight) * 200.)
                .round()
                .extend(f32::from(light.sky()) * 17.)
                .to_array()
                .map(|n| n as u8),
        }
    }
}

const OFFSET_STRIDE: u64 = size_of::<Origin>() as u64;

fn offset_buffer(device: &Device, count: u64) -> Buffer {
    device.create_buffer(&BufferDescriptor {
        label: Some("camera-relative mesh origins"),
        size: OFFSET_STRIDE * count.next_power_of_two(),
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

struct Batch {
    buffer: Buffer,
    indices: u32,
    bounds: Bounds,
}

impl Batch {
    fn upload(device: &Device, vertices: &[Vertex]) -> Self {
        Self {
            bounds: Bounds::from_vertices(vertices),
            buffer: device.create_buffer_init(&BufferInitDescriptor {
                label: Some("voxel mesh"),
                contents: bytemuck::cast_slice(vertices),
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
            }),
            indices: (vertices.len() / 4 * 6) as u32,
        }
    }

    fn draw(&self, pass: &mut RenderPass<'_>, instances: u32) {
        // Avoid base_vertex, which WebGL 2 lacks. Start each draw at its
        // first quad and reuse the same index range, even for large meshes.
        for start in (0..self.indices).step_by(mesh::INDICES_PER_DRAW as usize) {
            let offset = u64::from(start / 6) * 4 * size_of::<Vertex>() as u64;
            pass.set_vertex_buffer(0, self.buffer.slice(offset..));
            let count = (self.indices - start).min(mesh::INDICES_PER_DRAW);
            pass.draw_indexed(0..count, 0, 0..instances);
        }
    }
}

struct Chunk {
    y: i64,
    terrain: Option<Batch>,
    walls: Walls,
    liquid: Option<Batch>,
    plants: Vec<foliage::Plant>,
}

impl Chunk {
    fn upload(
        device: &Device,
        world: &World,
        key: I64Vec3,
        lights: &LightMap,
        ambient_occlusion: bool,
    ) -> Option<Self> {
        let (vertices, plants, water) =
            mesh::build_chunk_with_ao(world, key, lights, ambient_occlusion);
        if vertices.is_empty() && plants.is_empty() && water.is_empty() {
            return None;
        }
        let terrain = (!vertices.is_empty()).then(|| Batch::upload(device, &vertices));
        Some(Self {
            y: key.y,
            walls: if terrain.is_some() {
                Walls::build(world, key)
            } else {
                Walls::default()
            },
            terrain,
            liquid: (!water.is_empty()).then(|| Batch::upload(device, &water)),
            plants,
        })
    }
}

/// One resident template for each species, stage and level of detail.
/// Reuse the CPU allocations as the camera moves between frames.
struct PlantBatch {
    mesh: Batch,
    origins: Vec<Origin>,
}

struct Explorer {
    feet: Position,
    yaw: f32,
    phase: f32,
    moving: bool,
    seen: bool,
    batch: Batch,
}

// Auto-generated bind group layouts are local to a pipeline. Both groups
// reference the same camera, sampler, material table and texture views.
struct DrawPipeline {
    pipeline: RenderPipeline,
    group: BindGroup,
}

impl DrawPipeline {
    fn bind(&self, pass: &mut RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
    }
}

pub struct Renderer {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    solid: DrawPipeline,
    two_sided: DrawPipeline,
    camera: Buffer,
    depth: TextureView,
    distance: TextureView,
    post: post::Post,
    water: water::Water,
    precipitation: precipitation::Precipitation,
    pub weather: Weather,
    terrain_revision: u64,
    air: air::Air,
    pub show_clouds: bool,
    pub fancy_textures: bool,
    pub show_fog: bool,
    pub show_short_grass: bool,
    pub animate_grass: bool,
    pub animate_leaves: bool,
    pub volumetrics: bool,
    shadows: shadows::Shadows,
    revision: u64,
    hdr: bool,
    pub antialias: bool,
    pub occlusion: bool,
    pub bloom: bool,
    pub exposure: f32,
    pub cast_shadows: bool,
    pub reflections: bool,
    field: reflections::Field,
    field_texture: Texture,
    materials: Buffer,
    pub horizon: i32,
    distant: distant::Distant,
    sky: DrawPipeline,
    indices: Buffer,
    offsets: Buffer,
    columns: HashMap<I64Vec2, Vec<Chunk>>,
    lighting: Lighting,
    ambient_occlusion: bool,
    pub eye_light: Light,
    plants: Vec<PlantBatch>,
    players: HashMap<u32, Explorer>,
    monsters: monsters::Monsters,
    radius: f32,
    stats: [u32; 5],
    pub backend: &'static str,
}

fn image(
    width: u32,
    height: u32,
    format: TextureFormat,
    usage: TextureUsages,
) -> TextureDescriptor<'static> {
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    }
}

const DISTANCE: TextureFormat = TextureFormat::Rg8Unorm;

fn distance_view(device: &Device, config: &SurfaceConfiguration) -> TextureView {
    device
        .create_texture(&image(
            config.width,
            config.height,
            DISTANCE,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        ))
        .create_view(&Default::default())
}

fn depth_view(device: &Device, config: &SurfaceConfiguration) -> TextureView {
    device
        .create_texture(&image(
            config.width,
            config.height,
            DEPTH,
            TextureUsages::RENDER_ATTACHMENT,
        ))
        .create_view(&Default::default())
}

impl Renderer {
    pub async fn new(canvas: HtmlCanvasElement, webgl: bool) -> Result<Self, String> {
        let mut desc = InstanceDescriptor::new_with_display_handle(Box::new(WebDisplay));
        desc.backends = if webgl {
            Backends::GL
        } else {
            Backends::BROWSER_WEBGPU | Backends::GL
        };
        let instance = util::new_instance_with_webgpu_detection(desc).await;
        let (width, height) = (canvas.width(), canvas.height());
        let surface = instance
            .create_surface(SurfaceTarget::Canvas(canvas))
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let backend = if adapter.get_info().backend == Backend::Gl {
            "WebGL 2"
        } else {
            "WebGPU"
        };
        // WebGL 2 devices without a renderable half-float format use RGBM.
        let float = adapter.get_texture_format_features(TextureFormat::Rgba16Float);
        let hdr = float
            .allowed_usages
            .contains(TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING)
            && float.flags.contains(TextureFormatFeatureFlags::FILTERABLE);
        let (device, queue) = adapter
            .request_device(&DeviceDescriptor {
                required_limits: Limits::downlevel_webgl2_defaults()
                    .using_resolution(adapter.limits()),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let config = surface
            .get_default_config(&adapter, width, height)
            .ok_or("Unsupported canvas format")?;
        surface.configure(&device, &config);
        let scope = device.push_error_scope(ErrorFilter::Validation);
        let post = post::Post::new(&device, &config, hdr);
        let shadows = shadows::Shadows::new(&device);
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("terrain and water"),
            source: ShaderSource::Wgsl(crate::WORLD_SHADER.into()),
        });
        let colors = [Some(post::scene_format(hdr).into()), Some(DISTANCE.into())];
        let mut descriptor = RenderPipelineDescriptor {
            label: Some("two-sided plants"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[
                    VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: VertexStepMode::Vertex,
                        attributes: &vertex_attr_array![0=>Float32x3,1=>Sint8x4,2=>Unorm8x4,4=>Sint16x2,6=>Unorm8x4],
                    },
                    VertexBufferLayout {
                        array_stride: OFFSET_STRIDE,
                        step_mode: VertexStepMode::Instance,
                        attributes: &vertex_attr_array![3=>Float32x3,5=>Unorm8x4],
                    },
                ],
            },
            primitive: PrimitiveState::default(),
            depth_stencil: Some(DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("plant_fragment"),
                compilation_options: Default::default(),
                targets: &colors,
            }),
            multiview_mask: None,
            cache: None,
        };
        let two_sided = device.create_render_pipeline(&descriptor);
        // Reject hidden backs of closed solids before evaluating the BRDF.
        // Blades and crossed plant cutouts still need both sides of each face.
        descriptor.label = Some("terrain and explorers");
        descriptor.fragment.as_mut().unwrap().entry_point = Some("fragment");
        descriptor.primitive.cull_mode = Some(Face::Back);
        let solid = device.create_render_pipeline(&descriptor);
        descriptor.label = Some("water surface");
        descriptor.primitive.cull_mode = None;
        descriptor.vertex.entry_point = Some("water_vertex");
        descriptor.fragment.as_mut().unwrap().entry_point = Some("water_fragment");
        descriptor.fragment.as_mut().unwrap().targets = &colors[..1];
        let liquid = device.create_render_pipeline(&descriptor);
        descriptor.label = Some("distant landscape");
        descriptor.vertex.entry_point = Some("horizon_vertex");
        let horizon_layout = [VertexBufferLayout {
            array_stride: size_of::<crate::horizon::Vertex>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: &vertex_attr_array![0=>Float32x3,1=>Unorm8x4,2=>Sint8x4],
        }];
        descriptor.vertex.buffers = &horizon_layout;
        descriptor.fragment.as_mut().unwrap().entry_point = Some("horizon_fragment");
        descriptor.fragment.as_mut().unwrap().targets = &colors;
        // Distant tree trunks are crossed, two-sided triangles.
        let distant = device.create_render_pipeline(&descriptor);
        // Draw the sky last with a small shader that only needs the camera
        // and light shafts. Hardware depth rejects covered pixels.
        descriptor.label = Some("sky");
        descriptor.vertex.entry_point = Some("air_vertex");
        descriptor.vertex.buffers = &[];
        descriptor.fragment.as_mut().unwrap().entry_point = Some("sky_fragment");
        descriptor.fragment.as_mut().unwrap().targets = &colors;
        descriptor
            .depth_stencil
            .as_mut()
            .unwrap()
            .depth_write_enabled = Some(false);
        let sky = device.create_render_pipeline(&descriptor);
        let camera = device.create_buffer(&BufferDescriptor {
            label: Some("camera"),
            size: (CAMERA_ROWS * 16) as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let air = air::Air::new(&device, &shader, &camera, &shadows);
        let precipitation =
            precipitation::Precipitation::new(&device, &shader, &camera, config.format);
        let tile = texture::SIZE as u32;
        let pixels_and_shapes = reflections::profile_atlas();
        let atlas = device.create_texture_with_data(
            &queue,
            &image(
                3 * tile,
                pixels_and_shapes.len() as u32 / (4 * 3 * tile),
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING,
            ),
            util::TextureDataOrder::LayerMajor,
            &pixels_and_shapes,
        );
        let materials = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("surface properties by atlas row"),
            contents: bytemuck::cast_slice(&pbr::table(true)),
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        });
        // Creature maps share the terrain detail texture and sampler.
        let mut detail = texture::surface_atlas();
        texture::skins::append(&mut detail);
        let detail = device.create_texture_with_data(
            &queue,
            &image(
                3 * tile,
                detail.len() as u32 / (4 * 3 * tile),
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING,
            ),
            util::TextureDataOrder::LayerMajor,
            &detail,
        );
        let atlas = atlas.create_view(&Default::default());
        let detail = detail.create_view(&Default::default());
        let n = reflections::EDGE;
        let field_texture = device.create_texture(&image(
            n,
            n * n,
            TextureFormat::Rgba8Unorm,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        ));
        let field_view = field_texture.create_view(&Default::default());
        let pixels = device.create_sampler(&Default::default());
        let bind = |pipeline: RenderPipeline, bindings: &[u32]| {
            let mut entries = vec![
                BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&atlas),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&pixels),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: materials.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(&detail),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::TextureView(&shadows.view),
                },
                BindGroupEntry {
                    binding: 6,
                    resource: BindingResource::Sampler(&shadows.sampler),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: BindingResource::TextureView(&field_view),
                },
                BindGroupEntry {
                    binding: 8,
                    resource: BindingResource::TextureView(&air.view),
                },
                BindGroupEntry {
                    binding: 9,
                    resource: BindingResource::Sampler(&air.filter),
                },
            ];
            entries.retain(|entry| bindings.contains(&entry.binding));
            let group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("camera, materials and texture atlases"),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            DrawPipeline { pipeline, group }
        };
        let solid = bind(solid, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        // Neither plants nor water use the terrain relief atlas (binding 4).
        let surface_bindings = &[0, 1, 2, 3, 5, 6, 7, 8, 9];
        let two_sided = bind(two_sided, surface_bindings);
        let sky = bind(sky, &[0, 8, 9]);
        let distant = distant::Distant::new(bind(distant, &[0, 4, 8, 9]));
        let water = water::Water::new(
            &device,
            &shader,
            &camera,
            bind(liquid, surface_bindings),
            post::scene_format(hdr),
        );
        let depth = depth_view(&device, &config);
        let distance = distance_view(&device, &config);
        let indices = device.create_buffer_init(&BufferInitDescriptor {
            label: Some("shared quad indices"),
            contents: bytemuck::cast_slice(&mesh::quad_indices()),
            usage: BufferUsages::INDEX,
        });
        if let Some(e) = scope.pop().await {
            return Err(e.to_string());
        }
        Ok(Self {
            materials,
            surface,
            post,
            water,
            precipitation,
            weather: Weather::default(),
            terrain_revision: 0,
            shadows,
            hdr,
            revision: 0,
            antialias: true,
            occlusion: true,
            bloom: true,
            air,
            show_clouds: true,
            fancy_textures: true,
            show_fog: true,
            show_short_grass: true,
            animate_grass: true,
            animate_leaves: true,
            volumetrics: true,
            cast_shadows: true,
            exposure: 1.,
            reflections: true,
            field: reflections::Field::default(),
            field_texture,
            plants: foliage::models()
                .map(|vertices| PlantBatch {
                    mesh: Batch::upload(&device, &vertices),
                    origins: Vec::new(),
                })
                .collect(),
            offsets: offset_buffer(&device, 128),
            device,
            queue,
            config,
            solid,
            two_sided,
            camera,
            depth,
            distance,
            horizon: 512,
            distant,
            sky,
            indices,
            columns: HashMap::new(),
            lighting: Lighting::default(),
            ambient_occlusion: true,
            eye_light: Light::SKY,
            players: HashMap::new(),
            monsters: monsters::Monsters::default(),
            radius: (SIDE * 5) as f32,
            stats: [0; 5],
            backend,
        })
    }

    pub fn lighting_info(&self, sky: sun::Sky) -> String {
        let format = if self.hdr { "HDR16F" } else { "HDR RGBM" };
        let shadows = if self.cast_shadows {
            "3 cascades"
        } else {
            "Shadows off"
        };
        let body = if sky.sun.y >= 0. { "Sun" } else { "Moon" };
        let w = self.weather;
        format!(
            "{format} · {shadows} · {body} {:.0}°\nTime {} · Reflections {} · Rays {}\nWeather {} · Cloud {:.0}% · Mist {:.0}%",
            sky.light().y.asin().to_degrees(),
            sky.display(),
            if self.reflections { "on" } else { "off" },
            if self.volumetrics && self.cast_shadows {
                "on"
            } else {
                "off"
            },
            w.label(),
            w.cloud * 100.,
            w.fog * 100.
        )
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) == (self.config.width, self.config.height) {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth = depth_view(&self.device, &self.config);
        self.distance = distance_view(&self.device, &self.config);
        self.water.resize();
        self.post.resize(&self.device, &self.config);
    }

    pub fn set_distance(&mut self, radius: i32) {
        self.radius = (i64::from(radius.clamp(2, 8)) * SIDE) as f32;
    }

    /// Resident and visible chunks, total triangles, horizon triangles, hidden batches.
    pub fn stats(&self) -> [u32; 5] {
        self.stats
    }

    // Moving creatures and explorers invalidate shadows but have no effect
    // on which parts of the world shelter players from rain or snow.
    fn terrain_changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.terrain_revision = self.terrain_revision.wrapping_add(1);
    }

    pub fn remove_column(&mut self, column: I64Vec2) {
        self.terrain_changed();
        self.field.column_changed(column);
        self.columns.remove(&column);
        self.lighting.remove(column);
    }

    pub fn update_column(&mut self, world: &World, column: I64Vec2) {
        self.terrain_changed();
        self.field.column_changed(column);
        self.lighting.load(world, column);
        self.mesh_column(world, column);
    }

    pub fn update_columns(&mut self, world: &World, columns: &[I64Vec2]) {
        self.terrain_changed();
        self.lighting.load_columns(world, columns);
        for &column in columns {
            self.field.column_changed(column);
            self.mesh_column(world, column);
        }
    }

    pub fn set_terrain_lighting(
        &mut self,
        world: &World,
        ambient_occlusion: bool,
        options: LightingOptions,
    ) {
        let relight = self.lighting.set_options(options);
        if !relight && self.ambient_occlusion == ambient_occlusion {
            return;
        }
        self.ambient_occlusion = ambient_occlusion;
        if relight {
            self.queue.write_buffer(
                &self.materials,
                0,
                bytemuck::cast_slice(&pbr::table(!options.disable_crystals)),
            );
            self.field.invalidate();
        }
        // Corner lighting is baked into the resident terrain vertices.
        // Geometry is unchanged, so the existing shadow maps remain valid.
        let columns: Vec<_> = self.columns.keys().copied().collect();
        if relight {
            self.lighting.load_columns(world, &columns);
        }
        for column in columns {
            self.mesh_column(world, column);
        }
    }

    fn mesh_column(&mut self, world: &World, column: I64Vec2) {
        let meshes = self.columns.entry(column).or_default();
        meshes.clear();
        for key in world.column_keys(column) {
            if let Some(chunk) = Chunk::upload(
                &self.device,
                world,
                key,
                self.lighting.map(world, key),
                self.ambient_occlusion,
            ) {
                meshes.push(chunk);
            }
        }
    }

    pub fn rebuild(
        &mut self,
        world: &World,
        edits: &[I64Vec3],
        light_changes: &[I64Vec3],
        streamed: bool,
    ) {
        // A subscription snapshot can change thousands of cells at once.
        // A source can wet an adjacent slope, changing the water face on
        // the far side of the slope. A steep bank can fill two cells below.
        // Changes to distant shadows only invalidate the depth atlas.
        self.terrain_changed();
        self.field.invalidate();
        let mut dirty = HashSet::new();
        for &p in edits {
            // Ember Isles can expand into empty space without a streaming
            // event. Seeded worlds keep their outer columns CPU-only.
            if !streamed {
                let key = chunk_of(p);
                self.columns.entry(I64Vec2::new(key.x, key.z)).or_default();
            }
            let margin = I64Vec3::splat(2);
            let lo = chunk_of(p - margin);
            let hi = chunk_of(p + margin);
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        dirty.insert(i64vec3(x, y, z));
                    }
                }
            }
        }
        self.lighting.relight(world, light_changes, &mut dirty);
        for key in dirty {
            let Some(meshes) = self.columns.get_mut(&I64Vec2::new(key.x, key.z)) else {
                continue;
            };
            if world.chunk_blocks(key).is_none() {
                continue;
            }
            meshes.retain(|chunk| chunk.y != key.y);
            if let Some(chunk) = Chunk::upload(
                &self.device,
                world,
                key,
                self.lighting.map(world, key),
                self.ambient_occlusion,
            ) {
                meshes.push(chunk);
            }
        }
    }

    pub fn set_monsters(&mut self, monsters: &[Monster]) {
        self.monsters.current.clear();
        self.monsters.current.extend_from_slice(monsters);
    }

    pub fn set_players(&mut self, players: &[(u32, Position, f32)]) {
        let mut changed = self.players.len() != players.len();
        for &(id, feet, yaw) in players {
            if let Some(player) = self.players.get_mut(&id) {
                player.seen = true;
                let delta = feet.relative_to(player.feet.block) - player.feet.offset;
                player.feet = feet;
                if delta == Vec3::ZERO && player.yaw == yaw && !player.moving {
                    continue;
                }
                changed = true;
                let distance = delta.with_y(0.).length().min(3.);
                player.phase = (player.phase + distance * 3.) % std::f32::consts::TAU;
                player.moving = distance > 0.001;
                player.yaw = yaw;
                let stride = if player.moving {
                    player.phase.sin()
                } else {
                    0.
                };
                // The model's topology is fixed. Keep its GPU allocation between updates.
                let vertices = mesh::explorer::build(id, yaw, stride);
                player.batch.bounds = Bounds::from_vertices(&vertices);
                self.queue
                    .write_buffer(&player.batch.buffer, 0, bytemuck::cast_slice(&vertices));
            } else {
                changed = true;
                let vertices = mesh::explorer::build(id, yaw, 0.);
                self.players.insert(
                    id,
                    Explorer {
                        feet,
                        yaw,
                        phase: 0.,
                        moving: false,
                        seen: true,
                        batch: Batch::upload(&self.device, &vertices),
                    },
                );
            }
        }
        if changed {
            self.revision = self.revision.wrapping_add(1);
        }
        // Remove avatars outside the new view in one pass, even in crowds.
        self.players
            .retain(|_, player| std::mem::take(&mut player.seen));
    }

    pub fn draw(
        &mut self,
        world: &World,
        eye: Position,
        front: Vec3,
        time: f32,
        sky: sun::Sky,
        selected: Option<I64Vec3>,
    ) -> Result<(), String> {
        let aspect = self.config.width as f32 / self.config.height as f32;
        let fov = 68_f32.to_radians();
        let scale = (fov * 0.5).tan();
        let proj = Mat4::perspective_rh(fov, aspect, 0.04, 320.);
        let vp = proj * Mat4::look_to_rh(Vec3::ZERO, front, Vec3::Y);
        let frustum = View::new(eye, vp, self.radius);
        if self.monsters.animate(
            &self.device,
            &self.queue,
            eye,
            self.radius,
            time,
            &self.columns,
        ) {
            self.revision = self.revision.wrapping_add(1);
        }
        let right = front.cross(Vec3::Y).normalize();
        let up = right.cross(front);
        let target = selected.map_or(Vec3::splat(1.0e6), |p| {
            p.saturating_sub(eye.block).as_vec3() + 0.5
        });
        self.eye_light = self.lighting.sample(world, eye.block);
        let sun = sky.light();
        let daylight = sky.daylight();
        let mut field = Vec3::ZERO;
        if self.reflections {
            let (origin, data) = self.field.update(world, &self.lighting, eye.block);
            field = origin;
            if let Some(data) = data {
                self.queue.write_texture(
                    self.field_texture.as_image_copy(),
                    data,
                    TexelCopyBufferLayout {
                        bytes_per_row: Some(reflections::EDGE * 4),
                        ..Default::default()
                    },
                    self.field_texture.size(),
                );
            }
        }
        let submerged = in_water(world, eye);
        // The hand-built islands have no generated landscape beyond them.
        let horizon = if let Some(seed) = world.seed()
            && self.horizon > 0
        {
            let xz = I64Vec2::new(eye.block.x, eye.block.z);
            self.distant.prepare(
                &self.device,
                &self.queue,
                seed,
                xz,
                self.radius as i32,
                self.horizon,
            )
        } else {
            glam::Vec3::ZERO
        };
        let weather = self.weather;
        let falling = !submerged && weather.rain + weather.snow > 0.001;
        let rays = self.volumetrics
            && self.cast_shadows
            && !submerged
            && self.eye_light.sky() > 0
            && sun.y > 0.;
        let camera = [
            vp.x_axis,
            vp.y_axis,
            vp.z_axis,
            vp.w_axis,
            eye.offset.extend(time),
            front.extend(self.hdr as u8 as f32),
            (right * scale * aspect).extend(f32::from(submerged)),
            (up * scale).extend(sky.cloud_turn),
            target.extend(self.radius),
            // Preserve the low bits before converting the 64-bit eye to f32.
            eye.block
                .rem_euclid(I64Vec3::splat(256))
                .as_vec3()
                .extend(self.eye_light.sky() as f32 / 15.),
            sun.extend(self.cast_shadows as u8 as f32),
            sky.sun.extend(daylight),
            field.extend(f32::from(self.reflections)),
            sky.air(eye).extend(f32::from(rays)),
            glam::vec4(
                // Zero cover still draws fair-weather clouds. Negative skips the layer.
                if self.show_clouds { weather.cloud } else { -1. },
                weather.rain,
                weather.snow,
                if self.show_fog { weather.fog } else { 0. },
            ),
            glam::vec4(
                f32::from(self.animate_grass),
                f32::from(self.animate_leaves),
                f32::from(self.show_short_grass),
                f32::from(self.show_fog),
            ),
            glam::vec4(
                f32::from(self.fancy_textures),
                horizon.x,
                horizon.y,
                horizon.z,
            ),
        ];
        use CurrentSurfaceTexture::*;
        let frame = match self.surface.get_current_texture() {
            Success(f) | Suboptimal(f) => f,
            Timeout | Occluded => return Ok(()),
            Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Lost | Validation => {
                return Err("The graphics context was lost. Reload to reconnect.".into());
            }
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let mut uniforms = [[0f32; 4]; CAMERA_ROWS];
        uniforms[..camera.len()].copy_from_slice(&camera.map(|v| v.to_array()));
        if self.cast_shadows {
            let maps = self.shadows.update(
                &self.device,
                &self.queue,
                &mut encoder,
                shadows::Scene {
                    eye,
                    sun: sky.shadow_light,
                    radius: self.radius,
                    revision: self.revision,
                    columns: &self.columns,
                    players: &self.players,
                    monsters: &self.monsters,
                    indices: &self.indices,
                },
            );
            uniforms[camera.len()..].copy_from_slice(&maps);
        }
        self.queue
            .write_buffer(&self.camera, 0, bytemuck::cast_slice(&uniforms));
        if rays {
            self.air.update(
                &mut encoder,
                air::View {
                    block: eye.block,
                    offset: eye.offset,
                    front,
                    aspect,
                    sun: sky.shadow_light,
                    radius: self.radius,
                    revision: self.revision,
                },
            );
        }
        {
            let mut liquids = Vec::new();
            let mut visible = Vec::new();
            for batch in &mut self.plants {
                batch.origins.clear();
            }
            let mut total = 0;
            let mut count = 0;
            let mut hidden = 0;
            let mut cull = Occlusion::new(front);
            // Only faces of meshes the camera pass can draw qualify. Shadow
            // casters and reflection volumes keep the full resident geometry.
            if self.occlusion {
                for (column, meshes) in &self.columns {
                    for chunk in meshes {
                        let Some(batch) = &chunk.terrain else {
                            continue;
                        };
                        let block = i64vec3(column.x, chunk.y, column.y) * SIDE;
                        let offset = block.saturating_sub(eye.block).as_vec3();
                        if frustum
                            .visible_at(batch.bounds, offset)
                            .is_some_and(|d| d <= 48. * 48.)
                        {
                            cull.add(&chunk.walls, offset - eye.offset);
                        }
                    }
                }
            }
            // Include the half-cell margin occupied by sprigs on boundary faces.
            let plant_bounds = Bounds::cube(SIDE as f32 + 1.);
            for (column, meshes) in &self.columns {
                total += meshes.len() as u32;
                for chunk in meshes {
                    let origin = Position {
                        block: i64vec3(column.x, chunk.y, column.y) * SIDE,
                        offset: Vec3::ZERO,
                    };
                    let mut drawn = false;
                    if let Some(batch) = &chunk.terrain
                        && let Some((distance, offset)) = frustum.visible(batch.bounds, origin)
                    {
                        let (min, max) = batch.bounds.translated(offset - eye.offset);
                        if cull.hidden(min, max) {
                            hidden += 1;
                        } else {
                            visible.push((
                                distance,
                                batch,
                                Origin::new(offset, Light::SKY, daylight),
                            ));
                            drawn = true;
                        }
                    }
                    if let Some(batch) = &chunk.liquid
                        && let Some((_, offset)) = frustum.visible(batch.bounds, origin)
                    {
                        let (min, max) = batch.bounds.translated(offset - eye.offset);
                        if cull.hidden(min, max) {
                            hidden += 1;
                        } else {
                            liquids.push((batch, Origin::new(offset, Light::SKY, daylight)));
                            drawn = true;
                        }
                    }
                    // A clump can be above the highest solid cell, including
                    // in the next vertical chunk. Cull it independently.
                    let base = origin.relative_to(eye.block);
                    if !chunk.plants.is_empty()
                        && frustum.visible_at(plant_bounds, base - 0.5).is_some()
                        // Test the whole cluster with spare room for wind and
                        // overhanging leaves before walking individual plants.
                        && !cull.hidden(base - eye.offset - 2., base - eye.offset + SIDE as f32 + 2.)
                    {
                        let lights = self.lighting.map(world, chunk_of(origin.block));
                        for plant in &chunk.plants {
                            if !self.show_short_grass && plant.is_turf() {
                                continue;
                            }
                            if let Some((model, position, sample)) =
                                plant.visible(&frustum, base, eye.offset)
                            {
                                self.plants[model].origins.push(Origin::new(
                                    position,
                                    lights.get(sample),
                                    daylight,
                                ));
                                drawn = true;
                            }
                        }
                    }
                    count += u32::from(drawn);
                }
            }
            let explorers = self.players.values().map(|p| (&p.batch, p.feet));
            for (batch, feet) in explorers.chain(self.monsters.batches()) {
                if let Some((distance, offset)) = frustum.visible(batch.bounds, feet) {
                    let light = self.lighting.sample(world, feet.block + I64Vec3::Y);
                    visible.push((distance, batch, Origin::new(offset, light, daylight)));
                }
            }
            visible.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            // Only the visible origins change with the camera. One small upload
            // per frame keeps the (much larger) local meshes resident on the GPU.
            let offsets: Vec<_> = visible
                .iter()
                .map(|(_, _, offset)| *offset)
                .chain(
                    self.plants
                        .iter()
                        .flat_map(|batch| batch.origins.iter().copied()),
                )
                .chain(liquids.iter().map(|(_, origin)| *origin))
                .collect();
            if offsets.len() as u64 * OFFSET_STRIDE > self.offsets.size() {
                self.offsets = offset_buffer(&self.device, offsets.len() as u64);
            }
            if !offsets.is_empty() {
                self.queue
                    .write_buffer(&self.offsets, 0, bytemuck::cast_slice(&offsets));
            }
            let wet = submerged || !liquids.is_empty();
            let world_target = if wet {
                self.water
                    .scene(&self.device, &self.config, &self.distance, &self.depth)
            } else {
                &self.post.scene
            };
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[
                    Some(RenderPassColorAttachment {
                        view: world_target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::BLACK),
                            store: StoreOp::Store,
                        },
                    }),
                    Some(RenderPassColorAttachment {
                        view: &self.distance,
                        depth_slice: None,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::WHITE),
                            store: if wet {
                                StoreOp::Store
                            } else {
                                StoreOp::Discard
                            },
                        },
                    }),
                ],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: if wet || falling {
                            StoreOp::Store
                        } else {
                            StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            self.solid.bind(&mut pass);
            pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint32);
            let mut triangles = 0;
            let mut start = visible.len() as u64;
            for (i, (_, batch, _)) in visible.into_iter().enumerate() {
                // WebGL 2 requires first_instance = 0. Offset the binding instead.
                pass.set_vertex_buffer(1, self.offsets.slice(i as u64 * OFFSET_STRIDE..));
                batch.draw(&mut pass, 1);
                triangles += batch.indices / 3;
            }
            self.two_sided.bind(&mut pass);
            for batch in &self.plants {
                let instances = batch.origins.len() as u32;
                if instances != 0 {
                    pass.set_vertex_buffer(1, self.offsets.slice(start * OFFSET_STRIDE..));
                    batch.mesh.draw(&mut pass, instances);
                    triangles += batch.mesh.indices / 3 * instances;
                    start += u64::from(instances);
                }
            }
            let horizon_triangles = if horizon.x > 0. {
                self.distant.draw(&mut pass, &frustum)
            } else {
                0
            };
            triangles += horizon_triangles;
            self.sky.bind(&mut pass);
            pass.draw(0..3, 0..1);
            drop(pass);
            if wet {
                triangles += self.water.draw(
                    &mut encoder,
                    &self.post.scene,
                    &self.indices,
                    (&self.offsets, start),
                    &liquids,
                    if falling {
                        StoreOp::Store
                    } else {
                        StoreOp::Discard
                    },
                );
            }
            self.stats = [total, count, triangles, horizon_triangles, hidden];
        }
        self.post.draw(
            &mut encoder,
            &self.queue,
            &view,
            self.antialias,
            self.bloom,
            self.exposure,
        );
        if falling {
            self.stats[2] += self.precipitation.draw(
                &mut encoder,
                &self.queue,
                &view,
                &self.depth,
                world,
                eye,
                self.terrain_revision,
            );
        }
        self.queue.submit([encoder.finish()]);
        frame.present();
        Ok(())
    }
}
