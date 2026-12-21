use crate::{
    mesh::{self, Vertex},
    texture,
};
use glam::{IVec3, Mat4, Vec3};
use std::collections::HashMap;
use voxel42_world::{Block, SIDE, World};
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

struct Batch {
    buffer: Buffer,
    count: u32,
}

impl Batch {
    fn upload(device: &Device, vertices: &[Vertex]) -> Self {
        Self {
            buffer: device.create_buffer_init(&BufferInitDescriptor {
                label: Some("voxel mesh"),
                contents: bytemuck::cast_slice(vertices),
                usage: BufferUsages::VERTEX,
            }),
            count: vertices.len() as u32,
        }
    }

    fn draw(&self, pass: &mut RenderPass<'_>) {
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

pub struct Renderer {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    pipeline: RenderPipeline,
    camera: Buffer,
    group: BindGroup,
    depth: TextureView,
    sky: Batch,
    chunks: HashMap<IVec3, Batch>,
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
        let shader = device.create_shader_module(include_wgsl!("voxel.wgsl"));
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label:Some("voxel world"),
            layout:None,
            vertex:VertexState {
                module:&shader,entry_point:Some("vertex"),compilation_options:Default::default(),
                buffers:&[VertexBufferLayout {
                    array_stride:size_of::<Vertex>() as u64,
                    step_mode:VertexStepMode::Vertex,
                    attributes:&vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x2,3=>Float32x3],
                }],
            },
            primitive: PrimitiveState::default(),
            depth_stencil:Some(DepthStencilState {
                format:DEPTH, depth_write_enabled:Some(true), depth_compare:Some(CompareFunction::LessEqual),
                stencil:Default::default(),bias:Default::default(),
            }),
            multisample:MultisampleState::default(),
            fragment:Some(FragmentState {
                module:&shader,entry_point:Some("fragment"),compilation_options:Default::default(),
                targets:&[Some(config.format.into())],
            }),
            multiview_mask:None,cache:None,
        });
        if let Some(e) = scope.pop().await {
            return Err(e.to_string());
        }
        let camera = device.create_buffer(&BufferDescriptor {
            label: Some("camera"),
            size: 9 * 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let tile = texture::SIZE as u32;
        let atlas = device.create_texture_with_data(
            &queue,
            &image(
                3 * tile,
                Block::COUNT as u32 * tile,
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING,
            ),
            util::TextureDataOrder::LayerMajor,
            &texture::atlas(),
        );
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("camera and block atlas"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: camera.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&atlas.create_view(&Default::default())),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&device.create_sampler(&Default::default())),
                },
            ],
        });
        let depth = depth_view(&device, &config);
        let sky = Batch::upload(&device, &mesh::sky());
        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            camera,
            group,
            depth,
            sky,
            chunks: HashMap::new(),
            backend,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth = depth_view(&self.device, &self.config);
    }

    pub fn rebuild(&mut self, world: &World, edit: Option<IVec3>) {
        for key in world.chunks() {
            if let Some(p) = edit {
                // A block can affect adjacent occlusion samples and cast a shadow
                // up to eight cells south. Rebuild only chunks within that region.
                let lo = key * SIDE - 1;
                let hi = key * SIDE + SIDE;
                if p.cmpgt(hi + IVec3::Y * 5).any() || p.cmplt(lo - IVec3::Z * 8).any() {
                    continue;
                }
            }
            let vertices = mesh::build(world, key);
            if vertices.is_empty() {
                self.chunks.remove(&key);
            } else {
                self.chunks
                    .insert(key, Batch::upload(&self.device, &vertices));
            }
        }
    }

    pub fn draw(
        &self,
        eye: Vec3,
        front: Vec3,
        time: f32,
        selected: Option<IVec3>,
    ) -> Result<(), String> {
        let aspect = self.config.width as f32 / self.config.height as f32;
        let fov = 68_f32.to_radians();
        let scale = (fov * 0.5).tan();
        let proj = Mat4::perspective_rh(fov, aspect, 0.04, 160.);
        let vp = proj * Mat4::look_to_rh(eye, front, Vec3::Y);
        let right = front.cross(Vec3::Y).normalize();
        let up = right.cross(front);
        let target = selected.map_or(Vec3::splat(1.0e6), |p| p.as_vec3() + 0.5);
        let uniforms = [
            vp.x_axis,
            vp.y_axis,
            vp.z_axis,
            vp.w_axis,
            eye.extend(time),
            front.extend(self.config.format.is_srgb() as u8 as f32),
            (right * scale * aspect).extend(0.),
            (up * scale).extend(0.),
            target.extend(0.),
        ];
        self.queue.write_buffer(
            &self.camera,
            0,
            bytemuck::cast_slice(&uniforms.map(|v| v.to_array())),
        );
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
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("world"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.),
                        store: StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.group, &[]);
            for (key, batch) in &self.chunks {
                let center = (*key * SIDE).as_vec3() + SIDE as f32 * 0.5;
                if (center - eye).dot(front) > -14. {
                    batch.draw(&mut pass);
                }
            }
            self.sky.draw(&mut pass);
        }
        self.queue.submit([encoder.finish()]);
        frame.present();
        Ok(())
    }
}
