mod bus;
mod config;
mod gpu;
mod grid;
mod hypr;

use std::collections::HashMap;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, FrameCallbackData, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
};
use wayland_client::{
    Connection, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_pointer, wl_seat, wl_surface},
};

use bus::{Bus, BusRx, Msg};
use config::{Config, Palette};
use gpu::{Gpu, Sim};
use grid::{CellRect, Grid, Rng};
use hypr::MonState;

const BTN_LEFT: u32 = 0x110;

enum Edit {
    Obstacles,
    Carve((f32, f32), (f32, f32)),
}

struct Out {
    output: wl_output::WlOutput,
    name: String,
    layer: LayerSurface,
    width: u32,
    height: u32,
    scale: i32,
    surface: Option<wgpu::Surface<'static>>,
    format: wgpu::TextureFormat,
    sim: Option<Sim>,
    rects: Vec<CellRect>,
    fullscreen: bool,
    blanked: bool,
    /// Simulation still moving (not yet settled).
    running: bool,
    idle_steps: u32,
    edits: Vec<Edit>,
    frame_pending: bool,
    /// Something changed that needs a redraw even without a sim step.
    dirty: bool,
    last_tick: Instant,
    acc: f32,
    grains: usize,
    pressed: bool,
    last_ptr: (f64, f64),
}

struct App {
    registry: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    conn: Connection,
    pointer: Option<wl_pointer::WlPointer>,
    gpu: Option<Gpu>,
    cfg: Config,
    pal: Palette,
    outs: Vec<Out>,
    mons: HashMap<String, MonState>,
    draw: bool,
    rng: Rng,
    exit: bool,
    hypr_due: Option<Instant>,
    follow_due: Option<Instant>,
    theme_due: Option<Instant>,
}

fn to_cells(rects: &[hypr::Rect], cell: u32) -> Vec<CellRect> {
    let c = cell as i32;
    rects
        .iter()
        .map(|r| CellRect {
            x0: r.x.div_euclid(c),
            y0: r.y.div_euclid(c),
            x1: (r.x + r.w + c - 1).div_euclid(c),
            y1: (r.y + r.h + c - 1).div_euclid(c),
        })
        .collect()
}

impl App {
    fn out_idx(&self, s: &wl_surface::WlSurface) -> Option<usize> {
        self.outs.iter().position(|o| o.layer.wl_surface() == s)
    }

    fn set_input_regions(&self) {
        for o in &self.outs {
            let Ok(region) = Region::new(&self.compositor) else { continue };
            if self.draw {
                region.add(0, 0, o.width.max(1) as i32, o.height.max(1) as i32);
            }
            o.layer.wl_surface().set_input_region(Some(region.wl_region()));
            o.layer.commit();
        }
    }

    /// (Re)create the wgpu surface config and simulation after a configure.
    fn setup(&mut self, i: usize) {
        let o = &mut self.outs[i];
        if o.surface.is_none() {
            let display = raw_window_handle::RawDisplayHandle::Wayland(
                raw_window_handle::WaylandDisplayHandle::new(
                    NonNull::new(self.conn.backend().display_ptr() as *mut _).unwrap(),
                ),
            );
            let window = raw_window_handle::RawWindowHandle::Wayland(
                raw_window_handle::WaylandWindowHandle::new(
                    NonNull::new(o.layer.wl_surface().id().as_ptr() as *mut _).unwrap(),
                ),
            );
            let instance = match &self.gpu {
                Some(g) => g.instance.clone(),
                None => wgpu::Instance::new(wgpu::InstanceDescriptor {
                    backends: wgpu::Backends::VULKAN,
                    ..wgpu::InstanceDescriptor::new_without_display_handle()
                }),
            };
            let surface = unsafe {
                instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                    raw_display_handle: Some(display),
                    raw_window_handle: window,
                })
            }
            .expect("create surface");
            if self.gpu.is_none() {
                self.gpu = Some(Gpu::new(instance, &surface, &self.cfg));
            }
            o.surface = Some(surface);
        }
        let gpu = self.gpu.as_ref().unwrap();
        let surface = o.surface.as_ref().unwrap();
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| matches!(f, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm))
            .unwrap_or(caps.formats[0]);
        let alpha = if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
            wgpu::CompositeAlphaMode::PreMultiplied
        } else {
            caps.alpha_modes[0]
        };
        // Never FIFO-block when the compositor withholds frames (occluded/fullscreen).
        let present = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
            .into_iter()
            .find(|m| caps.present_modes.contains(m))
            .unwrap_or(wgpu::PresentMode::Fifo);
        o.scale = o.scale.max(1);
        o.layer.wl_surface().set_buffer_scale(o.scale);
        let pw = o.width * o.scale as u32;
        let ph = o.height * o.scale as u32;
        surface.configure(
            &gpu.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: pw,
                height: ph,
                present_mode: present,
                desired_maximum_frame_latency: 2,
                alpha_mode: alpha,
                color_space: wgpu::SurfaceColorSpace::Auto,
                view_formats: vec![],
            },
        );
        o.format = format;
        eprintln!(
            "sand-desktop: {} {}x{} scale {} format {:?} alpha {:?} present {:?}",
            o.name, o.width, o.height, o.scale, format, alpha, present
        );
        let cell = self.cfg.cell_px;
        let gw = o.width.div_ceil(cell);
        let gh = o.height.div_ceil(cell);
        if o.sim.as_ref().map(|s| (s.gw, s.gh)) != Some((gw, gh)) {
            if let Some(m) = self.mons.get(&o.name) {
                o.rects = to_cells(&m.rects, cell);
                o.fullscreen = m.fullscreen;
            }
            let g = Grid::initial(gw as i32, gh as i32, self.cfg.density, &o.rects, &mut self.rng);
            o.grains = g.grains();
            o.sim = Some(Sim::new(gpu, gw, gh, &g.data));
            o.edits.clear();
            o.running = true;
            o.idle_steps = 0;
        }
        self.wake(i);
    }

    fn update_render_params(&self, i: usize) {
        let o = &self.outs[i];
        if let (Some(gpu), Some(sim)) = (&self.gpu, &o.sim) {
            let hidden = o.fullscreen;
            sim.set_render_params(gpu, &self.cfg, &self.pal, (self.cfg.cell_px as i32 * o.scale) as f32, hidden);
        }
    }

    /// Start a frame now unless one is already scheduled by a frame callback.
    fn wake(&mut self, i: usize) {
        self.outs[i].dirty = true;
        if self.outs[i].frame_pending || self.outs[i].sim.is_none() {
            return;
        }
        if self.outs[i].fullscreen && self.outs[i].blanked {
            return;
        }
        self.outs[i].last_tick = Instant::now();
        self.outs[i].acc = 1.0; // step right away
        self.tick(i);
    }

    fn tick(&mut self, i: usize) {
        self.update_render_params(i);
        let qh = self.qh();
        let sps = self.cfg.steps_per_sec as f32;
        let repose = self.cfg.repose;
        let o = &mut self.outs[i];
        o.frame_pending = false;
        let Some(sim) = o.sim.as_mut() else { return };
        let now = Instant::now();
        let dt = now.duration_since(o.last_tick).as_secs_f32().min(0.1);
        o.last_tick = now;
        let editing = !o.edits.is_empty() || sim.grid_rb.in_flight;
        let mut steps = 0;
        if o.fullscreen {
            o.acc = 0.0;
        } else if o.running && !editing {
            o.acc += dt * sps;
            steps = (o.acc.floor() as u32).min(2);
            o.acc -= steps as f32;
        }
        let want_rb = !o.edits.is_empty() && !sim.grid_rb.in_flight && !o.fullscreen;
        let keep_going = !o.fullscreen && (o.running || editing);
        if steps == 0 && !want_rb && !o.dirty {
            // Nothing changed this vsync (sim rate < refresh rate): no redraw, just keep the
            // frame-callback clock running.
            if keep_going {
                let s = o.layer.wl_surface();
                s.frame(&qh, FrameCallbackData(s.clone()));
                s.commit();
                o.frame_pending = true;
            }
            return;
        }
        let surface = o.surface.as_ref().unwrap();
        let tex = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            other => {
                eprintln!("sand-desktop: get_current_texture: {other:?}");
                return;
            }
        };
        let gpu = self.gpu.as_mut().unwrap();
        sim.frame(gpu, &tex, o.format, steps, repose, want_rb);
        o.dirty = false;
        // Frame callbacks only while something is moving; settled or fullscreen = no callbacks.
        if keep_going {
            let s = o.layer.wl_surface();
            s.frame(&qh, FrameCallbackData(s.clone()));
            o.frame_pending = true;
        }
        o.blanked = o.fullscreen;
        gpu.queue.present(tex);
    }

    fn qh(&self) -> QueueHandle<App> {
        QH.with(|q| q.borrow().clone().unwrap())
    }

    /// Collect finished GPU readbacks: movement counter (settle detection) and grid edits.
    fn poll_readbacks(&mut self) -> bool {
        let Some(gpu) = &self.gpu else { return false };
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let settle = self.cfg.settle_steps;
        let mut any_in_flight = false;
        let mut wake = Vec::new();
        for (i, o) in self.outs.iter_mut().enumerate() {
            let Some(sim) = o.sim.as_mut() else { continue };
            let steps = sim.rb_steps;
            if let Some(moved) = sim.counter_rb.take(|b| u32::from_ne_bytes(b[..4].try_into().unwrap())) {
                if moved == 0 {
                    o.idle_steps += steps;
                    if o.idle_steps >= settle && o.running {
                        o.running = false;
                        eprintln!("sand-desktop: {} settled after {} steps", o.name, sim.step);
                    }
                } else {
                    o.idle_steps = 0;
                }
            }
            let cells = sim.grid_rb.take(|b| bytemuck::cast_slice::<u8, u32>(b).to_vec());
            if let Some(cells) = cells {
                let mut g = Grid { w: sim.gw as i32, h: sim.gh as i32, data: cells };
                let r = self.cfg.stroke_width / 2.0 / self.cfg.cell_px as f32;
                for e in o.edits.drain(..) {
                    match e {
                        Edit::Obstacles => g.apply_obstacles(&o.rects, &mut self.rng),
                        Edit::Carve(a, b) => g.carve(a, b, r, &mut self.rng),
                    }
                }
                o.grains = g.grains();
                sim.upload(gpu, &g.data);
                o.running = true;
                o.idle_steps = 0;
                wake.push(i);
            }
            any_in_flight |= sim.counter_rb.in_flight || sim.grid_rb.in_flight;
        }
        for i in wake {
            self.wake(i);
        }
        any_in_flight
    }

    fn refresh_hypr(&mut self) {
        let Ok(mons) = hypr::query() else { return };
        let mut changed = false;
        for i in 0..self.outs.len() {
            let Some(m) = mons.get(&self.outs[i].name) else { continue };
            let rects = to_cells(&m.rects, self.cfg.cell_px);
            let o = &mut self.outs[i];
            if m.fullscreen != o.fullscreen {
                eprintln!("sand-desktop: {} fullscreen={}", o.name, m.fullscreen);
                o.fullscreen = m.fullscreen;
                o.blanked = false;
                changed = true;
                if o.fullscreen {
                    // Render one transparent frame, then stop.
                    // A frame callback may never arrive while covered: blank right away.
                    o.frame_pending = false;
                }
            }
            if rects != o.rects {
                eprintln!("sand-desktop: {} windows {} -> {}", o.name, o.rects.len(), rects.len());
                o.rects = rects;
                o.edits.push(Edit::Obstacles);
                changed = true;
            }
            if changed {
                self.wake(i);
            }
        }
        self.mons = mons;
        // Keep polling at 2 Hz while geometry keeps changing (drags, resizes, animations).
        self.follow_due = changed.then(|| Instant::now() + Duration::from_millis(500));
    }

    fn handle_ctl(&mut self, cmd: &str) -> String {
        let args: Vec<&str> = cmd.split_whitespace().collect();
        match args.as_slice() {
            ["draw", mode] => {
                self.draw = match *mode {
                    "on" => true,
                    "off" => false,
                    "toggle" => !self.draw,
                    _ => return "error: draw on|off|toggle\n".into(),
                };
                self.set_input_regions();
                format!("draw {}\n", if self.draw { "on" } else { "off" })
            }
            ["carve", x1, y1, x2, y2] => {
                let p: Vec<f32> = [x1, y1, x2, y2].iter().filter_map(|s| s.parse().ok()).collect();
                if p.len() != 4 {
                    return "error: carve x1 y1 x2 y2\n".into();
                }
                if self.outs.is_empty() {
                    return "error: no outputs\n".into();
                }
                let c = self.cfg.cell_px as f32;
                self.outs[0].edits.push(Edit::Carve((p[0] / c, p[1] / c), (p[2] / c, p[3] / c)));
                self.wake(0);
                "ok\n".into()
            }
            ["status"] => {
                let mut s = format!("draw {}\n", if self.draw { "on" } else { "off" });
                for o in &self.outs {
                    let (gw, gh, step) = o.sim.as_ref().map_or((0, 0, 0), |s| (s.gw, s.gh, s.step));
                    s += &format!(
                        "{}: {}x{} grid {}x{} cell {}px state {} windows {} grains {} steps {}\n",
                        o.name,
                        o.width,
                        o.height,
                        gw,
                        gh,
                        self.cfg.cell_px,
                        if o.fullscreen {
                            "hidden(fullscreen)"
                        } else if o.running || !o.edits.is_empty() {
                            "active"
                        } else {
                            "idle"
                        },
                        o.rects.len(),
                        o.grains,
                        step
                    );
                }
                s
            }
            ["quit"] => {
                self.exit = true;
                "bye\n".into()
            }
            _ => "error: commands: draw on|off|toggle, carve x1 y1 x2 y2, status, quit\n".into(),
        }
    }

    fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Hypr => {
                if self.hypr_due.is_none() {
                    self.hypr_due = Some(Instant::now() + Duration::from_millis(40));
                }
            }
            Msg::Theme => {
                self.theme_due = Some(Instant::now() + Duration::from_millis(200));
            }
            Msg::Ctl(cmd, reply) => {
                let r = self.handle_ctl(&cmd);
                let _ = reply.send(r);
            }
        }
    }

    fn timers(&mut self) {
        let now = Instant::now();
        if self.hypr_due.is_some_and(|t| t <= now) {
            self.hypr_due = None;
            self.refresh_hypr();
            // One follow-up to catch the final geometry after open/close animations.
            if self.follow_due.is_none() {
                self.follow_due = Some(now + Duration::from_millis(500));
            }
        } else if self.follow_due.is_some_and(|t| t <= now) {
            self.follow_due = None;
            self.refresh_hypr();
        }
        if self.theme_due.is_some_and(|t| t <= now) {
            self.theme_due = None;
            self.pal = Palette::load();
            eprintln!("sand-desktop: theme reloaded");
            for i in 0..self.outs.len() {
                if !self.outs[i].fullscreen {
                    self.wake(i);
                }
            }
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        [self.hypr_due, self.follow_due, self.theme_due].into_iter().flatten().min()
    }
}

thread_local! {
    static QH: std::cell::RefCell<Option<QueueHandle<App>>> = const { std::cell::RefCell::new(None) };
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &wl_surface::WlSurface, f: i32) {
        if let Some(i) = self.out_idx(s) {
            if self.outs[i].scale != f {
                self.outs[i].scale = f;
                if self.outs[i].width > 0 {
                    self.setup(i);
                }
            }
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &wl_surface::WlSurface, _: u32) {
        if let Some(i) = self.out_idx(s) {
            self.outs[i].frame_pending = false;
            if !(self.outs[i].fullscreen && self.outs[i].blanked) {
                self.tick(i);
            }
        }
    }
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let info = self.output_state.info(&output);
        let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_default();
        let scale = info.as_ref().map_or(1, |i| i.scale_factor);
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(qh, surface, Layer::Bottom, Some("sand-desktop"), Some(&output));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(0, 0);
        if let Ok(region) = Region::new(&self.compositor) {
            layer.wl_surface().set_input_region(Some(region.wl_region()));
        }
        layer.commit();
        eprintln!("sand-desktop: output {name}");
        self.outs.push(Out {
            output,
            name,
            layer,
            width: 0,
            height: 0,
            scale,
            surface: None,
            format: wgpu::TextureFormat::Bgra8Unorm,
            sim: None,
            rects: Vec::new(),
            fullscreen: false,
            blanked: false,
            running: true,
            idle_steps: 0,
            edits: Vec::new(),
            frame_pending: false,
            dirty: true,
            last_tick: Instant::now(),
            acc: 0.0,
            grains: 0,
            pressed: false,
            last_ptr: (0.0, 0.0),
        });
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if let Some(i) = self.outs.iter().position(|o| o.output == output) {
            let mut o = self.outs.remove(i);
            o.sim = None;
            o.surface = None;
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(i) = self.outs.iter().position(|o| &o.layer == layer) {
            let mut o = self.outs.remove(i);
            o.sim = None;
            o.surface = None;
        }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, cfg: LayerSurfaceConfigure, _: u32) {
        let Some(i) = self.outs.iter().position(|o| &o.layer == layer) else { return };
        let (w, h) = cfg.new_size;
        if w == 0 || h == 0 {
            return;
        }
        let o = &mut self.outs[i];
        if o.width != w || o.height != h || o.surface.is_none() {
            o.width = w;
            o.height = h;
            self.setup(i);
            self.set_input_regions();
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer {
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        let c = self.cfg.cell_px as f64;
        for e in events {
            let Some(i) = self.out_idx(&e.surface) else { continue };
            if !self.draw {
                continue;
            }
            let o = &mut self.outs[i];
            let p = e.position;
            match e.kind {
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
                    o.pressed = true;
                    o.last_ptr = p;
                    o.edits.push(Edit::Carve(((p.0 / c) as f32, (p.1 / c) as f32), ((p.0 / c) as f32, (p.1 / c) as f32)));
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } | PointerEventKind::Leave { .. } => {
                    o.pressed = false;
                }
                PointerEventKind::Motion { .. } if o.pressed => {
                    let a = o.last_ptr;
                    if (a.0 - p.0).abs() + (a.1 - p.1).abs() < 2.0 {
                        continue;
                    }
                    o.last_ptr = p;
                    o.edits.push(Edit::Carve(((a.0 / c) as f32, (a.1 / c) as f32), ((p.0 / c) as f32, (p.1 / c) as f32)));
                }
                _ => continue,
            }
            self.wake(i);
        }
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_registry!(App);
smithay_client_toolkit::delegate_dispatch2!(App);

fn run() -> i32 {
    let (bus, rx): (Bus, BusRx) = bus::bus();
    if let Err(e) = bus::spawn_ctl(bus.clone()) {
        eprintln!("sand-desktop: {e}");
        return 1;
    }
    let conn = Connection::connect_to_env().expect("wayland connect");
    let (globals, mut queue) = registry_queue_init::<App>(&conn).expect("registry");
    let qh = queue.handle();
    QH.with(|q| *q.borrow_mut() = Some(qh.clone()));
    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1");
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let mut app = App {
        registry: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        compositor,
        layer_shell,
        conn: conn.clone(),
        pointer: None,
        gpu: None,
        cfg: Config::load(),
        pal: Palette::load(),
        outs: Vec::new(),
        mons: hypr::query().unwrap_or_default(),
        draw: false,
        rng: Rng::new(seed),
        exit: false,
        hypr_due: None,
        follow_due: None,
        theme_due: None,
    };
    eprintln!("sand-desktop: config {:?}", app.cfg);
    hypr::spawn_events(bus.clone());
    bus::spawn_theme(bus.clone(), config::theme_dir());

    let wl_fd = {
        use std::os::fd::AsRawFd;
        conn.backend().poll_fd().as_raw_fd()
    };
    while !app.exit {
        if queue.dispatch_pending(&mut app).is_err() {
            break;
        }
        let _ = queue.flush();
        let in_flight = app.poll_readbacks();
        let _ = queue.flush();
        let mut timeout: i32 = match app.next_deadline() {
            Some(t) => t.saturating_duration_since(Instant::now()).as_millis().min(60_000) as i32,
            None => -1,
        };
        if in_flight {
            timeout = if timeout < 0 { 4 } else { timeout.min(4) };
        }
        let guard = queue.prepare_read();
        let mut fds = [
            libc::pollfd { fd: wl_fd, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: rx.fd(), events: libc::POLLIN, revents: 0 },
        ];
        let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
        if let Some(g) = guard {
            if n > 0 && fds[0].revents & libc::POLLIN != 0 {
                if g.read().is_err() {
                    break;
                }
            }
        }
        if fds[0].revents & (libc::POLLHUP | libc::POLLERR) != 0 {
            eprintln!("sand-desktop: wayland connection closed");
            break;
        }
        if fds[1].revents & libc::POLLIN != 0 {
            rx.drain_wake();
        }
        while let Ok(m) = rx.rx.try_recv() {
            app.handle_msg(m);
        }
        app.timers();
    }
    let _ = std::fs::remove_file(bus::ctl_path());
    for o in &mut app.outs {
        o.sim = None;
        o.surface = None;
    }
    0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("ctl") => bus::ctl_client(&args[1..]),
        None | Some("run") => run(),
        _ => {
            eprintln!(
                "usage: sand-desktop [run]\n       sand-desktop ctl draw on|off|toggle | carve x1 y1 x2 y2 | status | quit"
            );
            2
        }
    };
    std::process::exit(code);
}
