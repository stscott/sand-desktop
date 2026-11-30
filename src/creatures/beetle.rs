//! The dung beetle: a small shiny black-green scarab scurries in, turns round and pats and
//! shapes a clump of sand into a ball with its front legs, then does the classic headstand
//! push (walking backwards on its front legs, back legs on the ball). The ball picks up the
//! grains it rolls over (keeping their colours) and grows to several times the beetle. Up a
//! dune it strains, legs scrabbling, slowing, sliding back a little, then a heroic heave
//! over the crest, and it rolls the ball off the edge of the screen (the grains leave with
//! it). A moment later it pops back in for one grain it dropped and scurries off again.
//! Clicking it knocks it on its back (legs waving) until it flips upright and goes back to
//! its ball, which waits where it was.
//!
//! The beetle is defined in local units for a right-facing beetle (head at +x, y down,
//! origin at the body centre), scaled by `scale`; the shader draws it in that frame from the
//! body transform. The ball is drawn in world pixels, textured with its grains' colours.

use super::{Creature, Emotes, Env, Flyers, ObjectKind, Particle, Rig, Spec, Suck, WorldObject, id_of};
use crate::config::{Config, Palette};
use crate::grid::{PACKED, Rng};
use std::f32::consts::PI;

pub const SPEC: Spec = Spec {
    name: "beetle",
    wgsl: include_str!("beetle.wgsl"),
    surprise: true,
    default_visits_per_hour: 6.0,
    spawn,
};

/// Config: `beetle_scale` (1 = about 85 px long at 4K), `beetle_ball_px` (largest ball
/// radius in px at scale 1), `beetle_speed` (push speed on the flat, px/s at scale 1). In pixel
/// style it comes a third bigger so its eye and antennae get whole blocks.
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let pixel = if cfg.visitor_style == crate::config::VisitorStyle::Pixel { 1.35 } else { 1.0 };
    let scale = cfg.num("beetle_scale", 1.0).clamp(0.4, 3.0) * pixel;
    let ball = cfg.num("beetle_ball_px", 125.0).clamp(30.0, 400.0);
    let speed = cfg.num("beetle_speed", 170.0).clamp(30.0, 500.0);
    Box::new(Beetle::new(env, scale, ball, speed, rng))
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
fn mix3(a: [f32; 4], b: [f32; 3], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

/// Hips (local): far front, far mid, far back, near front, near mid, near back. Must match
/// HIPS in beetle.wgsl.
const HIPS: [V2; 6] = [[23.0, 7.0], [9.0, 9.0], [-7.0, 9.0], [20.0, 10.0], [6.0, 12.0], [-10.0, 12.0]];
/// Femur and tibia lengths.
const L1: f32 = 15.0;
const L2: f32 = 17.0;
/// Where each foot rests (local x offset from the body centre, on the ground).
const REST_X: [f32; 6] = [36.0, 8.0, -22.0, 40.0, 4.0, -30.0];
/// Tripod gait: near front, far mid, near back together.
const LEG_PHASE: [f32; 6] = [0.5, 0.0, 0.5, 0.0, 0.5, 0.0];
const STRIDE: f32 = 18.0;
/// Body centre height above the ground standing, and lying on its back.
const STAND_H: f32 = 25.0;
const BACK_H: f32 = 15.0;
/// Rear tip of the abdomen (local), where it leans on the ball.
const REAR: V2 = [-36.0, -2.0];
const SCURRY: f32 = 430.0;
/// Radius of the clump it pats together before pushing (px at scale 1).
const GATHER_R: f32 = 20.0;
/// Grain colours sent to the shader for the ball texture.
const NCOL: usize = 48;
/// Radius of a poop rolled into the core of a ball (px at scale 1).
const POOP_R: f32 = 24.0;
/// Most grains it digs to get a buried poop out (a few scoops, not a quarry).
const DIG_MAX: u32 = 360;
/// Slope (dy/dx along the push) too steep to get a ball up, and the slips back down it before
/// it gives that way up.
const STEEP: f32 = 0.85;
const TRIES: u32 = 2;

/// The poop it came for (a copy of the world object).
struct Target {
    id: u32,
    x: f32,
    y: f32,
    n: u32,
    buried: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Scurries in, head first.
    Enter,
    /// Turns round and pats the first ball together.
    Gather,
    /// Digging a buried poop out with its front legs.
    Dig,
    Push,
    /// Just short of the crest: scrabbling, barely moving, sliding back a little.
    Strain,
    /// The heroic heave over the crest.
    Heave,
    /// Pops back in for the grain it dropped.
    Regrab,
    /// Leaves without a ball (hurry).
    Exit,
    /// Knocked on its back by a click.
    Flipped,
    /// Lost its grip on a slope too steep for it: the ball rolls back down, the beetle
    /// dragged along behind it, legs scrabbling, until it stops on gentler ground.
    Slip,
    /// Gave up on that slope: climbs over the top of its ball (head first, as real ones do
    /// to get their bearings) and pushes it off the other way.
    Over,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pose {
    /// On its feet (pitched with the ground, or head down when pushing).
    Ground,
    /// Flying, spinning (bowled over).
    Air,
    /// On its back, legs waving.
    Back,
    /// Rocking, then flipping upright.
    Righting,
}

struct Ball {
    x: f32,
    y: f32,
    r: f32,
    /// Rotation (radians; rolling +x turns it clockwise on screen, y down).
    rot: f32,
    grains: Vec<u32>,
    cols: [u32; NCOL],
    ncol: usize,
    squash: f32,
    /// Rolled round a poop: its radius (px, 0 = plain sand) and nugget count.
    core: f32,
    core_n: u32,
}

pub struct Beetle {
    s: f32,
    t: f32,
    state: State,
    state_t: f32,
    pose: Pose,
    pose_t: f32,
    /// Body centre (pixels), pitch (radians, + = head down in the facing frame).
    c: V2,
    ang: f32,
    vel: V2,
    spin: f32,
    bounces: u32,
    /// Facing: target sign and the drawn value (through 0 while turning).
    f: f32,
    fs: f32,
    squash: f32,
    phase: f32,
    /// Feet (world), knees (world) for the 6 legs, filled by `legs()`.
    knees: [V2; 6],
    feet: [V2; 6],
    /// Push direction (toward the dune).
    dir: f32,
    gather_x: f32,
    crest_x: f32,
    crest_y: f32,
    base_y: f32,
    speed: f32,
    ball_max: f32,
    ball: Option<Ball>,
    /// Where the big ball burst (the mess it stares at).
    /// Over the dune (no more straining); the grain it pops back in for.
    crested: bool,
    carry: Option<u32>,
    resume: State,
    droop: f32,
    lid: f32,
    eye_mode: f32,
    blink_in: f32,
    look: V2,
    look_at: Option<(V2, f32)>,
    antenna: f32,
    hurry: bool,
    pets: u32,
    eaten: u64,
    returned: u64,
    pushed: f32,
    /// Too-steep handling: seconds spent grinding on a slope it can't climb, roll-back speed
    /// (px/s), slips so far, run-up boost after a slip (0..1), and where the climb over the
    /// ball started (angle round it from behind, radius).
    steep_t: f32,
    vb: f32,
    tries: u32,
    runup: f32,
    over_from: (f32, f32),
    climbed: bool,
    w_px: f32,
    cell: f32,
    flyers: Flyers,
    drops: Vec<(f32, f32, u32)>,
    hit: [f32; 4],
    /// The poop it came for (a world object), whether it has looked yet, spotted it, rolled
    /// it away (remove it), or dropped it (leave it where it lies).
    target: Option<Target>,
    seen: bool,
    /// Suck budget (grains/s rates accumulate here, so the take doesn't depend on the frame
    /// rate) and grains dug out so far.
    suck_acc: f32,
    dug: u32,
    /// Sand surface just behind it (where dug sand lands), px.
    spoil_y: f32,
    spotted: bool,
    poop_gone: Option<u32>,
    poop_left: Option<(u32, f32)>,
    emotes: Emotes,
}

impl Beetle {
    pub fn new(env: &Env, scale: f32, ball_px: f32, speed: f32, rng: &mut Rng) -> Beetle {
        let s = scale;
        let w = env.w_px;
        let margin = 300.0 * s;
        let (hx, _) = env.best_heap(margin, (w - margin).max(margin + 1.0));
        // The crest: the highest ground near the best heap.
        let (mut crest_x, mut crest_y) = (hx, env.ground(hx));
        let mut x = (hx - 400.0 * s).max(0.0);
        while x < (hx + 400.0 * s).min(w - 1.0) {
            let g = env.ground(x);
            if g < crest_y {
                (crest_x, crest_y) = (x, g);
            }
            x += env.cell;
        }
        // The floor: a low percentile of the pile heights.
        let base_y = if env.heights.is_empty() {
            env.h_px
        } else {
            let mut hs = env.heights.to_vec();
            hs.sort_unstable();
            env.h_px - hs[hs.len() / 5] as f32 * env.cell
        };
        // Come in from the side with more room before the dune.
        let dir = if crest_x > w * 0.5 { 1.0 } else { -1.0 };
        let dir = if rng.f() < 0.25 { -dir } else { dir };
        let tall = base_y - crest_y;
        let mut foot_x = crest_x;
        while (foot_x - dir * env.cell) > 0.0 && (foot_x - dir * env.cell) < w && env.ground(foot_x) < base_y - 0.2 * tall {
            foot_x -= dir * env.cell;
        }
        let gather_x = (foot_x - dir * 130.0 * s).clamp(150.0 * s, w - 150.0 * s);
        let x0 = if dir > 0.0 { -120.0 * s } else { w + 120.0 * s };
        let mut b = Beetle {
            s,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            pose: Pose::Ground,
            pose_t: 0.0,
            c: [x0, env.ground(x0.clamp(0.0, w - 1.0)) - STAND_H * s],
            ang: 0.0,
            vel: [0.0; 2],
            spin: 0.0,
            bounces: 0,
            f: dir,
            fs: dir,
            squash: 1.0,
            phase: rng.f(),
            knees: [[0.0; 2]; 6],
            feet: [[0.0; 2]; 6],
            dir,
            gather_x,
            crest_x,
            crest_y,
            base_y,
            speed,
            ball_max: ball_px,
            ball: None,
            crested: false,
            carry: None,
            resume: State::Enter,
            droop: 0.0,
            lid: 0.0,
            eye_mode: 0.0,
            blink_in: 1.5,
            look: [1.0, 0.0],
            look_at: None,
            antenna: 0.0,
            hurry: false,
            pets: 0,
            eaten: 0,
            returned: 0,
            pushed: 0.0,
            steep_t: 0.0,
            vb: 0.0,
            tries: 0,
            runup: 0.0,
            over_from: (0.0, 0.0),
            climbed: false,
            w_px: w,
            cell: env.cell,
            flyers: Flyers::default(),
            drops: Vec::new(),
            hit: [0.0; 4],
            target: None,
            seen: false,
            suck_acc: 0.0,
            dug: 0,
            spoil_y: 0.0,
            spotted: false,
            poop_gone: None,
            poop_left: None,
            emotes: Emotes::default(),
        };
        b.legs(env);
        b.update_hit();
        b
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    fn set_pose(&mut self, p: Pose) {
        self.pose = p;
        self.pose_t = 0.0;
    }

    /// Local point to world pixels through the body transform (facing, squash, pitch).
    fn world(&self, l: V2) -> V2 {
        let fs = if self.fs.abs() < 0.15 { 0.15 * self.fs.signum() } else { self.fs };
        let sg = fs.signum();
        add(self.c, mul(rot([fs * l[0], self.squash * l[1]], sg * self.ang), self.s))
    }

    /// World pixels to local units (inverse of `world`).
    fn local(&self, w: V2) -> V2 {
        let fs = if self.fs.abs() < 0.15 { 0.15 * self.fs.signum() } else { self.fs };
        let sg = fs.signum();
        let q = rot(mul(sub(w, self.c), 1.0 / self.s), -sg * self.ang);
        [q[0] / fs, q[1] / self.squash]
    }

    /// Ground at x, interpolated between cell centres: per-cell steps would make the body and
    /// ball hop a cell at a time (a judder on slopes, where every few pixels is a step).
    fn ground(env: &Env, x: f32) -> f32 {
        let u = x.clamp(0.0, env.w_px - 1.0) / env.cell - 0.5;
        let (i, k) = (u.floor(), u - u.floor());
        let g = |c: f32| env.ground(((c + 0.5) * env.cell).clamp(0.0, env.w_px - 1.0));
        g(i) + (g(i + 1.0) - g(i)) * k
    }

    /// Centre height of a ball of radius r resting at x on the sand (sampled every cell, so it
    /// rolls over the pile smoothly instead of rocking between sample points).
    fn ball_rest_y(env: &Env, x: f32, r: f32) -> f32 {
        let n = ((r * 0.95 / env.cell).ceil() as i32).max(8);
        let mut y = f32::MAX;
        for k in -n..=n {
            let dx = k as f32 / n as f32 * r * 0.95;
            y = y.min(Self::ground(env, x + dx) - (r * r - dx * dx).max(0.0).sqrt());
        }
        y
    }

    /// Ground slope at x (dy/dx, y down: + means the ground falls toward +x).
    fn slope(env: &Env, x: f32, h: f32) -> f32 {
        (Self::ground(env, x + h) - Self::ground(env, x - h)) / (2.0 * h)
    }

    fn ball_r(&self, n: usize, core: f32) -> f32 {
        // Loosely packed sand: a tenth more room than the cells it came from.
        let sand = self.cell * self.cell * n as f32 / (PI * 0.9);
        (core * core + sand).sqrt().max(3.0 * self.s)
    }

    fn grain(&self, rng: &mut Rng) -> u32 {
        match &self.ball {
            Some(b) if b.ncol > 0 => b.cols[rng.next() as usize % b.ncol],
            _ => rng.grain(),
        }
    }

    fn dust(&mut self, at: V2, n: usize, spread: f32, rng: &mut Rng) {
        for _ in 0..n {
            let a = PI * (1.05 + rng.f() * 0.9);
            let sp = (30.0 + rng.f() * 70.0) * self.s * spread;
            let v = self.grain(rng);
            self.flyers.dust(at, [a.cos() * sp, a.sin() * sp], v, 2.2 * self.s.max(0.7));
        }
    }

    /// Drop the ball (leaving in a hurry before it got going): its grains go back into the
    /// sand (some flung, the rest dropped where it was) with a puff of dust.
    fn burst(&mut self, rng: &mut Rng) {
        let Some(b) = self.ball.take() else { return };
        if b.core > 0.0 {
            // The poop stays where the ball was.
            self.poop_left = self.target.take().map(|t| (t.id, b.x));
        }
        let s = self.s;
        let n = b.grains.len();
        self.returned += n as u64;
        for (i, &v) in b.grains.iter().enumerate() {
            let a = rng.f() * 2.0 * PI;
            let k = rng.f().sqrt();
            let off = [a.cos() * k * b.r, a.sin() * k * b.r];
            let pos = add([b.x, b.y], off);
            if i % 4 == 0 && i < 6000 {
                let sp = (160.0 + rng.f() * 360.0) * s * (b.r / (60.0 * s)).clamp(0.4, 1.4);
                let vel = [a.cos() * sp, a.sin().min(0.2) * sp - 120.0 * s];
                self.flyers.throw(pos, vel, v, 2.6 * s.max(0.7));
            } else {
                self.drops.push((pos[0], pos[1].max(b.y - b.r * 0.3), v));
            }
        }
        for _ in 0..(18.0 + b.r / s * 0.3) as usize {
            let a = rng.f() * 2.0 * PI;
            let sp = (60.0 + rng.f() * 160.0) * s;
            let v = b.cols[rng.next() as usize % b.ncol.max(1)];
            let at = add([b.x, b.y], [a.cos() * b.r * 0.8, a.sin() * b.r * 0.8]);
            self.flyers.dust(at, [a.cos() * sp, a.sin() * sp - 40.0 * s], if b.ncol > 0 { v } else { rng.grain() }, 4.0 * s.max(0.7));
        }
        eprintln!("sand-desktop: beetle dropped its ball: {n} grains back");
    }

    fn leave(&mut self) {
        self.f = if self.c[0] < self.w_px * 0.5 { -1.0 } else { 1.0 };
        self.set(State::Exit);
    }

    /// Feet and knees for this frame (world), from the pose.
    fn legs(&mut self, env: &Env) {
        let s = self.s;
        let pushing = matches!(self.state, State::Push | State::Strain | State::Heave | State::Slip);
        let over = self.state == State::Over;
        let gather = self.state == State::Gather;
        for i in 0..6 {
            let hip_l = HIPS[i];
            let hip = self.world(hip_l);
            let u = (self.phase + LEG_PHASE[i]).fract();
            let foot = match self.pose {
                Pose::Ground => {
                    let back = i == 2 || i == 5;
                    let front = i == 0 || i == 3;
                    match (&self.ball, back && pushing, front && gather) {
                        (Some(b), _, _) if over => {
                            // Climbing over the ball: every foot on its surface, under the hip.
                            let k = (u * 2.0 * PI).sin();
                            let d = sub(self.world([hip_l[0] + REST_X[i] * 0.3 + 6.0 * k, hip_l[1] + 18.0]), [b.x, b.y]);
                            add([b.x, b.y], mul(d, b.r / len(d).max(1e-3)))
                        }
                        (Some(b), _, true) => {
                            // Patting and shaping the clump: front feet slap the top and front.
                            let k = (self.t * 9.0 + i as f32 * 1.9).sin();
                            let a = -PI * 0.5 - self.dir * (0.6 + 0.5 * k) + if i == 0 { 0.25 * self.dir } else { 0.0 };
                            let r = b.r + (k.max(0.0) * 7.0 + 1.0) * s;
                            [b.x + a.cos() * r, b.y + a.sin() * r]
                        }
                        (Some(b), true, _) => {
                            // Back legs on the ball, paddling it round.
                            let ah = (hip[1] - b.y).atan2(hip[0] - b.x);
                            let paddle = if u < 0.6 { 0.5 - u / 0.6 } else { -0.5 + (u - 0.6) / 0.4 };
                            let lift = if u < 0.6 { 0.0 } else { (PI * (u - 0.6) / 0.4).sin() * 4.0 * s };
                            let a = ah - self.dir * paddle * 12.0 * s / b.r.max(4.0 * s);
                            let r = b.r - 1.5 * s + lift;
                            [b.x + a.cos() * r, b.y + a.sin() * r]
                        }
                        _ => {
                            let mv = if gather { 0.0 } else { 1.0 };
                            // Digging: the front legs scrape the sand back, fast.
                            let (sx, sl) = if self.state == State::Dig && (i == 0 || i == 3) {
                                let k = (self.t * 17.0 + i as f32 * 1.5).sin();
                                (self.f * (8.0 + 9.0 * k) * s, (k.max(0.0) * 6.0) * s)
                            } else {
                                (0.0, 0.0)
                            };
                            let travel = if pushing { -self.f } else { self.f };
                            let (dx, lift) = if u < 0.6 {
                                (travel * STRIDE * s * (0.5 - u / 0.6) * mv, 0.0)
                            } else {
                                let k = (u - 0.6) / 0.4;
                                (travel * STRIDE * s * (-0.5 + k) * mv, (PI * k).sin() * 7.0 * s)
                            };
                            let x = self.c[0] + self.f * REST_X[i] * s * self.fs.abs().max(0.3) + dx + sx;
                            [x, Self::ground(env, x) - lift - sl]
                        }
                    }
                }
                Pose::Air | Pose::Back | Pose::Righting => {
                    // Legs waving in the air (local: straight out from the belly).
                    let k = i as f32 * 1.7;
                    let fl = if self.pose == Pose::Air { 0.6 } else { 1.0 };
                    let l = [hip_l[0] + REST_X[i] * 0.35 + 8.0 * fl * (self.t * 19.0 + k).sin(), hip_l[1] + 20.0 + 6.0 * fl * (self.t * 15.0 + k * 1.3).cos()];
                    self.world(l)
                }
            };
            // Two-bone IK; the knee bends away from the body.
            let d = sub(foot, hip);
            let dl = len(d).max(1e-3);
            let (l1, l2) = (L1 * s, L2 * s);
            let reach = (l1 + l2) * 0.999;
            let foot = if dl > reach { add(hip, mul(d, reach / dl)) } else { foot };
            let dl = dl.min(reach).max((l1 - l2).abs() + 0.01);
            let ca = ((l1 * l1 + dl * dl - l2 * l2) / (2.0 * l1 * dl)).clamp(-1.0, 1.0);
            let a = ca.acos();
            let n = mul(d, 1.0 / len(d).max(1e-3));
            let k1 = add(hip, mul(rot(n, a), l1));
            let k2 = add(hip, mul(rot(n, -a), l1));
            // Away from the body centre, and upward from the hips' side of the body.
            let up = self.world([hip_l[0], hip_l[1] - 20.0]);
            let knee = if len(sub(k1, up)) < len(sub(k2, up)) { k1 } else { k2 };
            self.knees[i] = knee;
            self.feet[i] = foot;
        }
    }

    fn update_hit(&mut self) {
        let s = self.s;
        let pts = [self.world([-40.0, -26.0]), self.world([48.0, -26.0]), self.world([-40.0, 16.0]), self.world([48.0, 16.0])];
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in pts.iter().chain(self.feet.iter()) {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        let m = 8.0 * s;
        self.hit = [b[0] - m, b[1] - m, b[2] + m, b[3] + m];
    }

    /// Body centre height and ground slope (dy/dx) standing at x facing f, each foot end
    /// averaged over a few cells so single steps in the pile don't jolt it.
    fn stand_at(env: &Env, x: f32, f: f32, s: f32, lift: f32) -> (f32, f32) {
        let at = |x: f32| (Self::ground(env, x - env.cell) + Self::ground(env, x) + Self::ground(env, x + env.cell)) / 3.0;
        let (gf, gb) = (at(x + f * 22.0 * s), at(x - f * 22.0 * s));
        (0.5 * (gf + gb) - (STAND_H + lift) * s, (gf - gb) / (44.0 * s))
    }

    /// Stand on the sand: body centre and pitch from the ground under it.
    fn stand(&mut self, env: &Env, dt: f32, extra_pitch: f32, lift: f32) {
        let s = self.s;
        let (y, slope) = Self::stand_at(env, self.c[0], self.f, s, lift);
        let bob = -(2.0 * PI * self.phase * 2.0).sin().abs() * 1.2 * s;
        self.c[1] = approach(self.c[1], y + bob, 900.0 * s * dt);
        self.ang = approach(self.ang, (slope.atan() + extra_pitch).clamp(-0.6, 0.95), 5.0 * dt);
        self.unbury(env);
    }

    /// Never bury the head, shovel or rear in the sand.
    fn unbury(&mut self, env: &Env) {
        let mut dig = 0.0f32;
        for l in [[44.0, 9.0], [32.0, 11.0], [-34.0, 6.0]] {
            let w = self.world(l);
            dig = dig.max(w[1] - (Self::ground(env, w[0]) - 1.5 * self.s));
        }
        self.c[1] -= dig.max(0.0);
    }

    /// Place the beetle behind the ball with its rear on the ball's surface.
    fn behind_ball(&mut self, env: &Env, dt: f32) {
        let Some(b) = &self.ball else { return };
        let (bx, by, br) = (b.x, b.y, b.r);
        let s = self.s;
        let (pitch, lift) = self.push_stance(br);
        self.stand(env, dt, pitch, lift);
        let x = self.contact_x(env, [bx, by, br], self.dir, self.ang, lift);
        // Slides into place (after turning round from patting), keeping up with the ball.
        let rate = 400.0 * s + self.vb.abs() + 3.0 * (x - self.c[0]).abs();
        self.c[0] = approach(self.c[0], x, rate * dt);
    }

    /// Where to stand pushing ball [x, y, r] toward dir at pitch ang: the first spot, coming
    /// from well back, where the rear meets the ball. Solved from the ground and the ball alone
    /// (not from last frame's body), so the contact can't feed back on itself and judder on a
    /// steep slope, and with the facing it is turning to, so turning round doesn't swing it.
    fn contact_x(&self, env: &Env, ball: [f32; 3], dir: f32, ang: f32, lift: f32) -> f32 {
        let (s, f) = (self.s, -dir);
        let [bx, by, br] = ball;
        let rear = mul(rot([f * REAR[0], REAR[1]], f * ang), s);
        // How far the rear is behind the ball's surface at its height (that height kept off
        // the very top and bottom, where the surface turns vertical and a small ball would let
        // the rear flick over it).
        let gap = |x: f32| {
            let p = add([x, Self::stand_at(env, x, f, s, lift).0], rear);
            let h = (p[1] - by).clamp(-0.7 * br, 0.7 * br);
            dir * (bx - dir * ((br * br - h * h).sqrt() - 3.0 * s) - p[0])
        };
        // From well back (clear of the ball) to the rear right under or over its centre, in
        // steps to the first touch (on a slope there can be two), then bisect that step.
        let (from, to) = (bx - dir * (br + 120.0 * s), bx - rear[0]);
        let n = 24;
        let (mut far, mut near) = (from, to);
        for k in 1..=n {
            let x = from + (to - from) * k as f32 / n as f32;
            if gap(x) <= 0.0 {
                near = x;
                break;
            }
            far = x;
        }
        for _ in 0..12 {
            let mid = 0.5 * (far + near);
            if gap(mid) > 0.0 { far = mid } else { near = mid }
        }
        0.5 * (far + near)
    }

    /// Pushing stance for a ball of radius br: extra head-down pitch and body lift.
    fn push_stance(&self, br: f32) -> (f32, f32) {
        let k = (br / (60.0 * self.s)).min(1.0);
        (0.45 + 0.2 * k, 3.0 + 4.0 * k)
    }

    fn add_grains(&mut self, grains: &[[u32; 4]], rng: &mut Rng) {
        let r_max = self.ball_max * self.s;
        let Some(b) = &mut self.ball else { return };
        for g in grains {
            let v = g[2] & !PACKED;
            b.grains.push(v);
            if b.ncol < NCOL {
                b.cols[b.ncol] = v;
                b.ncol += 1;
            } else if (rng.next() as usize % b.grains.len()) < NCOL * 2 {
                b.cols[rng.next() as usize % NCOL] = v;
            }
        }
        let (n, core) = (b.grains.len(), b.core);
        let r = self.ball_r(n, core).min(r_max.max(core));
        if let Some(b) = &mut self.ball {
            b.r = b.r.max(r);
        }
    }

    fn ball_full(&self) -> bool {
        self.ball.as_ref().is_some_and(|b| self.ball_r(b.grains.len(), b.core) >= self.ball_max * self.s)
    }

    /// Suck under the front of the ball (it picks up what it rolls over).
    fn ball_suck(&self, env: &Env, max: u32) -> Option<Suck> {
        let b = self.ball.as_ref()?;
        if self.ball_full() {
            return None;
        }
        let x = b.x + self.dir * b.r * 0.45;
        let gy = Self::ground(env, x);
        Some(Suck { x: x / env.cell, y: (gy + 2.0 * env.cell) / env.cell, r: (b.r * 0.35).max(7.0 * self.s) / env.cell, max })
    }

    /// Grains it may take this frame at `rate` grains/s (independent of the frame rate).
    fn budget(&mut self, rate: f32, dt: f32) -> u32 {
        self.suck_acc = (self.suck_acc + rate * dt).min(rate * 0.1 + 1.0);
        let n = self.suck_acc.floor();
        self.suck_acc -= n;
        n as u32
    }

    fn new_ball(&mut self, env: &Env) {
        let s = self.s;
        // Round the poop it came for, or a plain clump in front.
        let (x, r, core, core_n) = match &self.target {
            Some(t) => (t.x, POOP_R * s, POOP_R * s, t.n),
            None => (self.c[0] + self.f * 50.0 * s, 3.0 * s, 0.0, 0),
        };
        self.ball = Some(Ball { x, y: Self::ball_rest_y(env, x, r), r, rot: 0.0, grains: Vec::new(), cols: [0; NCOL], ncol: 0, squash: 1.0, core, core_n });
    }
}

impl Creature for Beetle {
    fn name(&self) -> &'static str {
        "beetle"
    }

    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        self.t += dt;
        self.state_t += dt;
        self.pose_t += dt;
        self.w_px = env.w_px;
        self.cell = env.cell;
        if self.state == State::Gone {
            return None;
        }
        if self.hurry && matches!(self.state, State::Enter | State::Gather | State::Dig | State::Regrab) && self.pose == Pose::Ground {
            // Too early for a ball worth keeping: drop it and go.
            self.burst(rng);
            self.leave();
        }
        let mut suck = None;
        // Antennae sag when it's tired (straining up the dune).
        let want_droop = if self.state == State::Strain { 0.55 } else { 0.0 };
        let mut want_mode = 0.0;
        self.squash = approach(self.squash, 1.0, dt * 3.0);
        self.fs = approach(self.fs, self.f, dt / 0.18);

        match self.state {
            State::Enter => {
                let tx = self.target.as_ref().map(|t| t.x);
                let goal = tx.unwrap_or(self.gather_x) - self.dir * 50.0 * s;
                // Spotting the poop: a heart, antennae all a-twitch, and it hurries.
                if let Some(x) = tx
                    && !self.spotted
                    && (x - self.c[0]).abs() < 700.0 * s
                {
                    self.spotted = true;
                    self.squash = 1.2;
                    for k in 0..2 {
                        let at = self.world([36.0 + 8.0 * k as f32, -30.0 - 10.0 * k as f32]);
                        self.emotes.heart(at, rng.f() * std::f32::consts::TAU);
                    }
                    eprintln!("sand-desktop: the beetle spotted the poop");
                }
                let sp = if self.spotted { SCURRY * 1.3 } else { SCURRY };
                let step = (sp * s * dt).min((goal - self.c[0]).abs());
                self.c[0] += step * (goal - self.c[0]).signum();
                self.phase += step / (STRIDE * s * 1.6);
                self.stand(env, dt, 0.0, 0.0);
                if (goal - self.c[0]).abs() < 1.0 {
                    // Pick the spot: the poop (dig it out if it's buried) or a clump of sand.
                    let buried = self.target.as_ref().is_some_and(|t| t.buried);
                    self.set(if buried { State::Dig } else { State::Gather });
                }
            }
            State::Dig => {
                self.stand(env, dt, 0.3 * smooth(self.state_t / 0.3), 0.0);
                self.phase += dt * 3.0;
                let t = self.target.as_ref().map_or([self.c[0], 0.0], |t| [t.x, t.y]);
                let g = Self::ground(env, t[0]);
                let exposed = t[1] - g <= 3.0 * s && self.state_t > 1.2;
                self.spoil_y = Self::ground(env, self.c[0] - self.f * 60.0 * s);
                if !exposed && self.dug < DIG_MAX && self.state_t < 3.0 {
                    // One scoop per rake: when a front foot sweeps back down (the leg animation
                    // in `legs`: sin(t * 17 + i * 1.5) crossing zero downward), at its tip,
                    // kept to the hole over the poop.
                    for i in [0usize, 3] {
                        let ph = i as f32 * 1.5;
                        let (k0, k1) = (((self.t - dt) * 17.0 + ph).sin(), (self.t * 17.0 + ph).sin());
                        if k0 > 0.0 && k1 <= 0.0 {
                            let x = t[0] + (self.feet[i][0] - t[0]).clamp(-10.0 * s, 10.0 * s);
                            let gy = Self::ground(env, x);
                            suck = Some(Suck { x: x / env.cell, y: (gy + 2.0 * env.cell) / env.cell, r: 8.0 * s / env.cell, max: 22 });
                        }
                    }
                } else if self.state_t > 0.4 {
                    // Found it! A happy wiggle, then shape the ball round it.
                    self.squash = 1.15;
                    let at = self.world([40.0, -30.0]);
                    self.emotes.heart(at, rng.f() * std::f32::consts::TAU);
                    if let Some(t) = &mut self.target {
                        t.buried = false;
                    }
                    self.set(State::Gather);
                }
            }
            State::Gather => {
                self.stand(env, dt, 0.22 * smooth(self.state_t / 0.4) * (1.0 - smooth((self.state_t - 2.2) / 0.3)), 0.0);
                if self.state_t > 0.3 && self.ball.is_none() {
                    self.new_ball(env);
                }
                if let Some(b) = &mut self.ball {
                    b.y = Self::ball_rest_y(env, b.x, b.r);
                    b.squash = 1.0 + 0.08 * (self.t * 13.0).sin().max(0.0);
                }
                // A small clump to start with (it grows as it rolls).
                let clump = self.ball.as_ref().is_some_and(|b| b.grains.len() < (GATHER_R * GATHER_R * s * s * PI * 0.9 / (env.cell * env.cell)) as usize);
                if clump && self.state_t > 0.3 && self.state_t < 2.1 {
                    let b = self.ball.as_ref().unwrap();
                    let x = b.x + self.dir * (b.r + 6.0 * s) * (self.t * 7.0).sin();
                    let max = self.budget(480.0, dt);
                    suck = Some(Suck { x: x / env.cell, y: (Self::ground(env, x) + env.cell) / env.cell, r: 6.0 * s / env.cell, max });
                    if (self.state_t * 6.0).fract() < dt * 6.0 {
                        self.dust([x, Self::ground(env, x)], 2, 0.8, rng);
                    }
                }
                if self.state_t > 2.2 {
                    // Turn round: rear to the ball, ready to push.
                    self.f = -self.dir;
                }
                if self.state_t > 2.6 {
                    if let Some(b) = &mut self.ball {
                        b.squash = 1.0;
                    }
                    self.set(State::Push);
                }
            }
            State::Push | State::Strain | State::Heave => {
                let strain = self.state == State::Strain;
                let heave = self.state == State::Heave;
                let (bx, br) = self.ball.as_ref().map_or((self.c[0], 4.0 * s), |b| (b.x, b.r));
                let sl = -Self::slope(env, bx, br.max(10.0)) * self.dir;
                let size = (br / (self.ball_max * s)).clamp(0.0, 1.0);
                let v = if strain {
                    // Inch forward, slide back further: losing ground.
                    let k = (self.state_t * 5.0).sin();
                    if k > 0.0 { 10.0 * s * k } else { 22.0 * s * k }
                } else if heave {
                    // Wind-up (a last little slide back), then the lunge.
                    let lunge = self.speed * s * 2.2 * (1.0 - smooth((self.state_t - 0.5) / 0.6)).max(0.35);
                    -30.0 * s + (lunge + 30.0 * s) * smooth((self.state_t - 0.3) / 0.12)
                } else {
                    let hurry = if self.hurry { 5.0 } else { 1.0 };
                    // Over the top it trots the ball home, proud and quick.
                    let (over, heavy) = if self.crested { (1.8, 0.0) } else { (1.0, 0.35) };
                    let v = self.speed * s * hurry * over * (1.0 - 1.4 * sl).clamp(0.25, 2.2) * (1.0 - heavy * size);
                    // Steep: heave by heave with each stride (never stalling), and after a slip
                    // the run-up carries it further.
                    let heaves = 1.0 + 0.45 * (sl * 2.5).clamp(0.0, 1.0) * (2.0 * PI * self.phase).sin();
                    // Gets going (and eases off) over a moment rather than in a frame.
                    approach(self.vb, v * heaves * (1.0 + 1.5 * self.runup), 900.0 * s * dt)
                };
                self.vb = v;
                let dx = self.dir * v * dt;
                if let Some(b) = &mut self.ball {
                    b.x += dx;
                    b.rot += dx / b.r;
                    b.y = Self::ball_rest_y(env, b.x, b.r);
                    b.squash = if heave && self.state_t > 0.3 && self.state_t < 0.6 { 1.0 - 0.1 * (PI * (self.state_t - 0.3) / 0.3).sin() } else { 1.0 };
                }
                self.pushed += dx.abs();
                if sl > 0.15 {
                    self.climbed = true;
                }
                // Legs: walking pace, scrabbling fast when it struggles.
                let effort = if strain || heave { 1.0 } else { (sl * 2.5).clamp(0.0, 1.0) };
                self.phase += v.abs() * dt / (STRIDE * s * 1.2) + dt * (0.6 + 6.0 * effort);
                self.behind_ball(env, dt);
                self.runup = approach(self.runup, 0.0, dt / 2.0);
                if strain || (heave && self.state_t < 0.35) {
                    want_mode = 1.0;
                    if (self.state_t * 5.0).fract() < dt * 5.0 {
                        let ft = self.feet[3];
                        self.dust(ft, 3, 0.7, rng);
                        // Sweat flies off its back (a pale blue own-colour grain).
                        let top = self.world([-6.0 + rng.f() * 20.0, -22.0]);
                        let a = -PI * 0.5 + (rng.f() - 0.5) * 1.6;
                        let sp = (90.0 + rng.f() * 60.0) * s;
                        self.flyers.dust(top, [a.cos() * sp, a.sin() * sp], 0x00A8_D8FF, 4.2 * s.max(0.7));
                    }
                } else if heave {
                    want_mode = 3.0;
                    self.squash = 1.0 - 0.15 * (PI * ((self.state_t - 0.35) / 0.4).clamp(0.0, 1.0)).sin();
                    if self.state_t - dt < 0.35 {
                        let (f0, f1) = (self.feet[0], self.feet[3]);
                        self.dust(f0, 6, 1.4, rng);
                        self.dust(f1, 6, 1.4, rng);
                    }
                } else if effort > 0.5 {
                    want_mode = 1.0;
                }
                let rate = if strain { 0.0 } else { 840.0 };
                let max = self.budget(rate, dt);
                suck = self.ball_suck(env, max).filter(|q| q.max > 0);
                if strain && self.state_t > 1.9 {
                    self.set(State::Heave);
                } else if heave && self.state_t > 1.2 {
                    self.crested = true;
                    self.set(State::Push);
                } else if !strain && !heave && !self.crested && !self.hurry {
                    let frac = (self.base_y - Self::ground(env, bx + self.dir * br * 0.6)) / (self.base_y - self.crest_y).max(1.0);
                    let near_crest = self.dir * (self.crest_x - bx) < br * 0.6 + 40.0 * s;
                    let tall = self.base_y - self.crest_y > 50.0 * s;
                    // Grinding on a slope too steep for it: it loses its grip.
                    self.steep_t = if sl > STEEP { self.steep_t + dt } else { approach(self.steep_t, 0.0, dt) };
                    if self.steep_t > 1.4 && self.ball.is_some() {
                        self.steep_t = 0.0;
                        self.vb = 0.0;
                        self.set(State::Slip);
                    } else if tall && self.climbed && (frac > 0.78 || near_crest) {
                        self.set(State::Strain);
                    } else if self.climbed && sl < -0.05 {
                        // Over the top without a fuss.
                        self.crested = true;
                    }
                }
                // Off the edge of the screen, ball and all.
                let gone = |x: f32, r: f32| x < -r - 80.0 * s || x > env.w_px + r + 80.0 * s;
                if gone(bx, br) && gone(self.c[0], 0.0) {
                    let n = self.ball.take().map_or(0, |b| b.grains.len());
                    if let Some(t) = self.target.take() {
                        self.poop_gone = Some(t.id);
                    }
                    eprintln!("sand-desktop: beetle rolled a {n}-grain ball away, petted {} times", self.pets);
                    if self.hurry {
                        self.set(State::Gone);
                    } else {
                        // Back in, head first, for the grain it dropped.
                        self.f = -self.dir;
                        self.set(State::Regrab);
                    }
                }
            }
            State::Slip => {
                // The ball rolls back down, gathering speed while the slope is steep, then slows
                // to a stop on gentler ground; the beetle is dragged along behind, scrabbling.
                let (bx, br) = self.ball.as_ref().map_or((self.c[0], 4.0 * s), |b| (b.x, b.r));
                let sl = -Self::slope(env, bx, br.max(10.0)) * self.dir;
                let rate = 260.0 * s * dt;
                self.vb = if sl > 0.3 && self.state_t < 2.5 { approach(self.vb, 160.0 * s * sl.min(1.2), rate) } else { approach(self.vb, 0.0, 1.4 * rate) };
                let dx = -self.dir * self.vb * dt;
                if let Some(b) = &mut self.ball {
                    b.x += dx;
                    b.rot += dx / b.r;
                    b.y = Self::ball_rest_y(env, b.x, b.r);
                }
                self.phase += self.vb * dt / (STRIDE * s * 1.2) + dt * 6.6;
                self.behind_ball(env, dt);
                want_mode = 1.0;
                if (self.state_t * 5.0).fract() < dt * 5.0 {
                    let ft = self.feet[3];
                    self.dust(ft, 3, 0.9, rng);
                }
                if self.vb == 0.0 && self.state_t > 0.4 {
                    self.tries += 1;
                    if self.tries >= TRIES {
                        // Turns to face the ball and climbs over it.
                        self.f = self.dir;
                        self.set(State::Over);
                    } else {
                        // Another go, with a run-up.
                        self.runup = 1.0;
                        self.set(State::Push);
                    }
                }
            }
            State::Over => {
                // Up one side of the ball, over the top and down the other, along an arc from
                // where it stood to the mirror of that; then pushes it off the other way.
                let (bx, by, br) = self.ball.as_ref().map_or((self.c[0], self.c[1], 4.0 * s), |b| (b.x, b.y, b.r));
                if self.state_t <= dt {
                    let rel = [-self.dir * (self.c[0] - bx), by - self.c[1]];
                    self.over_from = (rel[1].atan2(rel[0]), len(rel));
                }
                let (a0, r0) = self.over_from;
                let dur = 1.8;
                let u = smooth(self.state_t / dur);
                let a = a0 + (PI - 2.0 * a0) * u;
                let r = r0 + (br + 14.0 * s - r0) * (PI * u).sin();
                let arc = [bx - self.dir * r * a.cos(), by - r * a.sin()];
                // Coming down the far side it settles into its pushing stance there.
                let k = smooth((u - 0.6) / 0.4);
                let (pitch, lift) = self.push_stance(br);
                let tilt = (a - PI * 0.5) * 0.85;
                let end = (Self::stand_at(env, arc[0], self.f, s, lift).1.atan() + pitch).clamp(-0.6, 0.95);
                self.ang = approach(self.ang, tilt + (end - tilt) * k, 6.0 * dt);
                let x = arc[0] + (self.contact_x(env, [bx, by, br], -self.dir, self.ang, lift) - arc[0]) * k;
                self.c = [x, arc[1] + (Self::stand_at(env, x, self.f, s, lift).0 - arc[1]) * k];
                self.unbury(env);
                self.phase += dt * 2.5;
                if self.state_t > dur {
                    self.dir = -self.dir;
                    self.crested = true;
                    self.set(State::Push);
                }
            }
            State::Regrab => {
                let edge = if self.dir > 0.0 { env.w_px } else { 0.0 };
                let spot = edge - self.dir * 150.0 * s;
                if self.state_t < 0.8 {
                    // Off-screen a moment.
                } else if self.f == -self.dir {
                    let step = (SCURRY * s * dt).min((spot - self.c[0]).abs());
                    self.c[0] += step * (spot - self.c[0]).signum();
                    self.phase += step / (STRIDE * s * 1.6);
                    self.stand(env, dt, 0.0, 0.0);
                    if (spot - self.c[0]).abs() < 1.0 {
                        // Grab: head down, one grain, turn and go.
                        let m = self.world([44.0, 6.0]);
                        suck = Some(Suck { x: m[0] / env.cell, y: (Self::ground(env, m[0]) + env.cell) / env.cell, r: 1.5, max: 1 });
                        self.f = self.dir;
                        self.state_t = 0.8;
                    }
                } else {
                    let t = self.state_t - 0.8;
                    if t < 0.45 {
                        self.stand(env, dt, 0.35 * (PI * t / 0.45).sin(), 0.0);
                        self.fs = -self.dir * 0.9;
                    } else {
                        let v = SCURRY * 1.2 * s;
                        self.c[0] += self.dir * v * dt;
                        self.phase += v * dt / (STRIDE * s * 1.6);
                        self.stand(env, dt, 0.0, 0.0);
                        if self.c[0] < -150.0 * s || self.c[0] > env.w_px + 150.0 * s {
                            self.set(State::Gone);
                        }
                    }
                }
            }
            State::Exit => {
                let v = if self.hurry { 700.0 } else { SCURRY } * s;
                self.c[0] += self.f * v * dt;
                self.phase += v * dt / (STRIDE * s * 1.6);
                if self.pose == Pose::Ground {
                    self.stand(env, dt, 0.0, 0.0);
                }
                if self.c[0] < -200.0 * s || self.c[0] > env.w_px + 200.0 * s {
                    eprintln!("sand-desktop: beetle visit: left, petted {} times", self.pets);
                    self.set(State::Gone);
                }
            }
            State::Flipped => {
                want_mode = 2.0;
                if self.pose == Pose::Back && self.pose_t > 1.3 {
                    self.set_pose(Pose::Righting);
                }
                if self.pose == Pose::Ground && self.pose_t > 0.2 {
                    let r = self.resume;
                    if r == State::Over {
                        // Knocked off the ball mid-climb: back behind it, and over again.
                        self.f = -self.dir;
                        self.set(State::Slip);
                    } else {
                        self.set(r);
                    }
                }
            }
            State::Gone => {}
        }

        // Body physics for the off-its-feet poses.
        match self.pose {
            Pose::Ground => {}
            Pose::Air => {
                self.vel[1] += 1300.0 * s * dt;
                self.c = add(self.c, mul(self.vel, dt));
                self.ang += self.spin * dt;
                let g = Self::ground(env, self.c[0]);
                if self.vel[1] > 0.0 && self.c[1] + BACK_H * s >= g {
                    self.c[1] = g - BACK_H * s;
                    if self.bounces < 1 && self.vel[1] > 250.0 * s {
                        self.bounces += 1;
                        self.vel = [self.vel[0] * 0.5, -self.vel[1] * 0.35];
                        self.spin *= 0.6;
                        self.dust([self.c[0], g], 5, 1.0, rng);
                    } else {
                        self.dust([self.c[0], g], 4, 0.8, rng);
                        self.set_pose(Pose::Back);
                    }
                }
            }
            Pose::Back => {
                // Settle onto its shell (pitch to the nearest odd multiple of π), rocking.
                let target = ((self.ang - PI) / (2.0 * PI)).round() * 2.0 * PI + PI;
                let rock = 0.14 * (self.t * 6.5).sin();
                self.ang = approach(self.ang, target + rock, 8.0 * dt);
                let g = Self::ground(env, self.c[0]);
                self.c[1] = approach(self.c[1], g - BACK_H * s, 400.0 * s * dt);
            }
            Pose::Righting => {
                // Two rocks building up, then the flip onto its feet.
                let t = self.pose_t;
                let base = ((self.ang - PI) / (2.0 * PI)).round() * 2.0 * PI + PI;
                let g = Self::ground(env, self.c[0]);
                if t < 0.8 {
                    let amp = 0.15 + 0.35 * (t / 0.8);
                    self.ang = base + amp * (t / 0.8 * 2.0 * PI * 2.0).sin();
                    self.c[1] = approach(self.c[1], g - BACK_H * s, 400.0 * s * dt);
                } else {
                    let k = ((t - 0.8) / 0.4).min(1.0);
                    let from = base;
                    let to = base + PI;
                    self.ang = from + (to - from) * smooth(k);
                    self.c[1] = g - (BACK_H + (STAND_H - BACK_H) * k) * s - (PI * k).sin() * 26.0 * s;
                    if k >= 1.0 {
                        self.ang = 0.0;
                        self.squash = 0.8;
                        self.set_pose(Pose::Ground);
                        self.dust([self.c[0], g], 4, 0.6, rng);
                    }
                }
            }
        }
        if matches!(self.pose, Pose::Back | Pose::Righting | Pose::Air) {
            want_mode = 2.0;
        }
        self.droop = approach(self.droop, want_droop, dt * 3.0);
        self.eye_mode = want_mode;
        // Antennae: idle sway; quivering with effort; a-twitch with excitement over a poop.
        let excited = self.spotted && matches!(self.state, State::Enter | State::Dig);
        self.antenna = (self.t * 3.0).sin() * 0.08
            + if want_mode == 1.0 { 0.15 * (self.t * 30.0).sin() } else { 0.0 }
            + if excited { 0.3 * (self.t * 24.0).sin() - 0.2 } else { 0.0 };
        // Blinks.
        self.blink_in -= dt;
        if self.blink_in <= 0.0 {
            self.blink_in = 1.8 + rng.f() * 2.5;
        }
        let blink = if self.blink_in < 0.12 { 1.0 } else { 0.0 };
        self.lid = approach(self.lid, blink, dt * 14.0);
        // Eyes: at the pointer when it's near, else ahead (down at the ball while pushing).
        let tgt = match self.look_at {
            Some((p, until)) if self.t < until => Some(p),
            _ => None,
        };
        self.look = match tgt {
            Some(p) => {
                let l = sub(self.local(p), [33.0, 0.0]);
                mul(l, 1.0 / len(l).max(1.0))
            }
            None => [1.0, if matches!(self.state, State::Push | State::Strain | State::Heave | State::Slip) { 0.6 } else { 0.0 }],
        };
        self.flyers.update(dt, env, self.c, 0.0, 1000.0 * s);
        self.emotes.update(dt, s);
        let landed = self.flyers.take_drops();
        self.drops.extend(landed);
        self.legs(env);
        self.update_hit();
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], _cell: f32, rng: &mut Rng) {
        if grains.is_empty() {
            return;
        }
        if self.state == State::Regrab {
            // The one it dropped: carried off in its jaws.
            self.eaten += grains.len() as u64;
            self.carry = Some(grains[0][2] & !PACKED);
            return;
        }
        if self.state == State::Dig {
            // Flicked back in short low arcs, landing just behind its own body (within a body
            // length), spread out so the avalanche smooths them in.
            self.dug += grains.len() as u32;
            let s = self.s;
            let g = 1000.0 * s;
            for gr in grains {
                let pos = [(gr[0] as f32 + 0.5) * self.cell, (gr[1] as f32 + 0.5) * self.cell];
                let vy = -(110.0 + rng.f() * 90.0) * s;
                let land = self.c[0] - self.f * (38.0 + rng.f() * 50.0) * s;
                // Time to come down to the surface there (it may be lower, downhill).
                let dy = (self.spoil_y - pos[1]).max(-0.4 * vy * vy / g);
                let t = (-vy + (vy * vy + 2.0 * g * dy).max(0.0).sqrt()) / g;
                let vx = (land - pos[0]) / t.max(0.05);
                self.flyers.throw(pos, [vx, vy], gr[2] & !PACKED, 2.6 * s.max(0.7));
            }
            return;
        }
        if self.ball.is_none() {
            // The ball was dropped (hurry); put them straight back.
            for g in grains {
                self.drops.push(((g[0] as f32 + 0.5) * self.cell, (g[1] as f32 + 0.5) * self.cell, g[2] & !PACKED));
            }
            return;
        }
        self.eaten += grains.len() as u64;
        self.add_grains(grains, rng);
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        rig.on = id_of("beetle");
        let fs = if self.fs.abs() < 0.15 { 0.15 * self.fs.signum() } else { self.fs };
        rig.body = [self.c[0], self.c[1], self.ang, s];
        rig.misc = [fs, self.squash, self.droop, 1.6];
        rig.eye = [self.look[0], self.look[1], self.lid, self.eye_mode];
        rig.ear = [self.antenna, self.t, 0.0, 0.0];
        let slots: [&mut [f32; 4]; 6] = {
            let [l0, l1, l2, l3] = &mut rig.legs;
            [l0, l1, l2, l3, &mut rig.tail, &mut rig.mouth]
        };
        for (i, slot) in slots.into_iter().enumerate() {
            let k = self.local(self.knees[i]);
            let f = self.local(self.feet[i]);
            *slot = [k[0], k[1], f[0], f[1]];
        }
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        grow(self.c, 62.0 * s);
        for p in self.emotes.points() {
            grow(p, 16.0 * s);
        }
        for p in self.feet.iter().chain(self.knees.iter()) {
            grow(*p, 6.0 * s);
        }
        match &self.ball {
            Some(b) => {
                rig.head = [b.x, b.y, b.r, b.rot];
                rig.cheek = [b.ncol as f32, b.squash, b.core, b.core_n as f32];
                for i in 0..NCOL {
                    let v = if b.ncol > 0 { b.cols[i % b.ncol] } else { 0x4000_0000 };
                    rig.trunk[i / 4][i % 4] = f32::from_bits(v);
                }
                grow([b.x, b.y], b.r + 4.0);
            }
            None => {
                rig.head = [0.0, 0.0, 0.0, 0.0];
                rig.cheek = [0.0, 1.0, 0.0, 0.0];
            }
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        // Shell: near-black with a green-metallic sheen, a hint of the theme accent.
        rig.body_col = mix3([0.05, 0.075, 0.06, 1.0], [pal.accent[0], pal.accent[1], pal.accent[2]], 0.06);
        rig.dark_col = [0.012, 0.016, 0.014, 1.0];
        rig.ear_col = mix3([0.16, 0.62, 0.38, 1.0], [pal.accent[0], pal.accent[1], pal.accent[2]], 0.15);
        rig.tip_col = [0.55, 0.35, 0.75, 1.0];
        if let Some(v) = self.carry {
            let m = self.world([47.0, 7.0]);
            particles.push(Particle { x: m[0], y: m[1], v, size: 2.6 * s.max(0.7) });
        }
        self.flyers.draw(particles);
        self.emotes.draw(particles, s);
    }

    fn eaten(&self) -> u64 {
        self.eaten.saturating_sub(self.returned)
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }

    fn status(&self) -> String {
        let (n, r) = self.ball.as_ref().map_or((0, 0.0), |b| (b.grains.len(), b.r));
        format!("beetle {:?}/{:?}, ball {} grains r {:.0}px, poop {:?}, pets {}", self.state, self.pose, n, r, self.target.as_ref().map(|t| (t.id, t.x as i32, t.buried)), self.pets)
    }

    fn danger(&self) -> Option<(f32, f32, f32)> {
        self.ball.as_ref().filter(|b| b.r > 10.0 * self.s).map(|b| (b.x, b.y, b.r + 20.0 * self.s))
    }

    fn hurry(&mut self) {
        self.hurry = true;
    }

    fn drops(&mut self) -> Vec<(f32, f32, u32)> {
        std::mem::take(&mut self.drops)
    }

    fn hitbox(&self) -> Option<[f32; 4]> {
        (!matches!(self.state, State::Gone | State::Exit)).then_some(self.hit)
    }

    fn pet(&mut self, at: (f32, f32), held: bool) {
        self.look_at = Some(([at.0, at.1], self.t + 1.5));
        if held || self.pose != Pose::Ground || matches!(self.state, State::Gone | State::Exit | State::Regrab | State::Flipped) {
            return;
        }
        self.pets += 1;
        // Knocked onto its back; the ball waits where it is.
        self.set_pose(Pose::Air);
        self.vel = [0.0, -220.0 * self.s];
        self.spin = -self.f * 9.0;
        self.bounces = 1;
        self.resume = self.state;
        self.set(State::Flipped);
    }

    fn look(&mut self, at: Option<(f32, f32)>) {
        if let Some(p) = at {
            self.look_at = Some(([p.0, p.1], self.t + 1.0));
        }
    }

    fn pets(&self) -> u32 {
        self.pets
    }

    fn objects(&mut self, objs: &mut Vec<WorldObject>) {
        let s = self.s;
        if let Some(id) = self.poop_gone.take() {
            objs.retain(|o| o.id != id);
        }
        if let Some((id, x)) = self.poop_left.take()
            && let Some(o) = objs.iter_mut().find(|o| o.id == id)
        {
            o.x = x;
            o.buried = false;
        }
        if !self.seen {
            // A poop in the sand: it comes for the nearest, from the nearer screen edge.
            self.seen = true;
            let x0 = self.c[0];
            let near = objs.iter().filter(|o| o.kind == ObjectKind::Poop).min_by(|a, b| (a.x - x0).abs().total_cmp(&(b.x - x0).abs()));
            if let Some(o) = near
                && self.state == State::Enter
                && !self.hurry
            {
                let dir = if o.x < self.w_px * 0.5 { 1.0 } else { -1.0 };
                self.dir = dir;
                self.f = dir;
                self.fs = dir;
                self.c[0] = if dir > 0.0 { -120.0 * s } else { self.w_px + 120.0 * s };
                self.target = Some(Target { id: o.id, x: o.x, y: o.y, n: o.size.clamp(1, 3), buried: o.buried });
                eprintln!("sand-desktop: the beetle comes for the poop at x {:.0} (buried {})", o.x, o.buried);
            }
        }
        if let Some(t) = &mut self.target {
            match objs.iter().find(|o| o.id == t.id) {
                Some(o) => {
                    t.y = o.y;
                    t.buried &= o.buried;
                }
                // Gone (the elephant?) before it got there: a plain ball after all.
                None if self.ball.is_none() => self.target = None,
                None => {}
            }
        }
    }
}
