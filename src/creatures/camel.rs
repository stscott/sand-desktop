//! The camel: a deadpan dromedary. It plods in with a pacing gait (both legs on a side
//! together, a sway, the head bobbing on its long neck), chewing all the while; stops on a dune
//! and looks slowly around; sits in the ungainly three-stage fold (front knees down with the
//! rump in the air, then the back end, then it settles, pressing the sand aside); rests and
//! chews with a lazy half-lidded stare, now and then munching a mouthful of sand. Come near
//! with the pointer (or click it) and it turns its head to you, holds a judgemental stare,
//! puffs its cheeks and spits a glob of real sand at the pointer, then chews on as if nothing
//! happened (6 s cooldown; with nobody around it spits once at a random spot anyway). Then it
//! gets up back end first, pitching forward, shakes, walks round in a small arc (head leading,
//! through facing you) and plods off the way it came.
//!
//! Petting: the first click gets the spit. A held press or another click during the cooldown:
//! eyes closed, a contented grumble (little notes) and a lean into the hand.
//!
//! The rig is in local pixels for a right-facing camel standing on y = 0 (y down), scaled by
//! `s`; the body pitches about its hips as the legs fold.

use super::{Creature, Dangle, Env, Flyers, Particle, Rig, Spec, Suck, id_of, tilt};
use crate::config::{Config, Palette};
use crate::grid::{PACKED, Rng};
use std::f32::consts::PI;

pub const SPEC: Spec = Spec { name: "camel", wgsl: include_str!("camel.wgsl"), surprise: true, default_visits_per_hour: 4.0, spawn };

/// Config: `camel_scale` (1 = about 420 px tall to the top of the head at 4K), `camel_rest`
/// (seconds sitting), `camel_spit` (grains per spit).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("camel_scale", 1.0).clamp(0.4, 2.0);
    let rest = cfg.num("camel_rest", 6.5).clamp(2.0, 30.0);
    let spit = cfg.num("camel_spit", 150.0).clamp(10.0, 600.0) as usize;
    Box::new(Camel::new(env, scale, rest, spit, rng))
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
fn mixf(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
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
/// Exponential ease factor for a rate per second (frame-rate independent).
fn ease(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

// Body frame (relative to the body centre, unrotated, right-facing).
const BODY_R: V2 = [125.0, 60.0];
const HIND_HIP: V2 = [-78.0, 22.0];
const HIP_SPAN: f32 = 158.0;
const SHOULDER: V2 = [98.0, -18.0];
const HUMP: [f32; 3] = [-12.0, -56.0, 58.0];
const TAIL_BASE: V2 = [-120.0, -6.0];
/// Tail length to the tuft (local px).
const TAIL_LEN: f32 = 78.0;
/// Saddle blanket: centre x, hem y, half width at the hem, how much narrower it is over the
/// hump crown (body frame). Its top edge is the back's own outline: it drapes over the hump.
const BLANKET: [f32; 4] = [-14.0, 18.0, 80.0, 30.0];
/// Leg depth across the body (local px, + = toward the viewer): far, far, near, near.
const LEG_Z: [f32; 4] = [-26.0, -26.0, 26.0, 26.0];
/// Seconds for the walk-round turn before it leaves the way it came.
const TURN_T: f32 = 2.6;
/// Leg segment lengths: front (upper, lower), hind (upper, lower).
const FRONT_LEG: V2 = [100.0, 112.0];
const HIND_LEG: V2 = [104.0, 112.0];
/// Hip heights standing, kneeling, folded, settled (front, hind).
const STAND_H: V2 = [206.0, 210.0];
const KNEEL_H: V2 = [92.0, 190.0];
const FOLD_H: V2 = [80.0, 76.0];
const SETTLE_H: V2 = [40.0, 40.0];
/// Head: snout length, skull radius; neutral skull offset from the shoulder.
const SNOUT: f32 = 60.0;
const SKULL_R: f32 = 31.0;
const NECK_JOINTS: usize = 7;
const STRIDE: f32 = 70.0;
const WALK_SPEED: f32 = 240.0;
const EXIT_SPEED: f32 = 260.0;
const SPIT_COOLDOWN: f32 = 6.0;
const GRAVITY: f32 = 1600.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Enter,
    Look,
    Kneel,
    Fold,
    Settle,
    Rest,
    RiseBack,
    RiseFront,
    Shake,
    Exit,
    /// Walking round in a small arc to face the other way (before Exit).
    Turn,
    Gone,
}

/// The spit, layered over whatever the body is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Spit {
    None,
    Turn,
    Stare,
    Puff,
    Shoot,
    Recover,
}

struct Glob {
    p0: V2,
    v0: V2,
    t: f32,
    flight: f32,
    target: V2,
    v: u32,
}

pub struct Camel {
    s: f32,
    x: f32,
    root_y: f32,
    /// Ground slope under it (radians): the whole body tilts with the sand.
    slope: f32,
    facing: f32,
    /// Body yaw during the turn (0 = facing `facing`, pi/2 = toward you, pi = turned round).
    turn: f32,
    /// x where the turn started (it walks a small arc out and back).
    turn_x0: f32,
    phase: f32,
    walk: f32,
    t: f32,
    state: State,
    state_t: f32,
    stand_x: f32,
    rest: f32,
    /// Fold amounts: front legs, back legs, settle (0..1 each).
    ff: f32,
    fb: f32,
    st: f32,
    /// Head (local): skull position, pitch (+ = snout down), yaw (1 ahead, 0 at you, -1 back).
    skull: V2,
    pitch: f32,
    yaw: f32,
    chew: f32,
    chewing: f32,
    lid: f32,
    blink: f32,
    next_blink: f32,
    puff: f32,
    shake: f32,
    /// Spit.
    spit: Spit,
    spit_t: f32,
    spit_at: V2,
    spit_ready_at: f32,
    spits: u32,
    spit_n: usize,
    spit_emit: f32,
    spit_left: usize,
    globs: Vec<Glob>,
    store: Vec<u32>,
    need_topup: bool,
    /// Munching a mouthful off the surface (seconds into it; < 0 = not).
    munch: f32,
    munches: u32,
    munch_ground: f32,
    munch_suck: bool,
    /// Pressing the sand as it settles (accumulator for the per-second suck rate).
    press_acc: f32,
    pressing: bool,
    /// Content (eyes shut, grumble, lean): seconds left.
    content: f32,
    lean_dir: f32,
    notes: Vec<(V2, f32)>,
    note_acc: f32,
    look_at: Option<V2>,
    look_t: f32,
    pets: u32,
    eaten: u64,
    spat: u64,
    hurry: bool,
    w_px: f32,
    drops: Vec<(f32, f32, u32)>,
    flyers: Flyers,
    hit: [f32; 4],
    /// The camel itself (the hitbox without the reach in front of its face).
    core: [f32; 4],
    /// Ground under each foot relative to the root (local px).
    foot_g: [f32; 4],
    /// Tail: a limp rope off the rump (world px), its joints after the root (last = tip).
    dangle: Dangle<3>,
    tail: [V2; 3],
}

impl Camel {
    pub fn new(env: &Env, scale: f32, rest: f32, spit_n: usize, rng: &mut Rng) -> Camel {
        let s = scale;
        let margin = 420.0 * s;
        let (hx, _) = env.best_heap(margin, (env.w_px - margin).max(margin + 1.0));
        let facing = if hx < env.w_px * 0.5 { 1.0 } else { -1.0 };
        let x = if facing > 0.0 { -320.0 * s } else { env.w_px + 320.0 * s };
        let mut c = Camel {
            s,
            x,
            root_y: env.ground(x.clamp(0.0, env.w_px - 1.0)),
            slope: 0.0,
            facing,
            phase: rng.f(),
            walk: 1.0,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            stand_x: hx,
            rest,
            ff: 0.0,
            fb: 0.0,
            st: 0.0,
            skull: [0.0, 0.0],
            pitch: 0.25,
            yaw: 1.0,
            chew: 0.0,
            chewing: 1.0,
            lid: 0.45,
            blink: 0.0,
            next_blink: 3.0,
            puff: 0.0,
            shake: 0.0,
            spit: Spit::None,
            spit_t: 0.0,
            spit_at: [0.0, 0.0],
            spit_ready_at: 0.0,
            spits: 0,
            spit_n,
            spit_emit: 0.0,
            spit_left: 0,
            globs: Vec::new(),
            store: Vec::new(),
            need_topup: false,
            munch: -1.0,
            munches: 0,
            munch_ground: 0.0,
            munch_suck: false,
            press_acc: 0.0,
            pressing: false,
            content: 0.0,
            lean_dir: 1.0,
            notes: Vec::new(),
            note_acc: 0.0,
            look_at: None,
            look_t: -10.0,
            pets: 0,
            eaten: 0,
            spat: 0,
            turn: 0.0,
            turn_x0: 0.0,
            hurry: false,
            w_px: env.w_px,
            drops: Vec::new(),
            flyers: Flyers::default(),
            hit: [0.0; 4],
            core: [0.0; 4],
            foot_g: [0.0; 4],
            dangle: Dangle::default(),
            tail: [[0.0; 2]; 3],
        };
        c.skull = c.head_target(None).0;
        c.update_hit();
        c
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    fn world(&self, l: V2) -> V2 {
        let d = tilt([l[0] * self.s * self.facing, l[1] * self.s], self.slope);
        [self.x + d[0], self.root_y + d[1]]
    }

    fn to_local(&self, w: V2) -> V2 {
        let d = tilt([w[0] - self.x, w[1] - self.root_y], -self.slope);
        [d[0] / (self.s * self.facing), d[1] / self.s]
    }

    /// Projects a body-local point at depth `z` (+ toward the viewer) through the turn yaw: the
    /// result is in the flat local frame `world` takes. Identity when not turning.
    fn pj(&self, l: V2, z: f32) -> V2 {
        let (sn, c) = self.turn.sin_cos();
        [l[0] * c - z * sn, l[1]]
    }

    /// Feet (world), never below the sand under them.
    fn feet_world(&self) -> [V2; 4] {
        let (_, feet) = self.legs();
        let mut out = [[0.0; 2]; 4];
        for i in 0..4 {
            let mut fw = self.world(self.pj(feet[i], LEG_Z[i]));
            fw[1] = fw[1].min(self.world(self.pj([feet[i][0], self.foot_g[i] + 1.0], LEG_Z[i]))[1]);
            out[i] = fw;
        }
        out
    }

    /// Hip heights (front, hind) from the fold amounts.
    fn hip_heights(&self) -> V2 {
        let (ff, fb, st) = (smooth(self.ff), smooth(self.fb), smooth(self.st));
        let f = mixf(mixf(STAND_H[0], KNEEL_H[0], ff), FOLD_H[0], fb);
        let h = mixf(mixf(STAND_H[1], KNEEL_H[1], ff), FOLD_H[1], fb);
        // Rising back end first: while the front is still folded the hind legs straighten.
        [mixf(f, SETTLE_H[0], st), mixf(h, SETTLE_H[1], st)]
    }

    /// Walking sway: body bob (local px) and a little rock.
    fn sway(&self) -> (f32, f32) {
        let a = 2.0 * PI * self.phase;
        let bob = (2.0 * a).cos() * 4.0 * self.walk;
        let rock = a.sin() * 0.025 * self.walk;
        let shake = if self.state == State::Shake { (self.state_t * 2.0 * PI * 7.0).sin() * 0.05 * self.shake } else { 0.0 };
        (bob, rock + shake)
    }

    /// Body frame: centre (local) and pitch (+ = nose down).
    fn body(&self) -> (V2, f32) {
        let [fh, hh] = self.hip_heights();
        let (bob, rock) = self.sway();
        let th = ((hh - fh) / HIP_SPAN).clamp(-0.9, 0.9).asin() + rock;
        let lean = if self.content > 0.0 { 5.0 * self.lean_dir * smooth(self.content.min(1.0)) } else { 0.0 };
        let hind = [HIND_HIP[0] + lean, -hh + bob];
        (sub(hind, rot(HIND_HIP, th)), th)
    }

    fn bpt(&self, l: V2) -> V2 {
        let (c, th) = self.body();
        add(c, rot(l, th))
    }

    /// Hips (local): far hind, far front, near hind, near front. Each pair is set a little
    /// apart from the other; through the turn a leg slides to the other side's offset as it
    /// goes from near to far, so nothing jumps when the frame flips at the end.
    fn hips(&self) -> [V2; 4] {
        const OFF: [V2; 4] = [[-4.0, 0.0], [-6.0, 0.0], [6.0, 2.0], [4.0, 2.0]];
        let front = [HIND_HIP[0] + HIP_SPAN, HIND_HIP[1]];
        let w = 0.5 - 0.5 * self.turn.cos();
        let mut out = [[0.0; 2]; 4];
        for i in 0..4 {
            let o = lerp(OFF[i], OFF[(i + 2) % 4], w);
            out[i] = self.bpt(add(if i % 2 == 1 { front } else { HIND_HIP }, o));
        }
        out
    }

    /// Knees and feet (local) for the four legs.
    fn legs(&self) -> ([V2; 4], [V2; 4]) {
        let hips = self.hips();
        let mut knees = [[0.0; 2]; 4];
        let mut feet = [[0.0; 2]; 4];
        for i in 0..4 {
            let hip = hips[i];
            let front = i % 2 == 1;
            // Pacing: both legs of a side together.
            let ph = 2.0 * PI * (self.phase + if i >= 2 { 0.0 } else { 0.5 });
            let base = if front { hip[0] + 6.0 } else { hip[0] - 6.0 };
            let stand_foot = [base + ph.sin() * STRIDE * 0.5 * self.walk, self.foot_g[i] - (ph.cos().max(0.0)) * 22.0 * self.walk];
            let (a, b) = if front { (FRONT_LEG[0], FRONT_LEG[1]) } else { (HIND_LEG[0], HIND_LEG[1]) };
            let d = sub(stand_foot, hip);
            let dl = len(d).clamp(1.0, (a + b) * 0.995);
            let cos_a = ((a * a + dl * dl - b * b) / (2.0 * a * dl)).clamp(-1.0, 1.0);
            let ang = cos_a.acos();
            // Front knees bend forward, hind hocks back.
            let dir = mul(d, 1.0 / len(d).max(1.0));
            let stand_knee = add(hip, mul(rot(dir, if front { -ang } else { ang }), a));
            let fold = smooth(if front { self.ff } else { self.fb });
            let fold_knee = [hip[0] + if front { 22.0 } else { 34.0 }, self.foot_g[i] - 11.0];
            let fold_foot = [hip[0] - if front { 66.0 } else { 58.0 }, self.foot_g[i] - 8.0];
            knees[i] = lerp(stand_knee, fold_knee, fold);
            feet[i] = lerp(stand_foot, fold_foot, fold);
        }
        (knees, feet)
    }

    fn shoulder(&self) -> V2 {
        self.bpt(SHOULDER)
    }

    fn mouth_of(&self, skull: V2, pitch: f32, yaw: f32) -> V2 {
        add(skull, [yaw * pitch.cos() * SNOUT, pitch.sin() * SNOUT])
    }

    fn mouth(&self) -> V2 {
        self.world(self.mouth_of(self.skull, self.pitch, self.yaw))
    }

    /// Where the head wants to be: skull (local), pitch, yaw, and how fast to get there.
    fn head_target(&self, ground_l: Option<f32>) -> (V2, f32, f32, f32) {
        let sh = self.pj(self.shoulder(), 0.0);
        let off = |yaw: f32| [30.0 + 85.0 * yaw, -135.0 - 20.0 * (1.0 - yaw.abs()) - 35.0 * (-yaw).max(0.0)];
        let a = 2.0 * PI * self.phase;
        let bob = [(2.0 * a).sin() * 6.0 * self.walk, (2.0 * a).cos() * 10.0 * self.walk];
        // The spit overrides everything.
        if self.spit != Spit::None {
            let tl = self.to_local(self.spit_at);
            let dx = tl[0] - sh[0];
            let aim_yaw = if dx >= 0.0 { 1.0 } else { -1.0 };
            let sk = add(sh, off(aim_yaw));
            let d = sub(tl, sk);
            let aim_pitch = d[1].atan2(d[0].abs()).clamp(-0.9, 1.0);
            return match self.spit {
                Spit::Turn | Spit::Stare => (sk, aim_pitch * 0.8, aim_yaw, 2.2),
                Spit::Puff => (add(sk, [-14.0 * aim_yaw, -8.0]), aim_pitch - 0.15, aim_yaw, 5.0),
                Spit::Shoot => (add(sk, [14.0 * aim_yaw, 4.0]), aim_pitch, aim_yaw, 22.0),
                _ => (add(sh, off(1.0)), 0.25, 1.0, 2.0),
            };
        }
        if self.munch >= 0.0 {
            if let Some(g) = ground_l {
                let down = self.munch > 0.3 && self.munch < 1.5;
                let sk = if down { [sh[0] + 128.0, g - 30.0] } else { add(sh, off(1.0)) };
                return (sk, if down { 1.2 } else { 0.3 }, 1.0, 3.0);
            }
        }
        let content_tilt = if self.content > 0.0 { 0.25 * smooth(self.content.min(1.0)) } else { 0.0 };
        match self.state {
            State::Enter | State::Exit => (add(add(sh, off(1.0)), bob), 0.22 + 0.06 * (2.0 * a).sin() * self.walk, 1.0, 6.0),
            State::Look => {
                // A slow look around: at you, back over its shoulder, ahead again.
                let u = self.state_t;
                let yaw = if u < 0.7 {
                    1.0
                } else if u < 1.5 {
                    0.0
                } else if u < 2.3 {
                    -1.0
                } else {
                    1.0
                };
                (add(sh, off(yaw)), 0.15, yaw, 2.4)
            }
            State::Kneel => ([sh[0] + 80.0, -48.0], 1.0, 1.0, 3.0),
            State::Fold => ([sh[0] + 95.0, sh[1] - 70.0], 0.6, 1.0, 2.5),
            State::RiseBack => ([sh[0] + 110.0, sh[1] - 40.0], 0.9, 1.0, 4.0),
            State::RiseFront | State::Shake => (add(sh, off(1.0)), 0.3, 1.0, 3.0),
            State::Turn => {
                // The head leads the turn: round toward you, then ahead on the other side (yaw
                // here is in the projected frame, so it runs 1 -> 0 -> -1).
                let yaw = (PI * smooth(self.state_t / TURN_T / 0.7)).cos();
                (add(add(sh, off(yaw)), bob), 0.25, yaw, 7.0)
            }
            _ => (add(sh, [100.0, -118.0]), 0.3 + content_tilt, 1.0, 2.5),
        }
    }

    fn update_hit(&mut self) {
        let (c, _) = self.body();
        let c = self.pj(c, 0.0);
        let pts = [
            self.world([c[0] - BODY_R[0], c[1] - BODY_R[1] - 60.0]),
            self.world([c[0] + BODY_R[0], c[1]]),
            self.world(add(self.skull, [0.0, -SKULL_R - 14.0])),
            self.world(self.mouth_of(self.skull, self.pitch, self.yaw)),
            self.world([c[0] - BODY_R[0], 0.0]),
            self.world([c[0] + BODY_R[0], 0.0]),
        ];
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for q in pts {
            b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
        }
        let m = 30.0 * self.s;
        self.core = [b[0] - m, b[1] - m, b[2] + m, b[3] + m];
        // The pointer counts as near within a reach in front of its face (and a bit above).
        let mo = self.mouth_of(self.skull, self.pitch, self.yaw);
        let reach = [self.world([mo[0] + 260.0, mo[1] - 90.0]), self.world([mo[0] + 260.0, mo[1] + 140.0])];
        let mut h = self.core;
        for q in reach {
            h = [h[0].min(q[0]), h[1].min(q[1]), h[2].max(q[0]), h[3].max(q[1])];
        }
        self.hit = h;
    }

    fn grain(&self, rng: &mut Rng) -> u32 {
        self.store.get(rng.next() as usize % self.store.len().max(1)).copied().unwrap_or(0x6000_0000 | (rng.next() & 0xFF_FFFF))
    }

    /// Start the spit routine at a point (pixels), if it can spit now.
    fn want_spit(&mut self, at: V2) -> bool {
        if self.spit != Spit::None || self.t < self.spit_ready_at || self.hurry || matches!(self.state, State::Turn | State::Exit | State::Gone) {
            return false;
        }
        self.spit_at = self.aim(at);
        self.spit = Spit::Turn;
        self.spit_t = 0.0;
        self.munch = -1.0;
        true
    }

    /// Where to aim for a point: a click on the camel itself goes just past it on that side
    /// (it won't spit on itself), at least a neck's length from the mouth, on the screen.
    fn aim(&self, at: V2) -> V2 {
        let s = self.s;
        let c = self.core;
        let mut p = at;
        if p[0] > c[0] && p[0] < c[2] && p[1] > c[1] && p[1] < c[3] {
            let mid = 0.5 * (c[0] + c[2]);
            p[0] = if p[0] >= mid { c[2] + 160.0 * s } else { c[0] - 160.0 * s };
        }
        let m = self.mouth();
        let d = sub(p, m);
        let l = len(d);
        let min = 220.0 * s;
        if l < min {
            let dir = if l > 1.0 { mul(d, 1.0 / l) } else { [self.facing, 0.3] };
            p = add(m, mul(dir, min));
        }
        [p[0].clamp(10.0, self.w_px - 10.0), p[1].max(10.0)]
    }

    fn may_spit_now(&self) -> bool {
        matches!(self.state, State::Enter | State::Look | State::Rest)
    }

    fn note(&mut self, rng: &mut Rng) {
        let at = self.world(add(self.skull, [-10.0 + 20.0 * rng.f(), -SKULL_R - 20.0]));
        if self.notes.len() < 6 {
            self.notes.push((at, 0.0));
        }
    }
}

impl Creature for Camel {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        self.t += dt;
        self.w_px = env.w_px;
        if self.hurry && matches!(self.state, State::Enter | State::Look | State::Kneel | State::Fold | State::Settle | State::Rest) {
            if self.ff > 0.0 || self.fb > 0.0 || self.st > 0.0 {
                self.set(State::RiseBack);
            } else {
                self.set(State::Exit);
            }
            self.spit = Spit::None;
        }
        let busy = self.spit != Spit::None || self.content > 0.0;
        if !busy || !matches!(self.state, State::Enter | State::Exit | State::Look | State::Rest) {
            self.state_t += dt * if self.hurry { 3.0 } else { 1.0 };
        }
        let mut suck = None;

        // Walking.
        let moving = matches!(self.state, State::Enter | State::Exit | State::Turn) && !busy;
        self.walk = approach(self.walk, moving as i32 as f32, dt * 2.5);
        if self.state == State::Turn {
            // Walking round on the spot; the arc itself is set from the turn below.
            self.phase += dt * WALK_SPEED * 0.6 / (STRIDE * 2.0) * if self.hurry { 3.0 } else { 1.0 };
        } else if moving {
            let goal = if self.state == State::Exit { self.x + self.facing * 1e6 } else { self.stand_x };
            let sp = if self.hurry { 700.0 } else if self.state == State::Exit { EXIT_SPEED } else { WALK_SPEED };
            // Setting off from a standstill (after the turn) picks up pace over the first steps.
            let sp = if self.state == State::Exit { sp * (0.25 + self.state_t / 1.2).min(1.0) } else { sp };
            let step = (sp * s * dt).min((goal - self.x).abs());
            self.x += step * (goal - self.x).signum();
            self.phase += step / (STRIDE * s * 2.0);
            if self.state == State::Exit {
                if self.x < -420.0 * s || self.x > env.w_px + 420.0 * s {
                    eprintln!("sand-desktop: camel visit: munched {}, spat {} grains in {} spits, petted {} times", self.eaten + self.spat, self.spat, self.spits, self.pets);
                    self.set(State::Gone);
                }
            } else if (goal - self.x).abs() < 1.0 {
                self.set(State::Look);
            }
        } else if self.walk > 0.01 {
            // Finish the step.
            self.phase += dt * 0.6 * self.walk;
        }

        // Folding and unfolding (rates per second).
        let r = |d: f32| dt / d * if self.hurry { 3.0 } else { 1.0 };
        match self.state {
            State::Look => {
                if self.state_t > 2.6 && !busy {
                    self.set(State::Kneel);
                }
            }
            State::Kneel => {
                self.ff = approach(self.ff, 1.0, r(1.3));
                if self.ff >= 1.0 && self.spit == Spit::None {
                    self.set(State::Fold);
                }
            }
            State::Fold => {
                self.fb = approach(self.fb, 1.0, r(1.2));
                if self.fb >= 1.0 {
                    self.set(State::Settle);
                }
            }
            State::Settle => {
                self.st = approach(self.st, 1.0, r(0.7));
                // Its weight presses the sand out from under it to the sides.
                self.pressing = true;
                self.press_acc += dt * 24.0;
                if self.press_acc >= 1.0 {
                    self.press_acc -= 1.0;
                    let (c, _) = self.body();
                    let lx = c[0] + (rng.f() * 2.0 - 1.0) * 95.0;
                    let w = self.world([lx, 0.0]);
                    let gy = env.ground(w[0].clamp(0.0, env.w_px - 1.0));
                    suck = Some(Suck { x: w[0] / env.cell, y: (gy + 4.0 * s) / env.cell, r: 16.0 * s / env.cell, max: 26 });
                }
                if self.st >= 1.0 {
                    self.pressing = false;
                    self.set(State::Rest);
                }
            }
            State::Rest => {
                if !busy {
                    if self.munch < 0.0 && self.munches < 2 && (self.state_t > 1.2 && self.munches == 0 || self.state_t > self.rest * 0.75 && self.munches == 1) {
                        self.munch = 0.0;
                        self.munches += 1;
                    }
                    if self.spits == 0 && self.munch < 0.0 && self.state_t > self.rest * 0.45 {
                        // Nobody came: spit at some spot on the sand anyway.
                        let side = if rng.f() < 0.5 { 1.0 } else { -1.0 };
                        let tx = (self.x + side * (500.0 + rng.f() * 700.0) * s).clamp(60.0, env.w_px - 60.0);
                        self.want_spit([tx, env.ground(tx)]);
                    }
                    if self.state_t > self.rest && self.munch < 0.0 {
                        self.set(State::RiseBack);
                    }
                }
            }
            State::RiseBack => {
                self.st = approach(self.st, 0.0, r(0.35));
                if self.st <= 0.0 {
                    self.fb = approach(self.fb, 0.0, r(0.9));
                }
                if self.fb <= 0.0 {
                    self.set(State::RiseFront);
                }
            }
            State::RiseFront => {
                self.ff = approach(self.ff, 0.0, r(1.0));
                if self.ff <= 0.0 {
                    self.set(State::Shake);
                }
            }
            State::Shake => {
                self.shake = approach(self.shake, if self.state_t < 0.8 { 1.0 } else { 0.0 }, dt * 6.0);
                if self.state_t < 0.8 {
                    let (c, _) = self.body();
                    for _ in 0..(dt * 90.0).ceil() as usize {
                        let p = self.world([c[0] + (rng.f() * 2.0 - 1.0) * 110.0, c[1] + BODY_R[1] * 0.6]);
                        let v = self.grain(rng);
                        self.flyers.dust(p, [(rng.f() - 0.5) * 160.0 * s, -(40.0 + rng.f() * 80.0) * s], v, 2.2 * s.max(0.7));
                    }
                }
                if self.state_t > 1.2 {
                    self.turn_x0 = self.x;
                    self.set(State::Turn);
                }
            }
            State::Turn => {
                // Head leads, the body follows: out in a small arc, round through facing you,
                // and back on the other side.
                let u = self.state_t / TURN_T;
                self.turn = PI * smooth((u - 0.2) / 0.75);
                self.x = self.turn_x0 + self.facing * 70.0 * s * self.turn.sin();
                if u >= 1.0 {
                    // Now really facing the other way: same pose in the flipped frame (near
                    // and far legs swap, so their gait phase and ground swap with them).
                    self.facing = -self.facing;
                    self.turn = 0.0;
                    self.x = self.turn_x0;
                    self.skull[0] = -self.skull[0];
                    self.yaw = -self.yaw;
                    self.phase += 0.5;
                    self.foot_g = [self.foot_g[2], self.foot_g[3], self.foot_g[0], self.foot_g[1]];
                    self.set(State::Exit);
                }
            }
            _ => {}
        }

        // Munching: the head goes down to the sand, a bite, back up to chew.
        let mut ground_l = None;
        if self.munch >= 0.0 {
            self.munch += dt;
            let sh = self.shoulder();
            let gx = self.world([sh[0] + 128.0 + SNOUT * 0.4, 0.0])[0].clamp(0.0, env.w_px - 1.0);
            if self.munch < 0.35 {
                self.munch_ground = self.to_local([gx, env.ground(gx)])[1];
            }
            ground_l = Some(self.munch_ground);
            if self.munch > 1.0 && !self.munch_suck {
                self.munch_suck = true;
                let m = self.mouth();
                let gy = env.ground(m[0].clamp(0.0, env.w_px - 1.0));
                suck = Some(Suck { x: m[0] / env.cell, y: (gy + 6.0 * s) / env.cell, r: 13.0 * s / env.cell, max: 90 });
                for _ in 0..4 {
                    let v = self.grain(rng);
                    self.flyers.dust([m[0], gy], [(rng.f() - 0.5) * 120.0 * s, -(30.0 + rng.f() * 60.0) * s], v, 2.2 * s.max(0.7));
                }
            }
            if self.munch > 2.2 {
                self.munch = -1.0;
                self.munch_suck = false;
            }
        }

        // The spit routine.
        if self.spit != Spit::None {
            self.spit_t += dt;
            if let Some(p) = self.look_at.filter(|_| self.t - self.look_t < 0.5 && matches!(self.spit, Spit::Turn | Spit::Stare | Spit::Puff)) {
                // Follow the pointer until it fires.
                self.spit_at = self.aim(p);
            }
            match self.spit {
                Spit::Turn if self.spit_t > 1.0 => {
                    self.spit = Spit::Stare;
                    self.spit_t = 0.0;
                }
                Spit::Stare if self.spit_t > 1.1 => {
                    self.spit = Spit::Puff;
                    self.spit_t = 0.0;
                    self.need_topup = self.store.len() < self.spit_n / 2;
                }
                Spit::Puff => {
                    if self.need_topup {
                        // Not enough in its mouth: a mouthful from under its own feet (hidden).
                        self.need_topup = false;
                        let (c, _) = self.body();
                        let w = self.world([c[0], 0.0]);
                        let gy = env.ground(w[0].clamp(0.0, env.w_px - 1.0));
                        suck = Some(Suck { x: w[0] / env.cell, y: (gy + 5.0 * s) / env.cell, r: 18.0 * s / env.cell, max: self.spit_n as u32 });
                    }
                    if self.spit_t > 0.75 {
                        self.spit = Spit::Shoot;
                        self.spit_t = 0.0;
                        self.spit_left = self.spit_n.min(self.store.len().max(12));
                        self.spit_emit = 0.0;
                        self.spits += 1;
                    }
                }
                Spit::Shoot => {
                    // A glob, not a stream: everything leaves within 0.12 s on near-equal arcs.
                    let rate = self.spit_n as f32 / 0.12;
                    self.spit_emit += dt * rate;
                    let m = self.mouth();
                    let g = GRAVITY * s;
                    while self.spit_emit >= 1.0 && self.spit_left > 0 {
                        self.spit_emit -= 1.0;
                        self.spit_left -= 1;
                        let v = match self.store.pop() {
                            Some(v) => v,
                            None => 0x6000_0000 | (rng.next() & 0xFF_FFFF),
                        };
                        let target = add(self.spit_at, [(rng.f() - 0.5) * 34.0 * s, (rng.f() - 0.5) * 16.0 * s]);
                        let d = sub(target, m);
                        let flight = (len(d) / (1250.0 * s)).clamp(0.35, 1.1) * (0.97 + rng.f() * 0.06);
                        let v0 = [d[0] / flight, (d[1] - 0.5 * g * flight * flight) / flight];
                        self.globs.push(Glob { p0: m, v0, t: 0.0, flight, target, v });
                    }
                    if self.spit_t > 0.35 && self.spit_left == 0 {
                        self.spit = Spit::Recover;
                        self.spit_t = 0.0;
                        self.spit_ready_at = self.t + SPIT_COOLDOWN;
                    }
                }
                Spit::Recover if self.spit_t > 0.9 => {
                    self.spit = Spit::None;
                }
                _ => {}
            }
        }
        // Pointer near (over it): a spit at it, when it can.
        if let Some(p) = self.look_at.filter(|_| self.t - self.look_t < 0.3)
            && self.content <= 0.0
            && self.may_spit_now()
        {
            self.want_spit(p);
        }
        for gl in &mut self.globs {
            gl.t += dt;
        }
        let w = env.w_px;
        let drops = &mut self.drops;
        self.globs.retain(|gl| {
            if gl.t >= gl.flight {
                drops.push((gl.target[0].clamp(0.0, w - 1.0), gl.target[1].max(0.0), gl.v & !PACKED));
                false
            } else {
                true
            }
        });

        // Face: chewing, lids, puffed cheeks, blinks; contentment.
        let want_chew = match self.spit {
            Spit::None => 1.0,
            Spit::Recover => smooth(self.spit_t / 0.9),
            _ => 0.0,
        };
        self.chewing = approach(self.chewing, want_chew, dt * 3.0);
        self.chew += dt * 2.0 * PI * 1.5 * self.chewing;
        let want_lid = if self.content > 0.0 {
            1.0
        } else {
            match self.spit {
                Spit::Stare | Spit::Puff => 0.6,
                Spit::Shoot => 0.75,
                _ if matches!(self.state, State::Rest) => 0.58,
                _ => 0.45,
            }
        };
        self.lid += (want_lid - self.lid) * ease(6.0, dt);
        let want_puff = if self.spit == Spit::Puff { smooth(self.spit_t / 0.6) } else { 0.0 };
        self.puff = approach(self.puff, want_puff, dt * if want_puff > self.puff { 3.0 } else { 9.0 });
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink = 1.0;
            self.next_blink = 3.0 + rng.f() * 4.0;
        }
        self.blink = approach(self.blink, 0.0, dt * 5.0);
        if self.content > 0.0 {
            self.content -= dt;
            self.note_acc += dt * 1.6;
            if self.note_acc >= 1.0 {
                self.note_acc -= 1.0;
                self.note(rng);
            }
        }
        for n in &mut self.notes {
            n.1 += dt;
            n.0[1] -= 50.0 * s * dt;
            n.0[0] += (n.1 * 5.0).sin() * 30.0 * s * dt;
        }
        self.notes.retain(|n| n.1 < 1.8);

        // Head toward its target.
        let (sk, pitch, yaw, rate) = self.head_target(ground_l);
        let k = ease(rate, dt);
        self.skull = lerp(self.skull, sk, k);
        self.pitch += (pitch - self.pitch) * k;
        self.yaw += (yaw - self.yaw) * ease(rate * 0.8, dt);

        // Stand on the sand: the body follows the ground under its hips.
        let hips = self.hips();
        let gx0 = self.world(self.pj([hips[2][0], 0.0], 0.0))[0].clamp(0.0, env.w_px - 1.0);
        let gx1 = self.world(self.pj([hips[3][0], 0.0], 0.0))[0].clamp(0.0, env.w_px - 1.0);
        let gnd = 0.5 * (env.ground(gx0) + env.ground(gx1));
        self.root_y = approach(self.root_y, gnd, 500.0 * s * dt);
        self.slope = approach(self.slope, env.slope(gx0.min(gx1), gx0.max(gx1)), 2.5 * dt);
        // Each foot on the sand under it (its height in the tilted body frame).
        let (_, feet) = self.legs();
        for (i, ft) in feet.iter().enumerate() {
            let fx = self.world(self.pj([ft[0], 0.0], LEG_Z[i]))[0].clamp(0.0, env.w_px - 1.0);
            let want = self.to_local([fx, env.ground(fx)])[1].clamp(-40.0, 40.0);
            self.foot_g[i] += (want - self.foot_g[i]) * ease(20.0, dt);
        }

        // Tail: hangs straight down from the rump under gravity, swinging as the body moves;
        // lying on the sand when the rump is down.
        let root = self.world(self.pj(self.bpt(TAIL_BASE), 0.0));
        let link = TAIL_LEN / 3.0 * s;
        let mut joints = self.dangle.step(root, &[[0.0, link]; 3], 0.0, dt);
        for j in &mut joints {
            j[1] = j[1].min(env.ground(j[0].clamp(0.0, env.w_px - 1.0)) - 4.0 * s);
        }
        self.tail = joints;

        self.flyers.update(dt, env, self.mouth(), 400.0 * s, 900.0 * s);
        self.update_hit();
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        if grains.is_empty() {
            return;
        }
        let s = self.s;
        if self.pressing || self.state == State::Settle {
            // Pressed out from under the body: pushed to the sides, low arcs.
            let (c, _) = self.body();
            for g in grains {
                let pos = [(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell - 3.0 * s];
                let lx = (pos[0] - self.x) / (s * self.facing);
                let side = if lx > c[0] { 1.0 } else { -1.0 };
                let out = side * self.facing * (130.0 + rng.f() * 160.0) * s;
                self.flyers.throw(pos, [out, -(90.0 + rng.f() * 110.0) * s], g[2], 3.2 * s.max(0.7));
            }
            return;
        }
        // A mouthful (munch or top-up): it keeps it for spitting.
        for g in grains {
            if self.store.len() < 2000 {
                self.store.push(g[2]);
            }
        }
        self.eaten += grains.len() as u64;
        if self.munch >= 0.0 {
            for (i, g) in grains.iter().enumerate() {
                if i % 4 == 0 {
                    self.flyers.eat([(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell], g[2], 3.0 * s.max(0.7));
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
        rig.on = id_of("camel");
        let (c, th) = self.body();
        let (tsn, tc) = self.turn.sin_cos();
        let cw = self.world(self.pj(c, 0.0));
        // Foreshortened through the turn: the barrel seen end-on is about as wide as it is deep.
        let rx = ((BODY_R[0] * tc).powi(2) + (58.0 * tsn).powi(2)).sqrt();
        rig.body = [cw[0], cw[1], rx * s, BODY_R[1] * s];
        // Shader frame: sign(tc) mirrors it once the body is past facing you; the head yaw is
        // kept relative to that so the snout and eyes never jump.
        let tsg = if tc < 0.0 { -1.0 } else { 1.0 };
        rig._p = [(th * f * tc + self.slope).to_bits(), (self.yaw * tsg).to_bits(), BLANKET[3].to_bits()];
        let hump = self.world(self.pj(self.bpt([HUMP[0], HUMP[1]]), 0.0));
        rig.trunk[11] = [hump[0], hump[1], HUMP[2] * s, 0.0];
        // Legs (past facing you the other side's pair is the near one).
        let hips = self.hips();
        let (knees, _) = self.legs();
        let feet = self.feet_world();
        for i in 0..4 {
            let hw = self.world(self.pj(hips[i], LEG_Z[i]));
            let kw = self.world(self.pj(knees[i], LEG_Z[i]));
            let fw = feet[i];
            let j = if tc < 0.0 { (i + 2) % 4 } else { i };
            rig.legs[j] = [hw[0], hw[1], fw[0], fw[1]];
            rig.trunk[7 + j] = [kw[0], kw[1].min(fw[1] - 6.0 * s), 0.0, 0.0];
        }
        rig.leg_r = [21.0 * s, 10.0 * s, 13.0 * s, 15.0 * s];
        // Neck: a curve from the shoulder forward and down, then up to the head.
        let sh = self.pj(self.shoulder(), 0.0);
        let sk = self.skull;
        let p0 = sh;
        let p1 = add(sh, [70.0 * self.yaw.max(0.25), 22.0]);
        let p2 = add(sk, [10.0 * self.yaw, 80.0]);
        let p3 = add(sk, [-14.0 * self.yaw, 10.0]);
        for i in 0..NECK_JOINTS {
            let u = i as f32 / (NECK_JOINTS - 1) as f32;
            let a = lerp(lerp(p0, p1, u), lerp(p1, p2, u), u);
            let b = lerp(lerp(p1, p2, u), lerp(p2, p3, u), u);
            let q = self.world(lerp(a, b, u));
            rig.trunk[i] = [q[0], q[1], mixf(34.0, 18.0, u) * s, 0.0];
        }
        let skw = self.world(sk);
        rig.head = [skw[0], skw[1], SKULL_R * s, self.pitch];
        let m = self.mouth();
        let open = match self.spit {
            Spit::Shoot => 1.0,
            Spit::Puff => 0.0,
            _ => 0.0,
        };
        rig.mouth = [m[0], m[1], 17.0 * s, open];
        let cheek = self.world(add(lerp(sk, self.mouth_of(sk, self.pitch, self.yaw), 0.55), [0.0, 15.0]));
        rig.cheek = [cheek[0], cheek[1], 21.0 * s * self.puff, self.chew.sin() * self.chewing];
        rig.misc = [self.lid, f * if tc.abs() < 1e-3 { 1e-3 * tsg } else { tc }, self.blink.max(if self.content > 0.0 { 1.0 } else { 0.0 }), 2.4];
        // Eyes look at the pointer or the spit target.
        let look_dx = match (self.spit, self.look_at) {
            (Spit::Turn | Spit::Stare | Spit::Puff | Spit::Shoot, _) => (self.spit_at[0] - skw[0]).signum(),
            (_, Some(p)) if self.t - self.look_t < 1.5 => (p[0] - skw[0]).signum(),
            _ => f * self.yaw,
        };
        let judge = match self.spit {
            Spit::Stare | Spit::Puff | Spit::Shoot => 0.32,
            _ => 0.0,
        };
        rig.eye = [judge, 0.0, 10.0 * s, look_dx * 2.5 * s];
        // Tail: root (rump, in the body frame) and the rope's joints (tail.zw, trunk[9].zw,
        // trunk[10].zw = tip).
        let tbw = self.world(self.pj(self.bpt(TAIL_BASE), 0.0));
        let [j1, j2, tw] = self.tail;
        rig.tail = [tbw[0], tbw[1], j1[0], j1[1]];
        rig.trunk[9][2] = j2[0];
        rig.trunk[9][3] = j2[1];
        rig.trunk[10][2] = tw[0];
        rig.trunk[10][3] = tw[1];
        // Blanket (body frame) and tassel swing.
        rig.tusk = [BLANKET[0], BLANKET[1], BLANKET[2], (self.t * 3.0).sin() * 0.25 * (0.3 + self.walk) + if self.state == State::Shake { (self.state_t * 40.0).sin() * 0.6 } else { 0.0 }];
        // Notes: the newest two.
        let mut nl = self.notes.iter().rev();
        let n0 = nl.next();
        let n1 = nl.next();
        let alpha = |n: &(V2, f32)| (1.0 - n.1 / 1.8).clamp(0.0, 1.0) * (n.1 / 0.2).min(1.0);
        rig.ear = match n0 {
            Some(n) => [n.0[0], n.0[1], alpha(n), 0.0],
            None => [0.0, 0.0, 0.0, 0.0],
        };
        rig.trunk[11][3] = 0.0;
        rig.trunk[7][2] = n1.map_or(0.0, |n| n.0[0]);
        rig.trunk[7][3] = n1.map_or(0.0, |n| n.0[1]);
        rig.trunk[8][2] = n1.map_or(0.0, alpha);
        // Colours: a camel tan nudged toward the theme; accent blanket with gold tassels.
        let theme = [(pal.yellow[0] + pal.brown[0]) * 0.5, (pal.yellow[1] + pal.brown[1]) * 0.5, (pal.yellow[2] + pal.brown[2]) * 0.5];
        rig.body_col = mix3([0.80, 0.62, 0.40], theme, 0.15);
        rig.dark_col = mix3([0.22, 0.14, 0.08], [pal.brown[0], pal.brown[1], pal.brown[2]], 0.15);
        rig.ear_col = pal.accent;
        rig.tip_col = mix3([0.96, 0.78, 0.3], [pal.yellow[0], pal.yellow[1], pal.yellow[2]], 0.3);
        // Bounding box.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |q: V2, r: f32| {
            lo = [lo[0].min(q[0] - r), lo[1].min(q[1] - r)];
            hi = [hi[0].max(q[0] + r), hi[1].max(q[1] + r)];
        };
        grow(cw, (BODY_R[0] + 20.0) * s);
        grow(hump, (HUMP[2] + 8.0) * s);
        for j in &rig.trunk[..NECK_JOINTS] {
            grow([j[0], j[1]], j[2] + 6.0 * s);
        }
        grow(skw, (SKULL_R + 30.0) * s);
        grow(m, 34.0 * s);
        for l in &rig.legs {
            grow([l[0], l[1]], 24.0 * s);
            grow([l[2], l[3]], 26.0 * s);
        }
        for j in self.tail {
            grow(j, 16.0 * s);
        }
        for n in &self.notes {
            grow(n.0, 24.0 * s);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        self.flyers.draw(particles);
        for gl in &self.globs {
            let t = gl.t;
            let p = [gl.p0[0] + gl.v0[0] * t, gl.p0[1] + gl.v0[1] * t + 0.5 * GRAVITY * s * t * t];
            particles.push(Particle { x: p[0], y: p[1], v: gl.v, size: 4.2 * s.max(0.7) });
        }
    }

    fn eaten(&self) -> u64 {
        self.eaten.saturating_sub(self.spat)
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }

    fn status(&self) -> String {
        format!("camel {:?} spit {:?}, munched {}, spat {} ({} spits), pets {}", self.state, self.spit, self.eaten, self.spat, self.spits, self.pets)
    }

    fn name(&self) -> &'static str {
        "camel"
    }

    fn hurry(&mut self) {
        self.hurry = true;
    }

    fn drops(&mut self) -> Vec<(f32, f32, u32)> {
        let mut d = self.flyers.take_drops();
        self.spat += self.drops.len() as u64;
        d.append(&mut self.drops);
        d
    }

    fn hitbox(&self) -> Option<[f32; 4]> {
        (self.state != State::Gone).then_some(self.hit)
    }

    fn pet(&mut self, at: (f32, f32), held: bool) {
        if self.state == State::Gone {
            return;
        }
        let p = [at.0, at.1];
        self.look_at = Some(p);
        self.look_t = self.t;
        if !held {
            self.pets += 1;
        }
        // First click: the spit. Held, or again during the cooldown: content.
        if !held && self.spit == Spit::None && self.t >= self.spit_ready_at && self.may_spit_now() && self.want_spit(p) {
            return;
        }
        if self.spit == Spit::None || self.spit == Spit::Recover {
            if self.content <= 0.0 {
                self.note_acc = 1.0;
            }
            self.content = self.content.max(0.0) + if held { 0.3 } else { 1.3 };
            self.content = self.content.min(2.4);
            self.lean_dir = if (at.0 - self.x) * self.facing >= 0.0 { 1.0 } else { -1.0 };
        }
    }

    fn look(&mut self, at: Option<(f32, f32)>) {
        if let Some(p) = at {
            self.look_at = Some([p.0, p.1]);
            self.look_t = self.t;
        }
    }

    fn foot_width(&self) -> f32 {
        24.0 * self.s
    }

    fn feet(&self) -> Vec<[f32; 2]> {
        self.feet_world().to_vec()
    }

    fn pets(&self) -> u32 {
        self.pets
    }
}
