//! Creatures that eat sand. A creature runs on the CPU (state machine, rig, particles) and
//! talks to the GPU through a small per-frame interface: a suck request (grains within a
//! radius are removed from the grid and handed back with their colours), a rig uniform drawn
//! by the render shader as smooth SDF shapes, and a list of particles.
//!
//! Only the elephant exists so far; another animal implements [`Creature`] and is added to
//! [`Kind`].

use crate::config::Palette;
use crate::grid::Rng;

pub const TRUNK_JOINTS: usize = 12;
pub const MAX_PARTICLES: usize = 8192;

/// What a creature sees: the resting pile height per grid column (cells), the number of
/// window-coloured grains per column, and the surface size.
pub struct Env<'a> {
    pub heights: &'a [u32],
    pub colored: &'a [u32],
    /// Logical (= physical at scale 1) pixels per cell.
    pub cell: f32,
    pub w_px: f32,
    pub h_px: f32,
}

impl Env<'_> {
    /// Ground (top of the resting pile) at pixel column `x`, in pixels from the top.
    pub fn ground(&self, x: f32) -> f32 {
        if self.heights.is_empty() {
            return self.h_px;
        }
        let c = ((x / self.cell) as i32).clamp(0, self.heights.len() as i32 - 1) as usize;
        self.h_px - self.heights[c] as f32 * self.cell
    }

    /// Best column (pixels) to eat at, between `lo` and `hi`: tall heaps and window-coloured
    /// grains first. Returns the x and its score (0 when there is nothing worth eating).
    pub fn best_heap(&self, lo: f32, hi: f32) -> (f32, f32) {
        let n = self.heights.len();
        if n == 0 {
            return ((lo + hi) * 0.5, 0.0);
        }
        let floor = {
            let mut hs: Vec<u32> = self.heights.to_vec();
            hs.sort_unstable();
            hs[n / 5] as f32
        };
        let (c0, c1) = (((lo / self.cell) as usize).min(n - 1), ((hi / self.cell) as usize).min(n - 1));
        let win = 30usize;
        let mut best = (c0, 0.0f32);
        let mut c = c0;
        while c <= c1 {
            let a = c.saturating_sub(win);
            let b = (c + win).min(n - 1);
            let mut s = 0.0;
            for k in a..=b {
                s += (self.heights[k] as f32 - floor).max(0.0) + 1.5 * self.colored[k] as f32;
            }
            s /= (b - a + 1) as f32;
            if s > best.1 {
                best = (c, s);
            }
            c += 4;
        }
        (best.0 as f32 * self.cell + self.cell * 0.5, best.1)
    }
}

/// Remove grains within `r` cells of (x, y) (cell coords), at most `max` this frame.
#[derive(Clone, Copy, Debug)]
pub struct Suck {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub max: u32,
}

/// Rig uniform for the render shader (all positions in surface pixels).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Rig {
    pub on: u32,
    pub _p: [u32; 3],
    pub bbox: [f32; 4],
    /// body ellipse: cx, cy, rx, ry
    pub body: [f32; 4],
    /// head circle: cx, cy, r, smooth-union radius
    pub head: [f32; 4],
    /// cheek circle: cx, cy, r, chew (0..1)
    pub cheek: [f32; 4],
    /// ear ellipse: cx, cy, rx, ry
    pub ear: [f32; 4],
    /// ear angle, facing (+1/-1 with turn squash), blink (0..1), outline width
    pub misc: [f32; 4],
    /// eye: cx, cy, r, _
    pub eye: [f32; 4],
    /// tusk: ax, ay, bx, by
    pub tusk: [f32; 4],
    /// legs: hip.xy, foot.xy (0, 1 far side; 2, 3 near side)
    pub legs: [[f32; 4]; 4],
    /// hip radius, foot radius, _, _
    pub leg_r: [f32; 4],
    /// tail: base.xy, tip.xy
    pub tail: [f32; 4],
    /// trunk joints: x, y, radius, _
    pub trunk: [[f32; 4]; TRUNK_JOINTS],
    /// mouth: cx, cy, r, open (0..1)
    pub mouth: [f32; 4],
    pub body_col: [f32; 4],
    pub dark_col: [f32; 4],
    pub ear_col: [f32; 4],
    pub tip_col: [f32; 4],
}

/// A particle: position in pixels, the grain value (for its colour), size in pixels.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub v: u32,
    pub size: f32,
}

pub trait Creature {
    /// Advance by `dt` seconds. Returns a suck request for this frame, if any.
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck>;
    /// Grains removed from the grid by the last suck: (cell x, cell y, value).
    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng);
    /// Fill the rig uniform and append particles for this frame.
    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette);
    /// Grains eaten (removed from the grid) so far.
    fn eaten(&self) -> u64;
    /// Gone from the screen.
    fn finished(&self) -> bool;
    /// One-line description for logs and `ctl status`.
    fn status(&self) -> String;
    /// Where small things should run from: (x, y, radius) in pixels (e.g. the trunk tip).
    fn danger(&self) -> Option<(f32, f32, f32)>;
}

/// Available creatures. Only the elephant so far.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Elephant,
}

/// The creature currently visiting (if any) plus how much is still to be eaten.
pub struct Zoo {
    pub kind: Kind,
    pub current: Option<Box<dyn Creature>>,
    /// Grains still to eat over this and later visits.
    pub wanted: u64,
    pub scale: f32,
    pub speed: f32,
    pub visits: u32,
}

impl Zoo {
    pub fn new(kind: Kind, scale: f32, speed: f32) -> Zoo {
        Zoo { kind, current: None, wanted: 0, scale, speed, visits: 0 }
    }

    pub fn danger(&self) -> Option<(f32, f32, f32)> {
        self.current.as_ref().and_then(|c| c.danger())
    }

    pub fn status(&self) -> Option<String> {
        self.current.as_ref().map(|c| c.status())
    }

    pub fn active(&self) -> bool {
        self.current.is_some()
    }

    /// Ask for `amount` more grains to be eaten; a creature comes if none is visiting.
    pub fn feed(&mut self, amount: u64, env: &Env, rng: &mut Rng) {
        self.wanted += amount;
        self.visits = 0;
        if self.current.is_none() {
            self.spawn(env, rng);
        }
    }

    fn spawn(&mut self, env: &Env, rng: &mut Rng) {
        self.visits += 1;
        let c: Box<dyn Creature> = match self.kind {
            Kind::Elephant => Box::new(crate::elephant::Elephant::new(env, self.scale, self.speed, self.wanted, rng)),
        };
        self.current = Some(c);
    }

    /// Per frame. Returns a suck request.
    pub fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let c = self.current.as_mut()?;
        let suck = c.update(dt, env, rng);
        if c.finished() {
            let eaten = c.eaten();
            self.wanted = self.wanted.saturating_sub(eaten);
            self.current = None;
            // Another visit if a lot is still wanted (bounded, so `all` always ends).
            if self.wanted > 2000 && self.visits < 4 {
                self.spawn(env, rng);
            } else {
                self.wanted = 0;
            }
        }
        suck
    }

    pub fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        if let Some(c) = self.current.as_mut() {
            c.sucked(grains, cell, rng);
        }
    }

    /// Vanish at once (fullscreen).
    pub fn vanish(&mut self) {
        self.current = None;
        self.wanted = 0;
    }

    pub fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        *rig = bytemuck::Zeroable::zeroed();
        particles.clear();
        if let Some(c) = &self.current {
            c.draw(rig, particles, pal);
        }
        particles.truncate(MAX_PARTICLES);
    }
}
