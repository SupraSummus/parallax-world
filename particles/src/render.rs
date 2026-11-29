//! What one sees: every particle its box (render.wgsl), its place made
//! relative to the eye in fixed point before it becomes a float.

use bytemuck::{Pod, Zeroable};
use particles::{FINEST, Pos, World, delta};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    at: [f32; 3],
    half: [f32; 3],
    color: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    sun: [f32; 4],
    lens: [f32; 4],
    sky: [f32; 4],
}

/** The sky, linear. */
const SKY: [f32; 3] = [0.42, 0.58, 0.82];
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/** Where the eye is, which way it looks, and how wide: radians the picture's longer side spans. */
pub struct Eye {
    pub at: Pos,
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
}

impl Eye {
    /** Right, up, forward: y up, yaw about it from +z, pitch up. */
    pub fn basis(&self) -> [[f32; 3]; 3] {
        let (sy, cy, sp, cp) = (self.yaw.sin(), self.yaw.cos(), self.pitch.sin(), self.pitch.cos());
        let forward = [sy * cp, sp, cy * cp];
        let right = [cy, 0.0, -sy];
        let up = [-sy * sp, cp, -cy * sp];
        [right, up, forward]
    }

    /** Focal lengths across and up, for a picture `aspect` wide to high. */
    fn lens(&self, aspect: f32) -> [f32; 2] {
        let f = aspect.max(1.0) / (self.fov / 2.0).tan();
        [f / aspect, f]
    }

    /** The way through a point of a picture `aspect` wide to high, as shares of its sides from the top left. */
    pub fn ray(&self, at: [f32; 2], aspect: f32) -> [f32; 3] {
        let [right, up, forward] = self.basis();
        let [fx, fy] = self.lens(aspect);
        let (a, b) = ((2.0 * at[0] - 1.0) / fx, (1.0 - 2.0 * at[1]) / fy);
        let d: [f32; 3] = std::array::from_fn(|i| forward[i] + right[i] * a + up[i] * b);
        let l = d.iter().map(|v| v * v).sum::<f32>().sqrt();
        d.map(|v| v / l)
    }
}

pub struct Renderer {
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
    instances: wgpu::Buffer,
    capacity: usize,
    depth: Option<(wgpu::TextureView, [u32; 2])>,
    /** How many it drew last. */
    pub drawn: usize,
}

impl Renderer {
    /** For targets of `format`, drawn into seen as sRGB. */
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Renderer {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particles"),
            source: wgpu::ShaderSource::Wgsl(include_str!("render.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<ViewUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Uint32];
        let buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &attributes,
        })];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("particles"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(format.add_srgb_suffix().into())],
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let capacity = 1 << 16;
        let instances = Renderer::buffer(device, capacity);
        Renderer { pipeline, uniform, bind, instances, capacity, depth: None, drawn: 0 }
    }

    fn buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (capacity * size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /** Draws `world` as `eye` sees it into `target`, within `area` of it (left, top, width, height), the rest the sky. */
    pub fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, target: &wgpu::Texture, area: [u32; 4], world: &World, eye: &Eye) {
        let [right, up, forward] = eye.basis();
        let mut instances: Vec<Instance> = Vec::with_capacity(world.count());
        for (i, p) in world.particles.iter().enumerate() {
            let Some(p) = p else { continue };
            if i as u32 == world.player {
                continue;
            }
            let at = delta(p.pos, eye.at);
            let [x, y, z] = p.half;
            if at[0] * forward[0] + at[1] * forward[1] + at[2] * forward[2] < -(x * x + y * y + z * z).sqrt() {
                continue;
            }
            // Each particle a shade of its material's own, by its site.
            let [r, g, b] = p.material.props().color;
            let k = 0.85 + 0.3 * p.shade as f32 / 255.0;
            let c = |v: u8| (v as f32 * k).min(255.0) as u32;
            instances.push(Instance { at, half: p.half, color: c(r) | c(g) << 8 | c(b) << 16 | 255 << 24 });
        }
        self.drawn = instances.len();
        if instances.len() > self.capacity {
            self.capacity = instances.len().next_power_of_two();
            self.instances = Renderer::buffer(device, self.capacity);
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&instances));
        let [fx, fy] = eye.lens(area[2] as f32 / area[3] as f32);
        let sun = {
            let s = [0.45f32, 0.8, 0.35];
            let l = (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt();
            s.map(|x| x / l)
        };
        let w = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        let uniform = ViewUniform {
            right: w(right),
            up: w(up),
            forward: w(forward),
            sun: w(sun),
            lens: [fx, fy, FINEST as f32 / 20.0, 0.0012],
            sky: w(SKY),
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        let pixels = [target.width(), target.height()];
        if self.depth.as_ref().is_none_or(|(_, size)| *size != pixels) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d { width: pixels[0], height: pixels[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            self.depth = Some((texture.create_view(&Default::default()), pixels));
        }
        let depth = &self.depth.as_ref().expect("depth").0;
        let view =
            target.create_view(&wgpu::TextureViewDescriptor { format: Some(target.format().add_srgb_suffix()), ..Default::default() });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let sky = wgpu::Color { r: SKY[0] as f64, g: SKY[1] as f64, b: SKY[2] as f64, a: 1.0 };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(sky), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(area[0] as f32, area[1] as f32, area[2] as f32, area[3] as f32, 0.0, 1.0);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            pass.draw(0..18, 0..instances.len() as u32);
        }
        queue.submit([encoder.finish()]);
    }
}
