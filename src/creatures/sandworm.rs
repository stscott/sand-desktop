//! "Rumble": a rusty tracked sand dredger grinds in along the dunes, lowers its intake
//! scoop and dredges (real sand up a conveyor into its hopper, a glittering orange plume out
//! the back, exhaust puffing). Then a ripple comes under the sand from the far side: a moving
//! hump of real grains heaving up and falling back. The dredger notices (beacon, "!"), tries
//! to run with its treads racing, far too slowly. The sand erupts under it and an enormous
//! ringed worm bursts up, mouth petals open on rows of crystal teeth and a glowing throat; the
//! dredger sinks in, the petals close, a gulp goes down, and the worm arcs over and dives,
//! its arch sinking away and leaving a crater the sand fills in. Dust settles. One lost tread
//! wheel rolls down a dune.
//!
//! Clicking the dredger sounds its horn (HONK, beacon) and the worm comes a little sooner
//! and faster. Clicking the worm: a small shudder.
//!
//! The dredger is defined in local pixels (right-facing, origin at the bottom centre of its
//! treads, y down), scaled by `scale`. The worm is a spine of 24 joints along a fixed path
//! (straight up out of the sand, a half circle over, straight down), slid along it; the shader
//! hides whatever is below the sand line (16 ground samples).

use super::{Creature, Env, Flyers, Particle, Rig, Spec, Suck, id_of};
use crate::config::{Config, Palette};
use crate::grid::{OCC, PACKED, Rng};
use std::f32::consts::PI;

pub const SPEC: Spec = Spec { name: "sandworm", wgsl: include_str!("sandworm.wgsl"), surprise: true, default_visits_per_hour: 2.0, spawn };

/// Config: `sandworm_scale` (1 = a dredger about 580 px long at 4K; the worm scales with it).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("sandworm_scale", 1.0).clamp(0.4, 2.5);
    Box::new(Sandworm::new(env, scale, rng))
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
fn len(a: V2) -> f32 {
    (a[0] * a[0] + a[1] * a[1]).sqrt()
}
fn rot(v: V2, a: f32) -> V2 {
    let (s, c) = a.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn approach(v: f32, target: f32, rate: f32) -> f32 {
    if v < target { (v + rate).min(target) } else { (v - rate).max(target) }
}
fn mix3(a: [f32; 3], b: [f32; 4], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}
fn rgb(r: f32, g: f32, b: f32) -> u32 {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u32;
    OCC | (c(r) << 16) | (c(g) << 8) | c(b)
}

// Dredger (local px at scale 1, right-facing, origin bottom centre, y down).
const HALF_LEN: f32 = 290.0;
const WHEELS_X: [f32; 2] = [-200.0, 150.0];
/// Scoop hinge and its mouth (relative to the hinge, raised).
const HINGE: V2 = [195.0, -80.0];
const SCOOP_MOUTH: V2 = [92.0, 70.0];
/// Conveyor: from the scoop up to the hopper.
const BELT_A: V2 = [250.0, -45.0];
const BELT_B: V2 = [72.0, -316.0];
const VENT: V2 = [-282.0, -150.0];
const STACKS: [V2; 2] = [[-235.0, -348.0], [-205.0, -348.0]];
const ENTER_SPEED: f32 = 230.0;

// Worm (px at scale 1).
const JOINTS: usize = 24;
const WORM_R: f32 = 330.0;
const SPACING: f32 = 158.0;
const RISE: f32 = 950.0;
const ARC_R: f32 = 520.0;

const MAX_PUFFS: usize = 1800;

#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
enum State {
    Enter,
    Dredge,
    /// The worm's hump comes under the sand.
    Rumble,
    /// Sand erupts, the worm rises with the dredger in its mouth.
    Rise,
    /// The dredger sinks in, petals close, gulp.
    Swallow,
    /// Arcs over and dives.
    Dive,
    /// The arch sinks away under the sand.
    Sink,
    /// Dust settles; the lost wheel rolls.
    After,
    /// Not enough sand to dredge: it turns round and leaves.
    Leave,
    Gone,
}

/// A soft particle (exhaust, ore, dust) with its own life, drag and growth.
struct Puff {
    pos: V2,
    vel: V2,
    life: f32,
    max: f32,
    s0: f32,
    s1: f32,
    v: u32,
    drag: f32,
    grav: f32,
}

struct Wheel {
    pos: V2,
    vel: V2,
    rot: f32,
    rolling: bool,
    rest: f32,
}

pub struct Sandworm {
    s: f32,
    t: f32,
    state: State,
    state_t: f32,
    /// Time scale for the worm phases (hurry makes it brisk).
    pace: f32,
    w_px: f32,
    cell: f32,
    // Dredger.
    x: f32,
    y: f32,
    pitch: f32,
    f: f32,
    tread: f32,
    tread_speed: f32,
    scoop: f32,
    conveyor: f32,
    hopper: f32,
    beacon: f32,
    shake: f32,
    bang_t: f32,
    honk_t: f32,
    stand_x: f32,
    dredge_for: f32,
    lifted: bool,
    /// Grains taken by the current crater (eruption, dive), and the dredger's ground height
    /// when the worm came (it rides the mouth up from there).
    crater: u64,
    lift_y: f32,
    swallowed: bool,
    // Worm.
    side: f32,
    wx: f32,
    wv: f32,
    xe: f32,
    yg: f32,
    dive: f32,
    sig: f32,
    sink: f32,
    open: f32,
    gulp: f32,
    shudder: f32,
    worm_on: bool,
    joints: [V2; JOINTS],
    // Sand.
    acc: f32,
    taken: u64,
    returned: u64,
    reservoir: Vec<u32>,
    recent: Vec<u32>,
    flyers: Flyers,
    drops: Vec<(f32, f32, u32)>,
    puffs: Vec<Puff>,
    stream: Vec<(f32, u32)>,
    wheel: Option<Wheel>,
    ground: [f32; 16],
    gx: [f32; 2],
    bbox: [f32; 4],
    hit: Option<[f32; 4]>,
    pets: u32,
    hurry: bool,
    ore_cols: [u32; 4],
}

impl Sandworm {
    pub fn new(env: &Env, scale: f32, rng: &mut Rng) -> Sandworm {
        let s = scale;
        let w = env.w_px;
        let margin = 500.0 * s;
        let (hx, _) = env.best_heap(margin, (w - margin).max(margin + 1.0));
        // In from the nearer edge, intake at the heap.
        let f = if hx < w * 0.5 { 1.0 } else { -1.0 };
        let x = if f > 0.0 { -HALF_LEN * s - 60.0 } else { w + HALF_LEN * s + 60.0 };
        let stand_x = (hx - f * 230.0 * s).clamp(HALF_LEN * s, w - HALF_LEN * s);
        let enough = env.pile_grains() > 15_000;
        let mut sp = Sandworm {
            s,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            pace: 1.0,
            w_px: w,
            cell: env.cell,
            x,
            y: env.ground(x.clamp(0.0, w - 1.0)),
            pitch: 0.0,
            f,
            tread: 0.0,
            tread_speed: 0.0,
            scoop: 0.0,
            conveyor: 0.0,
            hopper: 0.0,
            beacon: 0.0,
            shake: 0.0,
            bang_t: -10.0,
            honk_t: -10.0,
            stand_x,
            dredge_for: if enough { 4.5 + rng.f() * 1.5 } else { 0.0 },
            lifted: false,
            crater: 0,
            lift_y: 0.0,
            swallowed: false,
            side: 0.0,
            wx: 0.0,
            wv: 0.0,
            xe: 0.0,
            yg: 0.0,
            dive: -f,
            sig: -1e4,
            sink: 0.0,
            open: 0.0,
            gulp: -1e4,
            shudder: 0.0,
            worm_on: false,
            joints: [[0.0; 2]; JOINTS],
            acc: 0.0,
            taken: 0,
            returned: 0,
            reservoir: Vec::new(),
            recent: Vec::new(),
            flyers: Flyers::default(),
            drops: Vec::new(),
            puffs: Vec::new(),
            stream: Vec::new(),
            wheel: None,
            ground: [0.0; 16],
            gx: [0.0, 1.0],
            bbox: [0.0; 4],
            hit: None,
            pets: 0,
            hurry: false,
            ore_cols: [rgb(1.0, 0.55, 0.12), rgb(0.95, 0.44, 0.1), rgb(1.0, 0.7, 0.28), rgb(0.86, 0.36, 0.12)],
        };
        sp.place(env, 1.0);
        sp
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    /// Dredger local point to world pixels.
    fn world(&self, l: V2) -> V2 {
        let sh = self.shake * (self.t * 47.0).sin();
        add([self.x + sh, self.y], mul(rot([self.f * l[0], l[1]], self.f * self.pitch), self.s))
    }

    /// Treads on the sand: height and pitch from the ground under the end wheels.
    fn place(&mut self, env: &Env, k: f32) {
        let s = self.s;
        let g = |x: f32| env.ground(x.clamp(0.0, env.w_px - 1.0));
        let xb = self.x + self.f * WHEELS_X[0] * s;
        let xf = self.x + self.f * WHEELS_X[1] * s;
        let (gb, gf) = (g(xb), g(xf));
        let pitch = ((gf - gb) / ((WHEELS_X[1] - WHEELS_X[0]) * s)).atan().clamp(-0.4, 0.4);
        let y = 0.5 * (gb + gf) + 4.0 * s;
        self.pitch += (pitch - self.pitch) * k;
        self.y += (y - self.y) * k;
    }

    fn intake(&self) -> V2 {
        let a = 0.22 * self.scoop;
        self.world(add(HINGE, rot(SCOOP_MOUTH, a)))
    }

    fn grain(&self, rng: &mut Rng) -> u32 {
        self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(OCC | 0x4000_0000 | (rng.next() & 0xFF_FFFF))
    }

    fn puff(&mut self, p: Puff) {
        if self.puffs.len() < MAX_PUFFS {
            self.puffs.push(p);
        }
    }

    /// Grains it may take this frame at `rate` per second.
    fn budget(&mut self, rate: f32, dt: f32) -> u32 {
        self.acc = (self.acc + rate * dt).min(rate * 0.1 + 1.0);
        let n = self.acc.floor();
        self.acc -= n;
        n as u32
    }

    /// Dust burst of sand-coloured puffs.
    fn dust(&mut self, at: V2, n: usize, speed: f32, size: f32, life: f32, rng: &mut Rng) {
        let s = self.s;
        for _ in 0..n {
            let a = -PI * (0.05 + 0.9 * rng.f());
            let sp = speed * (0.3 + 0.7 * rng.f()) * s;
            let v = self.grain(rng) & !PACKED;
            let r = size * (0.6 + 0.6 * rng.f()) * s;
            self.puff(Puff { pos: at, vel: [a.cos() * sp, a.sin() * sp], life: 0.0, max: life * (0.6 + 0.6 * rng.f()), s0: r * 0.4, s1: r, v, drag: 1.6, grav: 60.0 * s });
        }
    }

    // --- The worm path: up out of the sand at xe, a half circle over, down at xe + 2 R dive.

    fn path(&self, sig: f32) -> V2 {
        let s = self.s;
        let (r, rho) = (RISE * s, ARC_R * s);
        let d = self.dive;
        let lean = 26.0 * s * (self.t * 2.1).sin() * smooth(sig / r) * (self.state <= State::Swallow) as i32 as f32;
        let wob = 7.0 * s * (sig / (150.0 * s) - self.t * 3.0).sin();
        let p = if sig <= r {
            [self.xe + lean + wob, self.yg - sig]
        } else if sig <= r + PI * rho {
            let th = (sig - r) / rho;
            [self.xe + d * rho - d * rho * th.cos(), self.yg - r - rho * th.sin()]
        } else {
            [self.xe + 2.0 * d * rho + wob, self.yg - r + (sig - r - PI * rho)]
        };
        [p[0], p[1] + self.sink]
    }

    fn update_worm(&mut self) {
        let s = self.s;
        let sp = SPACING * s;
        // Hungry nodding while it holds its prey up, a quiver while diving.
        let nod = match self.state {
            State::Rise => 18.0 * s * (self.t * 2.6).sin() * smooth(self.state_t / 0.8),
            State::Swallow => 30.0 * s * (self.t * 3.4).sin(),
            State::Dive => 14.0 * s * (self.t * 5.0).sin() * (1.0 - smooth(self.state_t / 2.4)),
            _ => 0.0,
        };
        for i in 0..JOINTS {
            let sig = self.sig - i as f32 * sp;
            let p = self.path(sig);
            let tg = sub(self.path(sig + 0.25 * sp), self.path(sig - 0.25 * sp));
            let n = mul([-tg[1], tg[0]], 1.0 / len(tg).max(1e-3));
            // A slow wave travelling down the body (fading out where it meets the sand) and
            // the head's nod, each joint trailing the one before.
            let up = smooth((self.yg + self.sink - p[1]) / (1.5 * self.worm_hide()));
            let wave = 12.0 * s * up * (sig / (420.0 * s) - self.t * 3.6).sin();
            let head = (1.0 - i as f32 / 4.0).max(0.0);
            self.joints[i] = add(p, mul(n, wave + nod * head * head));
        }
    }

    /// Mouth rim centre and the direction it faces.
    fn mouth(&self) -> (V2, V2) {
        let a = sub(self.joints[0], self.joints[1]);
        (self.joints[0], mul(a, 1.0 / len(a).max(1e-3)))
    }

    fn worm_hide(&self) -> f32 {
        WORM_R * self.s
    }

    fn start_rumble(&mut self) {
        let s = self.s;
        // From the far side: the side away from where the dredger came in (if there's room
        // for the dive the other way).
        let mut side = self.f;
        let x_dive = self.x - side * 2.0 * ARC_R * s;
        if x_dive < 200.0 * s || x_dive > self.w_px - 200.0 * s {
            side = -side;
        }
        self.side = side;
        self.dive = -side;
        self.wx = (self.x + side * 1500.0 * s).clamp(-200.0, self.w_px + 200.0);
        self.wv = 330.0 * s;
        self.set(State::Rumble);
    }

    fn erupt(&mut self, env: &Env, rng: &mut Rng) {
        let s = self.s;
        self.xe = self.x;
        self.yg = env.ground(self.xe.clamp(0.0, env.w_px - 1.0));
        if self.side == 0.0 {
            self.side = self.f;
            let xd = self.xe + self.side * -2.0 * ARC_R * s;
            if xd < 200.0 * s || xd > self.w_px - 200.0 * s {
                self.side = -self.side;
            }
            self.dive = -self.side;
        }
        self.sig = -2.6 * self.worm_hide();
        self.worm_on = true;
        // It breaks the surface with the petals barely parted; they bloom open as it rises.
        self.open = 0.3;
        self.acc = 0.0;
        self.crater = 0;
        self.lift_y = self.y;
        let at = [self.xe, self.yg];
        self.dust(at, 260, 1100.0, 15.0, 2.2, rng);
        self.set(State::Rise);
        eprintln!("sand-desktop: sandworm: the worm rises at x {:.0}", self.xe);
    }

    fn update_hit(&mut self) {
        let s = self.s;
        if !self.swallowed && self.state < State::Rise || self.state == State::Leave {
            let pts = [self.world([-HALF_LEN, 0.0]), self.world([HALF_LEN, 0.0]), self.world([-HALF_LEN, -350.0]), self.world([HALF_LEN, -350.0])];
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for p in pts {
                b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
            }
            self.hit = Some([b[0] - 6.0 * s, b[1] - 6.0 * s, b[2] + 6.0 * s, b[3] + 6.0 * s]);
        } else if self.worm_on && self.state < State::After {
            let r = self.worm_hide();
            let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for j in &self.joints {
                if j[1] < self.yg + self.sink.min(0.0) {
                    b = [b[0].min(j[0] - r), b[1].min(j[1] - r), b[2].max(j[0] + r), b[3].max(j[1])];
                }
            }
            self.hit = (b[0] < b[2]).then_some(b);
        } else {
            self.hit = None;
        }
    }
}

impl Creature for Sandworm {
    fn name(&self) -> &'static str {
        "sandworm"
    }

    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        self.t += dt;
        self.state_t += dt * if self.state >= State::Rise { self.pace } else { 1.0 };
        self.w_px = env.w_px;
        self.cell = env.cell;
        let mut suck = None;
        let g = |x: f32| env.ground(x.clamp(0.0, env.w_px - 1.0));
        if self.hurry && self.state < State::Rise && self.state != State::Leave && self.state != State::Gone {
            if self.state == State::Enter && (self.x < 0.0 || self.x > env.w_px) {
                self.set(State::Gone);
                return None;
            }
            self.pace = 2.5;
            self.erupt(env, rng);
        }
        let mut want_tread = 0.0;
        match self.state {
            State::Enter => {
                let goal = self.stand_x;
                let step = (ENTER_SPEED * s * dt).min((goal - self.x).abs());
                self.x += step * (goal - self.x).signum();
                want_tread = ENTER_SPEED * s;
                self.place(env, (dt * 8.0).min(1.0));
                if (goal - self.x).abs() < 1.0 {
                    if self.dredge_for > 0.0 {
                        self.set(State::Dredge);
                    } else {
                        // Nothing worth dredging here.
                        self.f = -self.f;
                        self.set(State::Leave);
                    }
                }
            }
            State::Dredge => {
                self.scoop = approach(self.scoop, 1.0, dt * 1.5);
                self.place(env, (dt * 4.0).min(1.0));
                if self.scoop > 0.8 {
                    let p = self.intake();
                    let max = self.budget(900.0, dt);
                    if max > 0 {
                        suck = Some(Suck { x: p[0] / env.cell, y: (g(p[0]) + 3.0 * s) / env.cell, r: 26.0 * s / env.cell, max });
                    }
                    // The ore plume out the back.
                    let n = (dt * 230.0 + rng.f()) as usize;
                    for _ in 0..n {
                        let vent = self.world(VENT);
                        let glitter = rng.f() < 0.18;
                        let k = rng.next() as usize % 4;
                        let v = if glitter { rgb(1.0, 0.95, 0.7) } else { self.ore_cols[k] };
                        let sp = (200.0 + rng.f() * 220.0) * s;
                        let a = -0.25 - rng.f() * 0.5;
                        let (s0, s1) = if glitter { (3.2 * s, 1.5 * s) } else { (4.0 * s, (10.0 + rng.f() * 14.0) * s) };
                        self.puff(Puff { pos: vent, vel: [-self.f * a.cos() * sp, a.sin() * sp], life: 0.0, max: 2.4 + rng.f() * 1.8, s0, s1, v, drag: 0.55, grav: -22.0 * s });
                    }
                }
                self.conveyor += dt * 2.2;
                if self.state_t > self.dredge_for {
                    self.start_rumble();
                }
            }
            State::Rumble => {
                // The hump: grains at the worm's back heave up and fall ahead of it.
                let dx = self.x - self.wx;
                let dir = dx.signum();
                self.wx += dir * self.wv * dt;
                let max = self.budget(2600.0, dt);
                if max > 0 && self.wx > 0.0 && self.wx < env.w_px {
                    suck = Some(Suck { x: self.wx / env.cell, y: (g(self.wx) + 6.0 * s) / env.cell, r: 22.0 * s / env.cell, max });
                }
                if (self.t * 12.0).fract() < dt * 12.0 && self.wx > 0.0 && self.wx < env.w_px {
                    let at = [self.wx, g(self.wx)];
                    self.dust(at, 4, 220.0, 9.0, 0.9, rng);
                }
                let near = dx.abs();
                if near < 950.0 * s {
                    // Alarm: beacon, "!", treads racing; it barely moves.
                    if self.bang_t < 0.0 {
                        self.bang_t = self.t;
                        eprintln!("sand-desktop: sandworm: rumble!");
                    }
                    self.scoop = approach(self.scoop, 0.0, dt * 3.0);
                    self.beacon = 1.0;
                    want_tread = 900.0 * s;
                    self.x -= dir * 45.0 * s * dt;
                    self.shake = 1.5 * s;
                    self.place(env, (dt * 6.0).min(1.0));
                } else {
                    self.scoop = approach(self.scoop, 0.4, dt * 2.0);
                    self.conveyor += dt * 2.2;
                }
                if near < 30.0 * s {
                    self.erupt(env, rng);
                }
            }
            State::Rise => {
                let k = (self.state_t / 1.1).min(1.0);
                // Ease out with a little overshoot.
                let e = 1.0 - (1.0 - k).powi(3) + 0.08 * (PI * k).sin();
                let from = -2.6 * self.worm_hide();
                self.sig = from + (RISE * s - from) * e;
                // Petals bloom with an overshoot (ease-out-back).
                let b = (self.state_t / 0.8).min(1.0) - 1.0;
                self.open = 0.3 + 0.7 * (1.0 + 2.7 * b * b * b + 1.7 * b * b);
                let max = self.budget(4500.0, dt);
                if max > 0 && self.crater < 5000 {
                    suck = Some(Suck { x: self.xe / env.cell, y: (self.yg + 30.0 * s) / env.cell, r: 0.75 * self.worm_hide() / env.cell, max });
                }
                self.lifted = true;
                want_tread = 900.0 * s;
                if k >= 1.0 {
                    self.set(State::Swallow);
                }
            }
            State::Swallow => {
                let t = self.state_t;
                self.sig = RISE * s + 10.0 * s * (t * 3.0).sin();
                want_tread = if t < 0.9 { 900.0 * s } else { 0.0 };
                // Sinks into the throat, then the petals close; a gulp goes down.
                // Close with a snap and a small rebound.
                let c = smooth((t - 0.9) / 0.4);
                let rb = ((t - 1.3) / 0.3).clamp(0.0, 1.0);
                self.open = if t < 0.9 { 1.0 } else { 1.0 - c + 0.1 * (PI * rb).sin() };
                if t > 1.3 && !self.swallowed {
                    self.swallowed = true;
                    self.lifted = false;
                    // One tread wheel escapes.
                    let (m, a) = self.mouth();
                    self.wheel = Some(Wheel { pos: add(m, mul(a, 30.0 * s)), vel: [self.dive * 520.0 * s, -950.0 * s], rot: 0.0, rolling: false, rest: 0.0 });
                    self.gulp = 0.0;
                }
                if self.swallowed {
                    self.gulp += 900.0 * s * dt * self.pace;
                }
                if t > 1.75 {
                    self.crater = 0;
                    self.set(State::Dive);
                }
            }
            State::Dive => {
                let total = RISE * s + PI * ARC_R * s + RISE * s + 900.0 * s;
                let k = (self.state_t / 2.4).min(1.0);
                let e = k * k * (3.0 - 2.0 * k);
                self.sig = RISE * s + (total - RISE * s) * e;
                self.gulp += 900.0 * s * dt * self.pace;
                // The dive crater.
                let xd = self.xe + 2.0 * self.dive * ARC_R * s;
                let head_down = self.joints[0][1] > g(xd) - 0.5 * self.worm_hide();
                if head_down && self.crater < 3500 {
                    let max = self.budget(3500.0, dt);
                    if max > 0 {
                        suck = Some(Suck { x: xd / env.cell, y: (g(xd) + 30.0 * s) / env.cell, r: 0.7 * self.worm_hide() / env.cell, max });
                    }
                }
                if k >= 1.0 {
                    self.set(State::Sink);
                }
            }
            State::Sink => {
                let k = (self.state_t / 2.2).min(1.0);
                self.sink = 2100.0 * s * k * k;
                if k >= 1.0 {
                    self.worm_on = false;
                    let xd = self.xe + 2.0 * self.dive * ARC_R * s;
                    self.dust([self.xe, g(self.xe)], 120, 420.0, 11.0, 3.2, rng);
                    self.dust([xd, g(xd)], 120, 420.0, 11.0, 3.2, rng);
                    self.set(State::After);
                }
            }
            State::After => {
                let wheel_done = self.wheel.as_ref().is_none_or(|w| w.rest > 1.5);
                if self.state_t > 3.0 && wheel_done && self.puffs.is_empty() && self.reservoir.is_empty() {
                    eprintln!("sand-desktop: sandworm visit: the worm took {} grains (and the dredger), petted {} times", self.eaten(), self.pets);
                    self.set(State::Gone);
                }
                if self.state_t > 12.0 {
                    self.set(State::Gone);
                }
            }
            State::Leave => {
                self.scoop = approach(self.scoop, 0.0, dt * 2.0);
                self.x += self.f * ENTER_SPEED * s * dt;
                want_tread = ENTER_SPEED * s;
                self.place(env, (dt * 8.0).min(1.0));
                if self.x < -HALF_LEN * s - 100.0 || self.x > env.w_px + HALF_LEN * s + 100.0 {
                    eprintln!("sand-desktop: sandworm visit: not enough sand to dredge, it left");
                    self.set(State::Gone);
                }
            }
            State::Gone => return None,
        }

        // Worm.
        if self.worm_on {
            self.update_worm();
            self.shudder = approach(self.shudder, 0.0, dt * 1.5);
        }
        if self.lifted && !self.swallowed {
            // Riding in the mouth, sinking in and tilting.
            let (m, a) = self.mouth();
            let sinkin = if self.state == State::Swallow { smooth(self.state_t / 1.2) } else { 0.0 };
            let at = sub(m, mul(a, (60.0 + 260.0 * sinkin) * s));
            self.x = at[0];
            self.y = at[1].min(self.lift_y);
            self.pitch = approach(self.pitch, -0.12 * self.dive * self.f - 0.1 * (self.t * 5.0).sin(), dt * 2.0);
        }
        // Sand pours off the worm.
        if self.worm_on && matches!(self.state, State::Rise | State::Swallow | State::Dive | State::Sink) && !self.reservoir.is_empty() {
            let n = ((dt * 420.0 + rng.f()) as usize).min(self.reservoir.len());
            let r = self.worm_hide();
            for _ in 0..n {
                let i = (rng.next() as usize) % 12;
                let j = self.joints[i];
                if j[1] > g(j[0]) - 10.0 {
                    continue;
                }
                let side = if rng.f() < 0.5 { -1.0 } else { 1.0 };
                let pos = [j[0] + side * r * (0.7 + 0.3 * rng.f()), j[1] + (rng.f() - 0.5) * r];
                let v = self.reservoir.pop().unwrap();
                self.returned += 1;
                self.flyers.throw(pos, [side * (20.0 + rng.f() * 60.0) * s, rng.f() * 60.0 * s], v, 2.8 * s.max(0.7));
            }
        }
        if self.state == State::After && !self.reservoir.is_empty() {
            // Whatever is left stays in the worm.
            self.reservoir.clear();
        }

        // Dredger bits.
        self.tread_speed = approach(self.tread_speed, want_tread, 2000.0 * s * dt);
        self.tread += self.tread_speed * dt / s;
        if self.bang_t >= 0.0 || self.t - self.honk_t < 1.2 {
            self.beacon = 1.0;
        }
        self.shake = approach(self.shake, 0.0, dt * 2.0 * s);
        if !self.swallowed && self.state != State::Gone {
            // Exhaust: more and blacker when it strains.
            let busy = (self.tread_speed / (900.0 * s)).clamp(0.0, 1.0);
            let rate = 9.0 + 30.0 * busy;
            let n = (dt * rate * 2.0 + rng.f()) as usize;
            for k in 0..n {
                let top = self.world(STACKS[k % 2]);
                let sp = (90.0 + rng.f() * 80.0) * s;
                let grey = 0.22 - 0.12 * busy + rng.f() * 0.06;
                self.puff(Puff { pos: top, vel: [-self.f * 30.0 * s + (rng.f() - 0.5) * 30.0 * s, -sp], life: 0.0, max: 1.2 + rng.f() * 0.6, s0: 4.0 * s, s1: (13.0 + 8.0 * busy) * s, v: rgb(grey, grey * 0.92, grey * 0.85), drag: 1.2, grav: -30.0 * s });
            }
        }
        // Conveyor stream into the hopper.
        for st in &mut self.stream {
            st.0 += dt * 1.6;
        }
        let before = self.stream.len();
        self.stream.retain(|st| st.0 < 1.0);
        self.hopper = (self.hopper + (before - self.stream.len()) as f32 * 0.0004).min(1.0);
        // Puffs.
        for p in &mut self.puffs {
            p.life += dt;
            let k = (1.0 - p.drag * dt).max(0.0);
            p.vel = [p.vel[0] * k, p.vel[1] * k + p.grav * dt];
            p.pos = add(p.pos, mul(p.vel, dt));
        }
        self.puffs.retain(|p| p.life < p.max);
        // The lost wheel.
        if let Some(w) = &mut self.wheel {
            let r = 34.0 * s;
            if !w.rolling {
                w.vel[1] += 1600.0 * s * dt;
                w.pos = add(w.pos, mul(w.vel, dt));
                w.rot += w.vel[0] * dt / r;
                if w.vel[1] > 0.0 && w.pos[1] + r >= g(w.pos[0]) {
                    w.rolling = true;
                    w.vel[1] = 0.0;
                    w.vel[0] *= 0.6;
                }
            } else {
                let sl = (g(w.pos[0] + 8.0) - g(w.pos[0] - 8.0)) / 16.0;
                w.vel[0] += (1100.0 * s * sl / (1.0 + sl * sl) - w.vel[0].signum() * 70.0 * s) * dt;
                if w.vel[0].abs() < 6.0 * s && sl.abs() < 0.15 {
                    w.vel[0] = 0.0;
                    w.rest += dt;
                }
                w.pos[0] += w.vel[0] * dt;
                w.pos[0] = w.pos[0].clamp(r, env.w_px - r);
                w.pos[1] = g(w.pos[0]) - r;
                w.rot += w.vel[0] * dt / r;
            }
        }
        self.flyers.update(dt, env, [0.0, 0.0], 0.0, 1500.0 * s);
        let landed = self.flyers.take_drops();
        self.drops.extend(landed);
        self.update_hit();

        // Bounding box and ground samples for the shader.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        if !self.swallowed {
            grow(self.world([0.0, -180.0]), 330.0 * s);
            grow(self.world([-60.0, -500.0]), 130.0 * s);
        }
        if self.worm_on {
            let r = self.worm_hide();
            for (i, j) in self.joints.iter().enumerate() {
                if j[1] - r < g(j[0]) {
                    grow(*j, r * if i < 3 { 2.3 } else { 1.15 });
                }
            }
        }
        if let Some(w) = &self.wheel {
            grow(w.pos, 34.0 * s);
        }
        if self.state == State::Rumble {
            grow([self.wx, g(self.wx) - 40.0 * s], 330.0 * s);
        }
        self.bbox = [lo[0].max(-50.0), lo[1].max(-50.0), hi[0].min(env.w_px + 50.0), hi[1].min(env.h_px + 50.0)];
        let (x0, x1) = (self.bbox[0], self.bbox[2].max(self.bbox[0] + 1.0));
        let dxs = (x1 - x0) / 15.0;
        for k in 0..16 {
            self.ground[k] = g(x0 + k as f32 * dxs);
        }
        self.gx = [x0, dxs];
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        if grains.is_empty() {
            return;
        }
        let s = self.s;
        for gr in grains {
            let v = gr[2] & !PACKED;
            if self.recent.len() < 160 {
                self.recent.push(v);
            } else {
                let i = rng.next() as usize % 160;
                self.recent[i] = v;
            }
        }
        self.taken += grains.len() as u64;
        if matches!(self.state, State::Rise | State::Swallow | State::Dive | State::Sink) {
            self.crater += grains.len() as u64;
        }
        let near_intake = {
            let p = self.intake();
            let gx = (grains[0][0] as f32 + 0.5) * cell;
            (gx - p[0]).abs() < 80.0 * s && self.state <= State::Rumble
        };
        match self.state {
            _ if near_intake && !self.swallowed => {
                // Up the conveyor into the hopper.
                for gr in grains {
                    if self.stream.len() < 260 {
                        self.stream.push((rng.f() * 0.15, gr[2] & !PACKED));
                    }
                }
            }
            State::Rumble => {
                // Heaved up and thrown ahead of the worm.
                let dir = (self.x - self.wx).signum();
                for gr in grains {
                    let pos = [(gr[0] as f32 + 0.5) * cell, (gr[1] as f32 + 0.5) * cell];
                    let vel = [dir * (20.0 + rng.f() * 160.0) * s, -(220.0 + rng.f() * 420.0) * s];
                    self.flyers.throw(pos, vel, gr[2] & !PACKED, 2.8 * s.max(0.7));
                    self.returned += 1;
                }
            }
            _ => {
                // Eruption or dive: a huge spray; some goes into (and pours off) the worm.
                let (cx, r) = (grains[0][0] as f32 * cell, self.worm_hide());
                for (i, gr) in grains.iter().enumerate() {
                    let v = gr[2] & !PACKED;
                    let pos = [(gr[0] as f32 + 0.5) * cell, (gr[1] as f32 + 0.5) * cell];
                    if i % 3 == 0 {
                        self.reservoir.push(v);
                    } else if i % 3 == 1 {
                        let side = if pos[0] < cx { -1.0 } else { 1.0 };
                        let vel = [side * (80.0 + rng.f() * 700.0) * s, -(700.0 + rng.f() * 1300.0) * s];
                        self.flyers.throw(pos, vel, v, 4.5 * s.max(0.7));
                        self.returned += 1;
                    } else {
                        // Shoved aside onto the rim.
                        let side = if rng.f() < 0.5 { -1.0 } else { 1.0 };
                        self.drops.push((cx + side * (r * (1.1 + 0.6 * rng.f())), pos[1] - 60.0 * s, v));
                        self.returned += 1;
                    }
                }
                let at = [cx, (grains[0][1] as f32) * cell];
                self.dust(at, 10, 800.0, 12.0, 1.8, rng);
            }
        }
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        rig.on = id_of("sandworm");
        rig.bbox = self.bbox;
        let sh = self.shake * (self.t * 47.0).sin();
        rig.body = [self.x + sh, self.y, self.pitch, s];
        let flash = if self.beacon > 0.0 { ((self.t * 7.0).sin() * 0.5 + 0.5).powf(0.6) } else { 0.0 };
        rig.misc = [self.f, self.tread, flash, self.dive];
        rig.eye = [self.scoop, self.conveyor, self.hopper, self.lifted as i32 as f32];
        let bang = if self.bang_t >= 0.0 { let k = self.t - self.bang_t; smooth(k / 0.12) * (1.0 - smooth((k - 1.4) / 0.3)) } else { 0.0 };
        let honk = { let k = self.t - self.honk_t; smooth(k / 0.08) * (1.0 - smooth((k - 0.9) / 0.25)) };
        rig.cheek = [bang, honk, (!self.swallowed) as i32 as f32, self.t];
        rig.tusk = [self.open, self.worm_on as i32 as f32, self.worm_hide(), self.shudder];
        let emote = self.world([-40.0, -470.0]);
        rig.mouth = [self.gulp, SPACING * s, emote[0], emote[1]];
        if let Some(w) = &self.wheel {
            let a = if w.rest > 1.5 { 1.0 - ((w.rest - 1.5) / 1.0).min(1.0) } else { 1.0 };
            rig.ear = [w.pos[0], w.pos[1], w.rot, a];
        }
        if self.state == State::Rumble {
            // The bulge over the worm: grows in as it nears.
            let k = smooth(self.state_t / 1.2);
            rig.tail = [self.wx, 70.0 * s * k, 260.0 * s, 0.0];
        }
        for k in 0..4 {
            rig.legs[k] = [self.ground[4 * k], self.ground[4 * k + 1], self.ground[4 * k + 2], self.ground[4 * k + 3]];
        }
        rig.leg_r = [self.gx[0], self.gx[1], 0.0, 0.0];
        for i in 0..JOINTS / 2 {
            let (a, b) = (self.joints[2 * i], self.joints[2 * i + 1]);
            rig.trunk[i] = [a[0], a[1], b[0], b[1]];
        }
        // Weathered ochre paint, a dusty worm hide, a hot throat, the sand's tint.
        let warm = [(pal.orange[0] + pal.brown[0]) * 0.5, (pal.orange[1] + pal.brown[1]) * 0.5, (pal.orange[2] + pal.brown[2]) * 0.5, 1.0];
        rig.body_col = mix3([0.76, 0.58, 0.26], warm, 0.18);
        rig.dark_col = mix3([0.42, 0.34, 0.27], pal.brown, 0.2);
        rig.ear_col = mix3([1.0, 0.62, 0.2], pal.accent, 0.2);
        rig.tip_col = mix3([0.78, 0.62, 0.42], pal.yellow, 0.35);
        // Particles: puffs (shrinking at the end of their life), the conveyor stream, flyers.
        for p in &self.puffs {
            let k = p.life / p.max;
            let size = (p.s0 + (p.s1 - p.s0) * smooth(k * 1.5)) * (1.0 - smooth((k - 0.7) / 0.3));
            if size > 0.4 {
                particles.push(Particle { x: p.pos[0], y: p.pos[1], v: p.v, size });
            }
        }
        if !self.swallowed {
            let a = self.world(BELT_A);
            let b = self.world(BELT_B);
            for (u, v) in &self.stream {
                let q = add(a, mul(sub(b, a), *u));
                particles.push(Particle { x: q[0], y: q[1] - 6.0 * s, v: *v, size: 2.6 * s.max(0.7) });
            }
        }
        self.flyers.draw(particles);
    }

    fn eaten(&self) -> u64 {
        self.taken.saturating_sub(self.returned)
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }

    fn status(&self) -> String {
        format!("sandworm {:?}, worm at {:.0}, took {} returned {}, pets {}", self.state, if self.worm_on { self.joints[0][1] } else { self.wx }, self.taken, self.returned, self.pets)
    }

    fn danger(&self) -> Option<(f32, f32, f32)> {
        match self.state {
            State::Rumble => Some((self.wx, self.y, 200.0 * self.s)),
            State::Rise | State::Swallow | State::Dive => Some((self.xe, self.yg, 2.0 * self.worm_hide())),
            _ => None,
        }
    }

    fn hurry(&mut self) {
        self.hurry = true;
        self.pace = 2.5;
    }

    fn drops(&mut self) -> Vec<(f32, f32, u32)> {
        std::mem::take(&mut self.drops)
    }

    fn hitbox(&self) -> Option<[f32; 4]> {
        self.hit
    }

    fn pet(&mut self, _at: (f32, f32), held: bool) {
        if held {
            return;
        }
        if self.state < State::Rise || self.state == State::Leave {
            // HONK. The worm hears it (a held-down horn doesn't call it any faster).
            self.pets += 1;
            let fresh = self.t - self.honk_t > 1.2;
            self.honk_t = self.t;
            self.shake = 3.0 * self.s;
            if fresh {
                match self.state {
                    State::Dredge => self.dredge_for = (self.dredge_for - 1.5).max(self.state_t + 0.3),
                    State::Rumble => self.wv *= 1.25,
                    _ => {}
                }
            }
        } else if self.worm_on {
            self.shudder = 1.0;
        }
    }

    fn pets(&self) -> u32 {
        self.pets
    }
}
