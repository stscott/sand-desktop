//! The groundskeeper bot: a little boxy robot on treads with a screen face, one antenna and
//! a long wooden rake in its one arm. It rolls in (treads hugging the slope, leaning into the
//! way it is going), its screen sweeps a scan line over the sand,
//! then shows a determined face, and it rakes the rough stretch of the dunes: the rake really
//! moves sand. Each pass rakes toward a bed (a gentle least-squares curve through the stretch,
//! easing into the surface at its ends): it trims whatever stands above the bed around the
//! rake head and spreads the sand it carries over the columns below it, lowest first, slowing
//! down where there is a lot to do, so the jagged dunes end as a smooth, nearly flat bed
//! (optionally combed with packed ridges, `rake_comb`). It hums while it works (a
//! little note, puffs from its exhaust), rakes back once if the stretch is still rough,
//! admires its work (^^, a sparkle), does a happy wiggle and rolls off.
//!
//! If something messes up the sand it has already raked, it stops and turns round: the
//! screen shows "...", then a flat annoyed face, the antenna droops and a sad descending beep
//! sounds (a falling note); then it goes back and rakes that patch again. A click: a happy
//! face, a heart and an antenna wiggle; clicking it again and again: a deadpan "-_-" (or "?").
//!
//! It eats nothing: every grain it lifts goes back down (the pile it pushes along is drawn in
//! front of the rake head). World objects (the cat's poop) are left alone. Rig in local pixels
//! for a right-facing robot standing on y = 0 (y down), scaled by `s`.

use super::{Creature, Env, Flyers, Particle, Rig, Spec, Suck, WorldObject, id_of, tilt};
use crate::config::{Config, Palette};
use crate::grid::{OCC, PACKED, PAL, Rng};
use std::f32::consts::PI;

pub const SPEC: Spec = Spec {
    name: "rake",
    wgsl: include_str!("rake.wgsl"),
    surprise: true,
    default_visits_per_hour: 2.0,
    spawn,
};

/// Config: `rake_scale` (1 = about 205 px tall at 4K), `rake_rate` (grains moved per second),
/// `rake_rough` (how rough the sand must be before it comes on its own; see [`roughness`]),
/// `rake_comb` (comb ridges behind the rake; default off).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("rake_scale", 1.0).clamp(0.4, 2.5);
    let rate = cfg.num("rake_rate", 7000.0).clamp(200.0, 30_000.0);
    let rough = cfg.num("rake_rough", ROUGH);
    // `rake_comb = true`: lay the packed comb ripple behind the rake (off: a smooth bed).
    let comb = matches!(cfg.raw.get("rake_comb"), Some(toml::Value::Boolean(true))) || cfg.num("rake_comb", 0.0) > 0.5;
    let mut r = Rake::new(env, scale, rate, rough, rng);
    r.comb = comb;
    Box::new(r)
}

/// Half-width (columns) of the moving average the target bed is smoothed with.
const SMOOTH: usize = 70;

/// Moving average of `h` over +-`r` columns (edges clamped), run twice (a triangle filter).
fn smooth(h: &[f32], r: usize) -> Vec<f32> {
    let pass = |src: &[f32]| -> Vec<f32> {
        let n = src.len();
        let mut pre = vec![0.0f64; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + src[i] as f64;
        }
        (0..n)
            .map(|i| {
                let a = i.saturating_sub(r);
                let b = (i + r + 1).min(n);
                ((pre[b] - pre[a]) / (b - a) as f64) as f32
            })
            .collect()
    };
    pass(&pass(h))
}

/// How rough the sand is: the mean distance (cells) of the surface from its smoothed version
/// (the bed the robot rakes toward), over the columns that have sand.
pub fn roughness(heights: &[u32]) -> f32 {
    let (dev, sand) = deviation(heights);
    let n = sand.iter().filter(|&&s| s).count();
    if n == 0 { 0.0 } else { dev.iter().zip(&sand).filter(|(_, s)| **s).map(|(d, _)| d).sum::<f32>() / n as f32 }
}

/// Per column: the distance of the surface from the smoothed bed, after averaging over one
/// comb period (so the raked ripple itself is not "rough"), and whether there is sand.
fn deviation(heights: &[u32]) -> (Vec<f32>, Vec<bool>) {
    let h: Vec<f32> = heights.iter().map(|&v| v as f32).collect();
    let fine = smooth(&h, PERIOD as usize / 2);
    let s = smooth(&h, SMOOTH);
    let dev = fine.iter().zip(&s).map(|(a, b)| (a - b).abs()).collect();
    let sand = h.iter().zip(&s).map(|(a, b)| *a > 0.0 || *b > 0.5).collect();
    (dev, sand)
}

/// Default for `rake_rough`: a lone fresh heap is about 6, a settled desktop of soft dunes 1-2.
pub const ROUGH: f32 = 3.0;

/// Surprise visits only to rough sand.
pub fn wants(env: &Env, cfg: &Config) -> bool {
    roughness(env.heights) > cfg.num("rake_rough", ROUGH)
}

type V2 = [f32; 2];

fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}
fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
fn mul(a: V2, s: f32) -> V2 {
    [a[0] * s, a[1] * s]
}
fn lerp(a: V2, b: V2, t: f32) -> V2 {
    add(a, mul(sub(b, a), t))
}
fn rot(v: V2, a: f32) -> V2 {
    let (s, c) = a.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}
fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn approach(v: f32, target: f32, rate: f32) -> f32 {
    if v < target { (v + rate).min(target) } else { (v - rate).max(target) }
}
fn mix3(a: [f32; 3], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

// Local rig (right-facing, tread bottom at y = 0).
/// Tread centre and half-width.
const BASE: V2 = [0.0, -13.0];
const BASE_W: f32 = 36.0;
/// Top of the treads: the body tilts (wiggles) about it.
const PIVOT: V2 = [0.0, -26.0];
/// Body box: centre and half-size; head box likewise.
const BODY: [f32; 4] = [0.0, -72.0, 29.0, 42.0];
const HEAD: [f32; 4] = [4.0, -148.0, 28.0, 21.0];
const SHOULDER: V2 = [14.0, -96.0];
const EXHAUST: V2 = [-27.0, -110.0];
/// Arm segment lengths.
const ARM: f32 = 30.0;
/// Grey exhaust puffs (own-colour grains: the palette flag clear).
const PUFF: u32 = OCC | 0x9a_9a_9a;
/// Where the rake head rides, ahead of the feet, and the tine length.
const RAKE_AHEAD: f32 = 150.0;
const RAKE_W: f32 = 30.0;
const TINES: f32 = 8.0;
/// Ripple period (columns).
const PERIOD: i32 = 15;
/// Comb profile over one period (cells above the bed): a ridge 7 columns wide, 6 cells high.
const RIPPLE: [f32; PERIOD as usize] = [1.0, 3.0, 5.0, 6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
/// The longest stretch raked in one visit (pixels): the roughest window of this width.
const MAX_SPAN: f32 = 1600.0;
/// The raked bed eases into the untouched surface over this many columns at each end.
const TAPER: usize = 40;
/// A raked stretch rougher than this after the first pass gets a second one.
const FINISH: f32 = 1.0;

/// The render shader's grain hash (render.wgsl `hash`), to pick palette grains that come out
/// light: the ridge tops of the comb catch the light.
fn grain_hash(x: u32) -> u32 {
    let mut v = x;
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^= v >> 16;
    v
}

/// Colour seeds that render near the light end of the theme's sand palette.
fn light_seeds(rng: &mut Rng) -> Vec<u32> {
    let mut out = Vec::new();
    for _ in 0..200_000 {
        let seed = rng.next() & 0xFF_FFFF;
        let h = grain_hash(seed);
        let t = (h & 255) as f32 / 255.0;
        let bright = ((h >> 8) & 255) as f32 / 255.0;
        let acc = (h >> 16) & 255;
        if t > 0.88 && bright > 0.8 && acc < 60 {
            out.push(seed);
            if out.len() >= 48 {
                break;
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Enter,
    Scan,
    Rake,
    Turn,
    Sigh,
    Admire,
    Wiggle,
    Leave,
    Happy,
    Deadpan,
    Gone,
}

pub struct Rake {
    s: f32,
    sc: f32,
    x: f32,
    root_y: f32,
    /// Ground slope under it (radians): the whole bot tilts with the sand.
    slope: f32,
    facing: f32,
    turn: f32,
    step: f32,
    t: f32,
    state: State,
    state_t: f32,
    resume: State,
    rate: f32,
    /// Rake back a second time only if the stretch is still rougher than this.
    rough_max: f32,
    light: Vec<u32>,
    /// The rough stretch to rake (pixels) and where this pass ends.
    span: [f32; 2],
    goal: f32,
    passes: u32,
    /// After a re-rake detour, the pass goal to go back to.
    after_redo: Option<f32>,
    /// Target bed (cells per column) for this pass.
    target: Vec<f32>,
    /// Heights as last raked (cells; -1 = not raked) and whether the ripple is laid there.
    raked: Vec<f32>,
    rippled: Vec<bool>,
    /// Its own model of the column heights (cells): updated at once by its own takes and
    /// drops, refreshed from the (possibly lagging) readback where it hasn't worked lately.
    hm: Vec<f32>,
    /// Lay the comb ripple (`rake_comb`).
    comb: bool,
    /// Rake speed factor: it slows down where there is a lot left to level.
    speed_k: f32,
    budget: f32,
    bank: Vec<u32>,
    objects: Vec<f32>,
    patch: Option<[i32; 2]>,
    sighs: u32,
    /// When the rake last took from or put into each column (seconds): its own work is not
    /// a disturbance.
    touched: Vec<f32>,
    /// Body tilt (rad): the happy wiggle.
    tilt: f32,
    /// Drive lean (rad, local: + = forward) on top of the slope, and the smoothed signed
    /// ground speed (px/s) and acceleration it is eased from.
    lean: f32,
    vel: f32,
    acc: f32,
    /// Antenna droop (sad) and wiggle (happy), 0..1.
    droop: f32,
    wiggle: f32,
    dots: f32,
    /// The deadpan face is a "?" this time (after a lot of clicks).
    question: bool,
    blink: f32,
    next_blink: f32,
    pets: u32,
    pet_times: Vec<f32>,
    hurry: bool,
    moved: u64,
    rough0: f32,
    span_rough0: f32,
    gh: f32,
    cell: f32,
    w_px: f32,
    flyers: Flyers,
    extra_drops: Vec<(f32, f32, u32)>,
    hit: [f32; 4],
    /// Rake head, grip and handle top (world) as of the last update.
    pose: [V2; 3],
    /// The turn in progress starts a new pass (not a re-rake detour).
    next_pass: bool,
}

impl Rake {
    pub fn new(env: &Env, scale: f32, rate: f32, rough_max: f32, rng: &mut Rng) -> Rake {
        let s = scale;
        let n = env.heights.len();
        let h: Vec<f32> = env.heights.iter().map(|&v| v as f32).collect();
        let sm = smooth(&h, SMOOTH);
        // The rough stretch: columns well off the smoothed bed, padded.
        let rough: Vec<usize> = (0..n).filter(|&i| (h[i] - sm[i]).abs() > 3.0).collect();
        let (lo, hi) = match (rough.first(), rough.last()) {
            (Some(&a), Some(&b)) => (a as f32 * env.cell - 160.0 * s, b as f32 * env.cell + 160.0 * s),
            _ => (env.w_px * 0.3, env.w_px * 0.7),
        };
        let margin = 140.0 * s;
        let (mut lo, mut hi) = (lo.max(margin), hi.min(env.w_px - margin));
        if hi - lo > MAX_SPAN && n > 0 {
            // Too long for one visit: the roughest window of MAX_SPAN.
            let mut pre = vec![0.0f64; n + 1];
            for i in 0..n {
                pre[i + 1] = pre[i] + (h[i] - sm[i]).abs() as f64;
            }
            let w = (MAX_SPAN / env.cell) as usize;
            let (a, b) = ((lo / env.cell) as usize, ((hi / env.cell) as usize).min(n));
            let best = (a..=b.saturating_sub(w).max(a)).max_by(|&i, &j| {
                let si = pre[(i + w).min(n)] - pre[i];
                let sj = pre[(j + w).min(n)] - pre[j];
                si.total_cmp(&sj)
            });
            let i = best.unwrap_or(a);
            lo = i as f32 * env.cell;
            hi = lo + MAX_SPAN;
        }
        if hi - lo < 600.0 * s {
            let c = 0.5 * (lo + hi);
            lo = (c - 300.0 * s).max(margin);
            hi = (c + 300.0 * s).min(env.w_px - margin);
        }
        // Come in from the nearer side; the rake rides ahead, so start a rake-length short.
        let from_left = lo < env.w_px - hi || (lo - (env.w_px - hi)).abs() < 1.0 && rng.f() < 0.5;
        let facing = if from_left { 1.0 } else { -1.0 };
        let x = if from_left { -260.0 * s } else { env.w_px + 260.0 * s };
        let mut r = Rake {
            s,
            sc: scale,
            x,
            root_y: env.ground(x.clamp(0.0, env.w_px - 1.0)),
            slope: 0.0,
            facing,
            turn: facing,
            step: 0.0,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            resume: State::Rake,
            rate,
            rough_max,
            light: light_seeds(rng),
            span: [lo, hi],
            goal: 0.0,
            passes: 0,
            after_redo: None,
            target: Vec::new(),
            raked: vec![-1.0; n],
            rippled: vec![false; n],
            hm: env.heights.iter().map(|&v| v as f32).collect(),
            comb: false,
            speed_k: 1.0,
            budget: 0.0,
            bank: Vec::new(),
            objects: Vec::new(),
            patch: None,
            sighs: 0,
            touched: vec![-10.0; n],
            tilt: 0.0,
            lean: 0.0,
            vel: 0.0,
            acc: 0.0,
            droop: 0.0,
            wiggle: 0.0,
            dots: 0.0,
            question: false,
            blink: 0.0,
            next_blink: 2.0,
            pets: 0,
            pet_times: Vec::new(),
            hurry: false,
            moved: 0,
            rough0: roughness(env.heights),
            span_rough0: 0.0,
            gh: env.h_px / env.cell,
            cell: env.cell,
            w_px: env.w_px,
            flyers: Flyers::default(),
            extra_drops: Vec::new(),
            hit: [0.0; 4],
            pose: [[0.0; 2]; 3],
            next_pass: false,
        };
        r.goal = r.pass_start();
        r.update_hit();
        r
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    /// Where the feet stand so the rake head is at the start of the span (facing in).
    fn pass_start(&self) -> f32 {
        let start = if self.facing > 0.0 { self.span[0] } else { self.span[1] };
        start - self.facing * RAKE_AHEAD * self.s
    }

    fn pass_end(&self) -> f32 {
        let end = if self.facing > 0.0 { self.span[1] } else { self.span[0] };
        end - self.facing * RAKE_AHEAD * self.s
    }

    fn raking(&self) -> bool {
        matches!(self.state, State::Rake)
    }

    /// Local point to world (the wiggle tilts everything above the treads; the ground slope
    /// tilts all of it).
    fn world(&self, l: V2, upper: bool) -> V2 {
        let mut q = l;
        if upper {
            q = add(rot(sub(l, PIVOT), self.tilt + self.lean), PIVOT);
        }
        let k = if self.turn.abs() < 0.2 { 0.2 * self.turn.signum() } else { self.turn };
        // A little rumble from the motor while it moves.
        let rumble = if upper { 0.6 * (self.step * 5.0).sin() } else { 0.0 };
        let d = tilt([q[0] * self.s * k, (q[1] + rumble) * self.s], self.slope);
        [self.x + d[0], self.root_y + d[1]]
    }

    /// Rake head centre on the sand (world) and the hands' grip (world).
    fn rake_pose(&self, ground: &dyn Fn(f32) -> f32) -> (V2, V2, V2) {
        let s = self.s;
        let f = self.facing * self.turn.abs().max(0.2);
        let st = self.state_t;
        // The rake: riding ahead on the sand while raking; planted upright when standing;
        // swung over through a turn.
        let stroke = if self.raking() { 6.0 * (self.t * 2.2 * PI).sin() } else { 0.0 };
        let mut head_x = self.x + f * (RAKE_AHEAD + stroke) * s;
        let mut head_y = ground(head_x) - TINES * s * 0.6;
        let upright = match self.state {
            State::Admire | State::Wiggle | State::Happy | State::Deadpan | State::Scan => 1.0,
            State::Enter | State::Leave => 0.6,
            State::Turn => (st / 0.9 * PI).sin(),
            State::Sigh => smoothstep(st / 0.35),
            _ => 0.0,
        };
        if upright > 0.0 {
            // Held upright beside it, head in the air.
            // Held upright on the side the body faces (it turns round to sigh).
            let fb = if self.turn.abs() < 0.2 { 0.2 * self.turn.signum() } else { self.turn };
            let up = [self.x + fb * 40.0 * s, self.root_y - 190.0 * s];
            head_x = head_x + (up[0] - head_x) * upright;
            head_y = head_y + (up[1] - head_y) * upright;
        }
        let head = [head_x, head_y];
        let grip = self.world([40.0, -92.0], true);
        // Handle top: from the head through the grip and a little beyond.
        let d = sub(grip, head);
        let len = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1.0);
        let top = add(grip, mul(d, 46.0 * s / len));
        (head, grip, top)
    }

    fn update_hit(&mut self) {
        let s = self.s;
        let a = self.world([-BASE_W - 4.0, -206.0], false);
        let b = self.world([BASE_W + 10.0, 0.0], false);
        self.hit = [a[0].min(b[0]) - 20.0 * s, a[1], a[0].max(b[0]) + 20.0 * s, b[1]];
    }

    fn col(&self, x: f32) -> i32 {
        (x / self.cell).floor() as i32
    }

    /// A new pass: the bed to rake toward. Over the stretch, a gentle curve (a least-squares
    /// quadratic through the current surface, so the stretch keeps its grains), easing into the
    /// untouched surface over the last TAPER columns at each end so neighbouring sand meets it
    /// without a step (nothing avalanches onto the raked bed). Elsewhere: the surface as it is.
    fn new_pass(&mut self, env: &Env) {
        if self.passes == 0 {
            self.span_rough0 = self.span_rough(env);
        }
        let h: Vec<f32> = env.heights.iter().map(|&v| v as f32).collect();
        let n = h.len();
        self.hm = h.clone();
        let soft = smooth(&h, 12);
        let mut bed = h.clone();
        let a = self.col(self.span[0]).clamp(0, n as i32) as usize;
        let b = self.col(self.span[1]).clamp(0, n as i32) as usize;
        if b > a + 8 {
            // Least squares y = c0 + c1 u + c2 u^2 over u in [-1, 1].
            let m = (b - a) as f64;
            let (mut s0, mut s1, mut s2, mut s3, mut s4, mut t0, mut t1, mut t2) = (0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64, 0f64);
            for (i, &y) in h[a..b].iter().enumerate() {
                let u = 2.0 * i as f64 / (m - 1.0) - 1.0;
                let y = y as f64;
                s0 += 1.0;
                s1 += u;
                s2 += u * u;
                s3 += u * u * u;
                s4 += u * u * u * u;
                t0 += y;
                t1 += u * y;
                t2 += u * u * y;
            }
            // Solve the 3x3 normal equations (Cramer).
            let det3 = |m: [[f64; 3]; 3]| {
                m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
            };
            let mm = [[s0, s1, s2], [s1, s2, s3], [s2, s3, s4]];
            let d = det3(mm);
            let coef = if d.abs() > 1e-9 {
                let col = |k: usize| {
                    let mut q = mm;
                    for (r, t) in [t0, t1, t2].iter().enumerate() {
                        q[r][k] = *t;
                    }
                    det3(q) / d
                };
                [col(0), col(1), col(2)]
            } else {
                [t0 / s0.max(1.0), 0.0, 0.0]
            };
            let taper = ((b - a) / 6).min(TAPER);
            for i in a..b {
                let u = 2.0 * (i - a) as f64 / (m - 1.0) - 1.0;
                let fit = (coef[0] + coef[1] * u + coef[2] * u * u) as f32;
                let edge = (i - a).min(b - 1 - i) as f32 / taper.max(1) as f32;
                let w = smoothstep(edge);
                bed[i] = soft[i] + (fit - soft[i]) * w;
            }
        }
        self.target = bed;
        self.passes += 1;
        for r in &mut self.rippled {
            *r = false;
        }
    }

    /// Roughness of the stretch being raked: like [`roughness`], but measured against the
    /// stretch's own smoothed surface (the heaps beyond its ends don't count).
    fn span_rough(&self, env: &Env) -> f32 {
        let n = env.heights.len();
        let (a, b) = (self.col(self.span[0]).clamp(0, n as i32) as usize, self.col(self.span[1]).clamp(0, n as i32) as usize);
        if b <= a {
            return 0.0;
        }
        let (dev, _) = deviation(&env.heights[a..b]);
        dev.iter().sum::<f32>() / dev.len() as f32
    }

    fn near_object(&self, x: f32) -> bool {
        self.objects.iter().any(|&o| (o - x).abs() < 30.0 * self.s)
    }

    /// One frame of raking around the rake head: fill every column below the bed (the carried
    /// sand spread out, the lowest column first, one grain at a time, never a pile), trim the
    /// highest column above it (in front of and behind the head), and optionally comb.
    fn rake_sand(&mut self, dt: f32, env: &Env, head: V2) -> Option<Suck> {
        let n = env.heights.len() as i32;
        if n == 0 || self.target.len() != n as usize || self.hm.len() != n as usize {
            return None;
        }
        let d = if self.facing > 0.0 { 1 } else { -1 };
        let hc = self.col(head[0]);
        let half = (RAKE_W * self.s / self.cell) as i32;
        // Trust the readback again where it hasn't worked for a while; that is also when a
        // finished column's raked height is noted (to notice disturbances later).
        for c in 0..n as usize {
            if self.t - self.touched[c] > 0.6 {
                self.hm[c] = env.heights[c] as f32;
                if self.rippled[c] && self.raked[c] < 0.0 {
                    self.raked[c] = self.hm[c];
                }
            }
        }
        // The zone it works on: from a little behind the head to a little ahead of it.
        let (z0, z1) = (hc - d * (half + 24), hc + d * (half + 30));
        let zone: Vec<i32> = (z0.min(z1)..=z0.max(z1)).filter(|&c| c >= 1 && c < n - 1).collect();
        self.budget = (self.budget + self.rate * dt).min(self.rate * 0.1);
        // Fill: spread what it carries over the columns below the bed, lowest first.
        let mut drops = (self.rate * dt * 1.2).ceil() as usize;
        while drops > 0 && !self.bank.is_empty() {
            let mut best = (0.5f32, -1);
            for &c in &zone {
                let deficit = self.target[c as usize] - self.hm[c as usize];
                if deficit > best.0 && !self.near_object((c as f32 + 0.5) * self.cell) {
                    best = (deficit, c);
                }
            }
            if best.1 < 0 {
                break;
            }
            let c = best.1 as usize;
            let v = self.bank.pop().unwrap_or(0);
            let row = self.gh - self.hm[c].round() - 1.0;
            self.extra_drops.push(((c as f32 + 0.5) * self.cell, (row + 0.5) * self.cell, v & !PACKED));
            self.hm[c] += 1.0;
            self.touched[c] = self.t;
            drops -= 1;
        }
        // How much is left to do here: it slows down over big jobs (and speeds up again).
        let work: f32 = zone.iter().map(|&c| (self.hm[c as usize] - self.target[c as usize]).abs()).sum::<f32>() / zone.len().max(1) as f32;
        let want_k = (1.0 - (work - 0.5) / 3.0).clamp(0.25, 1.0);
        self.speed_k = approach(self.speed_k, want_k, dt * 3.0);
        // Behind the trailing edge of the zone: done. Remember it (to notice disturbances),
        // and comb it if asked to.
        for k in 0..4 {
            let c = hc - d * (half + 24 + k);
            if c < 1 || c >= n - 1 || self.rippled[c as usize] {
                continue;
            }
            let cu = c as usize;
            if (self.hm[cu] - self.target[cu]).abs() > 1.5 {
                continue;
            }
            if !self.comb || self.near_object((c as f32 + 0.5) * self.cell) {
                self.rippled[cu] = true;
                self.raked[cu] = -1.0;
                continue;
            }
            // The comb: ridges every PERIOD columns on the bed line, packed so they hold.
            let hc0 = self.hm[cu].round();
            let ridge = RIPPLE[c.rem_euclid(PERIOD) as usize];
            let want = self.target[cu].round() + ridge;
            let fill = (want - hc0).max(0.0) as usize;
            if self.bank.len() < fill {
                continue;
            }
            self.rippled[cu] = true;
            let x = (c as f32 + 0.5) * self.cell;
            for i in 0..fill {
                let v = self.bank.pop().unwrap_or(0);
                let packed = i + ridge as usize >= fill;
                let row = self.gh - hc0 - 1.0 - i as f32;
                // The top two grains of a ridge in a light sand shade.
                let v = if packed && i + 2 >= fill && ridge >= 3.0 && !self.light.is_empty() {
                    OCC | PAL | self.light[(cu + i) % self.light.len()]
                } else {
                    v
                };
                self.extra_drops.push((x, (row + 0.5) * self.cell, if packed { v | PACKED } else { v }));
            }
            self.hm[cu] = hc0 + fill as f32;
            self.touched[cu] = self.t;
            self.raked[cu] = -1.0;
        }
        // Trim: one bite a frame off the highest column above the bed.
        if self.budget < 4.0 || self.bank.len() > 4000 {
            return None;
        }
        let mut best = (0.8f32, -1);
        for &c in &zone {
            let excess = self.hm[c as usize] - self.target[c as usize];
            if excess > best.0 && !self.near_object((c as f32 + 0.5) * self.cell) {
                best = (excess, c);
            }
        }
        let c = if best.1 >= 0 {
            best.1
        } else if self.comb && self.bank.len() < 24 {
            // A few grains in hand for the comb: a gap between ridges just ahead.
            let mut c = hc + d * (half / 2);
            while RIPPLE[c.rem_euclid(PERIOD) as usize] > 0.0 {
                c += d;
            }
            if c < 1 || c >= n - 1 {
                return None;
            }
            c
        } else {
            return None;
        };
        let excess = best.0.max(1.0);
        // A bite no deeper than the excess: a disc centred half its radius under the top.
        let r = (excess * 0.55).clamp(1.2, 5.0);
        let top = self.gh - self.hm[c as usize];
        let cy = top + r * 0.5;
        // What the disc takes off each column it covers, and its total.
        let mut take = 0.0;
        let ri = r.ceil() as i32;
        for k in -ri..=ri {
            let cc = c + k;
            if cc < 0 || cc >= n {
                continue;
            }
            let dx = k as f32;
            if dx.abs() > r {
                continue;
            }
            let bottom = cy + (r * r - dx * dx).sqrt();
            let ctop = self.gh - self.hm[cc as usize];
            let depth = (bottom - ctop).max(0.0);
            take += depth;
            self.hm[cc as usize] -= depth;
            self.touched[cc as usize] = self.t;
        }
        let take = take.min(self.budget).max(1.0);
        self.budget -= take;
        Some(Suck { x: c as f32 + 0.5, y: cy, r, max: take.ceil() as u32 })
    }

    /// Something disturbed sand it already raked (far enough behind the head): the patch.
    fn disturbed(&self, env: &Env, head_c: i32) -> Option<[i32; 2]> {
        let n = env.heights.len() as i32;
        let d = if self.facing > 0.0 { 1 } else { -1 };
        let mut run = 0;
        let mut start = 0;
        for k in 60..500 {
            let c = head_c - d * k;
            if c < 1 || c >= n - 1 {
                break;
            }
            let r = self.raked[c as usize];
            if r >= 0.0 && self.t - self.touched[c as usize] > 4.0 && (env.heights[c as usize] as f32 - r).abs() > 5.0 {
                if run == 0 {
                    start = c;
                }
                run += 1;
                if run >= 6 {
                    // Extend to the end of the messed-up stretch.
                    let mut end = c;
                    let mut k2 = k + 1;
                    while k2 < 700 {
                        let c2 = head_c - d * k2;
                        if c2 < 1 || c2 >= n - 1 {
                            break;
                        }
                        let r2 = self.raked[c2 as usize];
                        if r2 < 0.0 || (env.heights[c2 as usize] as f32 - r2).abs() <= 5.0 {
                            break;
                        }
                        end = c2;
                        k2 += 1;
                    }
                    return Some([start.min(end), start.max(end)]);
                }
            } else {
                run = 0;
            }
        }
        None
    }

    /// Put down everything in hand: into the columns below the bed over the raked stretch,
    /// lowest first (no lump); anything left over into the lowest columns nearby.
    fn flush_bank(&mut self, env: &Env, at: V2) {
        let n = env.heights.len() as i32;
        if n == 0 {
            self.bank.clear();
            return;
        }
        let (lo, hi) = if self.target.len() == n as usize {
            (self.col(self.span[0]).clamp(0, n - 1), self.col(self.span[1]).clamp(0, n - 1))
        } else {
            let c0 = self.col(at[0]);
            ((c0 - 150).max(0), (c0 + 150).min(n - 1))
        };
        let mut h: Vec<f32> = (lo..=hi).map(|c| self.hm.get(c as usize).copied().unwrap_or(env.heights[c as usize] as f32)).collect();
        let bed: Vec<f32> = (lo..=hi).map(|c| self.target.get(c as usize).copied().unwrap_or(0.0)).collect();
        for v in std::mem::take(&mut self.bank) {
            // The column furthest below its bed (or, all filled, the lowest).
            let (i, _) = h.iter().zip(&bed).enumerate().fold((0, f32::MIN), |b, (i, (&hv, &bv))| {
                let score = if bv > 0.0 { bv - hv } else { -hv };
                if score > b.1 { (i, score) } else { b }
            });
            let c = lo + i as i32;
            let row = self.gh - h[i].round() - 1.0;
            self.extra_drops.push(((c as f32 + 0.5) * self.cell, (row + 0.5) * self.cell, v & !PACKED));
            h[i] += 1.0;
        }
    }
}

impl Creature for Rake {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        let sc = self.sc;
        self.t += dt;
        self.state_t += dt;
        self.cell = env.cell;
        self.w_px = env.w_px;
        self.gh = env.h_px / env.cell;
        if self.raked.len() != env.heights.len() {
            let n = env.heights.len();
            self.raked = vec![-1.0; n];
            self.rippled = vec![false; n];
            self.hm = env.heights.iter().map(|&v| v as f32).collect();
            self.touched = vec![-10.0; n];
            self.target.clear();
        }
        let st = self.state_t;
        let x0 = self.x;
        let ground = |x: f32| env.ground(x.clamp(0.0, env.w_px - 1.0));
        if self.hurry && !matches!(self.state, State::Leave | State::Gone) {
            let (head, _, _) = self.rake_pose(&ground);
            self.flush_bank(env, head);
            self.facing = if self.x < env.w_px * 0.5 { -1.0 } else { 1.0 };
            self.set(State::Leave);
        }
        let mut suck = None;
        let walk_speed = 180.0 * sc;
        let rake_speed = 260.0 * sc;
        let mut moving = 0.0;
        match self.state {
            State::Enter => {
                let goal = self.goal;
                let step = (walk_speed * dt).min((goal - self.x).abs());
                self.x += step * (goal - self.x).signum();
                moving = step;
                if (goal - self.x).abs() < 0.5 {
                    self.set(State::Scan);
                }
            }
            State::Scan => {
                // The screen sweeps a scan line over the sand, then: determined.
                if st > 1.5 {
                    self.new_pass(env);
                    self.goal = self.pass_end();
                    self.set(State::Rake);
                }
            }
            State::Rake => {
                let (head, _, _) = self.rake_pose(&ground);
                let goal = self.goal;
                let step = (rake_speed * self.speed_k * dt).min((goal - self.x).abs());
                self.x += step * (goal - self.x).signum();
                moving = step;
                suck = self.rake_sand(dt, env, head);
                if (self.t * 5.0).fract() < dt * 5.0 {
                    let v = self.bank.last().copied().unwrap_or_else(|| rng.grain());
                    let sp = (20.0 + rng.f() * 40.0) * sc;
                    let fx = -self.facing * (0.5 + 0.5 * rng.f());
                    self.flyers.dust([head[0] - self.facing * RAKE_W * s, head[1]], [fx * sp, -sp * 0.6], v, 1.8 * sc.max(0.7));
                }
                // Puffs from the little exhaust pipe.
                if (self.t * 3.0).fract() < dt * 3.0 {
                    let ex = self.world(EXHAUST, true);
                    let vel = [-self.facing * (10.0 + rng.f() * 14.0) * sc, -(28.0 + rng.f() * 18.0) * sc];
                    self.flyers.dust(ex, vel, PUFF, 3.6 * sc.max(0.7));
                }
                // Someone messed up the sand behind it?
                if self.patch.is_none() && self.sighs < 1 {
                    if let Some(p) = self.disturbed(env, self.col(head[0])) {
                        self.patch = Some(p);
                        self.sighs += 1;
                        self.set(State::Sigh);
                    }
                }
                if self.state == State::Rake && (goal - self.x).abs() < 0.5 {
                    if let Some(g) = self.after_redo.take() {
                        // Patch re-raked: back to where it was.
                        self.goal = g;
                        self.patch = None;
                        self.facing = -self.facing;
                        self.next_pass = false;
                        self.set(State::Turn);
                    } else if self.passes < 2 && !self.hurry && self.span_rough(env) > FINISH.min(self.rough_max) {
                        // Still rough here: once more, back the other way.
                        self.facing = -self.facing;
                        self.next_pass = true;
                        self.set(State::Turn);
                    } else {
                        let (head, _, _) = self.rake_pose(&ground);
                        self.flush_bank(env, head);
                        self.set(State::Admire);
                    }
                }
            }
            State::Turn => {
                self.turn = approach(self.turn, self.facing, dt / 0.45);
                if st > 0.9 {
                    self.turn = self.facing;
                    if self.next_pass {
                        self.next_pass = false;
                        self.new_pass(env);
                        self.goal = self.pass_end();
                    }
                    self.set(State::Rake);
                }
            }
            State::Sigh => {
                // Turns round to look at the mess: "...", a flat annoyed face, the antenna
                // droops, a sad falling beep. It stays turned: it is about to go back anyway.
                let back = st > 0.2;
                self.turn = approach(self.turn, if back { -self.facing } else { self.facing }, dt / 0.22);
                self.dots = ((st - 0.5) / 0.25).clamp(0.0, 3.0);
                self.droop = smoothstep((st - 1.2) / 0.5);
                if st > 2.5 {
                    self.dots = 0.0;
                    // By now the mess has landed: measure it again, with a margin.
                    let hc = self.col(self.pose[0][0]);
                    let p0 = self.disturbed(env, hc).or(self.patch).unwrap_or([0, 0]);
                    let n = env.heights.len() as i32;
                    let p = [(p0[0] - 50).max(0), (p0[1] + 50).min(n - 1)];
                    self.patch = Some(p);
                    // Go back and rake it: the head must pass beyond the far end of the patch.
                    let d = self.facing;
                    let far = if d > 0.0 { p[0] } else { p[1] } as f32 * self.cell;
                    for c in p[0]..=p[1] {
                        if let Some(r) = self.rippled.get_mut(c as usize) {
                            *r = false;
                        }
                        if let Some(r) = self.raked.get_mut(c as usize) {
                            *r = -1.0;
                        }
                    }
                    // Fresh target over the patch (the new sand changes the bed a little).
                    let h: Vec<f32> = env.heights.iter().map(|&v| v as f32).collect();
                    self.target = smooth(&h, SMOOTH);
                    self.after_redo = Some(self.goal);
                    self.facing = -self.facing;
                    self.goal = (far - self.facing * RAKE_AHEAD * s).clamp(60.0 * s, env.w_px - 60.0 * s);
                    self.set(State::Turn);
                }
            }
            State::Admire => {
                // Looks over the work: ^^ and a sparkle.
                if st > 3.2 {
                    self.set(State::Wiggle);
                }
            }
            State::Wiggle => {
                // A happy little wiggle on its treads.
                let k = (1.0 - st / 1.4).max(0.0);
                self.tilt = 0.14 * (st * 2.0 * PI * 3.0).sin() * k;
                self.wiggle = k;
                if st > 1.4 {
                    self.tilt = 0.0;
                    self.facing = if self.x < env.w_px * 0.5 { -1.0 } else { 1.0 };
                    self.turn = self.facing;
                    let r = roughness(env.heights);
                    eprintln!(
                        "sand-desktop: rake visit: raked stretch roughness {:.2} -> {:.2} ({} pass{}), whole surface {:.2} -> {:.2}, {} grains moved, petted {} times",
                        self.span_rough0,
                        self.span_rough(env),
                        self.passes,
                        if self.passes == 1 { "" } else { "es" },
                        self.rough0,
                        r,
                        self.moved,
                        self.pets
                    );
                    self.set(State::Leave);
                }
            }
            State::Leave => {
                let sp = if self.hurry { 300.0 * sc } else { walk_speed };
                self.x += self.facing * sp * dt;
                moving = sp * dt;
                if self.x < -300.0 * s || self.x > env.w_px + 300.0 * s {
                    self.set(State::Gone);
                }
            }
            State::Happy => {
                self.wiggle = smoothstep(st / 0.2) * (1.0 - smoothstep((st - 1.3) / 0.3));
                if st > 1.6 {
                    let r = self.resume;
                    self.set(r);
                }
            }
            State::Deadpan => {
                if st > 2.0 {
                    let r = self.resume;
                    self.set(r);
                }
            }
            State::Gone => {}
        }
        if !matches!(self.state, State::Turn | State::Sigh) {
            self.turn = approach(self.turn, self.facing, dt / 0.3);
        }
        if !matches!(self.state, State::Happy | State::Wiggle) {
            self.wiggle = approach(self.wiggle, 0.0, dt * 4.0);
        }
        if self.state != State::Wiggle {
            self.tilt = approach(self.tilt, 0.0, dt * 1.5);
        }
        if self.state != State::Sigh {
            self.droop = approach(self.droop, 0.0, dt * 1.5);
            self.dots = 0.0;
        }
        // Treads (and the motor rumble) turn with the distance rolled.
        self.step += moving / (9.0 * s);
        // Lean into the drive: forward while driving / speeding up, back when braking or
        // reversing, eased back upright (relative to the treads) when stopped.
        if dt > 0.0 {
            let v = (self.x - x0) / dt;
            let k = 1.0 - (-dt * 8.0).exp();
            let nv = self.vel + (v - self.vel) * k;
            self.acc += ((nv - self.vel) / dt - self.acc) * k;
            self.vel = nv;
            let fwd = self.turn.signum();
            let want = (0.07 * self.vel * fwd / (180.0 * sc) + 0.04 * self.acc * fwd / (600.0 * sc)).clamp(-0.14, 0.14);
            self.lean += (want - self.lean) * (1.0 - (-dt * 5.0).exp());
        }
        let g = ground(self.x);
        self.root_y = if self.root_y == 0.0 { g } else { approach(self.root_y, g, 300.0 * sc * dt) };
        // Treads lie along the sand: the slope between the ground under their front and back,
        // eased so single grains don't jitter it.
        let want = env.slope(self.x - BASE_W * s, self.x + BASE_W * s);
        self.slope += (want - self.slope) * (1.0 - (-dt * 6.0).exp());
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink = 1.0;
            self.next_blink = 2.5 + rng.f() * 3.0;
        }
        self.blink = approach(self.blink, 0.0, dt * 8.0);
        let (head, grip, top) = self.rake_pose(&ground);
        self.pose = [head, grip, top];
        self.flyers.update(dt, env, head, 300.0 * sc, 700.0 * sc);
        self.update_hit();
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], _cell: f32, _rng: &mut Rng) {
        // Into the pile pushed along in front of the rake.
        self.moved += grains.len() as u64;
        for g in grains {
            self.bank.push(g[2] & !PACKED);
        }
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        let f = self.facing;
        rig.on = id_of("rake");
        let [head, grip, top] = self.pose;
        let st = self.state_t;
        // The body's facing (it turns round to look back when it sighs).
        let fb = if self.turn >= 0.0 { 1.0 } else { -1.0 };
        let base = self.world(BASE, false);
        let body = self.world([BODY[0], BODY[1]], true);
        let hd = self.world([HEAD[0], HEAD[1]], true);
        let sh = self.world(SHOULDER, true);
        let ex = self.world(EXHAUST, true);
        // The arm: two segments from the shoulder to the hand on the rake, elbow down.
        let hand = grip;
        let d = sub(hand, sh);
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().clamp(1.0, 2.0 * ARM * s - 0.5);
        let mid = lerp(sh, hand, 0.5);
        let h = ((ARM * s).powi(2) - (l * 0.5).powi(2)).max(0.0).sqrt();
        let n = [-d[1] / l, d[0] / l];
        let e1 = add(mid, mul(n, h));
        let e2 = add(mid, mul(n, -h));
        let elbow = if e1[1] > e2[1] { e1 } else { e2 };
        // Antenna: up from the head, drooping back when sad, wiggling when happy.
        let a_base = self.world([HEAD[0] - 8.0, HEAD[1] - HEAD[3]], true);
        let ang = -1.9 * self.droop + 0.45 * self.wiggle * (self.t * 24.0).sin() + self.tilt + self.lean;
        let a_dir = rot([0.0, -1.0], ang * fb + self.slope);
        let a_tip = add(a_base, mul(a_dir, 26.0 * s));
        let a_mid = add(add(a_base, mul(a_dir, 13.0 * s)), mul(rot(a_dir, PI * 0.5), 3.0 * s * self.droop * fb));
        let blink_light = if (self.t * 1.6).fract() < 0.18 { 1.0 } else { 0.25 };
        // Screen face: 0 neutral, 1 determined, 2 scanning, 3 "...", 4 annoyed, 5 happy ^^,
        // 6 deadpan -_-, 7 "?".
        let (face, param) = match self.state {
            State::Scan if st < 1.1 => (2.0, st / 1.1),
            State::Scan | State::Rake | State::Turn => (1.0, self.blink),
            State::Sigh if st < 0.5 => (0.0, 0.0),
            State::Sigh if st < 1.4 => (3.0, self.dots),
            State::Sigh => (4.0, 0.0),
            State::Admire | State::Wiggle | State::Happy => (5.0, 0.0),
            State::Deadpan if self.question => (7.0, 0.0),
            State::Deadpan => (6.0, 0.0),
            _ => (0.0, self.blink),
        };
        // Emote over the head: 1 hum note, 2 sad falling beep, 3 heart, 4 sparkle.
        let (emote, phase) = match self.state {
            State::Rake => (1.0, (self.t * 0.8).fract()),
            State::Sigh if st > 1.2 => (2.0, ((st - 1.2) / 1.2).min(1.0)),
            State::Happy => (3.0, st / 1.6),
            State::Admire | State::Wiggle => (4.0, (self.t * 1.5).fract()),
            _ => (0.0, 0.0),
        };
        rig.trunk[0] = [base[0], base[1], BASE_W * s, fb];
        // Body angle in world: the slope plus the local tilt/lean (mirrored with the facing).
        rig.trunk[1] = [body[0], body[1], (self.tilt + self.lean) * fb + self.slope, self.step];
        rig.trunk[2] = [hd[0], hd[1], face, param];
        rig.trunk[3] = [a_tip[0], a_tip[1], blink_light, self.slope];
        rig.trunk[4] = [a_base[0], a_base[1], a_mid[0], a_mid[1]];
        rig.trunk[5] = [sh[0], sh[1], elbow[0], elbow[1]];
        rig.trunk[6] = [hand[0], hand[1], self.blink, 0.0];
        rig.trunk[7] = [ex[0], ex[1], emote, phase];
        rig.trunk[8] = [top[0], top[1], 3.2 * s, 0.0];
        rig.trunk[9] = [head[0], head[1], RAKE_W * s, TINES * s];
        // Paint in the theme (a soft mix toward the accent), dark ink, the screen glow in the
        // accent, the rake's wood.
        rig.body_col = mix3([0.78, 0.74, 0.66], pal.accent, 0.4);
        rig.dark_col = [0.07, 0.07, 0.08, 1.0];
        rig.ear_col = mix3([0.45, 1.0, 0.85], pal.accent, 0.7);
        rig.tip_col = mix3([0.62, 0.45, 0.26], pal.yellow, 0.1);
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        grow(base, BASE_W * s + 8.0 * s);
        grow(body, 50.0 * s);
        grow(hd, 40.0 * s);
        grow(a_tip, 10.0 * s);
        grow(ex, 10.0 * s);
        grow(head, RAKE_W * s + 14.0 * s);
        grow(top, 10.0 * s);
        grow(elbow, 10.0 * s);
        // Emotes over the head.
        grow(add(hd, [0.0, -70.0 * s]), 42.0 * s);
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        // The pile pushed along in front of the rake head (what's in hand right now).
        if self.state == State::Rake && !self.bank.is_empty() {
            let gs = 2.2 * self.sc.max(0.7);
            // A little heap: rows narrowing by one grain (a big load just makes a wider heap).
            let n = self.bank.len().min(45);
            let base = ((2 * n) as f32).sqrt().ceil() as usize;
            let mut i = 0;
            let mut row = 0;
            while i < n {
                let w = base.saturating_sub(row).max(1);
                let cx = head[0] + f * (RAKE_W * s + 6.0 * gs);
                for k in 0..w {
                    if i >= n {
                        break;
                    }
                    let x = cx + (k as f32 - (w as f32 - 1.0) * 0.5) * gs * 1.4;
                    let y = head[1] + TINES * s * 0.5 - (row as f32) * gs * 1.3;
                    particles.push(Particle { x, y, v: self.bank[self.bank.len() - 1 - i], size: gs });
                    i += 1;
                }
                row += 1;
            }
        }
        self.flyers.draw(particles);
    }

    fn eaten(&self) -> u64 {
        0
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }

    fn status(&self) -> String {
        format!("rake {:?}, pass {}, {} grains moved, holding {}, pets {}", self.state, self.passes, self.moved, self.bank.len(), self.pets)
    }

    fn name(&self) -> &'static str {
        "rake"
    }

    fn hurry(&mut self) {
        self.hurry = true;
    }

    fn drops(&mut self) -> Vec<(f32, f32, u32)> {
        let mut d = self.flyers.take_drops();
        d.append(&mut self.extra_drops);
        d
    }

    fn hitbox(&self) -> Option<[f32; 4]> {
        (self.state != State::Gone).then_some(self.hit)
    }

    fn pet(&mut self, _at: (f32, f32), held: bool) {
        if held || matches!(self.state, State::Gone | State::Leave | State::Deadpan | State::Turn | State::Sigh) {
            return;
        }
        self.pets += 1;
        self.pet_times.retain(|&t| self.t - t < 5.0);
        self.pet_times.push(self.t);
        if self.state == State::Happy {
            // Clicked again (and again) while still smiling: the deadpan screen.
            if self.pet_times.len() >= 3 {
                self.question = self.pet_times.len() >= 5;
                self.set(State::Deadpan);
            }
            return;
        }
        self.resume = self.state;
        self.question = self.pet_times.len() >= 5;
        self.set(if self.pet_times.len() >= 3 { State::Deadpan } else { State::Happy });
    }

    fn objects(&mut self, objs: &mut Vec<WorldObject>) {
        self.objects.clear();
        self.objects.extend(objs.iter().map(|o| o.x));
    }

    fn pets(&self) -> u32 {
        self.pets
    }
}
