//! `sand-desktop debug-render`: run the real compute and render shaders offscreen with
//! synthetic windows and write PNG frames composited over a fake desktop. For checking the
//! look without touching the live screen.

use crate::config::{Config, Palette};
use crate::creatures::{Env, Particle, Rig as RigU, Zoo};
use crate::gpu::{CreatureFrame, Gpu, Sim, StepParams};
use crate::grid::{Grid, Rng};

pub(crate) const W: u32 = 3840;
/// The live surface: 4K less the bar.
pub(crate) const H: u32 = 2134;

struct Opts {
    scenario: String,
    frames: u32,
    out: String,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts { scenario: "dune".into(), frames: 0, out: "/tmp/sand-debug".into() };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--scenario" => o.scenario = val()?,
            "--frames" => o.frames = val()?.parse().map_err(|e| format!("--frames: {e}"))?,
            "--out" => o.out = val()?,
            _ => return Err(format!("unknown option {a}")),
        }
    }
    Ok(o)
}

pub(crate) struct Rig {
    pub(crate) gpu: Gpu,
    pub(crate) sim: Sim,
    pub(crate) cfg: Config,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
    pub(crate) wind_left: u32,
    wins_px: Vec<[i32; 4]>,
    pub(crate) heights: Vec<u32>,
    pub(crate) colored: Vec<u32>,
    pub(crate) rigu: RigU,
    pose: crate::creatures::PoseClock,
    parts: Vec<Particle>,
    pub(crate) ant_sprites: Vec<crate::colony::AntSprite>,
    /// Creature frame time (SAND_FPS, default 60; live runs at the display rate, e.g. 120).
    pub(crate) dt: f32,
    /// Sim steps owed at `steps_per_sec`, whatever the frame rate (as live).
    step_acc: f32,
    /// Creature cell ops waiting for room (at most MAX_OPS go each frame, as live).
    pending_ops: Vec<crate::colony::Op>,
}

impl Rig {
    pub(crate) fn new(cfg: Config, grid: &Grid) -> Rig {
        let instance = crate::gpu::instance();
        // SAND_ADAPTER (GPU name substring) keeps test renders off the display GPU on multi-GPU machines.
        let want = std::env::var("SAND_ADAPTER").unwrap_or_else(|_| cfg.adapter.clone());
        let gpu = Gpu::new(instance, None, &want);
        let sim = Sim::new(&gpu, grid.w as u32, grid.h as u32, &grid.data);
        sim.set_render_params(&gpu, &cfg, &Palette::load(), cfg.cell_px as f32, false);
        sim.set_main_view(&gpu, W as f32, H as f32, None);
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("debug target"),
            size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("debug readback"),
            size: (W * H * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let wind_left = cfg.wind_steps;
        Rig {
            gpu,
            sim,
            cfg,
            target,
            readback,
            wind_left,
            wins_px: Vec::new(),
            heights: Vec::new(),
            colored: Vec::new(),
            rigu: bytemuck::Zeroable::zeroed(),
            pose: Default::default(),
            parts: Vec::new(),
            ant_sprites: Vec::new(),
            dt: 1.0 / std::env::var("SAND_FPS").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(60.0).clamp(10.0, 480.0),
            step_acc: 0.0,
            pending_ops: Vec::new(),
        }
    }

    pub(crate) fn set_windows(&mut self, px: &[[i32; 4]]) {
        let c = self.cfg.cell_px as i32;
        self.wins_px = px.to_vec();
        let cells: Vec<[i32; 4]> = px.iter().map(|r| [r[0] / c, r[1] / c, r[2] / c, r[3] / c]).collect();
        self.sim.set_windows(&self.gpu, &cells);
    }

    /// Run `steps` simulation steps, at most two per submitted frame as in the live loop.
    /// Returns how many block moves the movement counter saw.
    pub(crate) fn run(&mut self, steps: u32) -> u64 {
        let mut moved = 0u64;
        let mut left = steps;
        while left > 0 {
            let n = left.min(2);
            left -= n;
            let wind = self.cfg.wind * self.wind_left as f32 / self.cfg.wind_steps.max(1) as f32;
            self.wind_left = self.wind_left.saturating_sub(n);
            let sp = StepParams { wind, loose: self.cfg.loose, slip: self.cfg.window_slip, friction: 0.0, slope: self.cfg.repose_deg.to_radians().tan() };
            self.sim.frame(&mut self.gpu, Some(&self.target), None, wgpu::TextureFormat::Rgba8Unorm, n, &sp, false, None);
            let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
            if let Some(m) = self.sim.counter_rb.take(|b| u32::from_ne_bytes(b[..4].try_into().unwrap())) {
                moved += m as u64;
            }
        }
        moved
    }

    pub(crate) fn gust(&mut self) {
        self.wind_left = self.cfg.wind_steps;
    }

    pub(crate) fn edit(&mut self, f: impl FnOnce(&mut Grid)) {
        let data = self.sim.read_grid_blocking(&self.gpu);
        let mut g = Grid { w: self.sim.gw as i32, h: self.sim.gh as i32, data };
        f(&mut g);
        self.sim.upload(&self.gpu, &g.data);
    }

    /// One ant tick: queue the colony's ops, apply them and snapshot the colony (blocking),
    /// feed the results back.
    pub(crate) fn ant_tick(&mut self, colony: &mut crate::colony::Colony, view: &mut Vec<u32>, rng: &mut Rng, flee: Option<(f32, f32, f32)>) {
        let (x0, y0, w, h) = (colony.x0, colony.y0, colony.w, colony.h);
        let ops = if view.len() == (w * h) as usize {
            let v = crate::colony::View { cells: view, x0, y0, w, h };
            colony.tick(&v, rng, flee)
        } else {
            Vec::new()
        };
        self.ant_sprites = colony.sprites(self.cfg.cell_px as f32, 9.4 * self.cfg.ant_scale);
        self.sim.set_colony_rect(&self.gpu, Some(colony.rect()));
        let sp = StepParams { wind: 0.0, loose: self.cfg.loose, slip: self.cfg.window_slip, friction: 0.0, slope: self.cfg.repose_deg.to_radians().tan() };
        let cf = CreatureFrame { rig: &self.rigu, particles: &[], suck: None, want_heights: false, ants: &self.ant_sprites, ant_ops: &ops, ant_view: Some([x0, y0, w, h]) };
        self.sim.frame(&mut self.gpu, Some(&self.target), None, wgpu::TextureFormat::Rgba8Unorm, 0, &sp, false, Some(&cf));
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let n = (w * h) as usize;
        if let Some((res, v)) = self.sim.ants_rb.take(|b| {
            let v: &[u32] = bytemuck::cast_slice(b);
            (v[..256].to_vec(), v[256..256 + n].to_vec())
        }) {
            colony.results(&ops, &res);
            *view = v;
        }
        self.ant_sprites = colony.sprites(self.cfg.cell_px as f32, 9.4 * self.cfg.ant_scale);
    }

    /// One live-like frame with a creature: a sim step, the creature update, its suck and
    /// heights readbacks (blocking here), like the main loop does asynchronously.
    pub(crate) fn creature_frame(&mut self, zoo: &mut Zoo, rng: &mut Rng, pal: &Palette, dt: f32) {
        let cell = self.cfg.cell_px as f32;
        let env = Env { heights: &self.heights, colored: &self.colored, cell, w_px: W as f32, h_px: H as f32 };
        let suck = zoo.update(dt, &env, rng);
        let mut fresh: RigU = bytemuck::Zeroable::zeroed();
        zoo.draw(&mut fresh, &mut self.parts, pal);
        if self.pose.step(crate::creatures::PoseClock::fps(&self.cfg), dt, &fresh, &self.rigu) {
            self.rigu = fresh;
        }
        self.pending_ops.extend(zoo.ops(cell));
        let n = self.pending_ops.len().min(crate::colony::MAX_OPS);
        let ops: Vec<crate::colony::Op> = self.pending_ops.drain(..n).collect();
        let sp = StepParams { wind: 0.0, loose: self.cfg.loose, slip: self.cfg.window_slip, friction: 0.0, slope: self.cfg.repose_deg.to_radians().tan() };
        let cf = CreatureFrame { rig: &self.rigu, particles: &self.parts, suck, want_heights: true, ants: &[], ant_ops: &ops, ant_view: None };
        // Sim steps at steps_per_sec (at most 2 per frame), as the live loop does.
        self.step_acc += dt * self.cfg.steps_per_sec as f32;
        let steps = (self.step_acc.floor() as u32).min(2);
        self.step_acc -= steps as f32;
        self.sim.frame(&mut self.gpu, Some(&self.target), None, wgpu::TextureFormat::Rgba8Unorm, steps, &sp, false, Some(&cf));
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let _ = self.sim.counter_rb.take(|_| ());
        if let Some(items) = self.sim.suck_rb.take(|b| {
            let n = u32::from_ne_bytes(b[..4].try_into().unwrap()).min(crate::gpu::MAX_SUCK) as usize;
            let v: &[u32] = bytemuck::cast_slice(&b[16..16 + n * 16]);
            v.chunks_exact(4).filter(|c| c[3] == 1).map(|c| [c[0], c[1], c[2], c[3]]).collect::<Vec<_>>()
        }) {
            zoo.sucked(&items, cell, rng);
        }
        if let Some(h) = self.sim.heights_rb.take(|b| bytemuck::cast_slice::<u8, u32>(b).to_vec()) {
            let gw = self.sim.gw as usize;
            self.heights = h[..gw].to_vec();
            self.colored = h[gw..].to_vec();
        }
    }

    /// Render the current state composited over a fake desktop (RGB, W x H).
    pub(crate) fn frame(&mut self) -> Vec<u8> {
        let sp = StepParams { wind: 0.0, loose: self.cfg.loose, slip: self.cfg.window_slip, friction: 0.0, slope: self.cfg.repose_deg.to_radians().tan() };
        let cf = CreatureFrame { rig: &self.rigu, particles: &self.parts, suck: None, want_heights: false, ants: &self.ant_sprites, ant_ops: &[], ant_view: None };
        self.sim.frame(&mut self.gpu, Some(&self.target), None, wgpu::TextureFormat::Rgba8Unorm, 0, &sp, false, Some(&cf));
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            self.target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(W * 4), rows_per_image: Some(H) },
            },
            wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 },
        );
        self.gpu.queue.submit([enc.finish()]);
        self.readback.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
        let mut img = vec![0u8; (W * H * 3) as usize];
        {
            let view = self.readback.slice(..).get_mapped_range().expect("map");
            for y in 0..H {
                for x in 0..W {
                    let (xi, yi) = (x as i32, y as i32);
                    // Fake desktop: dark gradient; windows as grey panels with a title bar.
                    let t = y as f32 / H as f32;
                    let mut bg = [18.0 + 30.0 * t, 22.0 + 20.0 * t, 34.0 + 10.0 * t];
                    for r in &self.wins_px {
                        if xi >= r[0] && xi < r[2] && yi >= r[1] && yi < r[3] {
                            let edge = xi < r[0] + 3 || xi >= r[2] - 3 || yi < r[1] + 3 || yi >= r[3] - 3;
                            bg = if edge { [200.0, 140.0, 40.0] } else if yi < r[1] + 60 { [60.0, 60.0, 66.0] } else { [36.0, 36.0, 40.0] };
                        }
                    }
                    let i = ((y * W + x) * 4) as usize;
                    let a = view[i + 3] as f32 / 255.0;
                    let o = ((y * W + x) * 3) as usize;
                    for k in 0..3 {
                        img[o + k] = (view[i + k] as f32 + bg[k] * (1.0 - a)).min(255.0) as u8;
                    }
                }
            }
        }
        self.readback.unmap();
        img
    }

    /// Render one frame (no sim steps, no readback) and wait for the GPU: the per-frame draw
    /// cost at full size.
    pub(crate) fn render(&mut self) {
        let sp = StepParams { wind: 0.0, loose: self.cfg.loose, slip: self.cfg.window_slip, friction: 0.0, slope: self.cfg.repose_deg.to_radians().tan() };
        let cf = CreatureFrame { rig: &self.rigu, particles: &self.parts, suck: None, want_heights: false, ants: &self.ant_sprites, ant_ops: &[], ant_view: None };
        self.sim.frame(&mut self.gpu, Some(&self.target), None, wgpu::TextureFormat::Rgba8Unorm, 0, &sp, false, Some(&cf));
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Render the current state and write it composited over a fake desktop.
    pub(crate) fn snapshot(&mut self, path: &str) {
        let img = self.frame();
        write_png(path, W, H, &img);
        eprintln!("wrote {path}");
    }
}

pub(crate) fn write_png(path: &str, w: u32, h: u32, rgb: &[u8]) {
    let file = std::fs::File::create(path).expect("create png");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgb).unwrap();
}

/// Steepest resting slope (degrees) measured over 8..24 columns, plus the 99th percentile,
/// from the contiguous-from-the-floor column heights.
fn slope_report(rig: &mut Rig) -> String {
    let (xmax, max, p99, around) = slopes(rig);
    format!("slope: max {max:.1} deg at column {xmax} (heights around: {around:?}), p99 {p99:.1} deg")
}

/// (column of the steepest slope, its angle, the 99th percentile angle, heights around it).
pub(crate) fn slopes(rig: &mut Rig) -> (usize, f32, f32, Vec<f32>) {
    let data = rig.sim.read_grid_blocking(&rig.gpu);
    let (w, h) = (rig.sim.gw as usize, rig.sim.gh as usize);
    let heights: Vec<f32> = (0..w)
        .map(|x| (0..h).rev().take_while(|&y| data[y * w + x] != 0).count() as f32)
        .collect();
    let mut angles = Vec::new();
    for x in 0..w {
        let mut a: f32 = 0.0;
        for k in 8..=24 {
            for xx in [x.checked_sub(k), (x + k < w).then_some(x + k)].into_iter().flatten() {
                a = a.max(((heights[x] - heights[xx]) / k as f32).atan().to_degrees());
            }
        }
        angles.push(a);
    }
    let (xmax, max) = angles.iter().cloned().enumerate().fold((0, 0.0), |m, (i, a)| if a > m.1 { (i, a) } else { m });
    let around: Vec<f32> = heights[xmax.saturating_sub(12)..(xmax + 13).min(w)].to_vec();
    angles.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p99 = angles[angles.len() * 99 / 100];
    (xmax, max, p99, around)
}

/// A colourful synthetic window image (colour bars over a gradient) at cell resolution.
pub(crate) fn test_image(cw: i32, ch: i32) -> Vec<u32> {
    let bars = [0xE04040u32, 0xE0A030, 0xE0E040, 0x40C060, 0x4090E0, 0x8050D0, 0xF0F0F0];
    let mut v = Vec::with_capacity((cw * ch) as usize);
    for y in 0..ch {
        for x in 0..cw {
            let c = if y < ch / 8 {
                0x303036
            } else if y < ch * 5 / 8 {
                bars[(x * bars.len() as i32 / cw) as usize]
            } else {
                let g = (x * 255 / cw) as u32;
                (g << 16) | ((255 - g) << 8) | 0x80
            };
            v.push(c);
        }
    }
    v
}

pub fn main(args: &[String]) -> i32 {
    let o = match parse(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("debug-render: {e}\nusage: sand-desktop debug-render --scenario dune|window-slide|dissolve|drop|stream|spike|elephant|ants|visit:NAME[,NAME]|frametime:NAME [--frames N] [--out PREFIX]");
            return 2;
        }
    };
    let cfg = Config::load();
    let c = cfg.cell_px as i32;
    let (gw, gh) = (W as i32 / c, H as i32 / c);
    let mut rng = Rng::new(0x5eed_1234);
    let grid = Grid::initial(gw, gh, cfg.density, cfg.wind, &mut rng);
    let mut rig = Rig::new(cfg.clone(), &grid);
    let p = |name: &str| format!("{}-{}-{name}.png", o.out, o.scenario);
    match o.scenario.as_str() {
        "dune" => {
            let steps = if o.frames > 0 { o.frames } else { 1500 };
            for chunk in [steps / 5, steps / 5 * 4] {
                let moved = rig.run(chunk);
                eprintln!("after {chunk} steps: moved {moved}");
            }
            let tail = rig.run(90);
            eprintln!("last 90 steps moved {tail} (0 = settled)");
            rig.snapshot(&p("settled"));
            eprintln!("{}", slope_report(&mut rig));
        }
        "window-slide" => {
            rig.run(if o.frames > 0 { o.frames } else { 900 });
            rig.set_windows(&[[700, 500, 2300, 1500], [2500, 1300, 3500, 1900]]);
            rig.edit(|g| {
                g.pour(1300.0 / c as f32, 700.0 / c as f32, 90_000, &mut rng);
                g.pour(3000.0 / c as f32, 1400.0 / c as f32, 30_000, &mut rng);
            });
            rig.gust();
            rig.snapshot(&p("0.0s"));
            for (s, name) in [(18, "0.3s"), (42, "1.0s"), (60, "2.0s"), (60, "3.0s")] {
                rig.run(s);
                rig.snapshot(&p(name));
            }
            for k in 0..8 {
                let m = rig.run(600);
                eprintln!("settle chunk {k}: moved {m}");
            }
            let tail = rig.run(90);
            eprintln!("last 90 steps moved {tail} (0 = settled)");
            rig.snapshot(&p("settled"));
            eprintln!("{}", slope_report(&mut rig));
            let before = rig.sim.read_grid_blocking(&rig.gpu);
            rig.run(10);
            let after = rig.sim.read_grid_blocking(&rig.gpu);
            let w = rig.sim.gw as usize;
            let mut hist = std::collections::BTreeMap::new();
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                if a != b {
                    let (x, y) = (i % w, i / w);
                    *hist.entry((x / 100 * 100, y / 100 * 100)).or_insert(0) += 1;
                }
            }
            eprintln!("cells changed in 10 steps, by 100-cell tile (cell coords): {hist:?}");
            let mut shown = 0;
            for (i, (a, b)) in before.iter().zip(&after).enumerate() {
                if a != b && shown < 40 {
                    shown += 1;
                    eprintln!("  ({},{}) {:08x} -> {:08x}", i % w, i / w, a, b);
                }
            }
        }
        "dissolve" => {
            rig.run(if o.frames > 0 { o.frames } else { 900 });
            let win = [1200, 600, 2600, 1500];
            rig.set_windows(&[win]);
            rig.snapshot(&p("before"));
            // Window closes: no longer glass; its image crumbles bottom-up into grains in place,
            // a band every ~45 ms (3 steps).
            rig.set_windows(&[]);
            let (x0, y0, cw, ch) = (win[0] / c, win[1] / c, (win[2] - win[0]) / c, (win[3] - win[1]) / c);
            let img = test_image(cw, ch);
            let (bands, ghost) = Grid::crumble_bands(x0, y0, cw, ch, 20, rig.cfg.dissolve_density, |x, y| img[(y * cw + x) as usize], &mut rng);
            rig.sim.set_ghost(&rig.gpu, x0, y0, cw, &ghost);
            for (band, grains) in bands.into_iter().enumerate() {
                rig.edit(|g| {
                    g.insert(&grains);
                });
                rig.sim.set_ghost_t(&rig.gpu, band as u32 + 1);
                rig.gust();
                rig.run(3);
                if band == 4 || band == 10 || band == 15 {
                    rig.snapshot(&p(&format!("band{band}")));
                }
            }
            rig.run(60);
            rig.snapshot(&p("1s"));
            rig.run(1500);
            let tail = rig.run(90);
            eprintln!("last 90 steps moved {tail} (0 = settled)");
            rig.snapshot(&p("settled"));
            eprintln!("{}", slope_report(&mut rig));
        }
        "drop" => {
            // Gravity check: a row of grains released from rest near the top; prints how far
            // the row's median grain has fallen (px) every 0.1 s of sim time.
            rig.run(300);
            let (y0, x0, n) = (20, 200, 1000);
            let grains: Vec<(i32, i32, u32)> = (0..n).map(|k| (x0 + k, y0, crate::grid::OCC | 0xe0c040)).collect();
            rig.edit(|g| {
                g.insert(&grains);
            });
            for tenth in 1..=12 {
                rig.run(6);
                let cells = rig.sim.read_grid_blocking(&rig.gpu);
                let w = rig.sim.gw as usize;
                let mut ys: Vec<usize> = (0..cells.len()).filter(|&i| cells[i] & 0xFF_FFFF == 0xe0c040 && cells[i] & crate::grid::PAL == 0).map(|i| i / w).collect();
                ys.sort_unstable();
                let med = ys.get(ys.len() / 2).copied().unwrap_or(0) as i32;
                eprintln!("t={:.1}s fallen {} px", tenth as f32 / 10.0, (med - y0) * c);
            }
        }
        "resettle" => {
            // Heaps poured onto the dunes slump back to the angle of repose: frames while
            // resettling, to check the flanks for needles.
            rig.run(600);
            rig.edit(|g| {
                for x in [900.0f32, 1900.0, 2900.0] {
                    g.pour(x / c as f32, 1300.0 / c as f32, 40_000, &mut rng);
                }
            });
            for (k, n) in [30u32, 30, 60, 120, 240].iter().enumerate() {
                rig.run(*n);
                rig.snapshot(&p(&format!("{k}")));
            }
            let mut steps = 480;
            while rig.run(60) > 0 && steps < 6000 {
                steps += 60;
            }
            eprintln!("settled after about {steps} steps");
            rig.snapshot(&p("settled"));
        }
        "stream" => {
            // A sustained pour onto a window: streams pour off both side edges onto the dune.
            rig.run(if o.frames > 0 { o.frames } else { 600 });
            rig.set_windows(&[[1200, 500, 2600, 1400]]);
            for round in 0..8 {
                rig.edit(|g| {
                    g.pour(1900.0 / c as f32, 350.0 / c as f32, 15_000, &mut rng);
                });
                rig.gust();
                rig.run(40);
                if round == 4 {
                    rig.snapshot(&p("pouring"));
                }
            }
            let mut active = 0;
            for k in 0..20 {
                let m = rig.run(60);
                if m == 0 {
                    break;
                }
                active = k + 1;
            }
            eprintln!("came to rest within {} s after the last pour (60 steps/s)", active);
            rig.snapshot(&p("settled"));
            eprintln!("{}", slope_report(&mut rig));
        }
        "elephant" => {
            // Dunes plus a couple of heaps (one window-coloured), then `feed all`: the elephant
            // walks in, vacuums, eats, moves on, and leaves. A frame every 1.5 s of sim time.
            rig.run(600);
            rig.edit(|g| {
                g.pour(2600.0 / c as f32, 900.0 / c as f32, 40_000, &mut rng);
                let grains: Vec<(i32, i32, u32)> = (0..30_000)
                    .map(|k| {
                        let x = 500 + (k % 150) as i32;
                        let y = 300 + (k / 150) as i32;
                        (x, y, crate::grid::OCC | [0x3060e0u32, 0xe0c040, 0x40c070][(k / 50) % 3])
                    })
                    .collect();
                g.insert(&grains);
            });
            rig.run(400);
            let pal = Palette::load();
            let mut zoo = Zoo::new(&rig.cfg);
            let before = rig.sim.read_grid_blocking(&rig.gpu).iter().filter(|&&v| v != 0).count();
            // Heights for targeting.
            let mut z = Zoo::new(&rig.cfg);
            rig.creature_frame(&mut z, &mut rng, &pal, rig.dt);
            let env = Env { heights: &rig.heights, colored: &rig.colored, cell: c as f32, w_px: W as f32, h_px: H as f32 };
            zoo.feed(before as u64, &env, &mut rng);
            let frames = if o.frames > 0 { o.frames } else { (90.0 / rig.dt) as u32 };
            let mut shot = 0;
            for f in 0..frames {
                rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
                if f % (1.0 / rig.dt).round() as u32 == 0 {
                    eprintln!("t={:.0}s {}", f as f32 * rig.dt, zoo.status().unwrap_or_default());
                }
                let every: u32 = std::env::var("SAND_SNAP_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(90);
                let from: u32 = std::env::var("SAND_SNAP_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
                if f >= from && (f - from) % every == 0 && zoo.active() {
                    rig.snapshot(&p(&format!("{shot:02}")));
                    shot += 1;
                }
                if !zoo.active() {
                    eprintln!("elephant left after {:.1} s", f as f32 * rig.dt);
                    break;
                }
            }
            rig.run(300);
            let after = rig.sim.read_grid_blocking(&rig.gpu).iter().filter(|&&v| v != 0).count();
            eprintln!("grains before {before}, after {after}");
            rig.snapshot(&p("after"));
        }
        "ants" => {
            // A colony at accelerated time: 10 ticks = 1 s of ant life.
            rig.run(900);
            let pal = Palette::load();
            let mut z = Zoo::new(&rig.cfg);
            rig.creature_frame(&mut z, &mut rng, &pal, rig.dt);
            let gw = rig.sim.gw as i32;
            let gh = rig.sim.gh as i32;
            let (mut ex, mut best) = (gw / 2, 0u32);
            for x in gw / 4..gw * 3 / 4 {
                if rig.heights[x as usize] > best {
                    best = rig.heights[x as usize];
                    ex = x;
                }
            }
            let depth = rig.heights[ex as usize] as i32;
            let mut colony = crate::colony::Colony::found(ex, gh - depth, depth, gw, gh, rig.cfg.ants_max, &mut rng);
            eprintln!("colony at column {ex}, {depth} cells deep, rect {}x{}", colony.w, colony.h);
            let mut view = Vec::new();
            let total = if o.frames > 0 { o.frames } else { 9000 };
            let marks = [60, 600, 1800, 4500, total];
            for t in 1..=total {
                rig.ant_tick(&mut colony, &mut view, &mut rng, None);
                if marks.contains(&t) {
                    eprintln!("tick {t} ({:.0} min): {} | entrance {:?}", t as f32 / 600.0, colony.summary(), colony.entrance);
                    rig.snapshot(&p(&format!("t{t:05}")));
                }
            }
            // Disturb: a pour onto the colony; the tunnels collapse and the sim settles.
            let (cx, cy) = (colony.entrance.0 as f32, colony.entrance.1 as f32);
            rig.edit(|g| {
                g.unpack([colony.x0, colony.y0, colony.x0 + colony.w, colony.y0 + colony.h]);
                g.pour(cx, cy - 40.0, 3000, &mut rng);
            });
            rig.run(400);
            rig.snapshot(&p("collapsed"));
            for t in 0..3000 {
                if t % 600 == 0 {
                    eprintln!("dig-out tick {t}: {}", colony.summary());
                }
                rig.ant_tick(&mut colony, &mut view, &mut rng, None);
            }
            eprintln!("after digging out: {}", colony.summary());
            rig.snapshot(&p("dug-out"));
        }
        v if v.starts_with("visit:") => {
            // Registered visitors one after another (`visit:cat,beetle`): a heap, then `ctl visit
            // <name>` for each, the sand settling in between and world objects (the cat's poop)
            // carried over. A lone visitor is petted once at 4 s and three times at 9 s if it can
            // be petted. A frame every SAND_SNAP_EVERY frames. If any of them needs ants, a
            // colony grows in the heap first and ants tick at the live rate during the visits
            // (and for a while after, to show the repair).
            let names: Vec<&str> = v["visit:".len()..].split(',').collect();
            // SAND_HEAP_X: where heaps are poured, a comma list of `x` or `x:grains` (px; default
            // one heap of 25000 at 1900, a bit left of centre).
            let heaps: Vec<(f32, usize)> = std::env::var("SAND_HEAP_X")
                .unwrap_or_else(|_| "1900".into())
                .split(',')
                .filter_map(|h| {
                    let mut it = h.split(':');
                    let x = it.next()?.trim().parse().ok()?;
                    let n = it.next().and_then(|n| n.trim().parse().ok()).unwrap_or(25_000);
                    Some((x, n))
                })
                .collect();
            rig.run(600);
            rig.edit(|g| {
                for &(x, n) in &heaps {
                    g.pour(x / c as f32, 1500.0 / c as f32, n, &mut rng);
                }
            });
            // A colony needs settled sand (an avalanche would cave its tunnels in).
            let need = names.iter().map(|n| crate::creatures::min_ants(n)).max().unwrap_or(0);
            rig.run(if need > 0 { 2500 } else { 500 });
            let pal = Palette::load();
            let mut zoo = Zoo::new(&rig.cfg);
            rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
            let mut colony = None;
            let mut view = Vec::new();
            if need > 0 {
                let (gw, gh) = (rig.sim.gw as i32, rig.sim.gh as i32);
                let ex = (gw / 4..gw * 3 / 4).max_by_key(|&x| rig.heights[x as usize]).unwrap_or(gw / 2);
                let depth = rig.heights[ex as usize] as i32;
                let mut col = crate::colony::Colony::found(ex, gh - depth, depth, gw, gh, rig.cfg.ants_max, &mut rng);
                let want = need.max(16);
                let mut t = 0;
                while col.ants.len() < want && t < 30_000 {
                    rig.ant_tick(&mut col, &mut view, &mut rng, None);
                    t += 1;
                }
                eprintln!("colony grown in {t} ticks: {} | {} tunnel cells open", col.summary(), col.tunnel_cells().count());
                rig.snapshot(&p("colony"));
                // The sim runs (as during any visit): how many tunnel cells stay open.
                rig.run(900);
                // Two ticks: the first reads the grid back, the second sees what caved in.
                for _ in 0..2 {
                    rig.ant_tick(&mut col, &mut view, &mut rng, None);
                }
                eprintln!("after a sim run: {} tunnel cells open", col.tunnel_cells().count());
                rig.snapshot(&p("colony-simrun"));
                colony = Some(col);
            }
            let ant_every = (1.0 / (rig.dt * rig.cfg.ants_fps)).round().max(1.0) as u32;
            let every: u32 = std::env::var("SAND_SNAP_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(30);
            let mut shot = 0;
            // SAND_POUR_AT=secs:x[:grains]: pour onto the sand during the (first) visit, to
            // disturb it. The surface profile and its roughness are written before and after.
            let pour_at: Option<(f32, f32, usize)> = std::env::var("SAND_POUR_AT").ok().and_then(|v| {
                let p: Vec<&str> = v.split(':').collect();
                Some((p.first()?.parse().ok()?, p.get(1)?.parse().ok()?, p.get(2).and_then(|n| n.parse().ok()).unwrap_or(3000)))
            });
            let profile = |rig: &Rig, tag: &str| {
                let path = format!("{}-{}-heights-{tag}.txt", o.out, o.scenario);
                let txt: String = rig.heights.iter().map(|h| format!("{h}\n")).collect();
                let _ = std::fs::write(&path, txt);
                eprintln!("surface roughness {tag}: {:.2} ({path})", crate::creatures::rake::roughness(&rig.heights));
            };
            profile(&rig, "before");
            let mut poured = false;
            for (n, name) in names.iter().enumerate() {
                if n > 0 {
                    rig.run(300);
                }
                rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
                let env = Env { heights: &rig.heights, colored: &rig.colored, cell: c as f32, w_px: W as f32, h_px: H as f32 };
                if !zoo.visit(name, &env, &mut rng) {
                    eprintln!("debug-render: no creature {name}");
                    return 2;
                }
                let frames = if o.frames > 0 { o.frames } else { (40.0 / rig.dt) as u32 };
                let mut petted = [names.len() > 1; 4];
                for f in 0..frames {
                    rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
                    if let Some(col) = colony.as_mut().filter(|_| f % ant_every == 0) {
                        zoo.hunt_ants(col, c as f32, &rig.heights, rig.sim.gh as i32);
                        let flee = zoo.danger().map(|(x, y, r)| (x / c as f32, y / c as f32, r / c as f32));
                        rig.ant_tick(col, &mut view, &mut rng, flee);
                    }
                    let t = f as f32 * rig.dt;
                    if let Some((_, x, amount)) = pour_at.filter(|p| n == 0 && !poured && t >= p.0) {
                        poured = true;
                        rig.edit(|g| {
                            g.pour(x / c as f32, 1500.0 / c as f32, amount, &mut rng);
                        });
                        eprintln!("poured {amount} grains at x {x} (t={t:.1} s)");
                    }
                    for (k, at) in [4.0f32, 9.0, 9.3, 9.6].iter().enumerate() {
                        if !petted[k] && t >= *at {
                            petted[k] = true;
                            if let Some(b) = zoo.hitbox() {
                                zoo.pet((b[0] * 0.3 + b[2] * 0.7, b[1] * 0.7 + b[3] * 0.3), false);
                            }
                        }
                    }
                    if f % (1.0 / rig.dt).round() as u32 == 0 {
                        eprintln!("t={t:.0}s {} hitbox {:?} objects {:?}", zoo.status().unwrap_or_default(), zoo.hitbox().map(|b| b.map(|v| v as i32)), zoo.objects);
                    }
                    if f % every == 0 && zoo.active() {
                        rig.snapshot(&p(&format!("{shot:03}")));
                        shot += 1;
                    }
                    if !zoo.active() {
                        eprintln!("{name} left after {t:.1} s, pets {}", zoo.pet_count());
                        if let Some(col) = colony.as_ref() {
                            eprintln!("colony after the visit: {} | {} tunnel cells open", col.summary(), col.tunnel_cells().count());
                        }
                        break;
                    }
                }
            }
            rig.run(200);
            rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
            profile(&rig, "after");
            rig.snapshot(&p("after"));
            if let Some(col) = colony.as_mut() {
                // The survivors come back and repair (accelerated: 10 ticks = 1 s).
                for k in 1..=3000 {
                    zoo.hunt_ants(col, c as f32, &rig.heights, rig.sim.gh as i32);
                    rig.ant_tick(col, &mut view, &mut rng, None);
                    if k % 1000 == 0 {
                        eprintln!("repair tick {k}: {}", col.summary());
                        rig.snapshot(&p(&format!("repair{k:04}")));
                    }
                }
            }
        }
        "spike" => {
            // A tall 20-cell-wide column of sand on the floor must avalanche out to the
            // angle of repose.
            rig.edit(|g| {
                let x0 = g.w / 2 - 10;
                for y in g.h / 3..g.h {
                    for x in x0..x0 + 20 {
                        let i = (y * g.w + x) as usize;
                        if g.data[i] == 0 {
                            g.data[i] = rng.grain();
                        }
                    }
                }
            });
            rig.wind_left = 0;
            for k in 0..10 {
                let m = rig.run(60);
                eprintln!("second {k}: moved {m}; {}", slope_report(&mut rig));
                let hs = rig.sim.read_heights_blocking(&rig.gpu);
                eprintln!("  gpu heights 950..970: {:?}", &hs[950..970]);
            }
            rig.snapshot(&p("settled"));
        }
        v if v.starts_with("frametime:") => {
            // Draw cost of a visitor (`frametime:camel`) in the configured visitor style: a heap,
            // `ctl visit`, frozen SAND_FRAMETIME_AT s in (default 6, well on screen), then
            // --frames renders (default 400) timed with and without it drawn, interleaved so
            // load from other GPU users hits both alike. Prints median / p10 / p90 ms.
            let name = &v["frametime:".len()..];
            rig.run(600);
            rig.edit(|g| {
                g.pour(1900.0 / c as f32, 1500.0 / c as f32, 25_000, &mut rng);
            });
            rig.run(500);
            let pal = Palette::load();
            let mut zoo = Zoo::new(&rig.cfg);
            rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
            let env = Env { heights: &rig.heights, colored: &rig.colored, cell: c as f32, w_px: W as f32, h_px: H as f32 };
            if !zoo.visit(name, &env, &mut rng) {
                eprintln!("debug-render: no creature {name}");
                return 2;
            }
            let at: f32 = std::env::var("SAND_FRAMETIME_AT").ok().and_then(|v| v.parse().ok()).unwrap_or(6.0);
            for _ in 0..(at / rig.dt) as u32 {
                rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
            }
            rig.snapshot(&p("frame"));
            let b = rig.rigu.bbox;
            let n = if o.frames > 0 { o.frames } else { 400 };
            let on = rig.rigu.on;
            let (mut with, mut without) = (Vec::new(), Vec::new());
            for k in 0..n + 20 {
                for (shown, times) in [(on, &mut with), (0, &mut without)] {
                    rig.rigu.on = shown;
                    let t = std::time::Instant::now();
                    rig.render();
                    // The first frames warm up pipelines and caches.
                    if k >= 20 {
                        times.push(t.elapsed().as_secs_f64() * 1e3);
                    }
                }
            }
            rig.rigu.on = on;
            let stats = |v: &mut Vec<f64>| {
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                (v[v.len() / 2], v[v.len() / 10], v[v.len() * 9 / 10])
            };
            let (wm, w10, w90) = stats(&mut with);
            let (om, o10, o90) = stats(&mut without);
            println!(
                "frametime {name} style {:?} {W}x{H} box {:.0}x{:.0}: with {wm:.3} ms (p10 {w10:.3}, p90 {w90:.3}); without {om:.3} ms (p10 {o10:.3}, p90 {o90:.3}); visitor {:.3} ms",
                rig.cfg.visitor_style,
                b[2] - b[0],
                b[3] - b[1],
                wm - om
            );
        }
        s => {
            eprintln!("debug-render: unknown scenario {s}");
            return 2;
        }
    }
    0
}
