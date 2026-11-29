//! Creatures that visit the sand: the elephant (eats the excess) and surprise visitors (the
//! pug, ...). A creature runs on the CPU (state machine, rig, particles) and talks to the GPU
//! through a small per-frame interface:
//!
//! - a suck request (grains within a radius are removed from the grid and handed back to
//!   [`Creature::sucked`] with their colours),
//! - drops: grains it puts back ([`Creature::drops`], pixels + grain value; they appear in the
//!   first free cell at or above the point and then fall),
//! - a [`Rig`] uniform drawn by its own WGSL function `fs_<name>` in `<name>.wgsl`,
//! - particles (grains in flight, dust, emote hearts: see [`Flyers`] and [`Emotes`]).
//!
//! Adding a creature: write `<name>.rs` (a type implementing [`Creature`] plus a `pub const
//! SPEC: Spec`) and `<name>.wgsl` (`fn fs_<name>(p: vec2<f32>) -> vec4<f32>` drawing from the
//! `rig` uniform; p is in surface pixels), declare `pub mod <name>;` below and add
//! `<name>::SPEC` to [`REGISTRY`]. The scheduler, `ctl visit <name>`, the quiet rule, petting
//! (input box) and the debug scenario `visit:<name>` then work for it. Its config keys are
//! read with [`Config::num`] (`<name>_scale`, `<name>_visits_per_hour`, ...).

use crate::config::{Config, Palette};
use crate::grid::{PACKED, Rng};

pub mod cat;
pub mod elephant;
pub mod beetle;
pub mod ostrich;
pub mod pug;
pub mod sandworm;
pub mod anteater;
pub mod camel;
pub mod rake;
pub mod stars;
pub mod stylegeo;

/// Every creature. Ids (the `rig.on` value its shader is selected by) are the index + 1.
pub const REGISTRY: &[Spec] = &[elephant::SPEC, pug::SPEC, cat::SPEC, ostrich::SPEC, beetle::SPEC, anteater::SPEC, camel::SPEC, sandworm::SPEC, rake::SPEC];

/// Visitors that only come to an ant colony with at least this many ants.
const NEEDS_ANTS: &[(&str, usize)] = &[("anteater", anteater::MIN_ANTS)];

/// Ants a colony needs before `name` visits (0 = it comes anyway).
pub fn min_ants(name: &str) -> usize {
    NEEDS_ANTS.iter().find(|n| n.0 == name).map_or(0, |n| n.1)
}

/// Visitors that only come on their own when the sand suits them (`ctl visit` always works).
const GATES: &[(&str, fn(&Env, &Config) -> bool)] = &[("rake", rake::wants)];

/// Whether `name` wants a surprise visit to this sand.
pub fn wants_visit(name: &str, env: &Env, cfg: &Config) -> bool {
    GATES.iter().find(|g| g.0 == name).is_none_or(|g| (g.1)(env, cfg))
}

/// What a creature sees of the ant colony each ant tick ([`Creature::ants`]).
pub struct AntSight {
    /// Pixels per cell.
    pub cell: f32,
    /// Entrance (cells: the column and its surface row).
    pub entrance: (i32, i32),
    /// Ants (cells).
    pub ants: Vec<(i32, i32)>,
    /// Open tunnel cells.
    pub tunnels: Vec<(i32, i32)>,
    /// Ants eaten by the previous [`AntHunt::eat`].
    pub eaten: u32,
}

/// A creature's answer to [`AntSight`], applied on the next ant tick.
#[derive(Default)]
pub struct AntHunt {
    /// Eat the ant nearest (x, y) if it is within r cells (cells; one ant per tick).
    pub eat: Option<(f32, f32, f32)>,
    /// The ants flee up out of the colony and scatter away from this point (cells).
    pub scare: Option<(f32, f32)>,
}

pub const TRUNK_JOINTS: usize = 12;
pub const MAX_PARTICLES: usize = 8192;

/// A registry entry.
pub struct Spec {
    pub name: &'static str,
    /// Its drawing: defines `fn fs_<name>(p: vec2<f32>) -> vec4<f32>`.
    pub wgsl: &'static str,
    /// Comes on its own at `<name>_visits_per_hour` (Poisson; this is the default rate).
    /// The elephant is not a surprise visitor (it comes for the grain cap and `ctl feed`).
    pub surprise: bool,
    pub default_visits_per_hour: f32,
    /// Make one that walks in now.
    pub spawn: fn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature>,
}

/// The registry id (rig.on) of a creature.
pub fn id_of(name: &str) -> u32 {
    REGISTRY.iter().position(|s| s.name == name).map_or(0, |i| i as u32 + 1)
}

pub fn spec(name: &str) -> Option<&'static Spec> {
    REGISTRY.iter().find(|s| s.name == name)
}

/// The render shader for one visitor style: the shared part plus every creature's drawing,
/// `creature_at` (picks one by `rig.on`) and an `fs_creature` with only that style's path, so
/// the driver compiles just what is drawn. `STYLE` is the style for the shared code too.
pub fn shader_source(base: &str, style: crate::config::VisitorStyle) -> String {
    use crate::config::VisitorStyle as V;
    let mut s = format!("const STYLE: u32 = {}u;\nconst PIXEL_STYLE: bool = {};\n", style as u32, style.pixel_based());
    for v in V::ALL {
        s += &format!("const STYLE_{}: u32 = {}u;\n", v.name().to_uppercase(), v as u32);
    }
    s.push_str(base);
    let body = match style {
        V::Smooth => "creature_at(in.px)",
        V::Pixel => "pixel_creature(in.px)",
        V::Ascii => "ascii_creature(in.px)",
        V::Mono => "mono_creature(in.px, pixel_creature(in.px))",
        V::Term => "term_creature(pixel_creature(in.px))",
        V::Cutout => "cutout_creature(in.px)",
        V::Comic => "comic_creature(in.px)",
        V::Crt => "crt_creature(in.px, pixel_creature(in.px))",
        V::Blueprint => "blueprint_creature(in.px)",
        V::Woodcut => "woodcut_creature(in.px)",
        V::Clay => "clay_creature(in.px)",
        V::Sand => "sand_creature(in.px, pixel_creature(in.px))",
        V::Constellation => "constellation_creature(in.px)",
        V::Deco => "deco_creature(in.px)",
        V::Monet => "monet_creature(in.px)",
        V::Vangogh => "vangogh_creature(in.px)",
        V::Dali => "dali_creature(in.px)",
        V::Psychedelic => "psy_creature(in.px)",
        V::Mosaic => "mosaic_creature(in.px)",
        V::Marble => "marble_creature(in.px)",
    };
    s += &format!("\n@fragment\nfn fs_creature(in: CreatureOut) -> @location(0) vec4<f32> {{\n    return {body};\n}}\n");
    let mut dispatch = String::from("fn creature_at(p: vec2<f32>) -> vec4<f32> {\n    switch rig.on {\n");
    for (i, c) in REGISTRY.iter().enumerate() {
        s.push('\n');
        s.push_str(c.wgsl);
        dispatch += &format!("        case {}u: {{ return fs_{}(p); }}\n", i + 1, c.name);
    }
    dispatch += "        default: { return vec4<f32>(0.0); }\n    }\n}\n";
    s.push('\n');
    s.push_str(&dispatch);
    s
}

/// What a creature sees: the resting pile height per grid column (cells), the number of
/// window-coloured grains per column, and the surface size.
pub struct Env<'a> {
    pub heights: &'a [u32],
    pub colored: &'a [u32],
    /// Pixels per cell.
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

    /// Ground slope between pixel columns `xa` < `xb` (radians, y down: negative when the
    /// ground rises toward `xb`), each end averaged over a few columns so single grains don't
    /// rock a body, and clamped to ±0.45.
    pub fn slope(&self, xa: f32, xb: f32) -> f32 {
        let at = |x: f32| (self.ground(x - 2.0 * self.cell) + self.ground(x) + self.ground(x + 2.0 * self.cell)) / 3.0;
        let (xa, xb) = (xa.clamp(0.0, self.w_px - 1.0), xb.clamp(0.0, self.w_px - 1.0));
        if xb - xa < 1.0 {
            return 0.0;
        }
        ((at(xb) - at(xa)) / (xb - xa)).atan().clamp(-0.45, 0.45)
    }
    /// Grains resting in piles (approximate total).
    pub fn pile_grains(&self) -> u64 {
        self.heights.iter().map(|&h| h as u64).sum()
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

/// Rig uniform for the render shader (all positions in surface pixels). The field names are
/// the elephant's; other creatures reuse the slots freely and document their meaning in their
/// `.wgsl`. `on` and `bbox` (the quad drawn) are set by every creature.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Rig {
    /// Registry id of the creature drawn (0 = none); see [`id_of`].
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
    /// Leg joints (knee or hock), pixels: legs 0, 1 in `knees[0]` (xy, zw), legs 2, 3 in
    /// `knees[1]`. Left zero, the shader draws the leg straight.
    pub knees: [[f32; 4]; 2],
    /// Constellation style: the visitor's stars (see [`stars`]) and the twinkle clock.
    pub stars: [[f32; 4]; stars::STARS],
    pub twinkle: [f32; 4],
    /// Dali and psychedelic styles: see [`stylegeo`] (zero in the other styles).
    pub geo: [[f32; 4]; 3],
}

impl Rig {
    pub fn set_knee(&mut self, leg: usize, k: [f32; 2]) {
        let o = (leg % 2) * 2;
        self.knees[leg / 2][o] = k[0];
        self.knees[leg / 2][o + 1] = k[1];
    }
}

/// The joint of a two-segment leg (`upper` from the hip, `lower` to the foot), bending so the
/// joint points toward `toward` (+1 right, -1 left). Straight when the foot is out of reach.
pub fn leg_joint(hip: [f32; 2], foot: [f32; 2], upper: f32, lower: f32, toward: f32) -> [f32; 2] {
    let d = [foot[0] - hip[0], foot[1] - hip[1]];
    let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
    let dir = [d[0] / l, d[1] / l];
    if l >= upper + lower {
        return [hip[0] + dir[0] * upper, hip[1] + dir[1] * upper];
    }
    let l = l.max((upper - lower).abs() + 1e-3);
    let x = (upper * upper - lower * lower + l * l) / (2.0 * l);
    let h = (upper * upper - x * x).max(0.0).sqrt();
    let mut n = [-dir[1], dir[0]];
    if n[0] * toward < 0.0 {
        n = [-n[0], -n[1]];
    }
    [hip[0] + dir[0] * x + n[0] * h, hip[1] + dir[1] * x + n[1] * h]
}

/// A particle: position in pixels, the grain value (for its colour), size (half-width) in
/// pixels. A value below 0x100 draws an emote heart in the theme accent with alpha v/255.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub v: u32,
    pub size: f32,
}

pub trait Creature {
    /// Registry name.
    fn name(&self) -> &'static str;
    /// Advance by `dt` seconds. Returns a suck request for this frame, if any.
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck>;
    /// Grains removed from the grid by the last suck: (cell x, cell y, value, ok).
    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng);
    /// Fill the rig uniform (`on` = its registry id) and append particles for this frame.
    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette);
    /// Grains eaten (removed from the grid) so far.
    fn eaten(&self) -> u64;
    /// Gone from the screen.
    fn finished(&self) -> bool;
    /// One-line description for logs and `ctl status`.
    fn status(&self) -> String;
    /// Where small things (ants) should run from: (x, y, radius) in pixels.
    fn danger(&self) -> Option<(f32, f32, f32)> {
        None
    }
    /// Wrap up quickly and leave (a game started).
    fn hurry(&mut self);
    /// Grains to put back into the grid (pixels, value): sneezes, digging, spraying.
    fn drops(&mut self) -> Vec<(f32, f32, u32)> {
        Vec::new()
    }
    /// Where its feet (or treads) touch down, pixels: each one leaves a print in the sand.
    fn feet(&self) -> Vec<[f32; 2]> {
        Vec::new()
    }
    /// Width of a footprint, pixels.
    fn foot_width(&self) -> f32 {
        0.0
    }
    /// Clickable box in pixels (x0, y0, x1, y1): while Some, clicks there come to it.
    fn hitbox(&self) -> Option<[f32; 4]> {
        None
    }
    /// Petted (clicked) at a point (pixels); `held` while the button stays down and moves.
    fn pet(&mut self, _at: (f32, f32), _held: bool) {}
    /// The pointer is over it (pixels), or the button was released / the pointer left (None).
    fn look(&mut self, _at: Option<(f32, f32)>) {}
    /// Times petted this visit.
    fn pets(&self) -> u32 {
        0
    }
    /// Hunt the ant colony: called before every ant tick while [`Creature::hunts_ants`].
    fn ants(&mut self, _seen: &AntSight) -> AntHunt {
        AntHunt::default()
    }
    /// It hunts the colony: it gets [`Creature::ants`] calls and wakes a sleeping colony.
    fn hunts_ants(&self) -> bool {
        false
    }
    /// Each frame before `update`: the shared world objects (things left in the sand), to
    /// add to (the cat's poop), mark buried, or take away (the beetle rolls one off).
    fn objects(&mut self, _objs: &mut Vec<WorldObject>) {}
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ObjectKind {
    Poop,
}

/// Something a creature left in the sand. In memory only (not saved with the sand). It rides
/// the sand: lying on the surface it follows it; buried it stays put unless the sand above it
/// goes (then it is back on the surface).
#[derive(Clone, Copy, Debug)]
pub struct WorldObject {
    pub kind: ObjectKind,
    /// Unique per object (creatures use it to find theirs again).
    pub id: u32,
    /// Pixels; y is the object's bottom.
    pub x: f32,
    pub y: f32,
    pub buried: bool,
    /// Look variation (the poop: how many nuggets, 1..3).
    pub size: u32,
}

/// Shared particle helper: grains flying into a mouth/nozzle, grains thrown through the air
/// that land back in the sand (they become drops), and dust that fades.
#[derive(Default)]
pub struct Flyers {
    parts: Vec<Flyer>,
    drops: Vec<(f32, f32, u32)>,
}

struct Flyer {
    pos: [f32; 2],
    vel: [f32; 2],
    v: u32,
    kind: u8,
    life: f32,
    size: f32,
}

impl Flyers {
    /// A grain pulled into `target` (passed to `update`), vanishing when it gets there.
    pub fn eat(&mut self, pos: [f32; 2], v: u32, size: f32) {
        self.push(Flyer { pos, vel: [0.0, -40.0], v, kind: 0, life: 0.0, size });
    }
    /// A grain thrown with a velocity (px/s); it falls and lands back in the sand.
    pub fn throw(&mut self, pos: [f32; 2], vel: [f32; 2], v: u32, size: f32) {
        self.push(Flyer { pos, vel, v, kind: 1, life: 0.0, size });
    }
    /// A puff of dust (fades in 0.6 s, not put back).
    pub fn dust(&mut self, pos: [f32; 2], vel: [f32; 2], v: u32, size: f32) {
        self.push(Flyer { pos, vel, v, kind: 2, life: 0.0, size });
    }
    fn push(&mut self, f: Flyer) {
        if self.parts.len() < 4000 {
            self.parts.push(f);
        }
    }
    /// Move everything; `target` is where eaten grains go, `speed` how fast (px/s).
    /// `gravity` in px/s². Landed thrown grains become drops.
    pub fn update(&mut self, dt: f32, env: &Env, target: [f32; 2], speed: f32, gravity: f32) {
        for p in &mut self.parts {
            p.life += dt;
            match p.kind {
                0 => {
                    let d = [target[0] - p.pos[0], target[1] - p.pos[1]];
                    let dl = (d[0] * d[0] + d[1] * d[1]).sqrt().max(0.5);
                    let k = (20.0 * dt).min(1.0);
                    p.vel = [p.vel[0] * (1.0 - k) + d[0] / dl * speed * k, p.vel[1] * (1.0 - k) + d[1] / dl * speed * k];
                    let step = (p.vel[0] * p.vel[0] + p.vel[1] * p.vel[1]).sqrt() * dt;
                    if step >= dl || p.life > 0.8 {
                        p.life = -1.0;
                    } else {
                        p.pos = [p.pos[0] + p.vel[0] * dt, p.pos[1] + p.vel[1] * dt];
                    }
                }
                1 => {
                    p.vel[1] += gravity * dt;
                    p.pos = [p.pos[0] + p.vel[0] * dt, p.pos[1] + p.vel[1] * dt];
                    let x = p.pos[0].clamp(0.0, env.w_px - 1.0);
                    let g = env.ground(x);
                    if p.vel[1] > 0.0 && p.pos[1] >= g - 1.0 {
                        self.drops.push((x, g - 0.5 * env.cell, p.v & !PACKED));
                        p.life = -1.0;
                    } else if p.life > 4.0 || p.pos[0] < -50.0 || p.pos[0] > env.w_px + 50.0 {
                        p.life = -1.0;
                    }
                }
                _ => {
                    p.vel[1] += gravity * 0.33 * dt;
                    p.pos = [p.pos[0] + p.vel[0] * dt, p.pos[1] + p.vel[1] * dt];
                    if p.life > 0.6 {
                        p.life = -1.0;
                    }
                }
            }
        }
        self.parts.retain(|p| p.life >= 0.0);
    }
    /// Landed grains to hand back via [`Creature::drops`].
    pub fn take_drops(&mut self) -> Vec<(f32, f32, u32)> {
        std::mem::take(&mut self.drops)
    }
    pub fn draw(&self, out: &mut Vec<Particle>) {
        for p in &self.parts {
            out.push(Particle { x: p.pos[0], y: p.pos[1], v: p.v, size: p.size });
        }
    }
}

/// Shared emotes: hearts that float up and fade (drawn by the particle pass in the theme
/// accent colour).
#[derive(Default)]
pub struct Emotes {
    hearts: Vec<([f32; 2], f32, f32)>,
}

impl Emotes {
    pub fn heart(&mut self, pos: [f32; 2], phase: f32) {
        if self.hearts.len() < 24 {
            self.hearts.push((pos, 0.0, phase));
        }
    }
    /// `scale`: creature size factor (rise speed and heart size).
    pub fn update(&mut self, dt: f32, scale: f32) {
        for h in &mut self.hearts {
            h.1 += dt;
            h.0[1] -= 46.0 * scale * dt;
            h.0[0] += 14.0 * scale * dt * (h.2 + h.1 * 4.0).sin();
        }
        self.hearts.retain(|h| h.1 < 1.6);
    }
    pub fn draw(&self, out: &mut Vec<Particle>, scale: f32) {
        for h in &self.hearts {
            let a = (1.0 - h.1 / 1.6).clamp(0.0, 1.0) * (h.1 / 0.15).min(1.0);
            out.push(Particle { x: h.0[0], y: h.0[1], v: (a * 255.0).clamp(1.0, 255.0) as u32, size: (10.0 + 4.0 * h.1) * scale });
        }
    }
    /// Pixels covered (for the rig bounding box): (x, y) list.
    pub fn points(&self) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.hearts.iter().map(|h| h.0)
    }
}

/// The creature currently visiting (if any) plus how much the elephant still has to eat.
pub struct Zoo {
    cfg: Config,
    pub current: Option<Box<dyn Creature>>,
    /// Grains still to eat over this and later elephant visits.
    pub wanted: u64,
    pub visits: u32,
    /// Pets over all visits (for fun, in `ctl status`).
    pub pets: u32,
    /// Things left in the sand (see [`WorldObject`]).
    pub objects: Vec<WorldObject>,
    /// Set when a poop was laid (the scheduler sends the beetle); cleared by the reader.
    pub poop_news: bool,
    /// Per foot: where it last left a print (x), NaN while lifted.
    printed: Vec<f32>,
    /// Footprints made this frame (pixels: x, ground y, width).
    prints: Vec<(f32, f32, f32)>,
    /// Seconds the current visitor has been around (the constellation twinkle).
    age: f32,
    /// What the dali and psychedelic styles draw from beyond the rig.
    geo: stylegeo::StyleGeo,
}

/// Rotate a creature-relative offset (pixels) by the ground slope `a` about its root.
pub fn tilt(d: [f32; 2], a: f32) -> [f32; 2] {
    let (s, c) = a.sin_cos();
    [c * d[0] - s * d[1], s * d[0] + c * d[1]]
}

/// A tail as a hanging chain of `N` links (world pixels, y down). Gravity pulls it straight
/// down and the motion of the point it hangs from swings it, so it trails a walk, swings on
/// through a stop, follows the body round a turn and settles.
#[derive(Clone, Copy)]
pub struct Dangle<const N: usize> {
    p: [[f32; 2]; N],
    v: [[f32; 2]; N],
    base: [f32; 2],
    live: bool,
}

impl<const N: usize> Default for Dangle<N> {
    fn default() -> Self {
        Dangle { p: [[0.0; 2]; N], v: [[0.0; 2]; N], base: [0.0; 2], live: false }
    }
}

impl<const N: usize> Dangle<N> {
    /// Advance by `dt` and return the joints after `base` (the last is the tip).
    ///
    /// `rest[i]` is link i's posed offset from the joint before it; its length is the link's
    /// length. `hold` is how firmly muscle keeps that pose: 0 is a limp rope that hangs
    /// straight down whatever the pose (never swinging much past 67° from straight down,
    /// trailing at most ~17° however fast the base moves), about 400 a held tail that droops a
    /// tenth of its length and wags a little behind the body (no swing limit from 50 up).
    pub fn step(&mut self, base: [f32; 2], rest: &[[f32; 2]; N], hold: f32, dt: f32) -> [[f32; 2]; N] {
        let seg = rest.map(|r| (r[0] * r[0] + r[1] * r[1]).sqrt().max(1e-3));
        let total: f32 = seg.iter().sum();
        let jump = ((base[0] - self.base[0]).powi(2) + (base[1] - self.base[1]).powi(2)).sqrt();
        if !self.live || jump > total * 4.0 {
            // First frame, or it reappeared somewhere else: start at rest, not mid-swing.
            let mut at = base;
            for i in 0..N {
                let d = if hold > 0.0 { rest[i] } else { [0.0, seg[i]] };
                at = [at[0] + d[0], at[1] + d[1]];
                self.p[i] = at;
            }
            self.v = [[0.0; 2]; N];
            self.live = true;
            self.base = base;
        }
        let from = std::mem::replace(&mut self.base, base);
        // A pendulum as long as the whole tail swings about once a second, at any scale.
        let g = total * 40.0;
        // Swinging (motion relative to the base) dies away quickly. Air drag saturates with
        // speed (full below a few tail lengths a second), so moving only trails it gently.
        let damp = 6.0 + hold.sqrt();
        let dtc = dt.min(0.05);
        let bv = [(base[0] - from[0]) / dtc.max(1e-4), (base[1] - from[1]) / dtc.max(1e-4)];
        let vref = total * 4.0;
        let drag = 3.0 * vref / (vref + (bv[0] * bv[0] + bv[1] * bv[1]).sqrt());
        let steps = (dtc * 240.0).ceil().max(1.0) as usize;
        let h = dtc / steps as f32;
        let keep = (-damp * h).exp();
        let air = (-drag * h).exp();
        // A limp rope can't be flung over its root: past 67° from straight down a link is eased
        // back and loses its outward swing. Muscle-held tails are posed freely.
        let limit = (1.0 - hold / 50.0).max(0.0);
        let (lim_s, lim_c) = 67f32.to_radians().sin_cos();
        for n in 1..=steps {
            // The base moves smoothly through the frame, not in one jerk.
            let t = n as f32 / steps as f32;
            let mut prev = [from[0] + (base[0] - from[0]) * t, from[1] + (base[1] - from[1]) * t];
            for i in 0..N {
                let pull = [hold * (prev[0] + rest[i][0] - self.p[i][0]), hold * (prev[1] + rest[i][1] - self.p[i][1])];
                let v0 = [self.v[i][0] + pull[0] * h, self.v[i][1] + (g + pull[1]) * h];
                let v = [(bv[0] + (v0[0] - bv[0]) * keep) * air, (bv[1] + (v0[1] - bv[1]) * keep) * air];
                let q = [self.p[i][0] + v[0] * h, self.p[i][1] + v[1] * h];
                // Keep the link's length; the correction is part of its velocity.
                let d = [q[0] - prev[0], q[1] - prev[1]];
                let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-3);
                let mut d = [d[0] / l, d[1] / l];
                let side = if d[0] >= 0.0 { 1.0 } else { -1.0 };
                let over = limit > 0.0 && d[1] < lim_c;
                if over {
                    let m = 0.25 * limit;
                    let e = [d[0] + (side * lim_s - d[0]) * m, d[1] + (lim_c - d[1]) * m];
                    let el = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-3);
                    d = [e[0] / el, e[1] / el];
                }
                let fixed = [prev[0] + d[0] * seg[i], prev[1] + d[1] * seg[i]];
                let mut v = [(fixed[0] - self.p[i][0]) / h, (fixed[1] - self.p[i][1]) / h];
                if over {
                    // Drop the part of its swing (relative to the base) still heading up and out.
                    let t = [d[1] * side, -d[0] * side];
                    let out = (v[0] - bv[0]) * t[0] + (v[1] - bv[1]) * t[1];
                    if out > 0.0 {
                        v = [v[0] - t[0] * out * limit, v[1] - t[1] * out * limit];
                    }
                }
                self.v[i] = v;
                self.p[i] = fixed;
                prev = fixed;
            }
        }
        self.p
    }
}

impl Zoo {
    pub fn new(cfg: &Config) -> Zoo {
        Zoo { cfg: cfg.clone(), current: None, wanted: 0, visits: 0, pets: 0, objects: Vec::new(), poop_news: false, printed: Vec::new(), prints: Vec::new(), age: 0.0, geo: stylegeo::StyleGeo::new(cfg.visitor_style) }
    }

    /// `ctl visitors`: the drawing changes at once; the elephant's stilt legs (dali) come or
    /// go with its next visit.
    pub fn set_style(&mut self, style: crate::config::VisitorStyle) {
        self.cfg.visitor_style = style;
        self.geo.set_style(style);
    }

    /// Before an ant tick: show a hunting visitor the colony and apply its hunt. `heights`
    /// (pile height per column, cells) and `gh` (grid rows) give the open sand ants that
    /// flee the colony run on.
    pub fn hunt_ants(&mut self, colony: &mut crate::colony::Colony, cell: f32, heights: &[u32], gh: i32) {
        colony.ground.clear();
        colony.ground.extend(heights.iter().map(|&h| gh - h as i32));
        let Some(c) = self.current.as_mut().filter(|c| c.hunts_ants()) else {
            colony.scare = None;
            colony.bite = None;
            return;
        };
        let seen = AntSight {
            cell,
            entrance: colony.entrance,
            ants: colony.ant_cells().collect(),
            tunnels: colony.tunnel_cells().collect(),
            eaten: colony.take_eaten(),
        };
        let hunt = c.ants(&seen);
        colony.bite = hunt.eat;
        colony.scare = hunt.scare;
    }

    pub fn hunts_ants(&self) -> bool {
        self.current.as_ref().is_some_and(|c| c.hunts_ants())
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

    /// Name of the visitor on screen.
    pub fn visitor(&self) -> Option<&'static str> {
        self.current.as_ref().map(|c| c.name())
    }

    /// Ask for `amount` more grains to be eaten; the elephant comes if nobody is visiting.
    /// Returns false if another creature is on screen.
    pub fn feed(&mut self, amount: u64, env: &Env, rng: &mut Rng) -> bool {
        match self.visitor() {
            None => {
                self.wanted += amount;
                self.visits = 0;
                self.spawn_elephant(env, rng);
                true
            }
            Some("elephant") => {
                self.wanted += amount;
                true
            }
            Some(_) => false,
        }
    }

    /// A visitor from the registry walks in, unless someone is already on screen.
    pub fn visit(&mut self, name: &str, env: &Env, rng: &mut Rng) -> bool {
        if self.current.is_some() {
            return false;
        }
        if name == "elephant" {
            return self.feed(env.pile_grains(), env, rng);
        }
        let Some(s) = spec(name) else { return false };
        self.current = Some((s.spawn)(env, &self.cfg, rng));
        self.geo.begin();
        true
    }

    fn spawn_elephant(&mut self, env: &Env, rng: &mut Rng) {
        self.visits += 1;
        let c = &self.cfg;
        let stilts = c.visitor_style == crate::config::VisitorStyle::Dali;
        self.current = Some(Box::new(elephant::Elephant::new(env, c.elephant_scale, c.elephant_speed, c.trunk_reach_px, self.wanted, stilts, rng)));
        self.geo.begin();
    }

    /// Per frame. Returns a suck request.
    pub fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        // Objects ride the sand.
        for o in &mut self.objects {
            let g = env.ground(o.x);
            o.y = if o.buried { o.y.max(g) } else { g };
        }
        self.age = if self.current.is_some() { self.age + dt } else { 0.0 };
        let c = self.current.as_mut()?;
        let poops = |v: &[WorldObject]| v.iter().filter(|o| o.kind == ObjectKind::Poop).count();
        let before = poops(&self.objects);
        c.objects(&mut self.objects);
        if poops(&self.objects) > before {
            self.poop_news = true;
        }
        let suck = c.update(dt, env, rng);
        self.geo.update(dt, env);
        // Footprints: a foot on the sand that has moved since its last print leaves a new one.
        let feet = c.feet();
        let width = c.foot_width();
        // A planted foot that slides less than about half its width doesn't print again.
        let step = (0.6 * width).max(3.0 * env.cell);
        self.printed.resize(feet.len(), f32::NAN);
        for (i, f) in feet.iter().enumerate() {
            let x = f[0].clamp(0.0, env.w_px - 1.0);
            let g = env.ground(x);
            if f[1] < g - 3.0 * env.cell {
                self.printed[i] = f32::NAN;
            } else if self.printed[i].is_nan() || (self.printed[i] - x).abs() > step {
                self.printed[i] = x;
                self.prints.push((x, g, width));
            }
        }
        if c.finished() {
            // A last word on the objects (a poop rolled off on its way out).
            c.objects(&mut self.objects);
            let elephant = c.name() == "elephant";
            let eaten = c.eaten();
            self.pets += c.pets();
            self.current = None;
            if elephant {
                self.wanted = self.wanted.saturating_sub(eaten);
                // Another visit if a lot is still wanted (bounded, so `all` always ends).
                if self.wanted > 2000 && self.visits < 3 {
                    self.spawn_elephant(env, rng);
                } else {
                    self.wanted = 0;
                }
            }
        }
        suck
    }

    pub fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        if let Some(c) = self.current.as_mut() {
            c.sucked(grains, cell, rng);
        }
    }

    /// Cell operations for this frame: grains the visitor puts back (drops) and its
    /// footprints (each pushes the surface grains under a foot aside and packs them, leaving a
    /// dent with a rim). `cell`: pixels per cell.
    pub fn ops(&mut self, cell: f32) -> Vec<crate::colony::Op> {
        use crate::colony::{OP_DROP, OP_PRESS};
        let mut ops: Vec<crate::colony::Op> = self.current.as_mut().map_or_else(Vec::new, |c| c.drops()).into_iter().map(|(x, y, v)| [(x / cell) as u32, (y / cell).max(0.0) as u32, OP_DROP, v]).collect();
        for (x, y, w) in self.prints.drain(..) {
            let (cx, cy) = ((x / cell) as i32, (y / cell).max(0.0) as u32);
            // Every column under the foot loses its top grains (more under a bigger foot: an
            // elephant presses about six deep, a cat two) onto a rim beside the print on its
            // side, spread over half the foot's width: a dent with a raised lip either side.
            let half = ((w / cell / 2.0).round() as i32).max(1);
            let depth = ((w / 10.0).round() as i32).clamp(2, 6);
            for _ in 0..depth {
                for k in 0..half {
                    for (col, to) in [(cx + k, cx + half + k), (cx - 1 - k, cx - half - 1 - k)] {
                        if col >= 0 && to >= 0 {
                            ops.push([col as u32, cy, OP_PRESS, to as u32]);
                        }
                    }
                }
            }
        }
        ops
    }

    pub fn hitbox(&self) -> Option<[f32; 4]> {
        let c = self.current.as_ref()?;
        c.hitbox().map(|b| self.geo.hitbox(b, c.name()))
    }

    /// Pet the visitor if it can be petted.
    pub fn pet(&mut self, at: (f32, f32), held: bool) -> bool {
        match self.current.as_mut() {
            Some(c) if c.hitbox().is_some() => {
                c.pet(self.geo.unwarp(at, c.name()), held);
                true
            }
            _ => false,
        }
    }

    pub fn look(&mut self, at: Option<(f32, f32)>) {
        if let Some(c) = self.current.as_mut() {
            c.look(at.map(|a| self.geo.unwarp(a, c.name())));
        }
    }

    /// Pets so far, including the current visit.
    pub fn pet_count(&self) -> u32 {
        self.pets + self.current.as_ref().map_or(0, |c| c.pets())
    }

    /// A game started: wrap up quickly; no more elephant visits.
    pub fn hurry(&mut self) {
        self.wanted = 0;
        if let Some(c) = self.current.as_mut() {
            c.hurry();
        }
    }

    /// Vanish at once (fullscreen).
    pub fn vanish(&mut self) {
        if let Some(c) = &self.current {
            self.pets += c.pets();
        }
        self.current = None;
        self.wanted = 0;
    }

    pub fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        *rig = bytemuck::Zeroable::zeroed();
        particles.clear();
        if let Some(c) = &self.current {
            c.draw(rig, particles, pal);
            stars::chart(rig, self.age);
            self.geo.apply(rig, c.name());
        }
        particles.truncate(MAX_PARTICLES);
    }
}

/// Steps the shown pose at `visitor_fps` in every style but smooth for a sprite feel: the rig is held
/// between steps while the creature (and its particles) keep moving every frame.
#[derive(Default)]
pub struct PoseClock {
    acc: f32,
}

impl PoseClock {
    /// Whether this frame's `fresh` rig replaces the `shown` one. A creature arriving or leaving
    /// always shows at once.
    pub fn step(&mut self, fps: f32, dt: f32, fresh: &Rig, shown: &Rig) -> bool {
        if fps <= 0.0 || fresh.on != shown.on {
            self.acc = 0.0;
            return true;
        }
        let period = 1.0 / fps;
        self.acc += dt;
        if self.acc < period {
            return false;
        }
        self.acc = (self.acc - period).min(period);
        true
    }

    /// The pose rate for `cfg` (0 = every frame; smooth style never steps; cutout steps at a
    /// stop-motion 16 fps unless `visitor_fps` is set).
    pub fn fps(cfg: &Config) -> f32 {
        use crate::config::VisitorStyle as V;
        match cfg.visitor_style {
            V::Smooth => 0.0,
            V::Cutout if cfg.visitor_fps <= 0.0 => 16.0,
            // Stop-motion: clay steps at 12 fps unless `visitor_fps` says otherwise.
            V::Clay if cfg.visitor_fps <= 0.0 => 12.0,
            // Painted styles hold each pose's brush strokes for a 12 fps step.
            V::Monet | V::Vangogh if cfg.visitor_fps <= 0.0 => 12.0,
            _ => cfg.visitor_fps,
        }
    }
}
