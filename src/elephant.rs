//! The elephant: walks in from the nearer edge along the dunes, vacuums heaps with its trunk
//! (the grains fly into the trunk as particles, keeping their colours), curls the trunk to its
//! mouth and shoots the sand in, chews, moves on to the next heap, and finally turns and walks
//! off the nearest edge.
//!
//! The rig is defined in local pixels for a right-facing elephant standing with its feet on
//! y = 0 (y grows downward) and scaled by `scale`; the render shader draws it as smooth SDF
//! shapes from the world-space positions computed here.

use crate::config::Palette;
use crate::creature::{Creature, Env, Particle, Rig, Suck, TRUNK_JOINTS};
use crate::grid::Rng;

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
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn approach(v: f32, target: f32, rate: f32) -> f32 {
    if v < target { (v + rate).min(target) } else { (v - rate).max(target) }
}

// Local rig (right-facing, feet at y = 0, before scaling).
const BODY: [f32; 4] = [-10.0, -205.0, 150.0, 108.0];
const HEAD: [f32; 3] = [128.0, -252.0, 80.0];
const CHEEK: [f32; 3] = [150.0, -214.0, 36.0];
const EAR: [f32; 4] = [92.0, -250.0, 60.0, 76.0];
const EYE: [f32; 3] = [168.0, -276.0, 7.5];
const TUSK: [f32; 4] = [168.0, -212.0, 198.0, -199.0];
const TRUNK_BASE: V2 = [196.0, -240.0];
const MOUTH: [f32; 3] = [160.0, -200.0, 13.0];
const SEG: f32 = 24.0;
/// Hips: far back, far front, near back, near front.
const HIPS: [V2; 4] = [[-95.0, -168.0], [78.0, -168.0], [-70.0, -164.0], [104.0, -164.0]];
/// Walk-cycle phase offsets (lateral sequence).
const LEG_PHASE: [f32; 4] = [0.5, 0.75, 0.0, 0.25];
const TAIL_BASE: V2 = [-158.0, -228.0];
const STRIDE: f32 = 72.0;
/// Trunk tip sits this far in front of the root when vacuuming.
const REACH_X: f32 = 235.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Enter,
    Walk,
    Lower,
    Vacuum,
    Curl,
    Shoot,
    Chew,
    Turn,
    Exit,
    Gone,
}

#[derive(Clone, Copy)]
struct P {
    pos: V2,
    vel: V2,
    v: u32,
    kind: u8, // 0 sucked, 1 shot into the mouth, 2 dust
    life: f32,
}

pub struct Elephant {
    s: f32,
    speed: f32,
    x: f32,
    root_y: f32,
    facing: f32,
    turn_from: f32,
    phase: f32,
    walk_blend: f32,
    t: f32,
    visit: f32,
    state: State,
    state_t: f32,
    stand_x: f32,
    heap_x: f32,
    wanted: u64,
    eaten: u64,
    belly: u32,
    since_suck: f32,
    /// Where the trunk tip is heading (pixels), re-aimed at the highest sand nearby.
    tip_x: f32,
    aim: f32,
    aim_t: f32,
    ik_w: f32,
    curl_w: f32,
    suck_w: f32,
    chew: f32,
    recent: Vec<u32>,
    parts: Vec<P>,
    shot_left: u32,
    after_turn: State,
    // Pose (world pixels), recomputed every update.
    joints: [V2; TRUNK_JOINTS],
    ik_joints: [V2; TRUNK_JOINTS],
    feet: [V2; 4],
    hips: [V2; 4],
    tip_target: V2,
    w_px: f32,
}

impl Elephant {
    pub fn new(env: &Env, scale: f32, speed: f32, wanted: u64, rng: &mut Rng) -> Elephant {
        let s = scale;
        let margin = REACH_X * s + 60.0 * s;
        let (hx, _) = env.best_heap(margin, env.w_px - margin);
        let facing = if hx < env.w_px * 0.5 { 1.0 } else { -1.0 };
        let x = if facing > 0.0 { -330.0 * s } else { env.w_px + 330.0 * s };
        let mut e = Elephant {
            s,
            speed,
            x,
            root_y: env.h_px,
            facing,
            turn_from: facing,
            phase: rng.f(),
            walk_blend: 1.0,
            t: 0.0,
            visit: 0.0,
            state: State::Enter,
            state_t: 0.0,
            stand_x: hx - facing * REACH_X * s,
            heap_x: hx,
            wanted,
            eaten: 0,
            belly: 0,
            since_suck: 0.0,
            tip_x: hx,
            aim: hx,
            aim_t: 0.0,
            ik_w: 0.0,
            curl_w: 0.0,
            suck_w: 0.0,
            chew: 0.0,
            recent: Vec::new(),
            parts: Vec::new(),
            shot_left: 0,
            after_turn: State::Walk,
            joints: [[0.0; 2]; TRUNK_JOINTS],
            ik_joints: [[0.0; 2]; TRUNK_JOINTS],
            feet: [[0.0; 2]; 4],
            hips: [[0.0; 2]; 4],
            tip_target: [0.0; 2],
            w_px: env.w_px,
        };
        e.pose(env);
        e.ik_joints = e.joints;
        e
    }

    /// Facing including the turn animation (squashes through 0 while turning).
    fn face(&self) -> f32 {
        if self.state == State::Turn {
            let k = smooth(self.state_t / 0.55);
            self.turn_from * (std::f32::consts::PI * k).cos()
        } else {
            self.facing
        }
    }

    fn world(&self, local: V2) -> V2 {
        [self.x + local[0] * self.s * self.face(), self.root_y + local[1] * self.s]
    }

    fn bob(&self) -> f32 {
        let walk = 3.5 * (4.0 * std::f32::consts::PI * self.phase).sin() * self.walk_blend;
        let chew = 3.0 * (self.chew * 12.0).sin() * (self.chew > 0.0) as i32 as f32;
        walk + chew
    }

    fn set(&mut self, st: State) {
        self.state = st;
        self.state_t = 0.0;
    }

    fn mouth(&self) -> V2 {
        self.world([MOUTH[0], MOUTH[1] + self.bob() / self.s])
    }

    fn tip(&self) -> V2 {
        self.joints[TRUNK_JOINTS - 1]
    }

    /// Recompute feet, hips and trunk in world space.
    fn pose(&mut self, env: &Env) {
        let s = self.s;
        let f = self.face();
        // Root height follows the ground under the hips.
        let mut g = 0.0;
        for h in HIPS {
            g += env.ground(self.x + h[0] * s * f);
        }
        let target_y = g / 4.0 + 7.0 * s; // feet sink a little into the sand
        self.root_y = if self.t < 0.02 { target_y } else { self.root_y + (target_y - self.root_y) * 0.25 };
        let bob = self.bob();
        for i in 0..4 {
            let sph = (self.phase + LEG_PHASE[i]).fract();
            let (u, lift) = if sph < 0.65 {
                (0.5 - sph / 0.65, 0.0)
            } else {
                let q = (sph - 0.65) / 0.35;
                (-0.5 + q, (std::f32::consts::PI * q).sin())
            };
            let lx = HIPS[i][0] + u * STRIDE * self.walk_blend;
            let fx = self.x + lx * s * f;
            let fy = env.ground(fx) + 7.0 * s - lift * 20.0 * s * self.walk_blend;
            self.feet[i] = [fx, fy.min(self.root_y + 10.0 * s)];
            self.hips[i] = [self.x + HIPS[i][0] * s * f, self.root_y + HIPS[i][1] * s + bob];
        }
        // Trunk: parametric chain (rest <-> curl) blended with IK toward the tip target.
        let base = self.world([TRUNK_BASE[0], TRUNK_BASE[1] + bob / s]);
        // Rest: hanging down-forward with a slight sway. Curl: down, forward, then back up
        // under the chin into the mouth (angles fitted so the tip lands on MOUTH).
        let sway = 0.06 * (self.t * 1.7).sin();
        let l = SEG * s;
        let chain = |angle: &dyn Fn(f32) -> f32| {
            let mut c = [[0.0f32; 2]; TRUNK_JOINTS];
            c[0] = base;
            for i in 1..TRUNK_JOINTS {
                let th = angle(i as f32 - 1.0);
                c[i] = add(c[i - 1], [th.cos() * l * f, th.sin() * l]);
            }
            c
        };
        let rest = chain(&|k| 1.32 + sway - 0.05 * k);
        let curl = chain(&|k| 0.8 + 0.3 * k + 0.02 * k * k);
        let cw = smooth(self.curl_w);
        let mut param = [[0.0f32; 2]; TRUNK_JOINTS];
        for i in 0..TRUNK_JOINTS {
            param[i] = lerp(rest[i], curl[i], cw);
        }
        if self.ik_w > 0.0 {
            // FABRIK from the parametric pose, toward the target.
            let mut j = param;
            let target = self.tip_target;
            for _ in 0..12 {
                j[TRUNK_JOINTS - 1] = target;
                for i in (0..TRUNK_JOINTS - 1).rev() {
                    let d = sub(j[i], j[i + 1]);
                    let dl = len(d).max(1e-3);
                    j[i] = add(j[i + 1], mul(d, l / dl));
                }
                j[0] = base;
                for i in 1..TRUNK_JOINTS {
                    let d = sub(j[i], j[i - 1]);
                    let dl = len(d).max(1e-3);
                    j[i] = add(j[i - 1], mul(d, l / dl));
                }
            }
            self.ik_joints = j;
            for i in 0..TRUNK_JOINTS {
                param[i] = lerp(param[i], j[i], smooth(self.ik_w));
            }
        }
        self.joints = param;
    }

    fn spawn_dust(&mut self, at: V2, n: usize, rng: &mut Rng) {
        for _ in 0..n {
            let a = std::f32::consts::PI * (1.05 + rng.f() * 0.9);
            let sp = (40.0 + rng.f() * 90.0) * self.s;
            let v = self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(0x6000_0000 | (rng.next() & 0xFF_FFFF));
            self.parts.push(P { pos: at, vel: [a.cos() * sp, a.sin() * sp], v, kind: 2, life: 0.0 });
        }
    }

    /// Choose what to do after a mouthful.
    fn next(&mut self, env: &Env) {
        let margin = REACH_X * self.s + 60.0 * self.s;
        let (hx, score) = env.best_heap(margin, env.w_px - margin);
        let done = self.eaten >= self.wanted || self.visit > 25.0 || score < 1.0;
        if done {
            // Leave by the nearest edge.
            let want = if self.x < env.w_px * 0.5 { -1.0 } else { 1.0 };
            if want != self.facing {
                self.turn_from = self.facing;
                self.facing = want;
                self.after_turn = State::Exit;
                self.set(State::Turn);
            } else {
                self.set(State::Exit);
            }
            return;
        }
        self.heap_x = hx;
        if (hx - (self.x + self.facing * REACH_X * self.s)).abs() < 90.0 * self.s {
            self.set(State::Lower);
            return;
        }
        // Stand on the side of the heap we are on.
        let side = if hx > self.x { 1.0 } else { -1.0 };
        self.stand_x = hx - side * REACH_X * self.s;
        if side != self.facing {
            self.turn_from = self.facing;
            self.facing = side;
            self.after_turn = State::Walk;
            self.set(State::Turn);
        } else {
            self.set(State::Walk);
        }
    }
}

impl Creature for Elephant {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        self.t += dt;
        self.visit += dt;
        self.state_t += dt;
        self.w_px = env.w_px;
        let s = self.s;
        let walking = matches!(self.state, State::Enter | State::Walk | State::Exit);
        self.walk_blend = approach(self.walk_blend, walking as i32 as f32, dt * 3.0);
        if walking {
            let goal = match self.state {
                State::Exit => self.x + self.facing * 1e6,
                _ => self.stand_x,
            };
            let step = (self.speed * s * dt).min((goal - self.x).abs());
            self.x += step * (goal - self.x).signum();
            self.phase += step / (STRIDE * s * 2.0);
            match self.state {
                State::Exit => {
                    if self.x < -380.0 * s || self.x > env.w_px + 380.0 * s {
                        self.set(State::Gone);
                    }
                }
                _ => {
                    if (goal - self.x).abs() < 1.0 {
                        self.set(State::Lower);
                    }
                }
            }
        } else if self.walk_blend > 0.0 {
            // Finish the stride so no foot is left in the air.
            self.phase += dt * 0.6;
        }

        let mut suck = None;
        match self.state {
            State::Lower => {
                self.ik_w = approach(self.ik_w, 1.0, dt / 0.7);
                self.curl_w = approach(self.curl_w, 0.0, dt / 0.4);
                if self.ik_w >= 1.0 {
                    self.set(State::Vacuum);
                    self.since_suck = 0.0;
                }
            }
            State::Vacuum => {
                self.ik_w = 1.0;
                self.suck_w = approach(self.suck_w, 1.0, dt * 3.0);
                self.since_suck += dt;
                let tip = self.tip();
                let close = len(sub(tip, self.tip_target)) < 30.0 * s;
                if close {
                    suck = Some(Suck {
                        x: tip[0] / env.cell,
                        y: tip[1] / env.cell,
                        r: 56.0 * s / env.cell,
                        max: 1400,
                    });
                }
                let full = self.belly >= 20000 || self.eaten >= self.wanted;
                let dry = self.since_suck > 0.9 && self.state_t > 1.2;
                if full || dry || self.state_t > 8.0 || self.visit > 21.0 {
                    if self.belly > 0 {
                        self.set(State::Curl);
                    } else {
                        self.next(env);
                    }
                }
            }
            State::Curl => {
                self.suck_w = approach(self.suck_w, 0.0, dt * 4.0);
                self.ik_w = approach(self.ik_w, 0.0, dt / 0.45);
                self.curl_w = approach(self.curl_w, 1.0, dt / 0.6);
                if self.curl_w >= 1.0 {
                    self.set(State::Shoot);
                    self.shot_left = 140;
                }
            }
            State::Shoot => {
                // A burst of sand from the trunk tip into the mouth.
                let n = ((self.shot_left as f32) * (dt / (0.5 - self.state_t).max(dt))).ceil() as u32;
                let n = n.min(self.shot_left);
                self.shot_left -= n;
                let tip = self.tip();
                let mouth = self.mouth();
                for _ in 0..n {
                    let v = self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(0x6000_0000);
                    let d = sub(mouth, tip);
                    let sp = 2.5 + rng.f() * 1.5;
                    let jitter = [(rng.f() - 0.5) * 60.0 * s, (rng.f() - 0.5) * 60.0 * s];
                    self.parts.push(P { pos: tip, vel: add(mul(d, sp), jitter), v, kind: 1, life: 0.0 });
                }
                if self.state_t > 0.55 {
                    self.set(State::Chew);
                    self.chew = 0.0;
                    let m = self.mouth();
                    self.spawn_dust(add(m, [0.0, -6.0 * s]), 10, rng);
                }
            }
            State::Chew => {
                self.chew += dt;
                self.curl_w = approach(self.curl_w, 0.0, dt / 0.7);
                if self.state_t > 0.95 {
                    self.chew = 0.0;
                    self.belly = 0;
                    self.next(env);
                }
            }
            State::Turn => {
                self.ik_w = approach(self.ik_w, 0.0, dt * 3.0);
                if self.state_t >= 0.55 {
                    let next = self.after_turn;
                    self.set(next);
                }
            }
            _ => {
                self.ik_w = approach(self.ik_w, 0.0, dt * 2.0);
                self.curl_w = approach(self.curl_w, 0.0, dt * 2.0);
            }
        }
        // Tip target sweeps a little across the heap and follows the sinking surface.
        // The tip goes for the highest sand within reach of the heap, re-aimed every 0.4 s,
        // so it keeps sucking the peaks instead of digging a crater in one spot.
        if !matches!(self.state, State::Vacuum | State::Lower) {
            self.tip_x = self.heap_x;
            self.aim = self.heap_x;
        }
        self.aim_t -= dt;
        if self.aim_t <= 0.0 && matches!(self.state, State::Vacuum | State::Lower) {
            self.aim_t = 0.4;
            let reach = 170.0 * s;
            let mut best = (self.heap_x, f32::MAX);
            let mut xx = self.heap_x - reach;
            while xx <= self.heap_x + reach {
                let g = env.ground(xx);
                if g < best.1 {
                    best = (xx, g);
                }
                xx += 6.0;
            }
            self.aim = best.0;
        }
        self.tip_x = approach(self.tip_x, self.aim, 260.0 * s * dt);
        let tx = self.tip_x + 18.0 * s * (self.t * 1.3).sin();
        self.tip_target = [tx, env.ground(tx) + 4.0 * s];
        self.pose(env);

        // Particles.
        let tip = self.tip();
        let mouth = self.mouth();
        let mut absorbed = 0u32;
        for p in &mut self.parts {
            p.life += dt;
            match p.kind {
                0 => {
                    let d = sub(tip, p.pos);
                    let dl = len(d).max(1.0);
                    let toward = mul(d, 1.0 / dl);
                    let swirl = [-toward[1], toward[0]];
                    let acc = add(mul(toward, 3200.0 * s), mul(swirl, 500.0 * s * (1.0 - (p.life * 2.0).min(1.0))));
                    p.vel = add(mul(p.vel, (1.0 - 3.0 * dt).max(0.0)), mul(acc, dt));
                    p.pos = add(p.pos, mul(p.vel, dt));
                    if dl < 10.0 * s || p.life > 1.6 {
                        p.life = -1.0;
                        absorbed += 1;
                    }
                }
                1 => {
                    p.pos = add(p.pos, mul(p.vel, dt));
                    if len(sub(mouth, p.pos)) < 12.0 * s || p.life > 0.45 {
                        p.life = -1.0;
                    }
                }
                _ => {
                    p.vel[1] += 400.0 * s * dt;
                    p.pos = add(p.pos, mul(p.vel, dt));
                    if p.life > 0.7 {
                        p.life = -1.0;
                    }
                }
            }
        }
        self.parts.retain(|p| p.life >= 0.0);
        self.belly += absorbed;
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        if grains.is_empty() {
            return;
        }
        self.since_suck = 0.0;
        self.eaten += grains.len() as u64;
        for g in grains {
            let pos = [(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell];
            let up = [(rng.f() - 0.5) * 80.0 * self.s, -(60.0 + rng.f() * 120.0) * self.s];
            if self.parts.len() < 7000 {
                self.parts.push(P { pos, vel: up, v: g[2], kind: 0, life: 0.0 });
            } else {
                self.belly += 1;
            }
            if self.recent.len() < 256 {
                self.recent.push(g[2]);
            } else {
                let i = rng.next() as usize % 256;
                self.recent[i] = g[2];
            }
        }
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        let f = self.face();
        let bob = self.bob();
        let w = |l: V2| -> V2 { [self.x + l[0] * s * f, self.root_y + l[1] * s + bob] };
        rig.on = 1;
        let b = w([BODY[0], BODY[1]]);
        rig.body = [b[0], b[1], BODY[2] * s * f.abs().max(0.25), BODY[3] * s];
        let h = w([HEAD[0], HEAD[1]]);
        rig.head = [h[0], h[1], HEAD[2] * s, 26.0 * s];
        let puff = if self.state == State::Chew { 1.0 + 0.25 * (self.chew * 10.0).sin().abs() } else { 1.0 };
        let c = w([CHEEK[0], CHEEK[1]]);
        rig.cheek = [c[0], c[1], CHEEK[2] * s * puff, (self.state == State::Chew) as i32 as f32];
        let e = w([EAR[0], EAR[1]]);
        rig.ear = [e[0], e[1], EAR[2] * s * f.abs().max(0.3), EAR[3] * s];
        let ear_ang = (-0.12 + 0.13 * (self.t * 2.3).sin() + 0.07 * (6.2832 * self.phase).sin() * self.walk_blend) * f.signum();
        let blink = {
            let k = (self.t % 3.7) / 3.7;
            if k > 0.96 { 1.0 - ((k - 0.98).abs() / 0.02) } else { 0.0 }
        };
        rig.misc = [ear_ang, f, blink.clamp(0.0, 1.0), 3.0 * s];
        let ey = w([EYE[0], EYE[1]]);
        rig.eye = [ey[0], ey[1], EYE[2] * s, 0.0];
        let ta = w([TUSK[0], TUSK[1]]);
        let tb = w([TUSK[2], TUSK[3]]);
        rig.tusk = [ta[0], ta[1], tb[0], tb[1]];
        for i in 0..4 {
            rig.legs[i] = [self.hips[i][0], self.hips[i][1], self.feet[i][0], self.feet[i][1]];
        }
        rig.leg_r = [33.0 * s, 31.0 * s, 0.0, 0.0];
        let tb_ = w(TAIL_BASE);
        let a = 0.22 + 0.16 * (self.t * 2.9).sin();
        let tt = [tb_[0] - a.sin() * 72.0 * s * f, tb_[1] + a.cos() * 72.0 * s];
        rig.tail = [tb_[0], tb_[1], tt[0], tt[1]];
        for i in 0..TRUNK_JOINTS {
            let k = i as f32 / (TRUNK_JOINTS - 1) as f32;
            let base_r = (25.0 - 13.0 * k) * s;
            let pulse = (6.2832 * (2.2 * self.t + i as f32 * 0.13)).sin().max(0.0);
            let bulge = 1.0 + 0.28 * pulse * pulse * self.suck_w;
            let j = self.joints[i];
            rig.trunk[i] = [j[0], j[1], base_r * bulge, 0.0];
        }
        let m = self.mouth();
        let open = if matches!(self.state, State::Shoot) { 1.0 } else if self.state == State::Chew { 0.4 * (self.chew * 12.0).sin().abs() } else { 0.0 };
        rig.mouth = [m[0], m[1], MOUTH[2] * s, open];
        // Colours from the theme: a muted grey between background and foreground, warmed a
        // touch toward the sand; ear inside and trunk tip tinted with the accent.
        let mix = |a: [f32; 4], b: [f32; 4], t: f32| -> [f32; 4] {
            [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
        };
        let fg = [0.75, 0.75, 0.75, 1.0];
        let base = mix(pal.background, fg, 0.5);
        let body = mix(base, pal.brown, 0.10);
        rig.body_col = body;
        rig.dark_col = [body[0] * 0.62, body[1] * 0.62, body[2] * 0.62, 1.0];
        let ear = mix(body, pal.accent, 0.30);
        rig.ear_col = [ear[0] * 1.08, ear[1] * 1.04, ear[2] * 1.04, 1.0];
        rig.tip_col = mix(body, pal.accent, 0.35);
        // Bounding box of everything.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        grow([rig.body[0], rig.body[1]], BODY[2] * s + 4.0);
        grow([rig.head[0], rig.head[1]], (HEAD[2] + 10.0) * s);
        grow([rig.ear[0], rig.ear[1]], EAR[3] * s + 4.0);
        for l in &rig.legs {
            grow([l[0], l[1]], 36.0 * s);
            grow([l[2], l[3]], 36.0 * s);
        }
        grow([rig.tail[2], rig.tail[3]], 20.0 * s);
        for j in &rig.trunk {
            grow([j[0], j[1]], j[2] + 4.0);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        for p in &self.parts {
            let size = match p.kind {
                0 => 3.6 * s.max(0.7),
                1 => 3.4 * s.max(0.7),
                _ => 2.0 * s.max(0.7),
            };
            particles.push(Particle { x: p.pos[0], y: p.pos[1], v: p.v, size });
        }
    }

    fn eaten(&self) -> u64 {
        self.eaten
    }

    fn danger(&self) -> Option<(f32, f32, f32)> {
        matches!(self.state, State::Lower | State::Vacuum).then(|| {
            let t = self.tip();
            (t[0], t[1], 56.0 * self.s)
        })
    }

    fn status(&self) -> String {
        format!("elephant {:?}, eaten {} of {}, visit {:.0} s", self.state, self.eaten, self.wanted, self.visit)
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }
}
