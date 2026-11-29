//! The ostrich: sprints in on long legs with comic high-knee strides, skids to a stop in a
//! spray of sand, and looks around nervously (jerky head snaps, neck bobbing, a bead of
//! sweat). The pointer coming near, a click, or a few nervous seconds anyway make it panic:
//! the neck stretches up (eep), then shoots down and the head plunges into the sand. Rump up,
//! legs locked straight, tail feathers trembling, it holds still (longer while the pointer
//! hangs around; a click fluffs and shakes the tail and adds a few seconds). Then it pops out
//! with a sand puff and a little pile of sand on its head, sneezes, shakes the sand off, gives
//! a deadpan look, and bolts off the far edge in a blur of legs.
//!
//! Every grain it moves goes back into the sand (the hole's sand makes the mound, the pile on
//! its head and the sneeze), so it eats nothing. Rig in local pixels for a right-facing
//! ostrich standing on y = 0 (y down), scaled by `scale`.

use super::{Creature, Env, Flyers, Particle, Rig, Spec, Suck, id_of, tilt};
use crate::config::{Config, Palette};
use crate::grid::Rng;
use std::f32::consts::PI;

pub const SPEC: Spec = Spec {
    name: "ostrich",
    wgsl: include_str!("ostrich.wgsl"),
    surprise: true,
    default_visits_per_hour: 6.0,
    spawn,
};

/// Config: `ostrich_scale` (1 = about 460 px tall at 4K), `ostrich_patience` (seconds of
/// nervous looking around before it panics on its own), `ostrich_hide` (seconds buried).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("ostrich_scale", 1.0).clamp(0.4, 2.5);
    let patience = cfg.num("ostrich_patience", 4.0).clamp(1.0, 20.0);
    let hide = cfg.num("ostrich_hide", 4.5).clamp(1.0, 20.0);
    Box::new(Ostrich::new(env, scale, patience, hide, rng))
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
fn lerp(a: V2, b: V2, t: f32) -> V2 {
    add(a, mul(sub(b, a), t))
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
/// Overshooting ease (back-out): goes a little past 1 and settles.
fn back_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + t * t * (2.7 * t + 1.7)
}
fn bezier(p: [V2; 4], t: f32) -> V2 {
    let u = 1.0 - t;
    let a = mul(p[0], u * u * u);
    let b = mul(p[1], 3.0 * u * u * t);
    let c = mul(p[2], 3.0 * u * t * t);
    let d = mul(p[3], t * t * t);
    add(add(a, b), add(c, d))
}

// Local rig (right-facing, feet at y = 0, before scaling).
const BODY: [f32; 4] = [0.0, -258.0, 90.0, 60.0];
/// Pivot of the body tilt (and both hips).
const HIP: V2 = [-4.0, -218.0];
const HIP_SPREAD: f32 = 10.0;
const WING: [f32; 4] = [-18.0, -262.0, 54.0, 28.0];
const TAIL: V2 = [-86.0, -276.0];
const NECK_BASE: V2 = [64.0, -282.0];
/// Head while standing tall.
const HEAD_UP: V2 = [84.0, -440.0];
const HEAD_R: f32 = 24.0;
const THIGH: f32 = 82.0;
const SHIN: f32 = 150.0;
const NECK_J: usize = 12;
const RUN: f32 = 1250.0;
const BOLT: f32 = 2600.0;
const SKID_T: f32 = 0.75;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Enter,
    Skid,
    Nervous,
    Eep,
    Plunge,
    Buried,
    Pop,
    Sneeze,
    Shake,
    Deadpan,
    Bolt,
    Gone,
}

pub struct Ostrich {
    s: f32,
    x: f32,
    root_y: f32,
    /// Ground slope under it (radians): the whole body tilts with the sand.
    slope: f32,
    facing: f32,
    phase: f32,
    speed: f32,
    run: f32,
    t: f32,
    state: State,
    state_t: f32,
    stand_x: f32,
    patience: f32,
    hide: f32,
    hide_until: f32,
    /// Head turn: -1 looking back .. 1 looking ahead (relative to facing); snaps.
    turn: f32,
    turn_to: f32,
    next_snap: f32,
    /// Head offset from its standing spot while looking around (local).
    peek: V2,
    peek_to: V2,
    blink: f32,
    next_blink: f32,
    fright: f32,
    sweat: f32,
    fluff: f32,
    /// Body tilt (rad, + = nose down).
    tilt: f32,
    /// Where the head goes in (world px) and the sand line there.
    hole: V2,
    hole_dug: bool,
    mound_h: f32,
    pile: Vec<u32>,
    bank: Vec<u32>,
    look_at: Option<V2>,
    look_t: f32,
    panic: bool,
    pets: u32,
    hurry: bool,
    sneezed: bool,
    w_px: f32,
    recent: Vec<u32>,
    flyers: Flyers,
    extra_drops: Vec<(f32, f32, u32)>,
    hit: [f32; 4],
}

impl Ostrich {
    pub fn new(env: &Env, scale: f32, patience: f32, hide: f32, rng: &mut Rng) -> Ostrich {
        let s = scale;
        let margin = 500.0 * s;
        let (hx, score) = env.best_heap(margin, (env.w_px - margin).max(margin + 1.0));
        let hx = if score > 0.0 { hx } else { env.w_px * (0.3 + 0.4 * rng.f()) };
        let facing = if rng.f() < 0.5 { 1.0 } else { -1.0 };
        let x = if facing > 0.0 { -300.0 * s } else { env.w_px + 300.0 * s };
        let mut o = Ostrich {
            s,
            x,
            root_y: env.ground(x.clamp(0.0, env.w_px - 1.0)),
            slope: 0.0,
            facing,
            phase: 0.0,
            speed: RUN,
            run: 1.0,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            stand_x: hx - facing * 170.0 * s,
            patience: patience * (0.8 + 0.4 * rng.f()),
            hide,
            hide_until: 0.0,
            turn: 1.0,
            turn_to: 1.0,
            next_snap: 0.3,
            peek: [0.0, 0.0],
            peek_to: [0.0, 0.0],
            blink: 0.0,
            next_blink: 1.5,
            fright: 0.0,
            sweat: 0.0,
            fluff: 0.0,
            tilt: 0.0,
            hole: [0.0, 0.0],
            hole_dug: false,
            mound_h: 0.0,
            pile: Vec::new(),
            bank: Vec::new(),
            look_at: None,
            look_t: -10.0,
            panic: false,
            pets: 0,
            hurry: false,
            sneezed: false,
            w_px: env.w_px,
            recent: Vec::new(),
            flyers: Flyers::default(),
            extra_drops: Vec::new(),
            hit: [0.0; 4],
        };
        o.update_hit();
        o
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    fn bob(&self) -> f32 {
        let gallop = -(2.0 * PI * self.phase).sin().abs() * 16.0 * self.run;
        let crouch = if self.state == State::Bolt && self.state_t < 0.3 { 18.0 * smooth(self.state_t / 0.15) } else { 0.0 };
        let skid = if self.state == State::Skid { 14.0 * (1.0 - self.state_t / SKID_T).max(0.0) } else { 0.0 };
        // Legs locked straight lift the body while buried.
        let lock = if matches!(self.state, State::Plunge | State::Buried) { -10.0 * smooth(self.tilt / 0.5) } else { 0.0 };
        gallop + crouch + skid + lock
    }

    /// Body-local point (tilts with the body) to world pixels.
    fn world(&self, l: V2) -> V2 {
        let q = add(rot(sub(l, HIP), self.tilt), HIP);
        self.flat(q)
    }

    /// Local point to world pixels without the body's own pose tilt (the ground slope applies).
    fn flat(&self, q: V2) -> V2 {
        let d = tilt([q[0] * self.s * self.facing, (q[1] + self.bob()) * self.s], self.slope);
        [self.x + d[0], self.root_y + d[1]]
    }

    /// The sand line under local x (world y): level with the root, tilted with the slope.
    fn sand_line(&self, lx: f32) -> f32 {
        self.root_y + tilt([lx * self.s * self.facing, self.s], self.slope)[1]
    }

    /// Head centre (world) and the "dive" weight (neck enters the sand vertically).
    fn head(&self) -> (V2, f32) {
        let st = self.state_t;
        let up = add(HEAD_UP, self.peek);
        let buried = add(self.hole, [0.0, 50.0 * self.s]);
        let run_lean = [26.0 * self.run, 22.0 * self.run];
        match self.state {
            State::Enter | State::Bolt => {
                let pump = (4.0 * PI * self.phase).sin() * 8.0 * self.run;
                (self.flat(add(up, [run_lean[0] + pump, run_lean[1]])), 0.0)
            }
            State::Skid => {
                // Thrown back by the braking, then whiplash forward.
                let k = st / SKID_T;
                let back = (k * PI).sin() * 34.0;
                (self.flat(add(up, [-back + 10.0 * (k * 9.0).sin() * (1.0 - k), 8.0 * (1.0 - k)])), 0.0)
            }
            State::Eep => {
                // Anticipation: stretches up tall and pulls back.
                let k = back_out(st / 0.35);
                (self.flat(add(up, [-20.0 * k, -58.0 * k])), 0.0)
            }
            State::Plunge => {
                let k = (st / 0.22).clamp(0.0, 1.0);
                let from = self.flat(add(up, [-20.0, -58.0]));
                (lerp(from, buried, k * k), smooth(k * 1.4))
            }
            State::Buried => (buried, 1.0),
            State::Pop => {
                let k = back_out(st / 0.3);
                let to = self.flat(up);
                (lerp(buried, to, k), 1.0 - smooth(st / 0.2))
            }
            State::Sneeze => {
                let ah = smooth(st / 0.7);
                let choo = if st > 0.7 { (1.0 - (st - 0.7) / 0.45).max(0.0) } else { 0.0 };
                let k = if st > 0.7 { choo } else { ah };
                let dir = if st > 0.7 { [34.0, 30.0] } else { [-22.0, -26.0] };
                (self.flat(add(up, mul(dir, k))), 0.0)
            }
            State::Shake => {
                let a = (1.0 - st / 0.9).max(0.0);
                (self.flat(add(up, [(st * 2.0 * PI * 9.0).sin() * 20.0 * a, -3.0 * a])), 0.0)
            }
            _ => (self.flat(up), 0.0),
        }
    }

    /// Head tilt (rad, + = beak down).
    fn head_tilt(&self) -> f32 {
        let st = self.state_t;
        match self.state {
            State::Plunge => 1.4 * smooth(st / 0.15),
            State::Buried => 1.4,
            State::Pop => 1.4 * (1.0 - smooth(st / 0.3)),
            State::Sneeze => {
                if st < 0.7 { -0.5 * smooth(st / 0.7) } else { 0.6 * (1.0 - (st - 0.7) / 0.45).max(0.0) }
            }
            State::Eep => -0.25,
            State::Nervous => 0.15 * (self.t * 7.0).sin() * 0.5,
            State::Shake => 0.25 * (st * 2.0 * PI * 9.0 + 1.0).sin() * (1.0 - st / 0.9).max(0.0),
            _ => 0.0,
        }
    }

    /// Head-frame point (x forward, y down, unscaled) to world, given the head centre.
    fn head_pt(&self, c: V2, l: V2) -> V2 {
        let hd = self.facing * self.turn;
        let sg = if hd >= 0.0 { 1.0 } else { -1.0 };
        let v = rot([l[0] * sg, l[1]], self.head_tilt() * sg);
        add(c, [v[0] * self.s * hd.abs().max(0.35), v[1] * self.s])
    }

    fn beak_tip(&self) -> V2 {
        let (c, _) = self.head();
        self.head_pt(c, [50.0, 8.0])
    }

    fn update_hit(&mut self) {
        let s = self.s;
        let (h, _) = self.head();
        let pts = [
            self.world([BODY[0] - BODY[2] - 24.0, BODY[1] - BODY[3] - 20.0]),
            self.world([BODY[0] + BODY[2], BODY[1] + BODY[3]]),
            self.flat([HIP[0] - 40.0, 0.0]),
            self.flat([HIP[0] + 40.0, 0.0]),
            add(h, [-30.0 * s, -30.0 * s]),
            add(h, [30.0 * s, 30.0 * s]),
        ];
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in pts {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
        self.hit = b;
    }

    fn grain(&self, rng: &mut Rng) -> u32 {
        self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(0x6000_0000 | (rng.next() & 0xFF_FFFF))
    }

    fn dust(&mut self, at: V2, n: usize, spread: f32, rng: &mut Rng) {
        for _ in 0..n {
            let a = PI * (1.0 + rng.f() * spread) + PI * 0.5 * (1.0 - spread);
            let sp = (60.0 + rng.f() * 140.0) * self.s;
            let v = self.grain(rng);
            self.flyers.dust(at, [a.cos() * sp, a.sin() * sp], v, 2.6 * self.s.max(0.7));
        }
    }

    fn throw_bank(&mut self, at: V2, n: usize, dir: V2, spread: f32, sp: (f32, f32), rng: &mut Rng) {
        let s = self.s;
        for _ in 0..n {
            let Some(v) = self.bank.pop() else { break };
            let a = dir[1].atan2(dir[0]) + (rng.f() - 0.5) * spread;
            let k = (sp.0 + rng.f() * (sp.1 - sp.0)) * s;
            self.flyers.throw(at, [a.cos() * k, a.sin() * k], v, 3.4 * s.max(0.7));
        }
    }

    fn pointer_near(&self) -> bool {
        let Some(p) = self.look_at else { return false };
        if self.t - self.look_t > 0.6 {
            return false;
        }
        let (h, _) = self.head();
        let b = self.world([BODY[0], BODY[1]]);
        let r = 250.0 * self.s.max(0.6);
        len(sub(p, h)) < r || len(sub(p, b)) < r * 1.3 || (p[0] > self.hit[0] && p[0] < self.hit[2] && p[1] > self.hit[1] && p[1] < self.hit[3])
    }

    fn feet(&self) -> [V2; 2] {
        [self.flat([HIP[0] - HIP_SPREAD, 0.0]), self.flat([HIP[0] + HIP_SPREAD, 0.0])]
    }

    /// Each leg's foot (world, on the tilted sand line at the lowest) and how high its knee
    /// is raised.
    fn leg_feet(&self) -> [(V2, f32); 2] {
        let squat = matches!(self.state, State::Plunge | State::Buried);
        let mut out = [([0.0; 2], 0.0); 2];
        for (leg, o) in out.iter_mut().enumerate() {
            let side = if leg == 0 { -HIP_SPREAD } else { HIP_SPREAD };
            let (fl, kneeup) = match self.state {
                State::Enter | State::Bolt => self.gait_foot(leg),
                State::Skid => ([HIP[0] + 70.0 + 26.0 * leg as f32, 0.0], 0.0),
                // Squatting: feet planted back under the rump so the head goes down well ahead of them.
                _ => ([HIP[0] + side * 2.2 + if squat { -26.0 } else { 0.0 }, 0.0], 0.0),
            };
            let mut foot = self.flat(fl);
            foot[1] = foot[1].min(self.sand_line(fl[0]));
            *o = (foot, kneeup);
        }
        out
    }

    /// Foot target (local) for a leg in the gait cycle, and how much its knee is raised.
    fn gait_foot(&self, leg: usize) -> (V2, f32) {
        let p = (self.phase + 0.5 * leg as f32).fract();
        let stride = 92.0;
        let hx = HIP[0] + if leg == 0 { -HIP_SPREAD } else { HIP_SPREAD };
        if p < 0.45 {
            let q = p / 0.45;
            ([hx + stride * (1.0 - 2.0 * q) * self.run, 0.0], 0.0)
        } else {
            let q = (p - 0.45) / 0.55;
            let lift = (q * PI).sin();
            // High knees: the foot comes way up and forward before it stamps down.
            ([hx + stride * (-1.0 + 2.0 * smooth(q) * 1.15) * self.run, -115.0 * lift * self.run], lift * self.run)
        }
    }
}

/// Two-bone IK in world space: the knee of a leg from `hip` to `foot`, bending toward `bend`
/// (a unit side vector sign: +1 bends to the right of hip->foot).
fn knee(hip: V2, foot: V2, a: f32, b: f32, bend: f32) -> V2 {
    let d = sub(foot, hip);
    let l = len(d).clamp(1e-3, a + b - 1e-3);
    let dir = mul(d, 1.0 / len(d).max(1e-3));
    let x = (a * a - b * b + l * l) / (2.0 * l);
    let y = (a * a - x * x).max(0.0).sqrt();
    let n = [-dir[1] * bend, dir[0] * bend];
    add(add(hip, mul(dir, x)), mul(n, y))
}

impl Creature for Ostrich {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        self.t += dt;
        self.state_t += dt;
        self.w_px = env.w_px;
        let st = self.state_t;
        if self.hurry {
            match self.state {
                State::Enter | State::Skid | State::Nervous | State::Eep | State::Sneeze | State::Shake | State::Deadpan => {
                    self.set(State::Bolt);
                    self.state_t = 0.3;
                }
                State::Buried => self.set(State::Pop),
                _ => {}
            }
        }
        let mut suck = None;
        let moving = matches!(self.state, State::Enter | State::Skid) || (self.state == State::Bolt && self.state_t > 0.3);
        self.run = approach(self.run, moving as i32 as f32, dt * 6.0);
        match self.state {
            State::Enter => {
                self.speed = RUN;
                let brake = RUN * s * SKID_T * 0.5;
                if self.facing * (self.stand_x - self.x) <= brake {
                    self.set(State::Skid);
                    let f = self.feet()[1];
                    self.dust(f, 10, 0.5, rng);
                }
            }
            State::Skid => {
                let k = (st / SKID_T).min(1.0);
                self.speed = RUN * (1.0 - k);
                // Braced feet plough the sand: it sprays out ahead.
                if (st * 14.0).fract() < dt * 14.0 && k < 0.85 {
                    let f = self.flat([HIP[0] + 90.0, 0.0]);
                    let gy = env.ground(f[0].clamp(0.0, env.w_px - 1.0));
                    suck = Some(Suck { x: f[0] / env.cell, y: (gy + 4.0 * s) / env.cell, r: 14.0 * s / env.cell, max: 45 });
                    self.dust([f[0], gy], 4, 0.5, rng);
                }
                if k >= 1.0 {
                    self.speed = 0.0;
                    self.set(State::Nervous);
                    self.next_snap = 0.35;
                }
            }
            State::Nervous => {
                // Jerky look-around: the head snaps to a new spot, holds, snaps again.
                self.next_snap -= dt;
                if self.next_snap <= 0.0 {
                    self.next_snap = 0.25 + rng.f() * 0.5;
                    self.turn_to = if rng.f() < 0.45 { -self.turn_to } else { self.turn_to };
                    self.peek_to = [(rng.f() - 0.5) * 40.0, (rng.f() - 0.3) * 50.0];
                }
                // Neck bob (pigeon-style pumping) while it frets.
                let bob = ((self.t * 5.5).sin() * 1.6).clamp(-1.0, 1.0) * 9.0;
                self.peek = [approach(self.peek[0], self.peek_to[0], dt * 900.0), approach(self.peek[1], self.peek_to[1] + bob, dt * 900.0)];
                self.sweat = approach(self.sweat, ((st - 0.8) / 1.2).clamp(0.0, 1.0), dt * 2.0);
                self.fright = approach(self.fright, 0.25 + 0.5 * (st / self.patience).min(1.0), dt);
                if self.panic || self.pointer_near() || st > self.patience {
                    self.set(State::Eep);
                    self.turn_to = 1.0;
                    self.peek_to = [0.0, 0.0];
                    // Straight down under the base of the neck as it will be with the body tipped,
                    // and clear ahead of the feet (on a slope the legs lean with the body).
                    let under_neck = self.flat(add(rot(sub(NECK_BASE, HIP), 0.55), HIP))[0] + self.facing * 6.0 * s;
                    let toes = self.flat([HIP[0] + HIP_SPREAD * 2.2 - 26.0, 0.0])[0] + self.facing * 55.0 * s;
                    let hx = if self.facing > 0.0 { under_neck.max(toes) } else { under_neck.min(toes) };
                    self.hole = [hx, 0.0];
                    self.hole[0] = self.hole[0].clamp(10.0, env.w_px - 10.0);
                    self.hole[1] = env.ground(self.hole[0]);
                }
            }
            State::Eep => {
                self.fright = approach(self.fright, 1.0, dt * 8.0);
                self.peek = [approach(self.peek[0], 0.0, dt * 600.0), approach(self.peek[1], 0.0, dt * 600.0)];
                if st > 0.42 {
                    self.set(State::Plunge);
                }
            }
            State::Plunge => {
                self.tilt = approach(self.tilt, 0.5, dt * 3.5);
                if st >= 0.22 && !self.hole_dug {
                    self.hole_dug = true;
                    let (hx, gy) = (self.hole[0], self.hole[1]);
                    suck = Some(Suck { x: hx / env.cell, y: (gy + 16.0 * s) / env.cell, r: 20.0 * s / env.cell, max: 220 });
                    self.dust([hx, gy], 18, 0.8, rng);
                }
                if st > 0.5 {
                    self.set(State::Buried);
                    self.hide_until = self.hide;
                }
            }
            State::Buried => {
                self.tilt = approach(self.tilt, 0.55, dt * 2.0);
                self.sweat = approach(self.sweat, 0.0, dt);
                if self.pointer_near() {
                    // Still there? Then it stays down.
                    self.hide_until = self.hide_until.max(st + 1.5).min(st.max(self.hide) + 6.0);
                }
                self.hide_until = self.hide_until.min(18.0);
                if st > self.hide_until {
                    self.set(State::Pop);
                    let (hx, gy) = (self.hole[0], self.hole[1]);
                    self.dust([hx, gy - 6.0 * s], 26, 1.0, rng);
                    self.throw_bank([hx, gy - 6.0 * s], 12, [0.0, -1.0], 1.6, (150.0, 380.0), rng);
                    // The pile it comes up wearing.
                    let n = self.bank.len().min(30);
                    let at = self.bank.len() - n;
                    self.pile = self.bank.split_off(at);
                    if self.pile.is_empty() {
                        self.pile = (0..14).map(|_| self.grain(rng)).collect();
                    }
                    self.fright = 0.6;
                }
            }
            State::Pop => {
                self.tilt = approach(self.tilt, 0.0, dt * 3.0);
                if st > 0.55 {
                    self.set(if self.hurry { State::Shake } else { State::Sneeze });
                }
            }
            State::Sneeze => {
                self.fright = approach(self.fright, 0.0, dt * 2.0);
                if st >= 0.7 && !self.sneezed {
                    self.sneezed = true;
                    let tip = self.beak_tip();
                    let n = self.bank.len().min(60);
                    self.throw_bank(tip, n, [self.facing, 0.25], 0.7, (250.0, 650.0), rng);
                    for _ in 0..12 {
                        let v = self.grain(rng);
                        let sp = (120.0 + rng.f() * 200.0) * s;
                        let a = (rng.f() - 0.5) * 0.9;
                        self.flyers.dust(tip, [self.facing * a.cos() * sp, a.sin() * sp], v, 2.6 * s.max(0.7));
                    }
                }
                if st > 1.35 {
                    self.set(State::Shake);
                }
            }
            State::Shake => {
                // Sand flies off its head a little at a time with each shake.
                let n = ((st / 0.7) * 30.0) as usize;
                let (c, _) = self.head();
                while 30 - self.pile.len().min(30) < n.min(30) && !self.pile.is_empty() {
                    let v = self.pile.pop().unwrap_or(0);
                    let side = (st * 2.0 * PI * 9.0).cos().signum();
                    let vel = [side * (200.0 + rng.f() * 300.0) * s, -(120.0 + rng.f() * 260.0) * s];
                    self.flyers.throw(add(c, [0.0, -HEAD_R * s]), vel, v, 3.4 * s.max(0.7));
                }
                if st > 0.9 {
                    let rest = std::mem::take(&mut self.pile);
                    for v in rest {
                        self.flyers.throw(add(c, [0.0, -HEAD_R * s]), [(rng.f() - 0.5) * 300.0 * s, -150.0 * s], v, 3.4 * s.max(0.7));
                    }
                    self.set(if self.hurry { State::Bolt } else { State::Deadpan });
                }
            }
            State::Deadpan => {
                // A beat: it looks at you. Blink. Blink. Gone.
                self.turn_to = 1.0;
                if st > 0.35 && st < 0.4 || st > 0.75 && st < 0.8 {
                    self.blink = 1.0;
                }
                if st > 1.1 {
                    self.set(State::Bolt);
                }
            }
            State::Bolt => {
                if self.state_t > 0.3 {
                    self.speed = if self.hurry { BOLT * 1.2 } else { BOLT };
                    self.fright = approach(self.fright, 0.9, dt * 6.0);
                    if (st * 20.0).fract() < dt * 20.0 {
                        let f = self.feet()[0];
                        self.dust(f, 3, 0.4, rng);
                    }
                } else {
                    self.speed = 0.0;
                }
                // Anything left over goes back.
                let rest = std::mem::take(&mut self.bank);
                for v in rest {
                    let x = self.hole[0] + (rng.f() - 0.5) * 60.0 * s;
                    self.extra_drops.push((x.clamp(0.0, env.w_px - 1.0), env.ground(x.clamp(0.0, env.w_px - 1.0)) - env.cell, v));
                }
                if self.x < -400.0 * s || self.x > env.w_px + 400.0 * s {
                    eprintln!("sand-desktop: ostrich visit: hid its head, petted {} times", self.pets);
                    self.set(State::Gone);
                }
            }
            State::Gone => {}
        }
        if matches!(self.state, State::Enter | State::Skid | State::Bolt) {
            let step = self.speed * s * dt;
            self.x += self.facing * step;
            self.phase += step / (2.0 * 92.0 * s * 1.1).max(1.0) * if self.state == State::Skid { 0.35 } else { 1.0 };
        }
        if !matches!(self.state, State::Nervous) {
            self.sweat = approach(self.sweat, 0.0, dt * 0.7);
        }
        self.turn = approach(self.turn, self.turn_to, dt * 16.0);
        if !matches!(self.state, State::Plunge | State::Buried | State::Pop) {
            self.tilt = approach(self.tilt, if self.state == State::Skid { -0.18 * (1.0 - st / SKID_T).max(0.0) } else if moving { 0.12 * self.run } else { 0.0 }, dt * 2.5);
        }
        if self.state == State::Buried {
            self.fright = approach(self.fright, 0.0, dt);
        }
        self.fluff = approach(self.fluff, 0.0, dt * 0.35);
        if self.hole_dug && matches!(self.state, State::Plunge | State::Buried) {
            // The sand line around the neck: the hole fills back in as the mound lands.
            let mut g = f32::MAX;
            for k in -3..=3 {
                let x = (self.hole[0] + k as f32 * 6.0 * s).clamp(0.0, env.w_px - 1.0);
                g = g.min(env.ground(x));
            }
            self.mound_h = if self.mound_h == 0.0 { g } else { approach(self.mound_h, g, 400.0 * s * dt) };
        } else {
            self.mound_h = 0.0;
        }
        // Stand on the sand (feet stay put while the head is in).
        if !matches!(self.state, State::Plunge | State::Buried) {
            let [a, b] = self.feet();
            let g = 0.5 * (env.ground(a[0].clamp(0.0, env.w_px - 1.0)) + env.ground(b[0].clamp(0.0, env.w_px - 1.0)));
            self.root_y = approach(self.root_y, g, 900.0 * s * dt);
            self.slope = approach(self.slope, env.slope(self.x - 50.0 * s, self.x + 50.0 * s), 2.5 * dt);
        }
        // Blinks.
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink = 1.0;
            self.next_blink = 1.2 + rng.f() * 2.5;
        }
        self.blink = approach(self.blink, 0.0, dt * 9.0);
        let tip = self.beak_tip();
        self.flyers.update(dt, env, tip, 400.0 * s, 1500.0 * s);
        self.update_hit();
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        if grains.is_empty() {
            return;
        }
        for g in grains {
            if self.recent.len() < 128 {
                self.recent.push(g[2]);
            } else {
                let i = rng.next() as usize % 128;
                self.recent[i] = g[2];
            }
        }
        let s = self.s;
        if self.state == State::Skid {
            for g in grains {
                let pos = [(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell - 4.0 * s];
                let vel = [self.facing * (250.0 + rng.f() * 450.0) * s, -(200.0 + rng.f() * 350.0) * s];
                self.flyers.throw(pos, vel, g[2], 3.4 * s.max(0.7));
            }
        } else {
            // The hole: most of it heaps up around the neck as a mound, some stays on its
            // head (popping out) and in its nose (the sneeze).
            let keep = (grains.len() / 3).min(80);
            for (i, g) in grains.iter().enumerate() {
                if i < keep {
                    self.bank.push(g[2]);
                } else {
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let dx = side * (4.0 + rng.f() * 30.0) * s;
                    self.extra_drops.push((self.hole[0] + dx, self.hole[1] - 6.0 * s, g[2]));
                }
            }
        }
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        let f = self.facing;
        rig.on = id_of("ostrich");
        let b = self.world([BODY[0], BODY[1]]);
        rig.body = [b[0], b[1], BODY[2] * s, BODY[3] * s];
        rig.misc = [self.tilt * f, f, self.blink, 2.4];
        let w = self.world([WING[0], WING[1]]);
        rig.ear = [w[0], w[1], WING[2] * s, WING[3] * s];
        // Tail plumes: tremble while buried, more when fluffed.
        let tb = self.world(TAIL);
        let buried = matches!(self.state, State::Buried) as i32 as f32;
        let quiver = buried * (0.35 + 0.65 * self.fluff) + (self.state == State::Eep) as i32 as f32 * 0.4;
        let shiver = (self.t * (38.0 + 30.0 * self.fluff)).sin() * 0.09 * quiver;
        let lift = 0.25 * buried + 0.15 * self.fluff;
        rig.tail = [tb[0], tb[1], (-0.35 - lift + shiver) * f + self.tilt * f, 1.0 + 0.6 * self.fluff];
        // Head and beak.
        let (h, dive) = self.head();
        let hd = f * self.turn;
        rig.head = [h[0], h[1], HEAD_R * s, self.fright];
        let bb = self.head_pt(h, [14.0, 4.0]);
        let tip = self.head_pt(h, [50.0, 8.0]);
        rig.cheek = [bb[0], bb[1], tip[0], tip[1]];
        let e = self.head_pt(h, [4.0, -5.0]);
        let er = 12.5 * s;
        rig.eye = [e[0], e[1], er, 0.0];
        let look = match (self.look_at, self.state) {
            (_, State::Deadpan) => [0.0, 0.1],
            (Some(t), _) if self.t - self.look_t < 1.0 => {
                let d = sub(t, e);
                mul(d, 1.0 / len(d).max(1.0))
            }
            _ => [hd.signum() * 0.5, 0.0],
        };
        rig.tusk = [look[0] * er * 0.35, look[1] * er * 0.35, quiver, hd];
        // Neck: a cubic from the shoulders to the head; while diving it enters straight down.
        let nb = self.world(NECK_BASE);
        let l = len(sub(h, nb)).max(1.0);
        let up_fwd = [f * 0.25, -1.0];
        let p1 = add(nb, mul(lerp(up_fwd, [0.0, 1.0], dive), l * 0.4));
        let p2 = add(h, mul(lerp([-hd * 0.15, 1.0], [0.0, -1.0], dive), l * 0.4));
        for i in 0..NECK_J {
            let t = i as f32 / (NECK_J - 1) as f32;
            let p = bezier([nb, p1, p2, h], t);
            rig.trunk[i] = [p[0], p[1], (15.0 - 6.0 * t) * s, 0.0];
        }
        // Burial clip: neck and head below the sand line around the hole are in the sand.
        let line = if self.mound_h > 0.0 { self.mound_h } else { self.hole[1] };
        let clip = matches!(self.state, State::Buried) || (self.state == State::Plunge && dive > 0.5);
        rig.mouth = [self.hole[0], line + 3.0 * s, 40.0 * s, clip as i32 as f32];
        // Extras: sweat drop, beak open, leg blur.
        let sw = self.head_pt(h, [-30.0, -22.0 + 18.0 * (self.t * 1.3).fract()]);
        rig.trunk[0][3] = sw[0];
        rig.trunk[1][3] = sw[1];
        rig.trunk[2][3] = self.sweat * (1.0 - smooth(((self.t * 1.3).fract() - 0.7) / 0.3));
        let open = if self.state == State::Sneeze {
            if self.state_t < 0.7 { 0.5 * smooth(self.state_t / 0.7) } else { (1.0 - (self.state_t - 0.7) / 0.3).max(0.0) }
        } else if self.state == State::Eep {
            0.7
        } else {
            0.0
        };
        rig.trunk[3][3] = open;
        let blur = if self.state == State::Bolt { smooth((self.state_t - 0.3) / 0.25) } else { 0.0 };
        rig.trunk[4][3] = blur;
        rig.trunk[5][3] = self.phase;
        // Legs (far, near): thigh hip->knee, shin knee->foot, toes. The joint bends back.
        let feet = self.leg_feet();
        for leg in 0..2 {
            let side = if leg == 0 { -HIP_SPREAD } else { HIP_SPREAD };
            let hip = self.world([HIP[0] + side * 0.5, HIP[1] + 6.0]);
            let foot = feet[leg].0;
            let kneeup = feet[leg].1;
            let mut k = knee(hip, foot, THIGH * s, SHIN * s, -f);
            // High knee: the knee jerks up and forward in the swing.
            k = add(k, [f * 55.0 * s * kneeup, -28.0 * s * kneeup]);
            // Never above the hip (it would poke out of the back).
            k[1] = k[1].max(hip[1] + 20.0 * s);
            let toe = add(foot, [f * 34.0 * s, 0.0]);
            let toe = if kneeup > 0.2 { add(foot, [f * 22.0 * s, 18.0 * s]) } else { toe };
            rig.legs[leg * 2] = [hip[0], hip[1], k[0], k[1]];
            rig.legs[leg * 2 + 1] = [foot[0], foot[1], toe[0], toe[1]];
        }
        rig.leg_r = [17.0 * s, 7.0 * s, 6.0 * s, (THIGH + SHIN) * s * 0.5];
        // Colours: black and white plumage, pink-grey skin; nudged a little toward the theme.
        rig.body_col = mix3([0.10, 0.09, 0.10], pal.brown, 0.10);
        rig.dark_col = [0.03, 0.025, 0.03, 1.0];
        rig.ear_col = mix3([0.86, 0.66, 0.66], pal.orange, 0.08);
        rig.tip_col = mix3([0.97, 0.95, 0.91], pal.yellow, 0.06);
        // Bounding box.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        grow(b, BODY[2] * s + 30.0 * s);
        grow(tb, 130.0 * s);
        grow(h, 50.0 * s);
        grow(tip, 30.0 * s);
        grow(sw, 14.0 * s);
        for j in &rig.trunk {
            grow([j[0], j[1]], j[2] + 4.0);
        }
        for l in &rig.legs {
            grow([l[0], l[1]], 24.0 * s);
            grow([l[2], l[3]], 24.0 * s);
        }
        if blur > 0.0 {
            let hp = self.world(HIP);
            grow(hp, (THIGH + SHIN) * s + 20.0 * s);
            grow([b[0] - f * 330.0 * s, b[1]], 60.0 * s);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        // The pile of sand on its head after popping out.
        if !self.pile.is_empty() && matches!(self.state, State::Pop | State::Sneeze | State::Shake) {
            let top = self.head_pt(h, [-2.0, -HEAD_R + 2.0]);
            let gs = 3.4 * s.max(0.7);
            let mut i = 0;
            let rows = [8usize, 7, 6, 4, 3, 2];
            'rows: for (r, &n) in rows.iter().enumerate() {
                for c in 0..n {
                    let Some(&v) = self.pile.get(i) else { break 'rows };
                    let x = (c as f32 - (n as f32 - 1.0) * 0.5) * gs * 1.5;
                    let y = -(r as f32) * gs * 1.3;
                    particles.push(Particle { x: top[0] + x, y: top[1] + y, v, size: gs });
                    i += 1;
                }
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
        format!("ostrich {:?}, pets {}", self.state, self.pets)
    }

    fn danger(&self) -> Option<(f32, f32, f32)> {
        matches!(self.state, State::Skid | State::Bolt | State::Plunge).then(|| {
            let p = self.flat([HIP[0], 0.0]);
            (p[0], p[1], 120.0 * self.s)
        })
    }

    fn name(&self) -> &'static str {
        "ostrich"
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

    fn pet(&mut self, at: (f32, f32), held: bool) {
        if self.state == State::Gone {
            return;
        }
        self.look_at = Some([at.0, at.1]);
        self.look_t = self.t;
        if held {
            return;
        }
        self.pets += 1;
        match self.state {
            State::Buried => {
                self.fluff = 1.0;
                self.hide_until = (self.hide_until + 2.5).min(self.state_t + 8.0);
            }
            State::Enter | State::Skid | State::Nervous => self.panic = true,
            _ => {}
        }
    }

    fn look(&mut self, at: Option<(f32, f32)>) {
        if let Some(p) = at {
            self.look_at = Some([p.0, p.1]);
            self.look_t = self.t;
        }
    }

    fn foot_width(&self) -> f32 {
        22.0 * self.s
    }

    fn feet(&self) -> Vec<[f32; 2]> {
        self.leg_feet().iter().map(|f| f.0).collect()
    }

    fn pets(&self) -> u32 {
        self.pets
    }
}
