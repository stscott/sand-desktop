//! wgpu device, pipelines and the per-output simulation resources.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::config::{Config, Palette};

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    sim_bgl: wgpu::BindGroupLayout,
    render_bgl: wgpu::BindGroupLayout,
    sim_pipeline: wgpu::ComputePipeline,
    render_pipeline: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
    render_layout: wgpu::PipelineLayout,
    render_module: wgpu::ShaderModule,
}

/// Each simulation step runs this many Margolus passes (offset cycle (0,0) (1,1) (1,0) (0,1)),
/// so a falling grain moves up to 4 cells per step.
pub const PASSES_PER_STEP: u32 = 4;
const MAX_STEPS_PER_FRAME: u32 = 2;
const SLOT: u64 = 256;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SimParams {
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    seed: u32,
    repose: u32,
    _p: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RenderParams {
    w: u32,
    h: u32,
    cell: f32,
    opacity: f32,
    accent_strength: f32,
    hidden: u32,
    _p: [f32; 2],
    brown: [f32; 4],
    yellow: [f32; 4],
    orange: [f32; 4],
    accent: [f32; 4],
}

fn storage_entry(binding: u32, vis: wgpu::ShaderStages, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32, vis: wgpu::ShaderStages, dynamic: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: vis,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: dynamic,
            min_binding_size: None,
        },
        count: None,
    }
}

impl Gpu {
    pub fn new(instance: wgpu::Instance, surface: &wgpu::Surface<'_>, cfg: &Config) -> Gpu {
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
        let mut adapter = None;
        for a in adapters {
            let info = a.get_info();
            if !a.is_surface_supported(surface) {
                continue;
            }
            let wanted = cfg.adapter.is_empty() || info.name.contains(&cfg.adapter);
            if wanted && adapter.is_none() {
                eprintln!("sand-desktop: using adapter {} ({:?})", info.name, info.backend);
                adapter = Some(a);
            }
        }
        let adapter = adapter.unwrap_or_else(|| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(surface),
                ..Default::default()
            }))
            .expect("no compatible GPU adapter")
        });
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sand"),
            ..Default::default()
        }))
        .expect("request_device");

        let sim_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("sim"),
            entries: &[
                storage_entry(0, wgpu::ShaderStages::COMPUTE, false),
                storage_entry(1, wgpu::ShaderStages::COMPUTE, false),
                uniform_entry(2, wgpu::ShaderStages::COMPUTE, true),
            ],
        });
        let render_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("render"),
            entries: &[
                storage_entry(0, wgpu::ShaderStages::FRAGMENT, true),
                uniform_entry(1, wgpu::ShaderStages::FRAGMENT, false),
            ],
        });
        let sim_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sim"),
            source: wgpu::ShaderSource::Wgsl(include_str!("sim.wgsl").into()),
        });
        let render_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("render"),
            source: wgpu::ShaderSource::Wgsl(include_str!("render.wgsl").into()),
        });
        let sim_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sim"),
            bind_group_layouts: &[Some(&sim_bgl)],
            immediate_size: 0,
        });
        let render_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("render"),
            bind_group_layouts: &[Some(&render_bgl)],
            immediate_size: 0,
        });
        let sim_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("sim"),
            layout: Some(&sim_layout),
            module: &sim_module,
            entry_point: Some("step"),
            compilation_options: Default::default(),
            cache: None,
        });
        Gpu {
            instance,
            adapter,
            device,
            queue,
            sim_bgl,
            render_bgl,
            sim_pipeline,
            render_pipeline: None,
            render_layout,
            render_module,
        }
    }

    fn render_pipeline(&mut self, format: wgpu::TextureFormat) -> &wgpu::RenderPipeline {
        if self.render_pipeline.as_ref().map(|p| p.0) != Some(format) {
            let p = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("render"),
                layout: Some(&self.render_layout),
                vertex: wgpu::VertexState {
                    module: &self.render_module,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &self.render_module,
                    entry_point: Some("fs"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
            self.render_pipeline = Some((format, p));
        }
        &self.render_pipeline.as_ref().unwrap().1
    }
}

/// Async readback slot: the map callback flips `ready`.
pub struct Readback {
    pub buf: wgpu::Buffer,
    pub in_flight: bool,
    pub ready: Arc<AtomicBool>,
    pub failed: Arc<AtomicBool>,
}

impl Readback {
    fn new(device: &wgpu::Device, size: u64, label: &str) -> Self {
        Readback {
            buf: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            in_flight: false,
            ready: Arc::new(AtomicBool::new(false)),
            failed: Arc::new(AtomicBool::new(false)),
        }
    }
    fn map(&mut self) {
        self.in_flight = true;
        let ready = self.ready.clone();
        let failed = self.failed.clone();
        self.buf.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            if r.is_err() {
                failed.store(true, Ordering::Release);
            }
            ready.store(true, Ordering::Release);
        });
    }
    /// If the mapping finished, hand the bytes to `f` and unmap.
    pub fn take<R>(&mut self, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
        if !self.in_flight || !self.ready.load(Ordering::Acquire) {
            return None;
        }
        self.ready.store(false, Ordering::Release);
        self.in_flight = false;
        if self.failed.swap(false, Ordering::AcqRel) {
            return None;
        }
        let r = {
            let Ok(view) = self.buf.slice(..).get_mapped_range() else {
                self.buf.unmap();
                return None;
            };
            f(&view)
        };
        self.buf.unmap();
        Some(r)
    }
}

pub struct Sim {
    pub gw: u32,
    pub gh: u32,
    grid: wgpu::Buffer,
    counter: wgpu::Buffer,
    sim_params: wgpu::Buffer,
    render_params: wgpu::Buffer,
    sim_bg: wgpu::BindGroup,
    render_bg: wgpu::BindGroup,
    pub counter_rb: Readback,
    pub grid_rb: Readback,
    /// Steps covered by the counter readback in flight.
    pub rb_steps: u32,
    /// Steps since the counter was last cleared.
    pub steps_since_clear: u32,
    pub step: u64,
    pass: u64,
}

impl Sim {
    pub fn new(gpu: &Gpu, gw: u32, gh: u32, cells: &[u32]) -> Sim {
        let d = &gpu.device;
        let size = (gw * gh * 4) as u64;
        let grid = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("grid"),
            size,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        gpu.queue.write_buffer(&grid, 0, bytemuck::cast_slice(cells));
        let counter = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("moved"),
            size: 4,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let sim_params = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("sim params"),
            size: SLOT * (MAX_STEPS_PER_FRAME * PASSES_PER_STEP) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let render_params = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("render params"),
            size: std::mem::size_of::<RenderParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sim_bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("sim"),
            layout: &gpu.sim_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: grid.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: counter.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &sim_params,
                        offset: 0,
                        size: wgpu::BufferSize::new(std::mem::size_of::<SimParams>() as u64),
                    }),
                },
            ],
        });
        let render_bg = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("render"),
            layout: &gpu.render_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: grid.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: render_params.as_entire_binding() },
            ],
        });
        Sim {
            gw,
            gh,
            counter_rb: Readback::new(d, 4, "moved rb"),
            grid_rb: Readback::new(d, size, "grid rb"),
            grid,
            counter,
            sim_params,
            render_params,
            sim_bg,
            render_bg,
            rb_steps: 0,
            steps_since_clear: 0,
            step: 0,
            pass: 0,
        }
    }

    pub fn set_render_params(
        &self,
        gpu: &Gpu,
        cfg: &Config,
        pal: &Palette,
        cell_phys: f32,
        hidden: bool,
    ) {
        let p = RenderParams {
            w: self.gw,
            h: self.gh,
            cell: cell_phys,
            opacity: cfg.opacity,
            accent_strength: cfg.accent_strength,
            hidden: hidden as u32,
            _p: [0.0; 2],
            brown: pal.brown,
            yellow: pal.yellow,
            orange: pal.orange,
            accent: pal.accent,
        };
        gpu.queue.write_buffer(&self.render_params, 0, bytemuck::bytes_of(&p));
    }

    pub fn upload(&self, gpu: &Gpu, cells: &[u32]) {
        gpu.queue.write_buffer(&self.grid, 0, bytemuck::cast_slice(cells));
    }

    /// Encode `steps` sim steps, the optional movement-counter readback copy, an optional grid
    /// readback copy and the render pass, and submit. The caller presents.
    pub fn frame(
        &mut self,
        gpu: &mut Gpu,
        target: &wgpu::SurfaceTexture,
        format: wgpu::TextureFormat,
        steps: u32,
        repose: u32,
        want_grid_rb: bool,
    ) {
        let steps = steps.min(MAX_STEPS_PER_FRAME);
        let passes = steps * PASSES_PER_STEP;
        const OFFS: [(u32, u32); 4] = [(0, 0), (1, 1), (1, 0), (0, 1)];
        if steps > 0 {
            self.step += steps as u64;
        }
        for i in 0..passes {
            self.pass += 1;
            let s = self.pass;
            let (ox, oy) = OFFS[(s & 3) as usize];
            let p = SimParams {
                w: self.gw,
                h: self.gh,
                ox,
                oy,
                seed: (s as u32).wrapping_mul(0x9E37_79B9),
                repose,
                _p: [0; 2],
            };
            gpu.queue
                .write_buffer(&self.sim_params, i as u64 * SLOT, bytemuck::bytes_of(&p));
        }
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        if steps > 0 {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("sim"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&gpu.sim_pipeline);
            let bw = (self.gw / 2 + 1).div_ceil(8);
            let bh = (self.gh / 2 + 1).div_ceil(8);
            for i in 0..passes {
                pass.set_bind_group(0, &self.sim_bg, &[(i as u64 * SLOT) as u32]);
                pass.dispatch_workgroups(bw, bh, 1);
            }
            drop(pass);
            self.steps_since_clear += steps;
        }
        let start_counter = steps > 0 && !self.counter_rb.in_flight;
        if start_counter {
            enc.copy_buffer_to_buffer(&self.counter, 0, &self.counter_rb.buf, 0, 4);
            enc.clear_buffer(&self.counter, 0, None);
            self.rb_steps = self.steps_since_clear;
            self.steps_since_clear = 0;
        }
        if want_grid_rb && !self.grid_rb.in_flight {
            enc.copy_buffer_to_buffer(
                &self.grid,
                0,
                &self.grid_rb.buf,
                0,
                (self.gw * self.gh * 4) as u64,
            );
        }
        let view = target.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let pipeline = gpu.render_pipeline(format).clone();
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("draw"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            rp.set_pipeline(&pipeline);
            rp.set_bind_group(0, &self.render_bg, &[]);
            rp.draw(0..3, 0..1);
        }
        gpu.queue.submit([enc.finish()]);
        if start_counter {
            self.counter_rb.map();
        }
        if want_grid_rb && !self.grid_rb.in_flight {
            self.grid_rb.map();
        }
    }
}
