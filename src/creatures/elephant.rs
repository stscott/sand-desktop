//! The elephant: walks in from the nearer edge along the dunes, vacuums heaps with its trunk
//! (the grains fly into the trunk as particles, keeping their colours), curls the trunk to its
//! mouth and shoots the sand in, chews, moves on to the next heap, and finally turns and walks
//! off the nearest edge.
//!
//! The rig is defined in local pixels for a right-facing elephant standing with its feet on
//! y = 0 (y grows downward) and scaled by `scale`; the render shader draws it as smooth SDF
//! shapes from the world-space positions computed here.

use super::{Creature, Dangle, Env, Particle, Rig, Spec, Suck, TRUNK_JOINTS, id_of, leg_joint, tilt};
use crate::config::{Config, Palette};
use crate::grid::Rng;

pub const SPEC: Spec = Spec {
    name: "elephant",
    wgsl: include_str!("elephant.wgsl"),
    surprise: false,
    default_visits_per_hour: 0.0,
    spawn,
};

/// `ctl visit elephant`: it comes for (roughly) all the sand in piles.
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let stilts = cfg.visitor_style == crate::config::VisitorStyle::Dali;
    Box::new(Elephant::new(env, cfg.elephant_scale, cfg.elephant_speed, cfg.trunk_reach_px, env.pile_grains(), stilts, rng))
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
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn approach(v: f32, target: f32, rate: f32) -> f32 {
    if v < target { (v + rate).min(target) } else { (v - rate).max(target) }
}

// Local rig (right-facing, feet at y = 0, before scaling). Proportions from a side-on photo of
// an African elephant: the belly hangs to about a third of the shoulder height, down to the
// hind knees; the body is about as long as the elephant is tall; the legs are thick columns.
const BODY: [f32; 4] = [-10.0, -217.0, 150.0, 105.0];
const HEAD: [f32; 3] = [128.0, -262.0, 80.0];
const CHEEK: [f32; 3] = [150.0, -224.0, 36.0];
const EAR: [f32; 4] = [92.0, -260.0, 60.0, 76.0];
const EYE: [f32; 3] = [168.0, -286.0, 7.5];
const TUSK: [f32; 4] = [168.0, -222.0, 198.0, -209.0];
const TRUNK_BASE: V2 = [196.0, -250.0];
const MOUTH: [f32; 3] = [160.0, -210.0, 13.0];
const SEG: f32 = 24.0;
/// Hips: far back, far front, near back, near front. Both pairs start high in the body; the
/// belly reaches down to the hind knees, so the hind legs show as near-straight columns, set
/// well back under the rump.
const HIPS: [V2; 4] = [[-122.0, -208.0], [78.0, -215.0], [-98.0, -204.0], [104.0, -211.0]];
/// Leg length over standing height: a planted leg keeps a slight bend, a lifted one folds.
const LEG_SLACK: f32 = 1.04;
/// Front legs: the wrist sits about a fifth of the shoulder height above the ground and
/// bends forward as the foot swings back under it; the elbow, high near the body, points back.
const WRIST_H: f32 = 66.0;

/// Dali style: the body rides this much higher (local px) on very long, spindly, many-jointed
/// legs, and the whole elephant is drawn this much smaller (a lean body high above the sand).
const STILT_LIFT: f32 = 1000.0;
const STILT_BODY: f32 = 0.6;
/// Dali style: the body's height and the head's size over the ordinary elephant's (lean and
/// bony, a small head), and the monument carried on its back: height, half-width at the foot,
/// and how far it floats above the saddle (local px).
const STILT_BELLY: f32 = 0.74;
const STILT_HEAD: f32 = 0.8;
const OBELISK: [f32; 3] = [380.0, 30.0, 28.0];

/// Hip to foot along leg `i` (local) for a body raised by `lift`. The hind legs have almost
/// no slack: they stay straight.
fn leg_len(i: usize, lift: f32) -> f32 {
    (-HIPS[i][1] + 7.0 + lift) * if i % 2 == 1 { LEG_SLACK } else { 1.01 }
}

/// How far offscreen (local px) a visit starts, for a body raised by `lift` (its long trunk
/// reaches further ahead); it leaves 50 px beyond that.
fn offscreen(lift: f32) -> f32 {
    330.0 + 0.75 * lift
}

/// Walk-cycle phase offsets (lateral sequence).
const LEG_PHASE: [f32; 4] = [0.5, 0.75, 0.0, 0.25];
const TAIL_BASE: V2 = [-158.0, -238.0];
/// The tail: a limp rope of this many links, each this long (local px).
const TAIL_LINKS: usize = 3;
const TAIL_LINK: f32 = 24.0;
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
    /// Grains this particle stands for (a big suck shows one particle per many grains).
    w: u32,
}

pub struct Elephant {
    s: f32,
    speed: f32,
    x: f32,
    root_y: f32,
    /// Ground slope under it (radians): the whole body tilts with the sand.
    slope: f32,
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
    /// Trunk opening reach (px at scale 1).
    reach: f32,
    /// Time the tip has been unable to touch the sand.
    far_t: f32,
    /// A game started: leave now, quickly.
    hurry: bool,
    ik_w: f32,
    curl_w: f32,
    suck_w: f32,
    chew: f32,
    recent: Vec<u32>,
    parts: Vec<P>,
    /// Sucked grains not yet released: each readback brings a mouthful at once, fed out a
    /// few particles per frame so the trunk draws a steady stream rather than clumps.
    queue: Vec<P>,
    shot_left: u32,
    after_turn: State,
    // Pose (world pixels), recomputed every update.
    joints: [V2; TRUNK_JOINTS],
    ik_joints: [V2; TRUNK_JOINTS],
    feet: [V2; 4],
    hips: [V2; 4],
    /// Front-leg wrists (legs 1 and 3; world pixels).
    wrists: [V2; 4],
    tip_target: V2,
    w_px: f32,
    /// The tail rope (world pixels): it hangs straight down and swings with the body's motion.
    tail_rope: Dangle<TAIL_LINKS>,
    tail: [V2; TAIL_LINKS],
    /// Pixels per sand cell (sucked grains are drawn one cell wide).
    cell: f32,
    /// How far the body is raised on stilt legs (local px; 0 = ordinary legs). Set for the
    /// whole visit from the visitor style it started in.
    lift: f32,
    /// Stilt legs: the hind hocks (world pixels; legs 0 and 2).
    hocks: [V2; 4],
}

impl Elephant {
    pub fn new(env: &Env, scale: f32, speed: f32, reach: f32, wanted: u64, stilts: bool, rng: &mut Rng) -> Elephant {
        // On stilts the whole elephant is smaller; it walks slowly and delicately.
        let s = if stilts { scale * STILT_BODY } else { scale };
        let lift = if stilts { STILT_LIFT } else { 0.0 };
        let margin = REACH_X * s + 60.0 * s;
        let (hx, _) = env.best_heap(margin, env.w_px - margin);
        let facing = if hx < env.w_px * 0.5 { 1.0 } else { -1.0 };
        let off = offscreen(lift) * s;
        let x = if facing > 0.0 { -off } else { env.w_px + off };
        let mut e = Elephant {
            s,
            speed,
            x,
            root_y: env.h_px,
            slope: 0.0,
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
            reach,
            far_t: 0.0,
            hurry: false,
            aim_t: 0.0,
            ik_w: 0.0,
            curl_w: 0.0,
            suck_w: 0.0,
            chew: 0.0,
            recent: Vec::new(),
            parts: Vec::new(),
            queue: Vec::new(),
            shot_left: 0,
            after_turn: State::Walk,
            joints: [[0.0; 2]; TRUNK_JOINTS],
            ik_joints: [[0.0; 2]; TRUNK_JOINTS],
            feet: [[0.0; 2]; 4],
            hips: [[0.0; 2]; 4],
            wrists: [[0.0; 2]; 4],
            tip_target: [0.0; 2],
            w_px: env.w_px,
            tail_rope: Dangle::default(),
            tail: [[0.0; 2]; TAIL_LINKS],
            cell: env.cell,
            lift,
            hocks: [[0.0; 2]; 4],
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

    /// World position of a local rig point (the body raised by `lift`, tilting with the
    /// slope about the hips' height, and on stilts swaying a little as it walks).
    fn world(&self, local: V2) -> V2 {
        let d = tilt([local[0] * self.s * self.face(), local[1] * self.s], self.slope);
        [self.x + d[0] + self.sway(), self.root_y + d[1] - self.lift * self.s]
    }

    /// Stilts: the raised body sways gently side to side with the stride and on its own.
    fn sway(&self) -> f32 {
        if self.lift <= 0.0 {
            return 0.0;
        }
        (6.0 * (std::f32::consts::TAU * self.phase).sin() * self.walk_blend + 4.0 * (self.t * 0.9).sin()) * self.s
    }

    /// Trunk segment length (local px): on stilts the trunk is long enough to reach the sand.
    fn seg(&self) -> f32 {
        SEG + self.lift * 0.11
    }

    /// Tail link length (local px): on stilts the tail hangs long.
    fn tail_link(&self) -> f32 {
        if self.lift > 0.0 { TAIL_LINK * 2.6 } else { TAIL_LINK }
    }

    /// Stride length (local px): long stately steps on stilts.
    fn stride(&self) -> f32 {
        STRIDE + 0.18 * self.lift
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
        let (xa, xb) = (self.x - HIPS[0][0].abs() * s, self.x + HIPS[0][0].abs() * s);
        self.slope += (env.slope(xa.min(xb), xa.max(xb)) - self.slope) * 0.08;
        let bob = self.bob();
        for i in 0..4 {
            let sph = (self.phase + LEG_PHASE[i]).fract();
            let (u, lift) = if sph < 0.65 {
                (0.5 - sph / 0.65, 0.0)
            } else {
                let q = (sph - 0.65) / 0.35;
                (-0.5 + q, (std::f32::consts::PI * q).sin())
            };
            // Hips tilt with the body; each foot steps straight under its hip (legs stay
            // upright on a slope) and stands on the sand there.
            self.hips[i] = self.world([HIPS[i][0], HIPS[i][1] + bob / s]);
            let fx = self.hips[i][0] + u * self.stride() * self.walk_blend * s * f;
            let step_h = 20.0 + 0.08 * self.lift;
            let fy = env.ground(fx.clamp(0.0, env.w_px - 1.0)) + 7.0 * s - lift * step_h * s * self.walk_blend;
            // A leg reaches no further than its length (into a hole it digs, the foot hangs).
            self.feet[i] = [fx, fy.min(self.hips[i][1] + leg_len(i, self.lift) * s * 0.99)];
            // The lowest joint: straight above the planted foot; as the foot lifts it swings
            // back under the joint (front wrist), or folds back behind it (stilt hind hock).
            let flex = lift * self.walk_blend * 1.1;
            let (sn, cs) = flex.sin_cos();
            if i % 2 == 1 {
                let wh = (WRIST_H + 0.42 * self.lift) * s;
                self.wrists[i] = [self.feet[i][0] + sn * wh * f, self.feet[i][1] - cs * wh];
            } else if self.lift > 0.0 {
                let hh = 0.36 * (-HIPS[i][1] + self.lift) * s;
                self.hocks[i] = [self.feet[i][0] - (0.08 + sn) * hh * f, self.feet[i][1] - cs * hh];
            }
        }
        // Trunk: parametric chain (rest <-> curl) blended with IK toward the tip target.
        let base = self.world([TRUNK_BASE[0], TRUNK_BASE[1] + bob / s]);
        // Rest: hanging down-forward with a slight sway. Curl: down, forward, then back up
        // under the chin into the mouth (angles fitted so the tip lands on MOUTH).
        let sway = 0.06 * (self.t * 1.7).sin();
        let l = self.seg() * s;
        let chain = |l: f32, angle: &dyn Fn(f32) -> f32| {
            let mut c = [[0.0f32; 2]; TRUNK_JOINTS];
            c[0] = base;
            for i in 1..TRUNK_JOINTS {
                let th = angle(i as f32 - 1.0);
                c[i] = add(c[i - 1], [th.cos() * l * f, th.sin() * l]);
            }
            c
        };
        // On stilts the long thin trunk hangs nearly straight down, curling forward and up at
        // the tip, clear of the sand.
        let rest = if self.lift > 0.0 {
            chain(l, &|k| 1.5 + sway - 0.04 * k - 0.3 * (k - 7.0).max(0.0))
        } else {
            chain(l, &|k| 1.32 + sway - 0.05 * k)
        };
        // The curl keeps the ordinary segment length, so the tip still lands on the mouth (a
        // long trunk draws itself in as it curls).
        let curl = chain(SEG * s, &|k| 0.8 + 0.3 * k + 0.02 * k * k);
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
            self.parts.push(P { pos: at, vel: [a.cos() * sp, a.sin() * sp], v, kind: 2, life: 0.0, w: 0 });
        }
    }

    /// Choose what to do after a mouthful: a heap near where we stand if there is a decent
    /// one (short walks), else the best on screen.
    fn next(&mut self, env: &Env) {
        let margin = REACH_X * self.s + 60.0 * self.s;
        let (gx, gscore) = env.best_heap(margin, env.w_px - margin);
        let near = 900.0 * self.s;
        let (lx, lscore) = env.best_heap((self.x - near).max(margin), (self.x + near).min(env.w_px - margin));
        let (hx, score) = if lscore >= 0.5 * gscore { (lx, lscore) } else { (gx, gscore) };
        // One long visit (no exit and re-entry between mouthfuls), bounded at 70 s.
        let done = self.eaten >= self.wanted || self.visit > 70.0 || score < 1.0;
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
        if self.hurry && !matches!(self.state, State::Exit | State::Turn | State::Gone) {
            self.wanted = self.eaten;
            self.next(env);
        }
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
            self.phase += step / (self.stride() * s * 2.0);
            match self.state {
                State::Exit => {
                    let off = (offscreen(self.lift) + 50.0) * s;
                    if self.x < -off || self.x > env.w_px + off {
                        eprintln!("sand-desktop: elephant visit: ate {} grains in {:.1} s", self.eaten, self.visit);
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
                self.ik_w = approach(self.ik_w, 1.0, dt / 0.45);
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
                // The opening nearly touches the sand: only grains within `reach` of it, in the
                // cone along the trunk's axis, are pulled in. Speed comes from the sweep and
                // the digging; sand further away avalanches down into the hollow by itself.
                let r = self.reach * s;
                let axis = {
                    let d = sub(tip, self.joints[TRUNK_JOINTS - 2]);
                    mul(d, 1.0 / len(d).max(1e-3))
                };
                let touching = len(sub(tip, self.tip_target)) < 24.0 * s;
                // Enough eaten (or a full mouthful): stop pulling and let the grains already in
                // flight reach the trunk before curling.
                let sated = self.belly >= 60000 || self.eaten >= self.wanted;
                if touching {
                    self.far_t = 0.0;
                    if !sated {
                        let c = add(tip, mul(axis, 0.6 * r));
                        let max = (self.wanted - self.eaten).min(4096) as u32;
                        suck = Some(Suck { x: c[0] / env.cell, y: c[1] / env.cell, r: r / env.cell, max });
                    }
                } else if self.state_t > 0.6 {
                    self.far_t += dt;
                }
                // The hollow got too deep (or the heap too far) for the trunk: step closer.
                let mut stepping = false;
                if self.far_t > 0.6 {
                    self.far_t = 0.0;
                    let to = self.x + self.facing * 70.0 * s;
                    if to > 60.0 * s && to < env.w_px - 60.0 * s {
                        self.stand_x = to;
                        self.set(State::Walk);
                        stepping = true;
                    }
                }
                let full = sated && self.queue.is_empty();
                let dry = !sated && self.since_suck > 1.2 && self.state_t > 1.5;
                if !stepping && (full || dry || self.state_t > 14.0 || self.visit > 68.0) {
                    if self.belly > 0 {
                        self.set(State::Curl);
                    } else {
                        self.next(env);
                    }
                }
            }
            State::Curl => {
                self.suck_w = approach(self.suck_w, 0.0, dt * 4.0);
                self.ik_w = approach(self.ik_w, 0.0, dt / 0.35);
                self.curl_w = approach(self.curl_w, 1.0, dt / 0.4);
                if self.curl_w >= 1.0 {
                    self.set(State::Shoot);
                    self.shot_left = 140;
                }
            }
            State::Shoot => {
                // A burst of sand from the trunk tip into the mouth.
                let n = ((self.shot_left as f32) * (dt / (0.35 - self.state_t).max(dt))).ceil() as u32;
                let n = n.min(self.shot_left);
                self.shot_left -= n;
                let tip = self.tip();
                let mouth = self.mouth();
                for _ in 0..n {
                    let v = self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(0x6000_0000);
                    let d = sub(mouth, tip);
                    let sp = 2.5 + rng.f() * 1.5;
                    let jitter = [(rng.f() - 0.5) * 16.0 * s, (rng.f() - 0.5) * 16.0 * s];
                    self.parts.push(P { pos: tip, vel: add(mul(d, sp), jitter), v, kind: 1, life: 0.0, w: 0 });
                }
                if self.state_t > 0.4 {
                    self.set(State::Chew);
                    self.chew = 0.0;
                    let m = self.mouth();
                    self.spawn_dust(add(m, [0.0, -6.0 * s]), 10, rng);
                }
            }
            State::Chew => {
                self.chew += dt;
                self.curl_w = approach(self.curl_w, 0.0, dt / 0.5);
                if self.state_t > 0.6 {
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
        // While sucking, the trunk sweeps slowly side to side across the heap like a vacuum
        // hose, following the sinking surface; its centre drifts to the highest sand in front
        // of the elephant (never under the body or behind the legs).
        if !matches!(self.state, State::Vacuum | State::Lower) {
            self.tip_x = self.heap_x;
            self.aim = self.heap_x;
        }
        self.aim_t -= dt;
        if self.aim_t <= 0.0 && matches!(self.state, State::Vacuum | State::Lower) {
            self.aim_t = 1.0;
            let mut best = (self.x + self.facing * REACH_X * s, f32::MAX);
            let mut ahead = 190.0 * s;
            while ahead <= 380.0 * s {
                let xx = self.x + self.facing * ahead;
                let g = env.ground(xx);
                if g < best.1 {
                    best = (xx, g);
                }
                ahead += 6.0;
            }
            self.aim = best.0;
        }
        self.tip_x = approach(self.tip_x, self.aim, 120.0 * s * dt);
        let tx = self.tip_x + if self.state == State::Vacuum { 90.0 * s * (self.t * 1.7).sin() } else { 0.0 };
        let tx = if matches!(self.state, State::Vacuum | State::Lower) { self.x + self.facing * (self.facing * (tx - self.x)).clamp(170.0 * s, 400.0 * s) } else { tx };
        // The opening hovers just above the surface, so the stream of grains shows below it.
        self.tip_target = [tx, env.ground(tx) - 10.0 * s];
        self.pose(env);
        // The tail hangs from the rump (where `draw` puts it, bob included) and swings.
        let tb = self.world([TAIL_BASE[0], TAIL_BASE[1] + self.bob() / s]);
        let link = self.tail_link() * s;
        self.tail = self.tail_rope.step(tb, &[[0.0, link]; TAIL_LINKS], 0.0, dt);

        // Particles. Release the queued grains steadily (each mouthful over about 0.4 s),
        // into the parts while there is room, else straight to the belly.
        if !self.queue.is_empty() {
            let n = ((self.queue.len() as f32 * dt / 0.4).ceil() as usize).clamp(1, self.queue.len());
            for p in self.queue.drain(..n) {
                if self.parts.len() < 4000 {
                    self.parts.push(p);
                } else {
                    self.belly += p.w;
                }
            }
        }
        let tip = self.tip();
        let mouth = self.mouth();
        // The trunk's axis at the opening (pointing out of the trunk, into the sand).
        let axis = {
            let d = sub(tip, self.joints[TRUNK_JOINTS - 2]);
            mul(d, 1.0 / len(d).max(1e-3))
        };
        let mut absorbed = 0u32;
        for p in &mut self.parts {
            p.life += dt;
            match p.kind {
                0 => {
                    // A funnel into the nozzle, in the opening's frame: the distance along the
                    // axis shrinks steadily (faster further out) while the sideways offset
                    // shrinks with its cube, so each grain first slides in toward the axis and
                    // then rises along it: the grains form a narrow stream into the tip.
                    // Grains level with or behind the opening start just in front of it (the
                    // last few pixels of the path are hidden inside the trunk).
                    let o = 8.0 * s;
                    let rel = sub(p.pos, tip);
                    let a = (rel[0] * axis[0] + rel[1] * axis[1]).max(0.0) + o;
                    let lat = sub(rel, mul(axis, a - o));
                    let a2 = a - (90.0 * s + 3.0 * a) * dt;
                    if a2 <= 0.4 * o || p.life > 1.4 {
                        // Vanish inside the opening.
                        p.life = -1.0;
                        absorbed += p.w;
                    } else {
                        let k = a2 / a;
                        p.pos = add(tip, add(mul(axis, a2 - o), mul(lat, k * k * k)));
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
        // One particle per grain where possible (a few grains each for a huge mouthful),
        // starting where the grain lay; queued and released a few per frame (see `update`).
        let stride = grains.len().div_ceil(2000);
        for chunk in grains.chunks(stride) {
            let g = chunk[rng.next() as usize % chunk.len()];
            let pos = [(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell];
            if self.queue.len() < 8000 {
                self.queue.push(P { pos, vel: [0.0; 2], v: g[2], kind: 0, life: 0.0, w: chunk.len() as u32 });
            } else {
                self.belly += chunk.len() as u32;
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
        let w = |l: V2| -> V2 { self.world([l[0], l[1] + bob / s]) };
        rig.on = id_of("elephant");
        let belly = if self.lift > 0.0 { STILT_BELLY } else { 1.0 };
        let head = if self.lift > 0.0 { STILT_HEAD } else { 1.0 };
        let b = w([BODY[0], BODY[1] + (1.0 - belly) * 0.3 * BODY[3]]);
        rig.body = [b[0], b[1], BODY[2] * s * f.abs().max(0.25), BODY[3] * belly * s];
        // The body ellipse turns with the slope.
        rig._p[0] = self.slope.to_bits();
        let h = w([HEAD[0], HEAD[1]]);
        rig.head = [h[0], h[1], HEAD[2] * head * s, 26.0 * head * s];
        let puff = if self.state == State::Chew { 1.0 + 0.25 * (self.chew * 10.0).sin().abs() } else { 1.0 };
        let c = w([CHEEK[0], CHEEK[1]]);
        rig.cheek = [c[0], c[1], CHEEK[2] * head * s * puff, (self.state == State::Chew) as i32 as f32];
        // On stilts the ears are narrower and hang lower, drooping.
        let (e, ear_w, droop) = if self.lift > 0.0 { (w([EAR[0] + 6.0, EAR[1] + 22.0]), 0.62, 0.22) } else { (w([EAR[0], EAR[1]]), 1.0, 0.0) };
        rig.ear = [e[0], e[1], EAR[2] * ear_w * s * f.abs().max(0.3), EAR[3] * s];
        let ear_ang = (-0.12 - droop + 0.13 * (1.0 - droop * 2.5) * (self.t * 2.3).sin() + 0.07 * (std::f32::consts::TAU * self.phase).sin() * self.walk_blend) * f.signum();
        let blink = {
            let k = (self.t % 3.7) / 3.7;
            if k > 0.96 { 1.0 - ((k - 0.98).abs() / 0.02) } else { 0.0 }
        };
        // Stilts: no cartoon outline (the shading carries the form).
        rig.misc = [ear_ang, f, blink.clamp(0.0, 1.0), if self.lift > 0.0 { 0.6 } else { 3.0 * s }];
        let ey = w([EYE[0], EYE[1]]);
        // eye.w: 1 = stilt legs (the shader draws them thin and jointed).
        rig.eye = [ey[0], ey[1], EYE[2] * s, (self.lift > 0.0) as i32 as f32];
        let ta = w([TUSK[0], TUSK[1]]);
        let tb = w([TUSK[2], TUSK[3]]);
        // Stilts: small tusks.
        let tb = if self.lift > 0.0 { lerp(ta, tb, 0.55) } else { tb };
        rig.tusk = [ta[0], ta[1], tb[0], tb[1]];
        // Stilts stay near straight, bending delicately at each joint.
        let slack = if self.lift > 0.0 { 1.04 } else { 1.0 };
        for i in 0..4 {
            rig.legs[i] = [self.hips[i][0], self.hips[i][1], self.feet[i][0], self.feet[i][1]];
            if i % 2 == 1 {
                // Front: hip to elbow (high, pointing back) to wrist; the wrist to the foot is
                // drawn by the shader. The wrist rides in the unused trunk joint slots.
                let len = (-HIPS[i][1] + self.lift - (WRIST_H + 0.42 * self.lift) + 7.0) * LEG_SLACK * slack * s;
                rig.set_knee(i, leg_joint(self.hips[i], self.wrists[i], len * 0.4, len * 0.6, -f));
                let k = if i == 1 { 0 } else { 2 };
                rig.trunk[k][3] = self.wrists[i][0];
                rig.trunk[k + 1][3] = self.wrists[i][1];
            } else if self.lift > 0.0 {
                // Stilt hind: hip, a knee bending forward, a hock bending back (in the unused
                // trunk joint slots 4..7), the foot.
                let rest = (-HIPS[i][1] + self.lift) * 0.64 * s;
                rig.set_knee(i, leg_joint(self.hips[i], self.hocks[i], rest * slack * 0.5, rest * slack * 0.5, f));
                let k = if i == 0 { 4 } else { 6 };
                rig.trunk[k][3] = self.hocks[i][0];
                rig.trunk[k + 1][3] = self.hocks[i][1];
            } else {
                // Hind: a straight column whatever the sand under the foot, with only the
                // faintest forward knee; the flank skin (shader) runs down to it.
                let (dx, dy) = (self.feet[i][0] - self.hips[i][0], self.feet[i][1] - self.hips[i][1]);
                let len = (dx * dx + dy * dy).sqrt() * 1.006;
                rig.set_knee(i, leg_joint(self.hips[i], self.feet[i], len * 0.5, len * 0.5, f));
            }
        }
        rig.leg_r = [33.0 * s, 31.0 * s, 0.0, 0.0];
        // Tail: base and tip in `tail`, the middle joints in leg_r.zw and _p[1..3] (f32 bits).
        let tb_ = w(TAIL_BASE);
        let [t1, t2, tt] = self.tail;
        rig.tail = [tb_[0], tb_[1], tt[0], tt[1]];
        rig.leg_r[2] = t1[0];
        rig.leg_r[3] = t1[1];
        rig._p[1] = t2[0].to_bits();
        rig._p[2] = t2[1].to_bits();
        for i in 0..TRUNK_JOINTS {
            let k = i as f32 / (TRUNK_JOINTS - 1) as f32;
            // Stilts: a long thin trunk.
            let base_r = (25.0 - 13.0 * k) * s * if self.lift > 0.0 { 0.72 } else { 1.0 };
            let pulse = (std::f32::consts::TAU * (2.2 * self.t + i as f32 * 0.13)).sin().max(0.0);
            let bulge = 1.0 + 0.28 * pulse * pulse * self.suck_w;
            let j = self.joints[i];
            // `w` stays: it carries the front wrists (set above).
            rig.trunk[i] = [j[0], j[1], base_r * bulge, rig.trunk[i][3]];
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
        if self.lift > 0.0 {
            // The monument floating on its back: foot (x, y), height and half-width ride in
            // the unused trunk joint slots 8..11 (the shader tilts it with the body).
            let gap = OBELISK[2] + 4.0 * (self.t * 1.3).sin();
            let top = BODY[1] + BODY[3] * ((1.0 - STILT_BELLY) * 0.3 - STILT_BELLY);
            let foot = w([BODY[0] + 8.0, top - 4.0 - gap]);
            rig.trunk[8][3] = foot[0];
            rig.trunk[9][3] = foot[1];
            rig.trunk[10][3] = OBELISK[0] * s;
            rig.trunk[11][3] = OBELISK[1] * s;
            grow(foot, OBELISK[1] * 1.6 * s);
            grow([foot[0], foot[1] - OBELISK[0] * s], OBELISK[1] * s + OBELISK[0] * s * self.slope.abs());
        }
        for l in &rig.legs {
            grow([l[0], l[1]], 36.0 * s);
            grow([l[2], l[3]], 36.0 * s);
        }
        for k in &rig.knees {
            grow([k[0], k[1]], 36.0 * s);
            grow([k[2], k[3]], 36.0 * s);
        }
        for j in &self.tail {
            grow(*j, 20.0 * s);
        }
        for j in &rig.trunk {
            grow([j[0], j[1]], j[2] + 4.0);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        for p in &self.parts {
            let size = match p.kind {
                // A sucked grain is one sand cell across (the quad's half-width; the dot's
                // soft edge fades from 0.55 of it).
                0 => 0.65 * self.cell,
                1 => 3.4 * s.max(0.7),
                _ => 2.0 * s.max(0.7),
            };
            particles.push(Particle { x: p.pos[0], y: p.pos[1], v: p.v, size });
        }
    }

    fn foot_width(&self) -> f32 {
        if self.lift > 0.0 { 26.0 * self.s } else { 56.0 * self.s }
    }

    fn feet(&self) -> Vec<[f32; 2]> {
        self.feet.to_vec()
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

    fn name(&self) -> &'static str {
        "elephant"
    }

    fn hurry(&mut self) {
        if !self.hurry {
            self.hurry = true;
            self.speed *= 2.0;
        }
    }

    fn status(&self) -> String {
        format!("elephant {:?}, eaten {} of {}, visit {:.0} s", self.state, self.eaten, self.wanted, self.visit)
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }
}
