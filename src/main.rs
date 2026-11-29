mod bus;
mod debug;
mod capture;
mod config;
mod gpu;
mod grid;
mod hypr;
mod creatures;
mod colony;
mod persist;
mod quiet;
mod sand;
mod service;
mod validate;

use std::collections::{HashMap, HashSet, VecDeque};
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
    shm::{Shm, ShmHandler},
    subcompositor::SubcompositorState,
    seat::pointer::cursor_shape::CursorShapeManager,
};
use wayland_client::{
    Connection, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_pointer, wl_seat, wl_subsurface::WlSubsurface, wl_surface},
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1};
use quiet::QuietChecker;

use bus::{Bus, BusRx, Msg};
use capture::{CaptureHandler, Capturer, Image, Pending, Purpose};
use config::{Config, Palette, VisitorStyle};
use gpu::{CreatureFrame, Gpu, Sim, StepParams};
use creatures::{Env, Particle, PoseClock, Rig, Zoo};
use colony::{AntSprite, Colony, MAX_OPS, Op, View};
use grid::{Grid, Rng};
use hypr::MonState;

const BTN_LEFT: u32 = 0x110;
/// Dissolve: the window crumbles bottom-up in clumps, in this many bands, this far apart.
const DISSOLVE_BANDS: usize = 20;
const DISSOLVE_BAND_GAP: Duration = Duration::from_millis(45);
/// Focus-out snapshots of the same window are at least this far apart.
const CACHE_MIN_AGE: Duration = Duration::from_millis(2500);
const CACHE_MAX: usize = 16;
/// Window geometry polling while it may be changing (drags, animations).
const TRACK_PERIOD: Duration = Duration::from_millis(33);
const TRACK_STABLE: Duration = Duration::from_millis(500);

enum Edit {
    Carve((f32, f32), (f32, f32)),
    Pour(f32, f32, usize),
    /// Dissolved window grains (cell coords, value), the window centre, and the ghost band
    /// they replace (its image stops being drawn once they land).
    Insert(Vec<(i32, i32, u32)>, (f32, f32), u32),
    /// Disturbance: unpack the damp tunnel walls in a rect (cells) so they collapse.
    Unpack([i32; 4]),
    /// Write the grid (and colony) to disk.
    Save,
}

/// Saves at most this often while something changed (plus one on exit).
const SAVE_EVERY: Duration = Duration::from_secs(300);

static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// SIGTERM/SIGINT: interrupt poll() and leave the loop, saving on the way out.
extern "C" fn on_term(_: libc::c_int) {
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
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
    /// Slippery window rects in cells, bottom to top.
    wins: Vec<[i32; 4]>,
    fullscreen: bool,
    blanked: bool,
    /// Simulation still moving (not yet settled).
    running: bool,
    idle_steps: u32,
    /// Steps of wind left; decays to zero so the field can settle.
    wind_left: u32,
    /// Last event that set things in motion (for the settle guarantee).
    last_event: Instant,
    edits: Vec<Edit>,
    frame_pending: bool,
    /// Something changed that needs a redraw even without a sim step.
    dirty: bool,
    last_tick: Instant,
    acc: f32,
    grains: usize,
    /// Visiting creature (the elephant) and what it needs per frame.
    zoo: Zoo,
    heights: Vec<u32>,
    colored: Vec<u32>,
    rig: Rig,
    /// Holds the shown pose between `visitor_fps` steps (every style but smooth).
    pose: PoseClock,
    parts: Vec<Particle>,
    /// Ant colony and its tick plumbing.
    colony: Option<Colony>,
    ant_view: Vec<u32>,
    ant_rect: [i32; 4],
    ant_ops: Vec<Op>,
    ant_sprites: Vec<AntSprite>,
    /// Ops queued for the next frame / submitted and awaiting results.
    ant_req: bool,
    ant_wait: bool,
    ant_next: Instant,
    ant_awake_until: Instant,
    ant_sleep_until: Option<Instant>,
    /// Waiting for column heights to found a colony.
    ant_found: bool,
    /// The elephant's trunk already shook the colony this visit.
    colony_shaken: bool,
    save_dirty: bool,
    last_save: Instant,
    /// Dissolve ghost bands: drawn while above `ghost_t`; `ghost_next` is the last one handed out.
    ghost_t: u32,
    ghost_next: u32,
    pressed: bool,
    last_ptr: (f64, f64),
    /// The ant colony's own sub-surface: ant frames redraw (and damage) only its rect.
    pane: Option<Pane>,
    pane_dirty: bool,
    /// Input region (logical px) over a creature that can be petted.
    pet_region: Option<[i32; 4]>,
    /// Grains creatures put back, waiting for the GPU (at most MAX_OPS per frame).
    drop_ops: Vec<Op>,
}

struct Pane {
    /// Dropped before the Wayland objects (the swapchain must go first).
    surface: Option<wgpu::Surface<'static>>,
    wl: wl_surface::WlSurface,
    sub: WlSubsurface,
    /// Cells covered (x0 y0 x1 y1).
    rect: [i32; 4],
    /// Pixel origin and size, for the shader.
    view: [f32; 4],
    /// A frame callback (the ant probe) is outstanding since `sent`.
    pending: bool,
    sent: Instant,
}

impl Pane {
    /// Whether the compositor is showing it (frame callbacks come back).
    fn presenting(&self) -> bool {
        !(self.pending && self.sent.elapsed() > Duration::from_secs(1))
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.surface = None;
        self.sub.destroy();
        self.wl.destroy();
    }
}

struct Dissolve {
    out: usize,
    bands: VecDeque<Vec<(i32, i32, u32)>>,
    centre: (f32, f32),
    /// Ghost band of the next release.
    band: u32,
    next_at: Instant,
}

struct App {
    registry: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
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
    poll_due: Option<Instant>,
    track_until: Option<Instant>,
    theme_due: Option<Instant>,
    /// Ants on (config `ants`, toggled by `ctl ants on|off`).
    ants_on: bool,
    capturer: Capturer,
    subcompositor: Option<SubcompositorState>,
    /// Focus-out snapshots for windows closed some other way than `ctl dissolve`.
    cache: HashMap<u64, (Instant, Image)>,
    /// Windows being dissolved by `ctl dissolve` (no longer slippery; their close is ours).
    dissolving: HashSet<u64>,
    dissolves: Vec<Dissolve>,
    active: u64,
    /// Last known geometry of every visible window: output name and surface-relative rect.
    known: HashMap<u64, (String, hypr::Rect)>,
    /// Game / busy-GPU detection; spontaneous activity waits while it says quiet.
    quiet: QuietChecker,
    /// The quiet verdict last acted on.
    quiet_now: Option<String>,
    last_quiet_req: Instant,
    /// Next surprise visit per registered creature (Poisson), and one waiting for a quiet check.
    next_visit: Vec<(&'static str, Instant)>,
    pending_visit: Option<&'static str>,
    /// The automatic elephant was deferred because of a game.
    elephant_deferred: bool,
    cursor_shape: Option<CursorShapeManager>,
    cursor_dev: Option<WpCursorShapeDeviceV1>,
}

/// The layer the sand lives on: above normal windows, or under them (behind_windows).
fn layer_for(behind: bool) -> Layer {
    if behind { Layer::Bottom } else { Layer::Top }
}

/// Window rects as glass (cells), or none when the sand is drawn behind the windows.
fn to_cells(rects: &[hypr::Rect], cell: u32, skip: &HashSet<u64>, behind: bool) -> Vec<[i32; 4]> {
    if behind {
        return Vec::new();
    }
    let c = cell as i32;
    rects
        .iter()
        .filter(|r| !skip.contains(&r.addr))
        .map(|r| {
            [
                r.x.div_euclid(c),
                r.y.div_euclid(c),
                (r.x + r.w + c - 1).div_euclid(c),
                (r.y + r.h + c - 1).div_euclid(c),
            ]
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
            } else if let Some(r) = o.pet_region {
                region.add(r[0], r[1], r[2] - r[0], r[3] - r[1]);
            }
            o.layer.wl_surface().set_input_region(Some(region.wl_region()));
            o.layer.commit();
        }
    }

    /// While a pettable creature is on screen the input region is its tight bounding box
    /// (updated as it moves); otherwise empty (or everything in draw mode).
    fn update_pet_region(&mut self, i: usize) {
        let o = &self.outs[i];
        let sc = o.scale.max(1) as f32;
        let want = o.zoo.hitbox().map(|b| [(b[0] / sc).floor() as i32, (b[1] / sc).floor() as i32, (b[2] / sc).ceil() as i32, (b[3] / sc).ceil() as i32]);
        let moved = match (want, o.pet_region) {
            (Some(a), Some(b)) => (0..4).any(|k| (a[k] - b[k]).abs() > 2),
            (None, None) => false,
            _ => true,
        };
        if moved {
            if want.is_none() || o.pet_region.is_none() {
                eprintln!("sand-desktop: input region {}", want.map_or("cleared".to_string(), |r| format!("set to pug {r:?}")));
            }
            self.outs[i].pet_region = want;
            self.set_input_regions();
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
                self.gpu = Some(Gpu::new(instance, Some(&surface), &self.cfg.adapter));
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
        surface.configure(
            &gpu.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format,
                width: o.width * o.scale as u32,
                height: o.height * o.scale as u32,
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
            let cells = if let Some(old) = o.sim.as_mut() {
                // The surface changed size while running (the bar hides in fullscreen, an
                // output reconfigures): keep the live sand, read back from the GPU, aligned
                // to the bottom. The disk copy is only for startup; it may be older.
                let (ow, oh) = (old.gw as usize, old.gh as usize);
                let src = old.read_grid_blocking(gpu);
                let (nw, nh) = (gw as usize, gh as usize);
                let mut cells = vec![0u32; nw * nh];
                for y in 0..nh.min(oh) {
                    let (sy, dy) = (oh - 1 - y, nh - 1 - y);
                    let n = nw.min(ow);
                    cells[dy * nw..dy * nw + n].copy_from_slice(&src[sy * ow..sy * ow + n]);
                }
                eprintln!("sand-desktop: {} resized {ow}x{oh} -> {nw}x{nh} cells; sand carried over", o.name);
                // Colony coordinates no longer line up; the ants will found a new one.
                o.colony = None;
                cells
            } else {
                match persist::load(&o.name, gw, gh) {
                    Some((cells, colony)) => {
                        eprintln!("sand-desktop: restored the sand{} from disk", if colony.is_some() { " and the ant colony" } else { "" });
                        o.colony = colony;
                        if let Some(c) = &o.colony {
                            o.ant_rect = [c.x0, c.y0, c.w, c.h];
                        }
                        cells
                    }
                    None => {
                        o.colony = None;
                        Grid::initial(gw as i32, gh as i32, self.cfg.density, self.cfg.wind, &mut self.rng).data
                    }
                }
            };
            o.grains = cells.iter().filter(|&&v| v != 0).count();
            let sim = Sim::new(gpu, gw, gh, &cells);
            o.ant_view.clear();
            o.ant_wait = false;
            o.ant_req = false;
            o.ant_awake_until = Instant::now() + Duration::from_secs_f32(self.cfg.ants_awake_secs);
            if let Some(m) = self.mons.get(&o.name) {
                o.wins = to_cells(&m.rects, cell, &self.dissolving, self.cfg.behind_windows);
                o.fullscreen = m.fullscreen;
            }
            sim.set_windows(gpu, &o.wins);
            o.sim = Some(sim);
            o.edits.clear();
            o.ghost_t = 0;
            o.ghost_next = 0;
            o.running = true;
            o.idle_steps = 0;
            o.wind_left = self.cfg.wind_steps;
        }
        self.wake(i);
    }

    fn update_render_params(&self, i: usize) {
        let o = &self.outs[i];
        if let (Some(gpu), Some(sim)) = (&self.gpu, &o.sim) {
            sim.set_render_params(gpu, &self.cfg, &self.pal, (self.cfg.cell_px as i32 * o.scale) as f32, o.fullscreen);
        }
    }

    /// Start a frame now unless one is already scheduled by a frame callback.
    fn wake(&mut self, i: usize) {
        self.outs[i].dirty = true;
        // A frame callback can be withheld indefinitely (display off, surface occluded); an
        // event more than a second later starts a fresh frame instead of waiting on it.
        let stale = self.outs[i].last_tick.elapsed() > Duration::from_secs(1);
        if (self.outs[i].frame_pending && !stale) || self.outs[i].sim.is_none() {
            return;
        }
        if self.outs[i].fullscreen && self.outs[i].blanked {
            return;
        }
        self.outs[i].last_tick = Instant::now();
        self.outs[i].acc = 1.0; // step right away
        self.tick(i);
    }

    /// Something happened: blow some wind and run the sim until everything settles again.
    fn gust(&mut self, i: usize) {
        let o = &mut self.outs[i];
        o.wind_left = self.cfg.wind_steps;
        o.last_event = Instant::now();
        o.running = true;
        o.idle_steps = 0;
        self.wake(i);
    }

    fn tick(&mut self, i: usize) {
        self.update_render_params(i);
        self.sync_pane(i);
        self.update_pet_region(i);
        let qh = self.qh();
        let sps = self.cfg.steps_per_sec as f32;
        let (wind_cfg, wind_steps) = (self.cfg.wind, self.cfg.wind_steps.max(1));
        let (loose, slip) = (self.cfg.loose, self.cfg.window_slip);
        let slope = self.cfg.repose_deg.to_radians().tan();
        let max_active = self.cfg.max_active_secs;
        let cell_px = self.cfg.cell_px as f32;
        let o = &mut self.outs[i];
        o.frame_pending = false;
        let Some(sim) = o.sim.as_mut() else { return };
        let now = Instant::now();
        let dt = now.duration_since(o.last_tick).as_secs_f32().min(0.1);
        o.last_tick = now;
        let editing = !o.edits.is_empty() || sim.grid_rb.in_flight;
        // Settle guarantee: once activity has outlasted max_active_secs since the last event,
        // friction ramps from 0 to 1 over 5 s, damping all sideways motion; at 1 the field is
        // declared at rest.
        let friction = ((o.last_event.elapsed().as_secs_f32() - max_active) / 5.0).clamp(0.0, 1.0);
        if friction >= 1.0 && !editing && (o.running || o.wind_left > 0) {
            o.running = false;
            o.wind_left = 0;
            eprintln!("sand-desktop: {} forced to rest after {:.0} s of activity", o.name, max_active + 5.0);
        }
        // A visiting creature: it vanishes in fullscreen; otherwise it keeps the sim awake.
        if o.fullscreen && o.zoo.active() {
            o.zoo.vanish();
        }
        let mut suck = None;
        let had_creature = o.zoo.active() || o.rig.on != 0;
        if o.zoo.active() {
            let sc = o.scale as f32;
            let env = Env {
                heights: &o.heights,
                colored: &o.colored,
                cell: cell_px * sc,
                w_px: o.width as f32 * sc,
                h_px: o.height as f32 * sc,
            };
            suck = o.zoo.update(dt, &env, &mut self.rng);
            // A cat poop draws the beetle: a visit 20-90 s later (the usual visit rules apply
            // when it is due). `beetle_poop_bonus = false` turns it off.
            let bonus = self.cfg.raw.get("beetle_poop_bonus").and_then(|v| v.as_bool()).unwrap_or(true);
            if std::mem::take(&mut o.zoo.poop_news) && bonus {
                let at = now + Duration::from_secs_f32(20.0 + 70.0 * self.rng.f());
                self.next_visit.retain(|(n, t)| *n != "beetle" || *t < at);
                if !self.next_visit.iter().any(|(n, _)| *n == "beetle") {
                    self.next_visit.push(("beetle", at));
                }
                eprintln!("sand-desktop: the cat pooped; a beetle may come in {:.0} s", (at - now).as_secs_f32());
            }
            o.running = true;
            o.last_event = now;
            o.dirty = true;
            // Grains a creature puts back (sneezes, digging) and its footprints: GPU cell ops.
            let c = cell_px * sc;
            o.drop_ops.extend(o.zoo.ops(c));
        }
        if !o.drop_ops.is_empty() {
            o.dirty = true;
            o.running = true;
        }
        if had_creature {
            let mut fresh: Rig = bytemuck::Zeroable::zeroed();
            o.zoo.draw(&mut fresh, &mut o.parts, &self.pal);
            if o.pose.step(PoseClock::fps(&self.cfg), dt, &fresh, &o.rig) {
                o.rig = fresh;
            }
            o.dirty = true;
        }
        let mut steps = 0;
        if o.fullscreen {
            o.acc = 0.0;
        } else if (o.running || o.wind_left > 0) && !editing {
            o.acc += dt * sps;
            steps = (o.acc.floor() as u32).min(2);
            o.acc -= steps as f32;
        }
        let want_rb = !o.edits.is_empty() && !sim.grid_rb.in_flight && !o.fullscreen;
        let keep_going = !o.fullscreen && (o.running || editing || o.wind_left > 0 || o.zoo.active());
        let main_needed = steps > 0 || want_rb || o.dirty;
        let pane_needed = o.pane.is_some() && (main_needed || o.pane_dirty);
        if !main_needed && !pane_needed {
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
        let acquire = |s: &wgpu::Surface| match s.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => Some(t),
            other => {
                eprintln!("sand-desktop: get_current_texture: {other:?}");
                None
            }
        };
        let tex = if main_needed {
            match acquire(o.surface.as_ref().unwrap()) {
                Some(t) => Some(t),
                None => return,
            }
        } else {
            None
        };
        let pane_tex = if pane_needed { o.pane.as_ref().and_then(|p| p.surface.as_ref()).and_then(acquire) } else { None };
        let wind = wind_cfg * o.wind_left as f32 / wind_steps as f32;
        o.wind_left = o.wind_left.saturating_sub(steps);
        let gpu = self.gpu.as_mut().unwrap();
        let cell_phys = cell_px * o.scale as f32;
        o.ant_sprites.clear();
        if self.ants_on {
            if let Some(c) = &o.colony {
                o.ant_sprites = c.sprites(cell_phys, 9.4 * self.cfg.ant_scale * o.scale as f32);
            }
        }
        sim.set_colony_rect(gpu, o.colony.as_ref().map(|c| c.rect()));
        let (w_px, h_px) = ((o.width * o.scale as u32) as f32, (o.height * o.scale as u32) as f32);
        sim.set_main_view(gpu, w_px, h_px, o.pane.as_ref().map(|p| p.rect));
        if let Some(p) = &o.pane {
            sim.set_pane_view(gpu, p.view);
        }
        let ant_view = o.ant_req.then_some(o.ant_rect);
        // Ant ops first (their results are read back by index), then drops.
        let mut ops: Vec<Op> = if o.ant_req { o.ant_ops.clone() } else { Vec::new() };
        let room = MAX_OPS.saturating_sub(ops.len()).min(o.drop_ops.len());
        ops.extend(o.drop_ops.drain(..room));
        let cf = CreatureFrame {
            rig: &o.rig,
            particles: &o.parts,
            suck,
            want_heights: o.zoo.active() || o.ant_found,
            ants: &o.ant_sprites,
            ant_ops: &ops,
            ant_view,
        };
        if o.ant_req {
            o.ant_req = false;
            o.ant_wait = true;
        }
        let sp = StepParams { wind, loose, slip, friction, slope };
        sim.frame(gpu, tex.as_ref().map(|t| &t.texture), pane_tex.as_ref().map(|t| &t.texture), o.format, steps, &sp, want_rb, Some(&cf));
        o.pane_dirty = false;
        if let Some(tex) = tex {
            o.dirty = false;
            // Frame callbacks only while something is moving; settled or fullscreen = no
            // callbacks. Without a pane an ant frame asks for one too, as a probe: if it never
            // comes back, the compositor is not showing us (locked, display off) and the ants stop.
            if keep_going || (ant_view.is_some() && o.pane.is_none()) {
                let s = o.layer.wl_surface();
                s.frame(&qh, FrameCallbackData(s.clone()));
                o.frame_pending = true;
            }
            o.blanked = o.fullscreen;
            gpu.queue.present(tex);
        }
        if let (Some(t), Some(p)) = (pane_tex, o.pane.as_mut()) {
            // The pane's own probe; only its small rect is damaged on screen.
            if ant_view.is_some() && !p.pending {
                p.wl.frame(&qh, FrameCallbackData(p.wl.clone()));
                p.pending = true;
                p.sent = Instant::now();
            }
            gpu.queue.present(t);
        }
    }

    /// Keep the ant colony's sub-surface in step with the colony: create it when a colony
    /// exists (and we are visible), drop it in fullscreen or without a colony. Its creation
    /// or removal redraws the full surface (which leaves the pane's rect to it).
    fn sync_pane(&mut self, i: usize) {
        let cell = self.cfg.cell_px as i32;
        let o = &self.outs[i];
        let want = match (&o.colony, &o.sim, &self.subcompositor) {
            (Some(c), Some(sim), Some(_)) if !o.fullscreen => {
                let m = 10;
                let r = c.rect();
                Some([(r[0] - m).max(0), (r[1] - m).max(0), (r[2] + m).min(sim.gw as i32), (r[3] + m).min(sim.gh as i32)])
            }
            _ => None,
        };
        if want == o.pane.as_ref().map(|p| p.rect) {
            return;
        }
        self.outs[i].pane = None;
        self.outs[i].dirty = true;
        let Some(r) = want else { return };
        let (Some(sub), Some(gpu)) = (&self.subcompositor, &self.gpu) else { return };
        let qh = self.qh();
        let o = &mut self.outs[i];
        let (sub_s, wl) = sub.create_subsurface(o.layer.wl_surface().clone(), &qh);
        sub_s.set_position(r[0] * cell, r[1] * cell);
        sub_s.set_desync();
        if let Ok(region) = Region::new(&self.compositor) {
            wl.set_input_region(Some(region.wl_region()));
        }
        wl.set_buffer_scale(o.scale);
        let display = raw_window_handle::RawDisplayHandle::Wayland(raw_window_handle::WaylandDisplayHandle::new(
            NonNull::new(self.conn.backend().display_ptr() as *mut _).unwrap(),
        ));
        let window = raw_window_handle::RawWindowHandle::Wayland(raw_window_handle::WaylandWindowHandle::new(
            NonNull::new(wl.id().as_ptr() as *mut _).unwrap(),
        ));
        let surface = match unsafe {
            gpu.instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle { raw_display_handle: Some(display), raw_window_handle: window })
        } {
            Ok(s) => s,
            Err(e) => {
                eprintln!("sand-desktop: colony pane surface: {e}");
                sub_s.destroy();
                wl.destroy();
                return;
            }
        };
        let caps = surface.get_capabilities(&gpu.adapter);
        let sc = o.scale;
        let (w, h) = (((r[2] - r[0]) * cell * sc) as u32, ((r[3] - r[1]) * cell * sc) as u32);
        surface.configure(
            &gpu.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: o.format,
                width: w,
                height: h,
                present_mode: if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) { wgpu::PresentMode::Mailbox } else { caps.present_modes[0] },
                desired_maximum_frame_latency: 2,
                alpha_mode: if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::PreMultiplied) { wgpu::CompositeAlphaMode::PreMultiplied } else { caps.alpha_modes[0] },
                color_space: wgpu::SurfaceColorSpace::Auto,
                view_formats: vec![],
            },
        );
        let px = (cell * sc) as f32;
        eprintln!("sand-desktop: {} colony pane {}x{} px at {},{}", o.name, w, h, r[0] * cell, r[1] * cell);
        o.pane = Some(Pane {
            surface: Some(surface),
            wl,
            sub: sub_s,
            rect: r,
            view: [r[0] as f32 * px, r[1] as f32 * px, w as f32, h as f32],
            pending: false,
            sent: Instant::now(),
        });
        o.pane_dirty = true;
    }

    fn qh(&self) -> QueueHandle<App> {
        QH.with(|q| q.borrow().clone().unwrap())
    }

    /// Collect finished GPU readbacks: movement counter (settle detection) and grid edits.
    fn poll_readbacks(&mut self) -> bool {
        let Some(gpu) = &self.gpu else { return false };
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let settle = self.cfg.settle_steps;
        let max_grains = self.cfg.max_grains;
        let auto = self.cfg.elephant_auto;
        // With the elephant on duty the total may overshoot the cap a little; it eats the excess.
        let hard_cap = if auto { max_grains + max_grains * 3 / 10 } else { max_grains };
        let cell_px = self.cfg.cell_px as f32;
        let mut any_in_flight = false;
        let mut wake = Vec::new();
        for (i, o) in self.outs.iter_mut().enumerate() {
            let Some(sim) = o.sim.as_mut() else { continue };
            let steps = sim.rb_steps;
            if let Some(moved) = sim.counter_rb.take(|b| u32::from_ne_bytes(b[..4].try_into().unwrap())) {
                if moved == 0 && o.wind_left == 0 {
                    o.idle_steps += steps;
                    if o.idle_steps >= settle && o.running {
                        o.running = false;
                        // Something moved since the last save: the 5-minute save picks it up.
                        o.save_dirty = true;
                        if !o.zoo.active() {
                            eprintln!("sand-desktop: {} settled after {} steps", o.name, sim.step);
                        }
                    }
                } else {
                    o.idle_steps = 0;
                }
            }
            let sc = o.scale as f32;
            if let Some(items) = sim.suck_rb.take(|b| {
                let n = u32::from_ne_bytes(b[..4].try_into().unwrap()).min(gpu::MAX_SUCK) as usize;
                let v: &[u32] = bytemuck::cast_slice(&b[16..16 + n * 16]);
                v.chunks_exact(4).filter(|c| c[3] == 1).map(|c| [c[0], c[1], c[2], c[3]]).collect::<Vec<_>>()
            }) {
                o.grains = o.grains.saturating_sub(items.len());
                o.zoo.sucked(&items, cell_px * sc, &mut self.rng);
            }
            if let Some((res, view)) = sim.ants_rb.take(|b| {
                let v: &[u32] = bytemuck::cast_slice(b);
                let n = (o.ant_rect[2] * o.ant_rect[3]) as usize;
                (v[..256].to_vec(), v[256..256 + n].to_vec())
            }) {
                o.ant_wait = false;
                if let Some(c) = o.colony.as_mut() {
                    c.results(&o.ant_ops, &res);
                }
                if !o.ant_ops.is_empty() {
                    o.save_dirty = true;
                }
                o.ant_ops.clear();
                o.ant_view = view;
            }
            if let Some(h) = sim.heights_rb.take(|b| bytemuck::cast_slice::<u8, u32>(b).to_vec()) {
                let gw = sim.gw as usize;
                o.heights = h[..gw].to_vec();
                o.colored = h[gw..].to_vec();
            }
            let cells = sim.grid_rb.take(|b| bytemuck::cast_slice::<u8, u32>(b).to_vec());
            if let Some(cells) = cells {
                let mut g = Grid { w: sim.gw as i32, h: sim.gh as i32, data: cells };
                let mut count = g.grains();
                let r = self.cfg.stroke_width / 2.0 / self.cfg.cell_px as f32;
                let mut changed = false;
                let mut save = false;
                let crect = o.colony.as_ref().map(|c| [c.x0, c.y0, c.x0 + c.w, c.y0 + c.h]);
                let near = |x: f32, y: f32| crect.is_some_and(|r| x >= (r[0] - 40) as f32 && x < (r[2] + 40) as f32 && y >= (r[1] - 80) as f32 && y < r[3] as f32);
                let mut shake = false;
                let mut ghost_t = o.ghost_t;
                for e in o.edits.drain(..) {
                    if !matches!(e, Edit::Save) {
                        changed = true;
                    }
                    match e {
                        Edit::Carve(a, b) => {
                            shake |= near(a.0, a.1) || near(b.0, b.1);
                            g.carve(a, b, r, &mut self.rng)
                        }
                        Edit::Unpack(rc) => g.unpack(rc),
                        Edit::Save => save = true,
                        Edit::Pour(x, y, n) => {
                            shake |= near(x, y);
                            let n = n.min(hard_cap.saturating_sub(count));
                            count += g.pour(x, y, n, &mut self.rng);
                        }
                        Edit::Insert(mut grains, centre, band) => {
                            shake |= near(centre.0, centre.1);
                            // Budget: a sparser sample when near the cap (at least a quarter of
                            // the window). Without the elephant, old palette grains make room.
                            let budget = hard_cap.saturating_sub(count);
                            if grains.len() > budget {
                                let keep = (budget as f32 / grains.len() as f32).max(0.25);
                                grains.retain(|_| self.rng.f() < keep);
                            }
                            let over = (count + grains.len()).saturating_sub(hard_cap);
                            if over > 0 {
                                count -= g.cull_palette(over, &mut self.rng);
                            }
                            count += g.insert(&grains);
                            ghost_t = ghost_t.max(band);
                        }
                    }
                }
                o.grains = count;
                if auto && count > max_grains && !o.zoo.active() && self.quiet_now.is_some() {
                    if !self.elephant_deferred {
                        eprintln!("sand-desktop: over the cap, but quiet ({}); the elephant waits", self.quiet_now.as_deref().unwrap_or(""));
                    }
                    self.elephant_deferred = true;
                } else if auto && count > max_grains && !o.zoo.active() {
                    let env = Env {
                        heights: &o.heights,
                        colored: &o.colored,
                        cell: cell_px * sc,
                        w_px: o.width as f32 * sc,
                        h_px: o.height as f32 * sc,
                    };
                    let excess = (count - max_grains * 85 / 100) as u64;
                    eprintln!("sand-desktop: {} grains over the cap; the elephant comes for {excess}", count - max_grains);
                    o.zoo.feed(excess, &env, &mut self.rng);
                }
                if shake {
                    if let Some(rc) = crect {
                        g.unpack(rc);
                    }
                }
                if save {
                    let colony = o.colony.as_ref();
                    match persist::save(&o.name, sim.gw, sim.gh, &g.data, colony) {
                        Ok(()) => eprintln!("sand-desktop: saved the sand to disk"),
                        Err(e) => eprintln!("sand-desktop: save failed: {e}"),
                    }
                }
                if changed {
                    sim.upload(gpu, &g.data);
                    if ghost_t != o.ghost_t {
                        // Same submit as the grains: each pixel turns into its grain.
                        o.ghost_t = ghost_t;
                        sim.set_ghost_t(gpu, ghost_t);
                    }
                    o.running = true;
                    o.idle_steps = 0;
                    o.save_dirty = true;
                    wake.push(i);
                }
            }
            any_in_flight |= sim.counter_rb.in_flight || sim.grid_rb.in_flight || sim.suck_rb.in_flight || sim.heights_rb.in_flight || sim.ants_rb.in_flight;
        }
        for i in wake {
            self.wake(i);
        }
        any_in_flight
    }

    /// Re-read window geometry; upload changed slippery rects. Returns whether anything changed.
    fn refresh_hypr(&mut self) -> bool {
        let Ok(mons) = hypr::query() else { return false };
        let mut changed = false;
        for (name, m) in &mons {
            for r in &m.rects {
                self.known.insert(r.addr, (name.clone(), *r));
            }
        }
        for i in 0..self.outs.len() {
            let Some(m) = mons.get(&self.outs[i].name) else { continue };
            let wins = to_cells(&m.rects, self.cfg.cell_px, &self.dissolving, self.cfg.behind_windows);
            let o = &mut self.outs[i];
            let mut here = false;
            if m.fullscreen != o.fullscreen {
                eprintln!("sand-desktop: {} fullscreen={}", o.name, m.fullscreen);
                o.fullscreen = m.fullscreen;
                o.blanked = false;
                // A frame callback may never arrive while covered: blank right away.
                o.frame_pending = false;
                here = true;
            }
            if wins != o.wins {
                // A window moving onto the colony disturbs it: the tunnels collapse.
                if let Some(c) = &o.colony {
                    let rc = [c.x0, c.y0, c.x0 + c.w, c.y0 + c.h];
                    let hits = |r: &[i32; 4]| r[0] < rc[2] && r[2] > rc[0] && r[1] < rc[3] && r[3] > rc[1];
                    if wins.iter().filter(|r| hits(r)).count() != o.wins.iter().filter(|r| hits(r)).count() || wins.iter().any(|r| hits(r) && !o.wins.contains(r)) {
                        o.edits.push(Edit::Unpack(rc));
                    }
                }
                o.wins = wins;
                if let (Some(gpu), Some(sim)) = (&self.gpu, &o.sim) {
                    sim.set_windows(gpu, &o.wins);
                }
                here = true;
            }
            if here {
                changed = true;
                self.gust(i);
            }
        }
        self.mons = mons;
        changed
    }

    /// Poll window geometry at ~30 Hz until it has been stable for 500 ms.
    fn track(&mut self) {
        let now = Instant::now();
        self.track_until = Some(now + TRACK_STABLE);
        if self.poll_due.is_none() {
            self.poll_due = Some(now);
        }
    }

    fn out_by_name(&self, name: &str) -> Option<usize> {
        self.outs.iter().position(|o| o.name == name)
    }

    /// Turn a window's area into sand: its image (or the theme background) stays on screen
    /// and crumbles bottom-up in clumps over ~0.9 s, each pixel replaced by a grain of its
    /// colour where it was.
    fn start_dissolve(&mut self, addr: u64, img: Option<Image>) {
        let Some((name, r)) = self.known.get(&addr).cloned() else { return };
        let Some(i) = self.out_by_name(&name) else { return };
        let c = self.cfg.cell_px as i32;
        let (x0, y0) = (r.x.div_euclid(c), r.y.div_euclid(c));
        let cw = (r.w + c - 1) / c;
        let ch = (r.h + c - 1) / c;
        if cw <= 0 || ch <= 0 {
            return;
        }
        let bg = self.pal.background;
        let flat = ((bg[0] * 255.0) as u32) << 16 | ((bg[1] * 255.0) as u32) << 8 | (bg[2] * 255.0) as u32;
        let img = img.map(|im| if im.w == cw as u32 && im.h == ch as u32 { im } else { im.resized(cw as u32, ch as u32) });
        let rgb = |x: i32, y: i32| match &img {
            Some(im) => im.rgb[(y * cw + x) as usize],
            None => flat,
        };
        let (bands, mut ghost) = Grid::crumble_bands(x0, y0, cw, ch, DISSOLVE_BANDS, self.cfg.dissolve_density, rgb, &mut self.rng);
        let o = &mut self.outs[i];
        let Some(sim) = o.sim.as_ref() else { return };
        let gpu = self.gpu.as_ref().expect("an output with a sim has a GPU");
        // Nothing else crumbling on this output: start the ghost bands over.
        if o.ghost_t == o.ghost_next && !self.dissolves.iter().any(|d| d.out == i) {
            sim.clear_ghost(gpu);
            o.ghost_t = 0;
            o.ghost_next = 0;
        }
        let base = o.ghost_next;
        for v in &mut ghost {
            let band = ((*v >> 24) + base).min(255);
            *v = band << 24 | (*v & 0xFF_FFFF);
        }
        sim.set_ghost(gpu, x0, y0, cw, &ghost);
        o.ghost_next = (base + DISSOLVE_BANDS as u32).min(255);
        eprintln!(
            "sand-desktop: dissolving {addr:x} ({}x{} cells, {})",
            cw,
            ch,
            if img.is_some() { "captured" } else { "flat colour" }
        );
        self.dissolves.push(Dissolve {
            out: i,
            bands: bands.into(),
            centre: ((x0 + cw / 2) as f32, (y0 + ch / 2) as f32),
            band: (base + 1).min(255),
            next_at: Instant::now(),
        });
        self.gust(i);
    }

    /// Snapshot a window for the close fallback (focus-out), rate limited per window.
    fn maybe_cache(&mut self, addr: u64) {
        if !self.capturer.available() || self.cache.get(&addr).is_some_and(|(t, _)| t.elapsed() < CACHE_MIN_AGE) {
            return;
        }
        let Some((_, r)) = self.known.get(&addr) else { return };
        let c = self.cfg.cell_px as i32;
        let (cw, ch) = (((r.w + c - 1) / c) as u32, ((r.h + c - 1) / c) as u32);
        let qh = self.qh();
        self.capturer.start(&qh, addr, cw, ch, Purpose::Cache);
    }

    fn handle_ctl(&mut self, cmd: &str) -> String {
        let args: Vec<&str> = cmd.split_whitespace().collect();
        let c = self.cfg.cell_px as f32;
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
            ["layer", mode] => {
                self.cfg.behind_windows = match *mode {
                    "front" => false,
                    "behind" => true,
                    "toggle" => !self.cfg.behind_windows,
                    _ => return "error: layer front|behind|toggle\n".into(),
                };
                for o in &self.outs {
                    o.layer.set_layer(layer_for(self.cfg.behind_windows));
                    o.layer.commit();
                }
                // Windows become glass again, or stop being glass.
                self.refresh_hypr();
                format!("layer {}\n", if self.cfg.behind_windows { "behind" } else { "front" })
            }
            ["visitors", style] => {
                self.cfg.visitor_style = match *style {
                    "toggle" => self.cfg.visitor_style.next(),
                    s => match VisitorStyle::parse(s) {
                        Some(v) => v,
                        None => return "error: visitors smooth|pixel|ascii|mono|term|cutout|comic|crt|blueprint|woodcut|clay|sand|constellation|deco|monet|vangogh|dali|psychedelic|mosaic|marble|toggle\n".into(),
                    },
                };
                // The style survives a restart.
                persist::save_visitor_style(self.cfg.visitor_style);
                for i in 0..self.outs.len() {
                    self.outs[i].zoo.set_style(self.cfg.visitor_style);
                    self.update_render_params(i);
                    self.wake(i);
                }
                format!("visitors {}\n", self.cfg.visitor_style.name())
            }
            // --- sand style ---
            ["sand", style] => {
                self.cfg.sand_style = match *style {
                    "toggle" => self.cfg.sand_style.next(),
                    s => match config::SandStyle::parse(s) {
                        Some(v) => v,
                        None => return format!("error: sand {}|toggle\n", config::SandStyle::names()),
                    },
                };
                // Display only: the grains are untouched; the style survives a restart.
                persist::save_sand_style(self.cfg.sand_style);
                for i in 0..self.outs.len() {
                    self.update_render_params(i);
                    self.wake(i);
                }
                format!("sand {}\n", self.cfg.sand_style.name())
            }
            // --- end sand style ---
            ["carve", x1, y1, x2, y2] => {
                let p: Vec<f32> = [x1, y1, x2, y2].iter().filter_map(|s| s.parse().ok()).collect();
                if p.len() != 4 || self.outs.is_empty() {
                    return "error: carve x1 y1 x2 y2\n".into();
                }
                self.outs[0].edits.push(Edit::Carve((p[0] / c, p[1] / c), (p[2] / c, p[3] / c)));
                self.gust(0);
                "ok\n".into()
            }
            ["feed", rest @ ..] => {
                if self.outs.is_empty() {
                    return "error: no outputs\n".into();
                }
                let amount = match rest.first().copied() {
                    None | Some("all") => self.outs[0].grains as u64,
                    Some(n) => match n.parse::<u64>() {
                        Ok(n) => n,
                        Err(_) => return "error: feed [amount|all]\n".into(),
                    },
                };
                let cell_px = self.cfg.cell_px as f32;
                let o = &mut self.outs[0];
                if o.fullscreen {
                    return "error: not while a window is fullscreen\n".into();
                }
                let sc = o.scale as f32;
                let env = Env {
                    heights: &o.heights,
                    colored: &o.colored,
                    cell: cell_px * sc,
                    w_px: o.width as f32 * sc,
                    h_px: o.height as f32 * sc,
                };
                o.zoo.feed(amount, &env, &mut self.rng);
                self.gust(0);
                format!("the elephant is coming for {amount} grains\n")
            }
            ["pour", x, y, n] => {
                let (Ok(x), Ok(y), Ok(n)) = (x.parse::<f32>(), y.parse::<f32>(), n.parse::<usize>()) else {
                    return "error: pour x y amount\n".into();
                };
                if self.outs.is_empty() {
                    return "error: no outputs\n".into();
                }
                self.outs[0].edits.push(Edit::Pour(x / c, y / c, n));
                self.gust(0);
                "ok\n".into()
            }
            ["dissolve", rest @ ..] => {
                // The target must be explicit: an empty argument (e.g. an unset shell
                // variable) must never fall back to closing whatever window has focus.
                let addr = match rest.first().copied() {
                    None => return "error: dissolve needs a window address or 'active'\n".into(),
                    Some("active") => hypr::active_window(),
                    Some(a) => hypr::parse_addr(a),
                };
                let Some(addr) = addr else { return "error: no such window\n".into() };
                self.refresh_hypr();
                if !self.known.contains_key(&addr) {
                    return format!("error: window {addr:x} is not visible\n");
                }
                let (_, r) = self.known[&addr].clone();
                let cc = self.cfg.cell_px as i32;
                let (cw, ch) = (((r.w + cc - 1) / cc) as u32, ((r.h + cc - 1) / cc) as u32);
                // No longer glass: the sand on it stops sliding while it crumbles.
                self.dissolving.insert(addr);
                self.refresh_hypr();
                let qh = self.qh();
                if self.capturer.start(&qh, addr, cw, ch, Purpose::Dissolve) {
                    format!("dissolving {addr:x}\n")
                } else {
                    let img = self.cache.remove(&addr).map(|(_, im)| im);
                    self.start_dissolve(addr, img);
                    close_window(addr);
                    format!("dissolving {addr:x} (no capture protocol; cached/flat colours)\n")
                }
            }
            ["status"] => {
                let mut s = format!(
                    "draw {} capture {}\n",
                    if self.draw { "on" } else { "off" },
                    if self.capturer.available() { "toplevel-export" } else { "unavailable" }
                );
                s += &format!("quiet: {}\n", self.quiet_now.as_deref().unwrap_or("no"));
                s += &format!("pets {}\n", self.outs.iter().map(|o| o.zoo.pet_count()).sum::<u32>());
                for (name, t) in &self.next_visit {
                    s += &format!("next {name} visit in {:.0} s\n", t.saturating_duration_since(Instant::now()).as_secs_f32());
                }
                for o in &self.outs {
                    if let Some(z) = o.zoo.status() {
                        s += &format!("{}: {z}\n", o.name);
                    }
                    if let Some(c) = &o.colony {
                        let phase = if !self.ants_on {
                            "off"
                        } else if o.ant_sleep_until.is_some() {
                            "asleep"
                        } else {
                            "awake"
                        };
                        s += &format!("{}: ants {phase}: {}\n", o.name, c.summary());
                    }
                }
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
                        } else if o.running || o.wind_left > 0 || !o.edits.is_empty() || o.zoo.active() {
                            "active"
                        } else {
                            "idle"
                        },
                        o.wins.len(),
                        o.grains,
                        step
                    );
                }
                s
            }
            ["ants", "grow", n] => {
                // More ants for the colony right now (a demo, or the anteater's minimum).
                let Ok(n) = n.parse::<usize>() else { return "error: ants grow N\n".into() };
                let Some(o) = self.outs.first_mut() else { return "error: no outputs\n".into() };
                let Some(c) = o.colony.as_mut() else { return "error: no colony (ctl ants spawn founds one)\n".into() };
                c.spawn_more(n, &mut self.rng);
                let count = c.ants.len();
                self.ants_on = true;
                persist::save_ants_on(true);
                o.ant_sleep_until = None;
                o.ant_awake_until = Instant::now() + Duration::from_secs_f32(self.cfg.ants_awake_secs);
                o.dirty = true;
                self.wake(0);
                format!("{count} ants\n")
            }
            ["ants", mode] => {
                match *mode {
                    "on" => self.ants_on = true,
                    "off" => self.ants_on = false,
                    "spawn" => {
                        self.ants_on = true;
                        if self.outs.is_empty() {
                            return "error: no outputs\n".into();
                        }
                        let o = &mut self.outs[0];
                        match o.colony.as_mut() {
                            Some(c) => c.spawn_more(3, &mut self.rng),
                            None => o.ant_found = true,
                        }
                        o.ant_sleep_until = None;
                        o.ant_awake_until = Instant::now() + Duration::from_secs_f32(self.cfg.ants_awake_secs);
                    }
                    _ => return "error: ants on|off|spawn|grow N\n".into(),
                }
                // The switch survives a restart.
                persist::save_ants_on(self.ants_on);
                for i in 0..self.outs.len() {
                    self.outs[i].dirty = true;
                    self.wake(i);
                }
                format!("ants {}\n", if self.ants_on { "on" } else { "off" })
            }
            ["visit", name] => match creatures::spec(name) {
                Some(s) => self.visit(s.name, true),
                None => format!("error: no creature {name}; known: {}\n", creatures::REGISTRY.iter().map(|s| s.name).collect::<Vec<_>>().join(", ")),
            },
            ["pug"] => self.visit("pug", true),
            ["pet"] => {
                // The same reaction as a click on the pug, at its head.
                let Some(o) = self.outs.first_mut() else { return "error: no outputs\n".into() };
                match o.zoo.hitbox() {
                    Some(b) => {
                        let at = (b[0] + (b[2] - b[0]) * 0.7, b[1] + (b[3] - b[1]) * 0.3);
                        o.zoo.pet(at, false);
                        eprintln!("sand-desktop: pug petted (ctl), pets {}", o.zoo.pet_count());
                        self.wake(0);
                        format!("petted; pets {}\n", self.outs[0].zoo.pet_count())
                    }
                    None => "error: no pug on screen\n".into(),
                }
            }
            ["quit"] => {
                self.exit = true;
                "bye\n".into()
            }
            _ => "error: commands: draw on|off|toggle, layer front|behind|toggle, carve x1 y1 x2 y2, pour x y amount, feed [amount|all], pug, pet, ants on|off|spawn|grow N, dissolve <address|active>, status, quit\n".into(),
        }
    }

    fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Hypr(ev, data) => {
                let addr = hypr::parse_addr(data.split(',').next().unwrap_or_default());
                match ev.as_str() {
                    "closewindow" => {
                        if let Some(a) = addr {
                            if !self.dissolving.remove(&a) && !hypr::window_exists(a) {
                                // Closed some other way: crumble from the focus-out snapshot,
                                // or flat theme colour without one. Hyprland also emits
                                // closewindow for live windows (seen with Herdr), hence the check.
                                let img = self.cache.remove(&a).map(|(_, im)| im);
                                self.start_dissolve(a, img);
                            }
                            self.cache.remove(&a);
                            self.known.remove(&a);
                        }
                    }
                    "activewindowv2" => {
                        let new = addr.unwrap_or(0);
                        let prev = std::mem::replace(&mut self.active, new);
                        if prev != 0 && prev != new {
                            self.maybe_cache(prev);
                        }
                    }
                    _ => {}
                }
                self.track();
            }
            Msg::Theme => {
                self.theme_due = Some(Instant::now() + Duration::from_millis(200));
            }
            Msg::Quiet => self.quiet_changed(),
            Msg::Ctl(cmd, reply) => {
                let r = self.handle_ctl(&cmd);
                let _ = reply.send(r);
            }
        }
    }

    /// Found a colony at the deepest sand away from windows and screen edges.
    fn found_colony(&mut self, i: usize) {
        let o = &mut self.outs[i];
        o.ant_found = false;
        let Some(sim) = &o.sim else { return };
        let (gw, gh) = (sim.gw as i32, sim.gh as i32);
        if o.heights.len() != gw as usize {
            return;
        }
        let mut best = (0i32, 0f32);
        for x in 160..gw - 160 {
            if o.wins.iter().any(|r| x >= r[0] - 20 && x < r[2] + 20 && r[3] > gh - o.heights[x as usize] as i32 - 60) {
                continue;
            }
            let a = (x - 20).max(0) as usize;
            let b = (x + 20).min(gw - 1) as usize;
            let h = o.heights[a..=b].iter().map(|&v| v as f32).sum::<f32>() / (b - a + 1) as f32;
            if h > best.1 {
                best = (x, h);
            }
        }
        if best.1 < 30.0 {
            eprintln!("sand-desktop: not enough sand for an ant colony");
            return;
        }
        let ex = best.0;
        let depth = o.heights[ex as usize] as i32;
        let c = Colony::found(ex, gh - depth, depth, gw, gh, self.cfg.ants_max, &mut self.rng);
        o.ant_rect = [c.x0, c.y0, c.w, c.h];
        eprintln!("sand-desktop: ants founded a colony at column {ex} ({} cells of sand)", depth);
        o.colony = Some(c);
        o.ant_view.clear();
        o.ant_next = Instant::now();
        o.ant_awake_until = Instant::now() + Duration::from_secs_f32(self.cfg.ants_awake_secs);
        o.save_dirty = true;
    }

    /// Ant scheduling: arrivals, awake/asleep, ticks at ants_fps, periodic saves.
    fn ant_timers(&mut self, now: Instant) {
        let after = Duration::from_secs_f32(self.cfg.ants_after_mins * 60.0);
        let tick = Duration::from_secs_f32(1.0 / self.cfg.ants_fps);
        let awake = Duration::from_secs_f32(self.cfg.ants_awake_secs);
        let sleep = Duration::from_secs_f32(self.cfg.ants_sleep_secs);
        for i in 0..self.outs.len() {
            // Periodic save while something changed (at most every 5 minutes).
            let o = &mut self.outs[i];
            if o.save_dirty && o.last_save.elapsed() > SAVE_EVERY && o.sim.is_some() {
                o.save_dirty = false;
                o.last_save = now;
                o.edits.push(Edit::Save);
                self.wake(i);
            }
            let o = &mut self.outs[i];
            if !self.ants_on || o.fullscreen || o.sim.is_none() {
                continue;
            }
            if o.colony.is_none() {
                if self.cfg.ants && !o.ant_found && o.last_event.elapsed() > after && !o.running {
                    if self.quiet_now.is_some() || self.quiet.fresh(Duration::from_secs(40)).is_none() {
                        if self.last_quiet_req.elapsed() > Duration::from_secs(30) {
                            self.last_quiet_req = now;
                            self.quiet.request(false);
                        }
                        continue;
                    }
                    o.ant_found = true;
                    o.dirty = true;
                    self.wake(i);
                }
                continue;
            }
            if let Some(t) = o.ant_sleep_until {
                // A hunter (the anteater) wakes them up.
                if now < t && !o.zoo.hunts_ants() {
                    continue;
                }
                // Wake only when no game or busy GPU (checked fresh).
                if self.quiet_now.is_some() || self.quiet.fresh(Duration::from_secs(40)).is_none() {
                    o.ant_sleep_until = Some(now + if self.quiet_now.is_some() { Duration::from_secs(30) } else { Duration::from_millis(1500) });
                    if self.quiet_now.is_none() || self.last_quiet_req.elapsed() > Duration::from_secs(30) {
                        self.last_quiet_req = now;
                        self.quiet.request(o.running || o.zoo.active());
                    }
                    continue;
                }
                o.ant_sleep_until = None;
                o.ant_awake_until = now + awake;
            }
            if self.last_quiet_req.elapsed() > Duration::from_secs(30) {
                self.last_quiet_req = now;
                self.quiet.request(true);
            }
            if now >= o.ant_awake_until && !sleep.is_zero() && !o.zoo.hunts_ants() {
                o.ant_sleep_until = Some(now + sleep);
                continue;
            }
            let presenting = match &o.pane {
                Some(p) => p.presenting(),
                None => !(o.frame_pending && o.last_tick.elapsed() > Duration::from_secs(1)),
            };
            let covered = o.colony.as_ref().is_some_and(|c| o.wins.iter().any(|r| c.covered_by(r)));
            if !presenting || covered || o.ant_wait || o.ant_req || now < o.ant_next || !o.edits.is_empty() {
                continue;
            }
            let cell = self.cfg.cell_px as f32 * o.scale as f32;
            let flee = o.zoo.danger().map(|(x, y, r)| (x / cell, y / cell, r / cell));
            let gh = o.sim.as_ref().map_or(0, |s| s.gh as i32);
            let c = o.colony.as_mut().unwrap();
            o.zoo.hunt_ants(c, cell, &o.heights, gh);
            o.ant_rect = [c.x0, c.y0, c.w, c.h];
            o.ant_ops = if o.ant_view.len() == (c.w * c.h) as usize {
                let view = View { cells: &o.ant_view, x0: c.x0, y0: c.y0, w: c.w, h: c.h };
                c.tick(&view, &mut self.rng, flee)
            } else {
                Vec::new()
            };
            // Ants that fled out onto the open sand are drawn on the full surface.
            let outside = c.ants_outside();
            // The trunk shakes the colony once per visit.
            if let Some((fx, fy, _)) = flee {
                if !o.colony_shaken && fx >= c.x0 as f32 && fx < (c.x0 + c.w) as f32 && fy >= c.y0 as f32 - 40.0 {
                    o.colony_shaken = true;
                    o.edits.push(Edit::Unpack([c.x0, c.y0, c.x0 + c.w, c.y0 + c.h]));
                }
            } else if !o.zoo.active() {
                o.colony_shaken = false;
            }
            o.ant_req = true;
            o.ant_next = now + tick;
            if o.pane.is_some() {
                // Only the pane redraws, unless a full frame is coming anyway.
                o.pane_dirty = true;
                if outside {
                    o.dirty = true;
                }
                if !o.frame_pending || o.last_tick.elapsed() > Duration::from_secs(1) {
                    self.tick(i);
                }
            } else {
                o.dirty = true;
                self.wake(i);
            }
        }
    }

    /// The quiet verdict changed (or a check finished): hurry visitors off and put the ants to
    /// sleep when a game starts; run deferred spawns when it is clear.
    fn quiet_changed(&mut self) {
        let st = self.quiet.state();
        let now = Instant::now();
        if st.reason != self.quiet_now {
            if let Some(r) = &st.reason {
                for o in &mut self.outs {
                    if o.zoo.active() {
                        eprintln!("sand-desktop: quiet ({r}): the visitor hurries off");
                        o.zoo.hurry();
                    }
                    if o.colony.is_some() && o.ant_sleep_until.is_none() {
                        o.ant_sleep_until = Some(now + Duration::from_secs(30));
                    }
                }
            } else if self.elephant_deferred {
                self.elephant_deferred = false;
                let max = self.cfg.max_grains;
                for i in 0..self.outs.len() {
                    let o = &mut self.outs[i];
                    if self.cfg.elephant_auto && o.grains > max && !o.zoo.active() && !o.fullscreen {
                        let sc = o.scale as f32;
                        let env = Env { heights: &o.heights, colored: &o.colored, cell: self.cfg.cell_px as f32 * sc, w_px: o.width as f32 * sc, h_px: o.height as f32 * sc };
                        let excess = (o.grains - max * 85 / 100) as u64;
                        eprintln!("sand-desktop: quiet over; the deferred elephant comes for {excess}");
                        o.zoo.feed(excess, &env, &mut self.rng);
                        self.gust(i);
                    }
                }
            }
            self.quiet_now = st.reason.clone();
        }
        if let Some(name) = self.pending_visit.take() {
            let r = self.visit(name, false);
            eprintln!("sand-desktop: surprise {name} visit: {}", r.trim());
        }
    }

    /// Next surprise visit of `name` at `<name>_visits_per_hour`: exponential intervals (a
    /// Poisson process), at least a minute apart.
    fn schedule_visit(&mut self, name: &'static str) {
        self.next_visit.retain(|(n, _)| *n != name);
        let Some(spec) = creatures::spec(name).filter(|s| s.surprise) else { return };
        let rate = self.cfg.num(&format!("{name}_visits_per_hour"), spec.default_visits_per_hour).clamp(0.0, 120.0);
        if rate > 0.0 {
            let mean = 3600.0 / rate;
            let dt = (-(1.0 - self.rng.f()).max(1e-6).ln() * mean).max(60.0);
            self.next_visit.push((name, Instant::now() + Duration::from_secs_f32(dt)));
        }
    }

    /// A visit from `name`. `manual` (ctl visit) skips the idle, sand, screen and quiet
    /// checks; nobody comes while a window is fullscreen or someone else is on screen.
    fn visit(&mut self, name: &'static str, manual: bool) -> String {
        let Some(o) = self.outs.first() else { return "error: no outputs\n".into() };
        if o.fullscreen {
            return "skipped: a window is fullscreen\n".into();
        }
        if let Some(v) = o.zoo.visitor() {
            return format!("skipped: the {v} is already visiting\n");
        }
        let need = creatures::min_ants(name);
        if need > 0 && o.colony.as_ref().is_none_or(|c| c.ants.len() < need) {
            return format!("skipped: the {name} needs a colony of {need} ants\n");
        }
        if !manual {
            if self.draw {
                return "skipped: draw mode is on\n".into();
            }
            if o.running || o.last_event.elapsed() < Duration::from_secs(60) {
                return "skipped: the sand is not idle\n".into();
            }
            if o.grains < 3000 {
                return "skipped: no sand to eat\n".into();
            }
            let sc = o.scale as f32;
            let env = Env { heights: &o.heights, colored: &o.colored, cell: self.cfg.cell_px as f32 * sc, w_px: o.width as f32 * sc, h_px: o.height as f32 * sc };
            if !creatures::wants_visit(name, &env, &self.cfg) {
                return format!("skipped: the sand doesn't need the {name}\n");
            }
            if screen_off_or_locked() {
                return "skipped: screen locked or off\n".into();
            }
            match self.quiet.fresh(Duration::from_secs(40)) {
                Some(st) if st.reason.is_none() => {}
                Some(st) => return format!("suppressed: quiet ({})\n", st.reason.unwrap_or_default()),
                None => {
                    self.pending_visit = Some(name);
                    self.last_quiet_req = Instant::now();
                    self.quiet.request(false);
                    return "waiting for a quiet check\n".into();
                }
            }
        }
        let cell = self.cfg.cell_px as f32;
        let o = &mut self.outs[0];
        let sc = o.scale as f32;
        let env = Env { heights: &o.heights, colored: &o.colored, cell: cell * sc, w_px: o.width as f32 * sc, h_px: o.height as f32 * sc };
        if !o.zoo.visit(name, &env, &mut self.rng) {
            return "skipped: someone is already visiting\n".into();
        }
        eprintln!("sand-desktop: the {name} visits ({})", if manual { "ctl" } else { "surprise" });
        o.running = true;
        o.last_event = Instant::now();
        self.wake(0);
        format!("the {name} is coming\n")
    }

    fn timers(&mut self) {
        let now = Instant::now();
        self.ant_timers(now);
        let due: Vec<&'static str> = self.next_visit.iter().filter(|(_, t)| *t <= now).map(|(n, _)| *n).collect();
        for name in due {
            self.schedule_visit(name);
            let r = self.visit(name, false);
            eprintln!("sand-desktop: surprise {name} visit: {}", r.trim());
        }
        for i in 0..self.outs.len() {
            if self.outs[i].ant_found && self.outs[i].heights.len() == self.outs[i].sim.as_ref().map_or(0, |s| s.gw as usize) {
                self.found_colony(i);
            }
        }
        let now = Instant::now();
        if self.poll_due.is_some_and(|t| t <= now) {
            if self.refresh_hypr() {
                self.track_until = Some(now + TRACK_STABLE);
            }
            self.poll_due = match self.track_until {
                Some(t) if t > now => Some(now + TRACK_PERIOD),
                _ => {
                    self.track_until = None;
                    None
                }
            };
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
        let mut released = Vec::new();
        for d in &mut self.dissolves {
            if d.next_at <= now {
                if let Some(band) = d.bands.pop_front() {
                    released.push((d.out, band, d.centre, d.band));
                    d.band = (d.band + 1).min(255);
                }
                d.next_at = now + DISSOLVE_BAND_GAP;
            }
        }
        self.dissolves.retain(|d| !d.bands.is_empty());
        for (i, band, centre, ghost_band) in released {
            if i < self.outs.len() {
                self.outs[i].edits.push(Edit::Insert(band, centre, ghost_band));
                self.gust(i);
            }
        }
    }

    fn next_deadline(&self) -> Option<Instant> {
        let mut ants = Vec::new();
        for o in &self.outs {
            if o.save_dirty {
                ants.push(o.last_save + SAVE_EVERY);
            }
            if !self.ants_on || o.fullscreen {
                continue;
            }
            match &o.colony {
                None if self.cfg.ants && !o.running => {
                    ants.push(o.last_event + Duration::from_secs_f32(self.cfg.ants_after_mins * 60.0));
                }
                None => {}
                Some(_) => {
                    if let Some(t) = o.ant_sleep_until {
                        ants.push(t);
                    } else if o.pane.as_ref().map_or(!(o.frame_pending && o.last_tick.elapsed() > Duration::from_secs(1)), |p| p.presenting()) && !o.ant_wait {
                        ants.push(o.ant_next.min(o.ant_awake_until));
                    }
                }
            }
        }
        [self.poll_due, self.theme_due, self.next_visit.iter().map(|(_, t)| *t).min()]
            .into_iter()
            .flatten()
            .chain(self.dissolves.iter().map(|d| d.next_at))
            .chain(ants)
            .min()
    }
}

/// Display off (DPMS) or the screen locked: no spontaneous visits.
fn screen_off_or_locked() -> bool {
    let dpms_off = hypr::request("j/monitors")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|v| v.as_array().map(|a| a.iter().any(|m| m["dpmsStatus"] == serde_json::Value::Bool(false))))
        .unwrap_or(false);
    let locked = std::fs::read_dir("/proc").map_or(false, |d| {
        d.flatten().any(|e| std::fs::read_to_string(e.path().join("comm")).is_ok_and(|c| c.trim() == "hyprlock"))
    });
    dpms_off || locked
}

fn close_window(addr: u64) {
    if let Err(e) = hypr::dispatch(&format!("hl.dsp.window.close({{ window = \"address:0x{addr:x}\" }})")) {
        eprintln!("sand-desktop: close {addr:x}: {e}");
    }
}

impl CaptureHandler for App {
    fn capturer(&mut self) -> &mut Capturer {
        &mut self.capturer
    }
    fn shm(&self) -> &Shm {
        &self.shm
    }
    fn capture_done(&mut self, p: Pending, img: Option<Image>) {
        match p.purpose {
            Purpose::Cache => {
                if let Some(img) = img {
                    if self.cache.len() >= CACHE_MAX && !self.cache.contains_key(&p.addr) {
                        let oldest = self.cache.iter().min_by_key(|(_, (t, _))| *t).map(|(k, _)| *k);
                        if let Some(k) = oldest {
                            self.cache.remove(&k);
                        }
                    }
                    self.cache.insert(p.addr, (Instant::now(), img));
                }
            }
            Purpose::Dissolve => {
                if img.is_none() {
                    eprintln!("sand-desktop: capture of {:x} failed; using cache/flat colour", p.addr);
                }
                let img = img.or_else(|| self.cache.remove(&p.addr).map(|(_, im)| im));
                self.start_dissolve(p.addr, img);
                close_window(p.addr);
            }
        }
    }
}

thread_local! {
    static QH: std::cell::RefCell<Option<QueueHandle<App>>> = const { std::cell::RefCell::new(None) };
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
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
        } else if let Some(p) = self.outs.iter_mut().filter_map(|o| o.pane.as_mut()).find(|p| &p.wl == s) {
            p.pending = false;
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
        // Top layer, above normal windows (or Bottom, under them, with behind_windows).
        // Exclusive zone 0 keeps us out of the bar's reserved area; the input region stays
        // empty unless draw mode is on.
        let layer = self.layer_shell.create_layer_surface(qh, surface, layer_for(self.cfg.behind_windows), Some("sand-desktop"), Some(&output));
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(0);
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
            wins: Vec::new(),
            fullscreen: false,
            blanked: false,
            running: true,
            idle_steps: 0,
            wind_left: 0,
            last_event: Instant::now(),
            edits: Vec::new(),
            frame_pending: false,
            dirty: true,
            last_tick: Instant::now(),
            acc: 0.0,
            grains: 0,
            zoo: Zoo::new(&self.cfg),
            heights: Vec::new(),
            colored: Vec::new(),
            rig: bytemuck::Zeroable::zeroed(),
            pose: PoseClock::default(),
            parts: Vec::new(),
            colony: None,
            ant_view: Vec::new(),
            ant_rect: [0; 4],
            ant_ops: Vec::new(),
            ant_sprites: Vec::new(),
            ant_req: false,
            ant_wait: false,
            ant_next: Instant::now(),
            ant_awake_until: Instant::now(),
            ant_sleep_until: None,
            ant_found: false,
            colony_shaken: false,
            save_dirty: false,
            last_save: Instant::now(),
            ghost_t: 0,
            ghost_next: 0,
            pressed: false,
            last_ptr: (0.0, 0.0),
            pane: None,
            pane_dirty: false,
            pet_region: None,
            drop_ops: Vec::new(),
        });
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: wl_output::WlOutput) {
        if let Some(i) = self.outs.iter().position(|o| o.output == output) {
            let mut o = self.outs.remove(i);
            o.sim = None;
            o.surface = None;
            self.dissolves.retain(|d| d.out != i);
        }
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(i) = self.outs.iter().position(|o| &o.layer == layer) {
            let mut o = self.outs.remove(i);
            o.sim = None;
            o.surface = None;
            self.dissolves.retain(|d| d.out != i);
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
    fn pointer_frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, ptr: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        let c = self.cfg.cell_px as f64;
        for e in events {
            let Some(i) = self.out_idx(&e.surface) else { continue };
            // A hand cursor over us (only the pug's box gets events unless draw mode is on).
            if let PointerEventKind::Enter { serial } = e.kind {
                if self.cursor_dev.is_none() {
                    self.cursor_dev = self.cursor_shape.as_ref().map(|m| m.get_shape_device(ptr, qh));
                }
                if let Some(d) = &self.cursor_dev {
                    d.set_shape(serial, if self.draw { Shape::Crosshair } else { Shape::Pointer });
                }
            }
            if !self.draw {
                // Petting: a press on the pug, held or repeated; hovering makes it look.
                let o = &mut self.outs[i];
                let sc = o.scale as f32;
                let pp = (e.position.0 as f32 * sc, e.position.1 as f32 * sc);
                let on = o.zoo.hitbox().is_some_and(|b| pp.0 >= b[0] && pp.0 <= b[2] && pp.1 >= b[1] && pp.1 <= b[3]);
                match e.kind {
                    PointerEventKind::Press { button: BTN_LEFT, .. } if on => {
                        o.pressed = true;
                        if o.zoo.pet(pp, false) {
                            eprintln!("sand-desktop: pug petted (click), pets {}", o.zoo.pet_count());
                        }
                    }
                    PointerEventKind::Release { button: BTN_LEFT, .. } | PointerEventKind::Leave { .. } => {
                        o.pressed = false;
                        o.zoo.look(None);
                    }
                    PointerEventKind::Motion { .. } if o.pressed && on => {
                        o.zoo.pet(pp, true);
                    }
                    PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } if on => o.zoo.look(Some(pp)),
                    _ => {}
                }
                continue;
            }
            let o = &mut self.outs[i];
            let p = e.position;
            let cell = |q: (f64, f64)| ((q.0 / c) as f32, (q.1 / c) as f32);
            match e.kind {
                PointerEventKind::Press { button: BTN_LEFT, .. } => {
                    o.pressed = true;
                    o.last_ptr = p;
                    o.edits.push(Edit::Carve(cell(p), cell(p)));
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
                    o.edits.push(Edit::Carve(cell(a), cell(p)));
                }
                _ => continue,
            }
            self.gust(i);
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
    let compositor_wl = compositor.wl_compositor().clone();
    let layer_shell = LayerShell::bind(&globals, &qh).expect("zwlr_layer_shell_v1");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm");
    let export = globals.bind(&qh, 1..=2, capture::ManagerData).ok();
    eprintln!(
        "sand-desktop: window capture: {}",
        if export.is_some() { "hyprland_toplevel_export_v1" } else { "unavailable" }
    );
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let cfg = Config::load();
    let quiet = QuietChecker::spawn(
        quiet::Rules { patterns: cfg.game_process_patterns.clone(), busy_pct: cfg.gpu_busy_pct, busy_mem_mb: cfg.gpu_busy_mem_mb },
        bus.clone(),
    );
    let cursor_shape = CursorShapeManager::bind(&globals, &qh).ok();
    let mut app = App {
        registry: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        conn: conn.clone(),
        pointer: None,
        gpu: None,
        cfg,
        pal: Palette::load(),
        outs: Vec::new(),
        mons: HashMap::new(),
        draw: false,
        rng: Rng::new(seed),
        exit: false,
        poll_due: None,
        track_until: None,
        theme_due: None,
        ants_on: true,
        capturer: Capturer::new(export),
        subcompositor: SubcompositorState::bind(compositor_wl, &globals, &qh).ok(),
        cache: HashMap::new(),
        dissolving: HashSet::new(),
        dissolves: Vec::new(),
        active: hypr::active_window().unwrap_or(0),
        known: HashMap::new(),
        quiet,
        quiet_now: None,
        last_quiet_req: Instant::now(),
        next_visit: Vec::new(),
        pending_visit: None,
        elephant_deferred: false,
        cursor_shape,
        cursor_dev: None,
    };
    app.refresh_hypr();
    eprintln!("sand-desktop: config {:?}", app.cfg);
    hypr::spawn_events(bus.clone());
    bus::spawn_theme(bus.clone(), config::theme_dir());

    let wl_fd = {
        use std::os::fd::AsRawFd;
        conn.backend().poll_fd().as_raw_fd()
    };
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_term as *const () as usize;
        libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
    }
    // `ctl ants on|off` (kept in the state dir) wins over the config.
    app.ants_on = persist::load_ants_on().unwrap_or(app.cfg.ants);
    // `ctl visitors <style>` likewise.
    if let Some(s) = persist::load_visitor_style() {
        app.cfg.visitor_style = s;
        for o in &mut app.outs {
            o.zoo.set_style(s);
        }
    }
    // `ctl sand <style>` likewise.
    if let Some(s) = persist::load_sand_style() {
        app.cfg.sand_style = s;
    }
    for s in creatures::REGISTRY {
        app.schedule_visit(s.name);
    }
    app.quiet.request(false);
    while !app.exit && !STOP.load(std::sync::atomic::Ordering::Relaxed) {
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
            if n > 0 && fds[0].revents & libc::POLLIN != 0 && g.read().is_err() {
                break;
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
    // Save the sand (and the colony) so a restart picks up where it left off.
    if let Some(gpu) = &app.gpu {
        for o in &mut app.outs {
            if let Some(sim) = o.sim.as_mut() {
                let cells = sim.read_grid_blocking(gpu);
                match persist::save(&o.name, sim.gw, sim.gh, &cells, o.colony.as_ref()) {
                    Ok(()) => eprintln!("sand-desktop: saved the sand to disk"),
                    Err(e) => eprintln!("sand-desktop: save failed: {e}"),
                }
            }
        }
    }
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
        Some("debug-render") => debug::main(&args[1..]),
        Some("validate") => validate::main(&args[1..]),
        Some(cmd @ ("on" | "off" | "toggle")) => service::main(cmd),
        None | Some("run") => run(),
        _ => {
            eprintln!(
                "usage: sand-desktop [run]\n       sand-desktop on|off|toggle\n       sand-desktop ctl draw on|off|toggle | layer front|behind|toggle | carve X1 Y1 X2 Y2 | pour X Y AMOUNT | dissolve ADDRESS|active | feed [AMOUNT|all] | visit NAME | pet | ants on|off|spawn|grow N | status | quit\n       sand-desktop debug-render --scenario NAME [--frames N] [--out PREFIX]\n       sand-desktop validate [--live] [--vision] [--only NAME] [--out DIR]"
            );
            2
        }
    };
    std::process::exit(code);
}
