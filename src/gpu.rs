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
    hop_bgl: wgpu::BindGroupLayout,
    prep_bgl: wgpu::BindGroupLayout,
    render_bgl: wgpu::BindGroupLayout,
    suck_bgl: wgpu::BindGroupLayout,
    cells_bgl: wgpu::BindGroupLayout,
    sim_pipeline: wgpu::ComputePipeline,
    hop_pipeline: wgpu::ComputePipeline,
    heights_pipeline: wgpu::ComputePipeline,
    relax_pipeline: wgpu::ComputePipeline,
    prep_pipeline: wgpu::ComputePipeline,
    suck_pipeline: wgpu::ComputePipeline,
    ops_pipeline: wgpu::ComputePipeline,
    extract_pipeline: wgpu::ComputePipeline,
    /// Sand, creature and particle pipelines for the current surface format and visitor style.
    render_pipelines: Option<(wgpu::TextureFormat, crate::config::VisitorStyle, [wgpu::RenderPipeline; 4])>,
    render_layout: wgpu::PipelineLayout,
    /// The visitor style the render pipelines are built for (set with the render params).
    visitor_style: std::cell::Cell<crate::config::VisitorStyle>,
    /// The sand style's shader addendum ("" = normal; set with the render params), and the
    /// one the render pipelines were built with.
    sand_src: std::cell::RefCell<String>,
    built_sand_src: String,
    sampler: wgpu::Sampler,
}

/// Each simulation step runs this many Margolus passes (offset cycle (0,0) (1,1) (1,0) (0,1))
/// plus one wind pass (the offset cycle repeats). Every `FULL_EVERY`th pass runs the full sand
/// rules; the others are fall-only (gravity for airborne grains), so a falling grain at full
/// speed moves up to 18 cells per step while slopes, glass and creep keep the pace of 6.
pub const PASSES_PER_STEP: u32 = 18;
const FULL_EVERY: u32 = 3;
/// Avalanche relaxation iterations (column heights + relax) per step.
const RELAX_ITERS: u32 = 3;
/// Uniform slots per step: Margolus passes, the wind pass, the relax iterations.
const SLOTS_PER_STEP: u32 = PASSES_PER_STEP + 1 + RELAX_ITERS;
const MAX_STEPS_PER_FRAME: u32 = 2;
const SLOT: u64 = 256;
pub const MAX_WINS: usize = 64;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SimParams {
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    seed: u32,
    wind: f32,
    loose: f32,
    slip: f32,
    friction: f32,
    slope: f32,
    fall_only: u32,
    _p: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RenderParams {
    w: u32,
    h: u32,
    cell: f32,
    opacity: f32,
    win_opacity: f32,
    accent_strength: f32,
    hidden: u32,
    /// Dissolve ghosts with a band above this are still drawn (see `Sim::set_ghost`).
    ghost_t: u32,
    brown: [f32; 4],
    yellow: [f32; 4],
    orange: [f32; 4],
    accent: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Wins {
    n: u32,
    _p: [u32; 3],
    r: [[i32; 4]; MAX_WINS],
}

fn entry(binding: u32, vis: wgpu::ShaderStages, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: vis, ty, count: None }
}

fn storage(read_only: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Storage { read_only },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

fn uniform(dynamic: bool) -> wgpu::BindingType {
    wgpu::BindingType::Buffer {
        ty: wgpu::BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: None,
    }
}

/// Exit status when no usable GPU adapter exists (sysexits EX_UNAVAILABLE). The systemd unit
/// lists it in `RestartPreventExitStatus`, so a machine without one does not restart forever.
pub const EXIT_NO_GPU: i32 = 69;

/// The Vulkan instance. Honours wgpu's `WGPU_*` instance flags, notably
/// `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER` (development Mesa drivers report Vulkan
/// conformance 0.0.0.0 and wgpu hides them without it).
pub fn instance() -> wgpu::Instance {
    wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        flags: wgpu::InstanceFlags::default().with_env(),
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    })
}

/// No adapter at all: say why in plain words and exit with `EXIT_NO_GPU` (no panic backtrace).
fn no_adapter(err: &wgpu::RequestAdapterError, surface: bool) -> ! {
    let what = if surface { "Vulkan GPU that can draw to this display" } else { "Vulkan GPU" };
    let allowed = std::env::var("WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER").is_ok_and(|v| v != "0");
    let hint = if allowed {
        "WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER is already set, so check the driver install itself."
    } else {
        "If it lists your GPU with conformanceVersion 0.0.0.0 (a development driver, e.g. a Mesa git build), \
         wgpu hides it unless WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1 is set; for the service run \
         `systemctl --user edit sand-desktop` and add `Environment=WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1` \
         under [Service]."
    };
    // wgpu explains every backend; only Vulkan is requested, so keep its part.
    let full = err.to_string();
    let why = full.split([';', ',']).map(str::trim).find(|s| s.starts_with("vulkan")).unwrap_or(&full);
    eprintln!(
        "sand-desktop: cannot start: found no {what} (wgpu: {why}). Check that `vulkaninfo --summary` lists your GPU \
         and its Vulkan driver is installed. {hint} Exiting with status {EXIT_NO_GPU}."
    );
    std::process::exit(EXIT_NO_GPU);
}

/// Creating the window surface failed. With no Vulkan driver loaded at all that is the first
/// symptom of having no GPU, so report it as such; anything else stays a bug (panic).
pub fn surface_failed(instance: &wgpu::Instance, err: wgpu::CreateSurfaceError) -> ! {
    if let Err(e) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) {
        no_adapter(&e, true);
    }
    panic!("create surface: {err:?}");
}

impl Gpu {
    /// `surface`: the adapter must be able to present to it (None for headless rendering).
    /// `want`: adapter name substring (empty = first suitable).
    pub fn new(instance: wgpu::Instance, surface: Option<&wgpu::Surface<'_>>, want: &str) -> Gpu {
        let adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
        let mut adapter = None;
        let mut seen = Vec::new();
        for a in adapters {
            let info = a.get_info();
            if surface.is_some_and(|s| !a.is_surface_supported(s)) {
                continue;
            }
            let wanted = want.is_empty() || info.name.contains(want);
            if wanted && adapter.is_none() {
                eprintln!("sand-desktop: using adapter {} ({:?})", info.name, info.backend);
                adapter = Some(a);
            } else {
                seen.push(info.name);
            }
        }
        let adapter = adapter.unwrap_or_else(|| {
            let a = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: surface,
                ..Default::default()
            }))
            .unwrap_or_else(|e| no_adapter(&e, surface.is_some()));
            // A wanted name that matched nothing must not silently land on another GPU.
            if !want.is_empty() {
                eprintln!(
                    "sand-desktop: no adapter matches \"{want}\" (found: {}); falling back to {}",
                    if seen.is_empty() { "none usable".into() } else { seen.join(", ") },
                    a.get_info().name
                );
            }
            a
        });
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("sand"),
            ..Default::default()
        }))
        .expect("request_device");

        let c = wgpu::ShaderStages::COMPUTE;
        let fr = wgpu::ShaderStages::FRAGMENT;
        let bgl = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries })
        };
        let sim_bgl = bgl("sim", &[
            entry(0, c, storage(false)),
            entry(1, c, storage(false)),
            entry(2, c, uniform(true)),
            entry(3, c, storage(true)),
        ]);
        let hop_bgl = bgl("hop", &[
            entry(0, c, storage(false)),
            entry(1, c, storage(false)),
            entry(2, c, uniform(true)),
            entry(3, c, storage(false)),
        ]);
        let prep_bgl = bgl("prep", &[
            entry(0, c, storage(true)),
            entry(1, c, wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba8Unorm,
                view_dimension: wgpu::TextureViewDimension::D2,
            }),
            entry(2, c, uniform(false)),
        ]);
        let vf = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
        let render_bgl = bgl("render", &[
            entry(0, fr, storage(true)),
            entry(1, vf, uniform(false)),
            entry(2, fr, wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            }),
            entry(3, fr, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            entry(4, fr, storage(true)),
            entry(5, vf, uniform(false)),
            entry(6, wgpu::ShaderStages::VERTEX, storage(true)),
            entry(7, vf, storage(true)),
            entry(8, fr, storage(true)),
        ]);
        let cells_bgl = bgl("cells", &[
            entry(0, c, storage(false)),
            entry(1, c, uniform(false)),
            entry(2, c, storage(true)),
            entry(3, c, storage(false)),
        ]);
        let suck_bgl = bgl("suck", &[
            entry(0, c, storage(false)),
            entry(1, c, uniform(false)),
            entry(2, c, storage(false)),
        ]);
        let module = |label, src: &'static str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let sim_module = module("sim", include_str!("sim.wgsl"));
        let hop_module = module("hop", include_str!("hop.wgsl"));
        let prep_module = module("prep", include_str!("prep.wgsl"));
        let suck_module = module("suck", include_str!("suck.wgsl"));
        let cells_module = module("cells", include_str!("cells.wgsl"));
        let layout = |label, l: &wgpu::BindGroupLayout| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &[Some(l)],
                immediate_size: 0,
            })
        };
        let compute = |label, l: &wgpu::PipelineLayout, m: &wgpu::ShaderModule, entry_point| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(l),
                module: m,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let sim_pipeline = compute("sim", &layout("sim", &sim_bgl), &sim_module, "step");
        let hop_layout = layout("hop", &hop_bgl);
        let hop_pipeline = compute("hop", &hop_layout, &hop_module, "hop");
        let heights_pipeline = compute("heights", &hop_layout, &hop_module, "heights_pass");
        let relax_pipeline = compute("relax", &hop_layout, &hop_module, "relax");
        let prep_pipeline = compute("prep", &layout("prep", &prep_bgl), &prep_module, "prep");
        let suck_pipeline = compute("suck", &layout("suck", &suck_bgl), &suck_module, "suck");
        let cells_layout = layout("cells", &cells_bgl);
        let ops_pipeline = compute("ant ops", &cells_layout, &cells_module, "apply_ops");
        let extract_pipeline = compute("ant view", &cells_layout, &cells_module, "extract");
        let render_layout = layout("render", &render_bgl);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("shade"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Gpu {
            instance,
            adapter,
            device,
            queue,
            sim_bgl,
            hop_bgl,
            prep_bgl,
            render_bgl,
            suck_bgl,
            cells_bgl,
            sim_pipeline,
            hop_pipeline,
            heights_pipeline,
            relax_pipeline,
            prep_pipeline,
            suck_pipeline,
            ops_pipeline,
            extract_pipeline,
            render_pipelines: None,
            visitor_style: Default::default(),
            sand_src: Default::default(),
            built_sand_src: String::new(),
            render_layout,
            sampler,
        }
    }

    /// Sand (opaque write), creature and particle (premultiplied blend) pipelines, from the
    /// render shader for the visitor style last given to `set_render_params` (rebuilt when it
    /// changes: each style's shader holds only its own drawing path).
    fn render_pipelines(&mut self, format: wgpu::TextureFormat) -> [wgpu::RenderPipeline; 4] {
        let style = self.visitor_style.get();
        let sand_changed = *self.sand_src.borrow() != self.built_sand_src;
        if sand_changed || self.render_pipelines.as_ref().map(|p| (p.0, p.1)) != Some((format, style)) {
            self.built_sand_src = self.sand_src.borrow().clone();
            let mut src = crate::creatures::shader_source(include_str!("render.wgsl"), style);
            src.push_str(&self.built_sand_src);
            let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("render"),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            });
            let make = |vs: &str, fs: &str, blend: Option<wgpu::BlendState>| {
                self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(fs),
                    layout: Some(&self.render_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some(vs),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fs),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let pre = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
            let p = [
                make("vs", crate::sand::entry_point(&self.built_sand_src), None),
                make("vs_creature", "fs_creature", pre),
                make("vs_particle", "fs_particle", pre),
                make("vs_ant", "fs_ant", pre),
            ];
            self.render_pipelines = Some((format, style, p));
        }
        self.render_pipelines.as_ref().unwrap().2.clone()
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
    pane_params: wgpu::Buffer,
    wins: wgpu::Buffer,
    /// Per cell: a dissolving window's pixel, `band << 24 | rgb`, 0 = none.
    ghost: wgpu::Buffer,
    ghost_t: std::cell::Cell<u32>,
    heights: wgpu::Buffer,
    sim_bg: wgpu::BindGroup,
    hop_bg: wgpu::BindGroup,
    prep_bg: wgpu::BindGroup,
    render_bg: wgpu::BindGroup,
    pane_bg: wgpu::BindGroup,
    rig: wgpu::Buffer,
    particles: wgpu::Buffer,
    suck_params: wgpu::Buffer,
    suck_out: wgpu::Buffer,
    suck_bg: wgpu::BindGroup,
    ants: wgpu::Buffer,
    ant_ops: wgpu::Buffer,
    cells_params: wgpu::Buffer,
    cells_out: wgpu::Buffer,
    cells_bg: wgpu::BindGroup,
    /// Ant operation results and the colony snapshot (see cells.wgsl).
    pub ants_rb: Readback,
    pub counter_rb: Readback,
    pub grid_rb: Readback,
    /// Column heights and window-coloured grain counts (2 x gw u32).
    pub heights_rb: Readback,
    /// Grains taken by the last suck: count + up to MAX_SUCK (x, y, value, ok).
    pub suck_rb: Readback,
    /// Steps covered by the counter readback in flight.
    pub rb_steps: u32,
    /// Steps since the counter was last cleared.
    pub steps_since_clear: u32,
    pub step: u64,
    pass: u64,
}

/// Most grains one suck dispatch can take.
pub const MAX_SUCK: u32 = 4096;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct SuckParams {
    x: f32,
    y: f32,
    r: f32,
    max: u32,
    w: u32,
    h: u32,
    x0: i32,
    y0: i32,
}

/// Per-frame creature input to [`Sim::frame`].
pub struct CreatureFrame<'a> {
    pub rig: &'a Rig,
    pub particles: &'a [Particle],
    pub suck: Option<Suck>,
    pub want_heights: bool,
    pub ants: &'a [AntSprite],
    pub ant_ops: &'a [Op],
    /// Colony rectangle to snapshot (x0, y0, w, h in cells).
    pub ant_view: Option<[i32; 4]>,
}

/// Per-step simulation knobs.
pub struct StepParams {
    pub wind: f32,
    pub loose: f32,
    pub slip: f32,
    /// 0..1; damps all sideways motion (settle guarantee).
    pub friction: f32,
    /// tan(angle of repose) for the avalanche relaxation.
    pub slope: f32,
}

impl Sim {
    pub fn new(gpu: &Gpu, gw: u32, gh: u32, cells: &[u32]) -> Sim {
        let d = &gpu.device;
        let size = (gw * gh * 4) as u64;
        let buf = |label, size, usage| {
            d.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size, usage, mapped_at_creation: false })
        };
        use wgpu::BufferUsages as B;
        let grid = buf("grid", size, B::STORAGE | B::COPY_DST | B::COPY_SRC);
        gpu.queue.write_buffer(&grid, 0, bytemuck::cast_slice(cells));
        let counter = buf("moved", 4, B::STORAGE | B::COPY_DST | B::COPY_SRC);
        let sim_params = buf("sim params", SLOT * (MAX_STEPS_PER_FRAME * SLOTS_PER_STEP) as u64, B::UNIFORM | B::COPY_DST);
        let heights = buf("heights", (gw * 8) as u64, B::STORAGE | B::COPY_SRC);
        let rig = buf("rig", std::mem::size_of::<Rig>() as u64, B::UNIFORM | B::COPY_DST);
        gpu.queue.write_buffer(&rig, 0, bytemuck::bytes_of(&Rig::zeroed()));
        let particles = buf("particles", (MAX_PARTICLES * std::mem::size_of::<Particle>()) as u64, B::STORAGE | B::COPY_DST);
        let suck_params = buf("suck params", std::mem::size_of::<SuckParams>() as u64, B::UNIFORM | B::COPY_DST);
        let suck_size = 16 + MAX_SUCK as u64 * 16;
        let suck_out = buf("suck out", suck_size, B::STORAGE | B::COPY_DST | B::COPY_SRC);
        let ants = buf("ants", (MAX_ANTS_DRAWN * std::mem::size_of::<AntSprite>()) as u64, B::STORAGE | B::COPY_DST);
        let ant_ops = buf("ant ops", (MAX_OPS * 16) as u64, B::STORAGE | B::COPY_DST);
        let cells_params = buf("cells params", 32, B::UNIFORM | B::COPY_DST);
        let cells_size = ((256 + MAX_VIEW_CELLS) * 4) as u64;
        let cells_out = buf("cells out", cells_size, B::STORAGE | B::COPY_SRC);
        // The render params are followed by the colony rect, the cut rect (cells; x0 y0 x1 y1,
        // all 0 = none), the view (origin and size in pixels), the visitor style (style, block px,
        // ascii cell px), the theme foreground and background, and its 16 terminal colours. The
        // colony pane has its own.
        let rp_size = std::mem::size_of::<RenderParams>() as u64 + 96 + 256;
        let render_params = buf("render params", rp_size, B::UNIFORM | B::COPY_DST);
        let pane_params = buf("pane params", rp_size, B::UNIFORM | B::COPY_DST);
        let prep_params = buf("prep params", 16, B::UNIFORM | B::COPY_DST);
        gpu.queue.write_buffer(&prep_params, 0, bytemuck::cast_slice(&[gw, gh, 0u32, 0u32]));
        let wins = buf("wins", std::mem::size_of::<Wins>() as u64, B::STORAGE | B::COPY_DST);
        gpu.queue.write_buffer(&wins, 0, bytemuck::bytes_of(&Wins::zeroed()));
        let ghost = buf("ghost", size, B::STORAGE | B::COPY_DST);
        let shade = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("shade"),
            size: wgpu::Extent3d { width: gw, height: gh, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let shade_view = shade.create_view(&wgpu::TextureViewDescriptor::default());
        let step_binding = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &sim_params,
            offset: 0,
            size: wgpu::BufferSize::new(std::mem::size_of::<SimParams>() as u64),
        });
        let bg = |label, layout, entries: &[wgpu::BindGroupEntry]| {
            d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some(label), layout, entries })
        };
        let e = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        let sim_bg = bg("sim", &gpu.sim_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, counter.as_entire_binding()),
            e(2, step_binding.clone()),
            e(3, wins.as_entire_binding()),
        ]);
        let hop_bg = bg("hop", &gpu.hop_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, counter.as_entire_binding()),
            e(2, step_binding),
            e(3, heights.as_entire_binding()),
        ]);
        let prep_bg = bg("prep", &gpu.prep_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, wgpu::BindingResource::TextureView(&shade_view)),
            e(2, prep_params.as_entire_binding()),
        ]);
        let render_bg = bg("render", &gpu.render_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, render_params.as_entire_binding()),
            e(2, wgpu::BindingResource::TextureView(&shade_view)),
            e(3, wgpu::BindingResource::Sampler(&gpu.sampler)),
            e(4, wins.as_entire_binding()),
            e(5, rig.as_entire_binding()),
            e(6, particles.as_entire_binding()),
            e(7, ants.as_entire_binding()),
            e(8, ghost.as_entire_binding()),
        ]);
        let pane_bg = bg("pane", &gpu.render_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, pane_params.as_entire_binding()),
            e(2, wgpu::BindingResource::TextureView(&shade_view)),
            e(3, wgpu::BindingResource::Sampler(&gpu.sampler)),
            e(4, wins.as_entire_binding()),
            e(5, rig.as_entire_binding()),
            e(6, particles.as_entire_binding()),
            e(7, ants.as_entire_binding()),
            e(8, ghost.as_entire_binding()),
        ]);
        let suck_bg = bg("suck", &gpu.suck_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, suck_params.as_entire_binding()),
            e(2, suck_out.as_entire_binding()),
        ]);
        let cells_bg = bg("cells", &gpu.cells_bgl, &[
            e(0, grid.as_entire_binding()),
            e(1, cells_params.as_entire_binding()),
            e(2, ant_ops.as_entire_binding()),
            e(3, cells_out.as_entire_binding()),
        ]);
        Sim {
            gw,
            gh,
            counter_rb: Readback::new(d, 4, "moved rb"),
            grid_rb: Readback::new(d, size, "grid rb"),
            heights_rb: Readback::new(d, (gw * 8) as u64, "heights rb"),
            suck_rb: Readback::new(d, suck_size, "suck rb"),
            ants_rb: Readback::new(d, cells_size, "ants rb"),
            grid,
            counter,
            sim_params,
            render_params,
            pane_params,
            wins,
            ghost,
            ghost_t: std::cell::Cell::new(0),
            heights,
            sim_bg,
            hop_bg,
            prep_bg,
            render_bg,
            pane_bg,
            rig,
            particles,
            suck_params,
            suck_out,
            suck_bg,
            ants,
            ant_ops,
            cells_params,
            cells_out,
            cells_bg,
            rb_steps: 0,
            steps_since_clear: 0,
            step: 0,
            pass: 0,
        }
    }

    /// Upload window rects (cell coords, bottom to top) as the slippery regions.
    pub fn set_windows(&self, gpu: &Gpu, rects: &[[i32; 4]]) {
        let mut w = Wins::zeroed();
        let n = rects.len().min(MAX_WINS);
        w.n = n as u32;
        w.r[..n].copy_from_slice(&rects[rects.len() - n..]);
        gpu.queue.write_buffer(&self.wins, 0, bytemuck::bytes_of(&w));
    }

    pub fn set_render_params(&self, gpu: &Gpu, cfg: &Config, pal: &Palette, cell_phys: f32, hidden: bool) {
        let p = RenderParams {
            w: self.gw,
            h: self.gh,
            cell: cell_phys,
            opacity: cfg.opacity,
            win_opacity: cfg.window_opacity,
            accent_strength: cfg.accent_strength,
            hidden: hidden as u32,
            ghost_t: self.ghost_t.get(),
            brown: pal.brown,
            yellow: pal.yellow,
            orange: pal.orange,
            accent: pal.accent,
        };
        gpu.queue.write_buffer(&self.render_params, 0, bytemuck::bytes_of(&p));
        gpu.queue.write_buffer(&self.pane_params, 0, bytemuck::bytes_of(&p));
        gpu.visitor_style.set(cfg.visitor_style);
        let sand = crate::sand::shader_addendum(cfg);
        if *gpu.sand_src.borrow() != sand {
            *gpu.sand_src.borrow_mut() = sand;
        }
        let block = cell_phys * cfg.visitor_pixel as f32;
        let mut style = [0.0; 12 + 64];
        // Cutout and comic are drawn at full resolution: creatures' simplified drawing on a 1 px
        // grid. z: the ascii character cell width, or the comic halftone dot pitch.
        use crate::config::VisitorStyle as V;
        let full = matches!(cfg.visitor_style, V::Cutout | V::Comic);
        // Mosaic: tiles 1.5 blocks across (3 cells by default, matching the mosaic sand tiles).
        style[1] = if full { 1.0 } else if cfg.visitor_style == V::Mosaic { cell_phys * (1.5 * cfg.visitor_pixel as f32).round() } else { block };
        style[2] = if cfg.visitor_style == V::Comic { (1.25 * block).max(4.0) } else { 3.0 * block };
        style[4..8].copy_from_slice(&pal.foreground);
        style[8..12].copy_from_slice(&pal.background);
        style[12..].copy_from_slice(pal.ansi.as_flattened());
        let off = std::mem::size_of::<RenderParams>() as u64 + 48;
        gpu.queue.write_buffer(&self.render_params, off, bytemuck::cast_slice(&style));
        gpu.queue.write_buffer(&self.pane_params, off, bytemuck::cast_slice(&style));
    }

    /// Show a dissolving window's image (cells; `vals` row-major `cw` wide, `band << 24 | rgb`)
    /// until the ghost threshold passes each cell's band.
    pub fn set_ghost(&self, gpu: &Gpu, x0: i32, y0: i32, cw: i32, vals: &[u32]) {
        let (gw, gh) = (self.gw as i32, self.gh as i32);
        let (xa, xb) = (x0.max(0), (x0 + cw).min(gw));
        if xa >= xb {
            return;
        }
        for (r, row) in vals.chunks_exact(cw as usize).enumerate() {
            let y = y0 + r as i32;
            if y < 0 || y >= gh {
                continue;
            }
            let src = &row[(xa - x0) as usize..(xb - x0) as usize];
            gpu.queue.write_buffer(&self.ghost, ((y * gw + xa) * 4) as u64, bytemuck::cast_slice(src));
        }
    }

    /// Ghost cells with a band at or below `t` have crumbled and are no longer drawn.
    pub fn set_ghost_t(&self, gpu: &Gpu, t: u32) {
        self.ghost_t.set(t);
        let off = std::mem::offset_of!(RenderParams, ghost_t) as u64;
        gpu.queue.write_buffer(&self.render_params, off, bytemuck::bytes_of(&t));
        gpu.queue.write_buffer(&self.pane_params, off, bytemuck::bytes_of(&t));
    }

    /// Drop every ghost and reset the threshold (no dissolve in progress).
    pub fn clear_ghost(&self, gpu: &Gpu) {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        enc.clear_buffer(&self.ghost, 0, None);
        gpu.queue.submit([enc.finish()]);
        self.set_ghost_t(gpu, 0);
    }

    /// The ant colony's rect (cells, x0 y0 x1 y1): empty cells under sand in it are drawn as
    /// a dark tunnel back wall. `None` clears it.
    pub fn set_colony_rect(&self, gpu: &Gpu, rect: Option<[i32; 4]>) {
        let r = rect.unwrap_or([0; 4]);
        let off = std::mem::size_of::<RenderParams>() as u64;
        gpu.queue.write_buffer(&self.render_params, off, bytemuck::cast_slice(&r));
        gpu.queue.write_buffer(&self.pane_params, off, bytemuck::cast_slice(&r));
    }

    /// The full surface's view (size in pixels) and the cells it leaves to the colony pane.
    pub fn set_main_view(&self, gpu: &Gpu, w_px: f32, h_px: f32, cut: Option<[i32; 4]>) {
        let off = std::mem::size_of::<RenderParams>() as u64 + 16;
        gpu.queue.write_buffer(&self.render_params, off, bytemuck::cast_slice(&cut.unwrap_or([0; 4])));
        gpu.queue.write_buffer(&self.render_params, off + 16, bytemuck::cast_slice(&[0.0f32, 0.0, w_px, h_px]));
    }

    /// The colony pane's view: origin and size in pixels.
    pub fn set_pane_view(&self, gpu: &Gpu, view: [f32; 4]) {
        let off = std::mem::size_of::<RenderParams>() as u64 + 16;
        gpu.queue.write_buffer(&self.pane_params, off, bytemuck::cast_slice(&[0i32; 4]));
        gpu.queue.write_buffer(&self.pane_params, off + 16, bytemuck::cast_slice(&view));
    }

    pub fn upload(&self, gpu: &Gpu, cells: &[u32]) {
        gpu.queue.write_buffer(&self.grid, 0, bytemuck::cast_slice(cells));
    }

    /// Blocking grid readback (headless debug rendering only).
    pub fn read_grid_blocking(&mut self, gpu: &Gpu) -> Vec<u32> {
        // An async grid readback may be pending (edits): finish and drop it first, the
        // buffer can't take a new copy while mapped. Its edits are retried by the caller.
        if self.grid_rb.in_flight {
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
            let _ = self.grid_rb.take(|_| ());
        }
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.grid, 0, &self.grid_rb.buf, 0, (self.gw * self.gh * 4) as u64);
        gpu.queue.submit([enc.finish()]);
        self.grid_rb.map();
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        self.grid_rb.take(|b| bytemuck::cast_slice::<u8, u32>(b).to_vec()).expect("grid readback")
    }

    /// Blocking readback of the per-column pile heights (headless debug rendering only).
    pub fn read_heights_blocking(&self, gpu: &Gpu) -> Vec<u32> {
        let size = (self.gw * 4) as u64;
        let rb = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("heights rb"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(&self.heights, 0, &rb, 0, size);
        gpu.queue.submit([enc.finish()]);
        rb.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let v = bytemuck::cast_slice::<u8, u32>(&rb.slice(..).get_mapped_range().unwrap()).to_vec();
        v
    }

    /// Encode queued edits/ops, `steps` sim steps, the readback copies and the shading prep,
    /// then draw into `target` (the full surface) and/or `pane` (the ant colony's
    /// sub-surface), and submit. With a pane the ants are drawn only there. The caller presents.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(
        &mut self,
        gpu: &mut Gpu,
        target: Option<&wgpu::Texture>,
        pane: Option<&wgpu::Texture>,
        format: wgpu::TextureFormat,
        steps: u32,
        sp: &StepParams,
        want_grid_rb: bool,
        creature: Option<&CreatureFrame>,
    ) {
        if let Some(cf) = creature {
            gpu.queue.write_buffer(&self.rig, 0, bytemuck::bytes_of(cf.rig));
            if !cf.particles.is_empty() {
                gpu.queue.write_buffer(&self.particles, 0, bytemuck::cast_slice(cf.particles));
            }
        }
        let steps = steps.min(MAX_STEPS_PER_FRAME);
        const OFFS: [(u32, u32); 4] = [(0, 0), (1, 1), (1, 0), (0, 1)];
        self.step += steps as u64;
        let slots = steps * SLOTS_PER_STEP;
        for i in 0..slots {
            self.pass += 1;
            let s = self.pass;
            let (ox, oy) = OFFS[(s & 3) as usize];
            let k = i % SLOTS_PER_STEP;
            let p = SimParams {
                w: self.gw,
                h: self.gh,
                ox,
                oy,
                seed: (s as u32).wrapping_mul(0x9E37_79B9),
                wind: sp.wind,
                loose: sp.loose,
                slip: sp.slip,
                friction: sp.friction,
                slope: sp.slope,
                fall_only: (k < PASSES_PER_STEP && k % FULL_EVERY != 0) as u32,
                _p: 0,
            };
            gpu.queue.write_buffer(&self.sim_params, i as u64 * SLOT, bytemuck::bytes_of(&p));
        }
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        if steps > 0 {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("sim"),
                timestamp_writes: None,
            });
            let bw = (self.gw / 2 + 1).div_ceil(8);
            let bh = (self.gh / 2 + 1).div_ceil(8);
            for st in 0..steps {
                pass.set_pipeline(&gpu.sim_pipeline);
                for k in 0..PASSES_PER_STEP {
                    let slot = st * SLOTS_PER_STEP + k;
                    pass.set_bind_group(0, &self.sim_bg, &[(slot as u64 * SLOT) as u32]);
                    pass.dispatch_workgroups(bw, bh, 1);
                }
                if sp.wind != 0.0 {
                    let slot = st * SLOTS_PER_STEP + PASSES_PER_STEP;
                    pass.set_pipeline(&gpu.hop_pipeline);
                    pass.set_bind_group(0, &self.hop_bg, &[(slot as u64 * SLOT) as u32]);
                    pass.dispatch_workgroups(self.gw.div_ceil(8), self.gh.div_ceil(8), 1);
                }
                for k in 0..RELAX_ITERS {
                    let off = ((st * SLOTS_PER_STEP + PASSES_PER_STEP + 1 + k) as u64 * SLOT) as u32;
                    pass.set_bind_group(0, &self.hop_bg, &[off]);
                    pass.set_pipeline(&gpu.heights_pipeline);
                    pass.dispatch_workgroups(self.gw.div_ceil(64), 1, 1);
                    pass.set_pipeline(&gpu.relax_pipeline);
                    pass.dispatch_workgroups(self.gw.div_ceil(64), 1, 1);
                }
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
        let start_grid = want_grid_rb && !self.grid_rb.in_flight;
        if start_grid {
            enc.copy_buffer_to_buffer(&self.grid, 0, &self.grid_rb.buf, 0, (self.gw * self.gh * 4) as u64);
        }
        // Creature: suck grains near the trunk tip (only when the previous batch has been
        // collected), and read back the column heights it walks on.
        let mut start_suck = false;
        let mut start_heights = false;
        if let Some(cf) = creature {
            if let Some(s) = cf.suck.filter(|_| !self.suck_rb.in_flight) {
                let r = s.r.ceil() as i32 + 1;
                let p = SuckParams {
                    x: s.x,
                    y: s.y,
                    r: s.r,
                    max: s.max.min(MAX_SUCK),
                    w: self.gw,
                    h: self.gh,
                    x0: s.x as i32 - r,
                    y0: s.y as i32 - r,
                };
                gpu.queue.write_buffer(&self.suck_params, 0, bytemuck::bytes_of(&p));
                // Clear the whole list, not just the count: once more grains are in reach than
                // `max`, the count runs past `max` and the reader would otherwise pick up stale
                // entries from earlier sucks (phantom grains flying in from old suck spots).
                enc.clear_buffer(&self.suck_out, 0, None);
                {
                    let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("suck"), timestamp_writes: None });
                    pass.set_pipeline(&gpu.suck_pipeline);
                    pass.set_bind_group(0, &self.suck_bg, &[]);
                    let n = (2 * r + 1) as u32;
                    pass.dispatch_workgroups(n.div_ceil(8), n.div_ceil(8), 1);
                }
                enc.copy_buffer_to_buffer(&self.suck_out, 0, &self.suck_rb.buf, 0, self.suck_rb.buf.size());
                start_suck = true;
            }
            if cf.want_heights && !self.heights_rb.in_flight {
                enc.copy_buffer_to_buffer(&self.heights, 0, &self.heights_rb.buf, 0, (self.gw * 8) as u64);
                start_heights = true;
            }
        }
        // Ants: apply their cell operations, then snapshot the colony for their next tick.
        let mut start_ants = false;
        if let Some(cf) = creature {
            if let Some(v) = cf.ant_view.filter(|v| !self.ants_rb.in_flight && (v[2] * v[3]) as usize <= MAX_VIEW_CELLS) {
                let n = cf.ant_ops.len().min(MAX_OPS);
                if n > 0 {
                    gpu.queue.write_buffer(&self.ant_ops, 0, bytemuck::cast_slice(&cf.ant_ops[..n]));
                }
                let p: [u32; 8] = [n as u32, self.gw, self.gh, 0, v[0] as u32, v[1] as u32, v[2] as u32, v[3] as u32];
                gpu.queue.write_buffer(&self.cells_params, 0, bytemuck::cast_slice(&p));
                {
                    let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("ants"), timestamp_writes: None });
                    pass.set_bind_group(0, &self.cells_bg, &[]);
                    pass.set_pipeline(&gpu.ops_pipeline);
                    pass.dispatch_workgroups(1, 1, 1);
                    pass.set_pipeline(&gpu.extract_pipeline);
                    pass.dispatch_workgroups((v[2] as u32).div_ceil(8), (v[3] as u32).div_ceil(8), 1);
                }
                let bytes = ((256 + v[2] * v[3]) * 4) as u64;
                enc.copy_buffer_to_buffer(&self.cells_out, 0, &self.ants_rb.buf, 0, bytes);
                start_ants = true;
            } else if !cf.ant_ops.is_empty() {
                // Only operations (a creature putting grains back): no snapshot.
                let n = cf.ant_ops.len().min(MAX_OPS);
                gpu.queue.write_buffer(&self.ant_ops, 0, bytemuck::cast_slice(&cf.ant_ops[..n]));
                let p: [u32; 8] = [n as u32, self.gw, self.gh, 0, 0, 0, 0, 0];
                gpu.queue.write_buffer(&self.cells_params, 0, bytemuck::cast_slice(&p));
                let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("drops"), timestamp_writes: None });
                pass.set_bind_group(0, &self.cells_bg, &[]);
                pass.set_pipeline(&gpu.ops_pipeline);
                pass.dispatch_workgroups(1, 1, 1);
            }
            if !cf.ants.is_empty() {
                let n = cf.ants.len().min(MAX_ANTS_DRAWN);
                gpu.queue.write_buffer(&self.ants, 0, bytemuck::cast_slice(&cf.ants[..n]));
            }
        }
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("prep"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&gpu.prep_pipeline);
            pass.set_bind_group(0, &self.prep_bg, &[]);
            pass.dispatch_workgroups(self.gw.div_ceil(8), self.gh.div_ceil(8), 1);
        }
        let [sand, creature_pipe, particle_pipe, ant_pipe] = gpu.render_pipelines(format);
        // Ants are drawn on the full surface too: there only those outside the cut (the colony
        // pane draws its own), e.g. ants that fled out onto the open sand.
        let draws = [(target, &self.render_bg), (pane, &self.pane_bg)];
        for (tex, bgp) in draws {
            let Some(tex) = tex else { continue };
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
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
            rp.set_pipeline(&sand);
            rp.set_bind_group(0, bgp, &[]);
            rp.draw(0..3, 0..1);
            if let Some(cf) = creature {
                if cf.rig.on != 0 {
                    rp.set_pipeline(&creature_pipe);
                    rp.draw(0..6, 0..1);
                }
                if !cf.particles.is_empty() {
                    rp.set_pipeline(&particle_pipe);
                    rp.draw(0..6, 0..cf.particles.len() as u32);
                }
                if !cf.ants.is_empty() {
                    rp.set_pipeline(&ant_pipe);
                    rp.draw(0..6, 0..cf.ants.len().min(MAX_ANTS_DRAWN) as u32);
                }
            }
        }
        gpu.queue.submit([enc.finish()]);
        if start_counter {
            self.counter_rb.map();
        }
        if start_grid {
            self.grid_rb.map();
        }
        if start_suck {
            self.suck_rb.map();
        }
        if start_heights {
            self.heights_rb.map();
        }
        if start_ants {
            self.ants_rb.map();
        }
    }
}

use bytemuck::Zeroable;
use crate::colony::{AntSprite, MAX_ANTS_DRAWN, MAX_OPS, Op};

/// Largest colony snapshot (cells).
pub const MAX_VIEW_CELLS: usize = 320 * 340;
use crate::creatures::{MAX_PARTICLES, Particle, Rig, Suck};
