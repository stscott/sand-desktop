//! The giant anteater: a predator for the ant colony. It ambles in nose-down, sniffing along
//! the sand in a zig-zag (snout twitching, little dust puffs, plume tail swishing), finds the
//! colony entrance ("!": eyes wide, tail puffed), rips the mound open with its big claws (sand
//! flies, and some of it pours down the shaft so the top of the tunnels caves in), then jams
//! its snout down the hole. Its long pink tongue darts along the tunnels and the ants vanish
//! one gulp at a time while the rest flee up and out and scatter over the sand. Having eaten
//! its share (never all of them), it pulls its snout out, licks its lips, burps a puff of
//! sand, and waddles off with a satisfied tail flop. The survivors come back and dig the
//! tunnels out again.
//!
//! Clicking it makes it rear up on its hind legs, claws spread in the classic threat hug, then
//! drop back down and carry on.
//!
//! It only visits a colony of at least [`MIN_ANTS`] ants, and sees it through
//! [`Creature::ants`]. Rig in local pixels for a right-facing anteater standing on y = 0
//! (y down), scaled by `s`.

use super::{AntHunt, AntSight, Creature, Dangle, Env, Flyers, Particle, Rig, Spec, Suck, id_of, leg_joint};
use crate::config::{Config, Palette};
use crate::grid::Rng;
use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::PI;

pub const SPEC: Spec = Spec {
    name: "anteater",
    wgsl: include_str!("anteater.wgsl"),
    surprise: true,
    default_visits_per_hour: 3.0,
    spawn,
};

/// It only comes to a colony with at least this many ants.
pub const MIN_ANTS: usize = 8;

/// Config: `anteater_scale` (1 = about 400 px from snout to tail tip at 4K),
/// `anteater_appetite` (share of the colony it eats, 0.5 = about half, give or take a tenth;
/// never all of them).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("anteater_scale", 1.0).clamp(0.4, 2.5);
    let appetite = cfg.num("anteater_appetite", 0.5).clamp(0.05, 0.9);
    Box::new(Anteater::new(env, scale, appetite, rng))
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
/// Overshooting ease (back-out).
fn back_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + t * t * (2.7 * t + 1.7)
}

/// Local units to pixels at scale 1 (the rig below is drawn about 1.4x too big).
const UNIT: f32 = 0.72;
// Local rig (right-facing, feet at y = 0).
const BODY: [f32; 4] = [0.0, -100.0, 100.0, 54.0];
const NECK: V2 = [78.0, -110.0];
const HEAD: V2 = [148.0, -86.0];
const HEAD_R: f32 = 24.0;
const SNOUT: f32 = 128.0;
const SNOUT_J: usize = 7;
const TAIL_J: usize = 5;
/// Pivot of body tilt (the hind hips: rearing up turns about them).
const PIVOT: V2 = [-55.0, -68.0];
/// Hips: far back, far front, near back, near front.
const HIPS: [V2; 4] = [[-62.0, -72.0], [50.0, -72.0], [-48.0, -66.0], [64.0, -66.0]];
/// Hip to paw along the leg (local), a little longer than standing height.
const LEG_LEN: f32 = 78.0;
const LEG_PHASE: [f32; 4] = [0.0, 0.5, 0.5, 0.0];
const STRIDE: f32 = 30.0;
const TAIL_BASE: V2 = [-92.0, -118.0];
/// Tail joints at rest (from the base, before the tail angle), and their radii.
const TAIL: [V2; TAIL_J] = [[-28.0, -4.0], [-72.0, -8.0], [-122.0, -6.0], [-170.0, 2.0], [-208.0, 12.0]];
const TAIL_R: [f32; TAIL_J] = [20.0, 34.0, 42.0, 40.0, 26.0];
const TONGUE: u32 = 0x00E8_7F95;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Walk,
    Sniff,
    Turn,
    Find,
    Dig,
    Insert,
    Hunt,
    Pull,
    Lick,
    Burp,
    Leave,
    Rear,
    Gone,
}

pub struct Anteater {
    s: f32,
    sc: f32,
    x: f32,
    root_y: f32,
    /// Facing: +1 right, -1 left; `turn` follows it (squashes the body through a turn).
    facing: f32,
    turn: f32,
    phase: f32,
    walk: f32,
    t: f32,
    state: State,
    state_t: f32,
    resume: State,
    /// Where to walk next (pixels); a reversal makes it turn around first.
    waypoints: Vec<f32>,
    /// The colony entrance (pixels: column centre, surface) once seen.
    entrance: Option<V2>,
    /// Shaft direction from the entrance (unit).
    shaft: V2,
    tunnels: HashSet<(i32, i32)>,
    ants_seen: Vec<(i32, i32)>,
    ants_at_start: usize,
    cell: f32,
    appetite: f32,
    want: u32,
    eaten: u32,
    misses: u32,
    hunt_t: f32,
    /// Snout depth in the hole (0..1).
    ins: f32,
    /// Tongue flick clock, its path (pixels, from the snout tip) and target (an ant cell).
    flick_t: f32,
    tongue: Vec<V2>,
    tongue_ext: f32,
    tongue_ant: Option<(i32, i32)>,
    bit: bool,
    pending_bite: Option<(i32, i32)>,
    gulp_t: f32,
    lick: f32,
    tail_puff: f32,
    tail_flop: f32,
    tilt: f32,
    exclaim: f32,
    wide: f32,
    blink: f32,
    next_blink: f32,
    strike_t: f32,
    pets: u32,
    hurry: bool,
    w_px: f32,
    recent: Vec<u32>,
    flyers: Flyers,
    extra_drops: Vec<(f32, f32, u32)>,
    collapse_i: usize,
    hit: [f32; 4],
    /// Snout joints as of the last update (draw and the hunt hook have no Env).
    sj: [V2; SNOUT_J],
    /// Plume tail physics and its joints (world) for this frame.
    tail_dangle: Dangle<TAIL_J>,
    tj: [V2; TAIL_J],
}

impl Anteater {
    pub fn new(env: &Env, scale: f32, appetite: f32, rng: &mut Rng) -> Anteater {
        let s = scale * UNIT;
        let facing = if rng.f() < 0.5 { 1.0 } else { -1.0 };
        let x = if facing > 0.0 { -260.0 * s } else { env.w_px + 260.0 * s };
        let mut a = Anteater {
            s,
            sc: scale,
            x,
            root_y: env.ground(x.clamp(0.0, env.w_px - 1.0)),
            facing,
            turn: facing,
            phase: rng.f(),
            walk: 1.0,
            t: 0.0,
            state: State::Walk,
            state_t: 0.0,
            resume: State::Walk,
            waypoints: vec![env.w_px * 0.5],
            entrance: None,
            shaft: [0.0, 1.0],
            tunnels: HashSet::new(),
            ants_seen: Vec::new(),
            ants_at_start: 0,
            cell: env.cell,
            appetite: (appetite + (rng.f() - 0.5) * 0.2).clamp(0.05, 0.95),
            want: 1,
            eaten: 0,
            misses: 0,
            hunt_t: 0.0,
            ins: 0.0,
            flick_t: 0.0,
            tongue: Vec::new(),
            tongue_ext: 0.0,
            tongue_ant: None,
            bit: false,
            pending_bite: None,
            gulp_t: 1.0,
            lick: 0.0,
            tail_puff: 0.0,
            tail_flop: 0.0,
            tilt: 0.0,
            exclaim: 0.0,
            wide: 0.0,
            blink: 0.0,
            next_blink: 1.5,
            strike_t: 0.0,
            pets: 0,
            hurry: false,
            w_px: env.w_px,
            recent: Vec::new(),
            flyers: Flyers::default(),
            extra_drops: Vec::new(),
            collapse_i: 0,
            hit: [0.0; 4],
            sj: [[0.0; 2]; SNOUT_J],
            tail_dangle: Dangle::default(),
            tj: [[0.0; 2]; TAIL_J],
        };
        a.tj = a.tail_rest().1;
        a.update_hit();
        a
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    fn bob(&self) -> f32 {
        let waddle = if self.state == State::Leave { 2.2 } else { 1.0 };
        let gait = -(2.0 * PI * self.phase).sin().abs() * 4.0 * self.walk * waddle;
        let hop = if self.state == State::Find && self.state_t > 0.5 { -14.0 * (((self.state_t - 0.5) / 0.3).clamp(0.0, 1.0) * PI).sin() } else { 0.0 };
        let crouch = match self.state {
            State::Dig => 6.0,
            State::Insert | State::Hunt => 8.0 * self.ins,
            _ => 0.0,
        };
        gait + hop + crouch
    }

    /// Body-local point (tilts with the body) to world pixels.
    fn world(&self, l: V2) -> V2 {
        let q = add(rot(sub(l, PIVOT), self.tilt), PIVOT);
        self.flat(q)
    }

    /// Local point (no tilt) to world pixels; a turn squashes it horizontally.
    fn flat(&self, q: V2) -> V2 {
        let k = if self.turn.abs() < 0.25 { 0.25 * self.turn.signum() } else { self.turn };
        [self.x + q[0] * self.s * k, self.root_y + (q[1] + self.bob()) * self.s]
    }

    /// Paws (world): a slow amble; front claws rip in turn while digging; spread when rearing.
    fn paws(&self) -> [V2; 4] {
        let (s, f) = (self.s, self.facing);
        let mut out = [[0.0; 2]; 4];
        for (i, hip) in HIPS.iter().enumerate() {
            let a = 2.0 * PI * (self.phase + LEG_PHASE[i]);
            let mut foot = [hip[0] + a.sin() * 14.0 * self.walk, -(a.cos().max(0.0)) * 10.0 * self.walk];
            let front = i % 2 == 1;
            if front && self.state == State::Dig {
                let ph = (self.strike_t + if i == 1 { 0.5 } else { 0.0 }).fract();
                let up = [hip[0] + 34.0, -46.0];
                let down = [hip[0] + 62.0, 2.0];
                foot = if ph < 0.6 { lerp(down, up, smooth(ph / 0.6)) } else { lerp(up, down, ((ph - 0.6) / 0.15).min(1.0)) };
            }
            // Hind feet stay planted (rearing turns about them).
            let mut fw = if front { self.world(foot) } else { self.flat(foot) };
            if self.state == State::Rear && front {
                // Arms out wide: the threat hug.
                let hw = self.world(*hip);
                let up = smooth(self.state_t / 0.35) * (1.0 - smooth((self.state_t - 1.35) / 0.35));
                let spread = if i == 1 { [34.0, -112.0] } else { [64.0, -30.0] };
                let wob = 5.0 * (self.t * 12.0 + i as f32 * 2.0).sin();
                let arm = add(hw, [f * spread[0] * s, (spread[1] + wob) * s]);
                fw = lerp(fw, arm, up);
            } else {
                // Never below the sand line (tilted with the body for the front feet).
                let gl = if front { self.world([foot[0], 0.0])[1] } else { self.root_y + self.bob() * s };
                fw[1] = fw[1].min(gl + 2.0 * s);
            }
            out[i] = fw;
        }
        out
    }

    /// Head centre (world).
    fn head(&self) -> V2 {
        let st = self.state_t;
        let s = self.s;
        let f = self.facing;
        if let (Some(e), State::Insert | State::Hunt | State::Pull) = (self.entrance, self.state) {
            // Down over the hole; it pumps with the tongue and nods with each gulp.
            let base = self.world(HEAD);
            let pump = if self.state == State::Hunt { 2.5 * (self.flick_t * 2.0 * PI / 0.33).sin() } else { 0.0 };
            let nod = 5.0 * (self.gulp_t.min(1.0) * PI).sin() * (self.gulp_t < 1.0) as i32 as f32;
            let over = [e[0] - f * 50.0 * s, e[1] - (40.0 - 10.0 * self.ins - pump - nod) * s];
            return lerp(base, over, smooth(self.ins * 2.5).max(if self.state == State::Pull { 1.0 - st / 0.5 } else { 0.0 }));
        }
        let mut l = HEAD;
        match self.state {
            State::Walk | State::Sniff | State::Turn => l[1] += 10.0 + 3.0 * (self.t * 7.0).sin(),
            State::Find => {
                if st < 0.5 {
                    l[1] += 14.0 + 3.0 * (self.t * 30.0).sin();
                } else {
                    l = add(l, mul([-6.0, -18.0], back_out((st - 0.5) / 0.25)));
                }
            }
            State::Dig => l = add(l, [-6.0, 4.0 + 3.0 * (self.strike_t * 2.0 * PI).sin()]),
            State::Burp => {
                let swell = smooth(st / 0.4);
                let jerk = if st > 0.45 { (1.0 - (st - 0.45) / 0.4).max(0.0) } else { 0.0 };
                l = add(l, [-8.0 * swell + 6.0 * jerk, -4.0 * swell - 14.0 * jerk]);
                if st > 0.45 {
                    l[0] += 8.0 * (1.0 - jerk);
                }
            }
            State::Leave => l[1] += 4.0,
            _ => {}
        }
        self.world(l)
    }

    /// Snout angle below the facing direction (rad) outside the hole.
    fn snout_angle(&self, head: V2, env_ground: impl Fn(f32) -> f32) -> f32 {
        let st = self.state_t;
        let s = self.s;
        let sniff = || {
            let tip_x = head[0] + self.facing * SNOUT * s * 0.9;
            let gy = env_ground(tip_x) - 4.0 * s;
            ((gy - head[1]) / (SNOUT * s)).clamp(-0.5, 0.95).asin() + 0.035 * (self.t * 26.0).sin()
        };
        let a = match self.state {
            State::Walk | State::Sniff | State::Turn => sniff(),
            State::Find => {
                if st < 0.5 { sniff() + 0.06 * (self.t * 40.0).sin() } else { -0.15 - 0.15 * (1.0 - smooth((st - 0.5) / 0.4)) }
            }
            State::Dig => 0.75,
            State::Lick => 0.22,
            State::Burp => {
                if st < 0.45 { 0.25 - 0.2 * smooth(st / 0.4) } else { -0.35 + 0.5 * smooth((st - 0.45) / 0.5) }
            }
            State::Leave => 0.35 + 0.05 * (self.t * 5.0).sin(),
            State::Rear => 0.5,
            _ => 0.3,
        };
        a + self.tilt
    }

    /// Snout joints (world): from the face out to the tip, or down the hole.
    fn snout(&self, env_ground: impl Fn(f32) -> f32) -> [V2; SNOUT_J] {
        let s = self.s;
        let f = self.facing;
        let h = self.head();
        let mut j = [[0.0; 2]; SNOUT_J];
        let a = self.snout_angle(h, &env_ground);
        let base = add(h, [f * 10.0 * s, 4.0 * s]);
        for (i, p) in j.iter_mut().enumerate() {
            let t = i as f32 / (SNOUT_J - 1) as f32;
            let ang = a + 0.12 * t;
            *p = add(base, mul([f * ang.cos(), ang.sin()], SNOUT * s * t));
        }
        if let (Some(e), true) = (self.entrance, self.ins > 0.0) {
            // Down the hole: face -> entrance -> along the shaft.
            let top = [e[0], env_ground(e[0])];
            let depth = 72.0 * s * self.ins;
            let bottom = add(top, mul(self.shaft, depth));
            let l1 = len(sub(top, base)).max(1.0);
            let total = l1 + depth;
            let k = smooth(self.ins * 3.0);
            for (i, p) in j.iter_mut().enumerate() {
                let d = total * i as f32 / (SNOUT_J - 1) as f32;
                let q = if d <= l1 { lerp(base, top, d / l1) } else { lerp(top, bottom, (d - l1) / depth.max(1e-3)) };
                *p = lerp(*p, q, k);
            }
        }
        j
    }

    /// The tail's posed joints (world): the muscle's target before gravity and lag.
    fn tail_rest(&self) -> (V2, [V2; TAIL_J]) {
        let st = self.state_t;
        let base = self.world(TAIL_BASE);
        let swish = match self.state {
            State::Walk | State::Sniff | State::Turn | State::Leave => 0.14,
            State::Hunt => 0.2,
            State::Rear => 0.03,
            _ => 0.07,
        };
        let speed = if self.state == State::Hunt { 7.0 } else { 3.2 };
        let mut a0 = 0.08 + self.tail_puff * 0.35 + self.tail_flop * 1.25;
        if self.state == State::Rear {
            // A prop on the ground.
            a0 = 0.5 * smooth(st / 0.3).min(1.0 - smooth((st - 1.35) / 0.35));
        }
        let puff = 1.0 + 0.3 * self.tail_puff;
        let mut j = [[0.0; 2]; TAIL_J];
        for (i, p) in j.iter_mut().enumerate() {
            let k = i as f32 + 1.0;
            let a = a0 + 0.06 * k + swish * (self.t * speed - k * 0.7).sin() * k * 0.45;
            let l = rot([TAIL[i][0] * puff.sqrt(), TAIL[i][1]], a + self.tilt);
            *p = add(base, [l[0] * self.s * self.facing, l[1] * self.s]);
        }
        (base, j)
    }

    /// The tail as drawn: the posed plume drooping and lagging through [`Dangle`].
    fn tail(&self) -> (V2, [V2; TAIL_J]) {
        (self.world(TAIL_BASE), self.tj)
    }

    fn step_tail(&mut self, dt: f32) {
        let (base, rest) = self.tail_rest();
        let mut off = [[0.0; 2]; TAIL_J];
        let mut prev = base;
        for i in 0..TAIL_J {
            off[i] = sub(rest[i], prev);
            prev = rest[i];
        }
        // Firmer when puffed or flopping on purpose; a prop on the ground while rearing.
        let firm = self.tail_puff.max(self.tail_flop).max(if self.state == State::Rear { 1.0 } else { 0.0 });
        let hold = 300.0 + 500.0 * firm;
        self.tj = self.tail_dangle.step(base, &off, hold, dt);
    }

    fn update_hit(&mut self) {
        let s = self.s;
        let h = self.head();
        let (_, tj) = self.tail();
        let pts = [
            self.world([BODY[0] - BODY[2], BODY[1] - BODY[3] - 6.0]),
            self.world([BODY[0] + BODY[2], BODY[1] + BODY[3]]),
            add(h, [-30.0 * s, -30.0 * s]),
            add(h, [30.0 * s, 30.0 * s]),
            tj[2],
            self.flat([HIPS[0][0], 0.0]),
            self.flat([HIPS[3][0], 0.0]),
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
        self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or_else(|| rng.grain())
    }

    fn dust(&mut self, at: V2, n: usize, up: f32, rng: &mut Rng) {
        for _ in 0..n {
            let a = PI * (1.05 + rng.f() * 0.9);
            let sp = (40.0 + rng.f() * 90.0) * self.sc * (1.0 + up);
            let v = self.grain(rng);
            self.flyers.dust(at, [a.cos() * sp, a.sin() * sp], v, 2.2 * self.sc.max(0.7));
        }
    }

    /// Plan the sniffing zig-zag to the entrance: past the spot, back, on, back, there.
    fn plan_route(&mut self, e: V2) {
        let f = self.facing;
        let sc = self.sc;
        let stand = e[0] - f * HEAD[0] * self.s;
        let w = self.w_px;
        let ok = |x: f32| x > 120.0 * sc && x < w - 120.0 * sc;
        let mut wp: Vec<f32> = [-430.0, -540.0, -200.0, -270.0].iter().map(|d| stand + f * d * sc).filter(|&x| ok(x)).collect();
        // Never start with a step backwards.
        while wp.first().is_some_and(|&x| (x - self.x) * f < 0.0) {
            wp.remove(0);
        }
        wp.push(stand);
        self.waypoints = wp;
    }

    fn leave(&mut self) {
        self.waypoints.clear();
        self.tongue.clear();
        self.ins = 0.0;
        let away = if self.x < self.w_px * 0.5 { -1.0 } else { 1.0 };
        if away != self.facing {
            self.facing = away;
        }
        self.set(State::Leave);
    }

    /// The tongue's next target: breadth-first along the tunnels from the snout tip to the
    /// nearest ant within reach, or (none in reach) a random spot down a tunnel.
    fn aim(&self, tip: V2, rng: &mut Rng) -> (Vec<V2>, Option<(i32, i32)>) {
        let c = self.cell;
        let tc = ((tip[0] / c) as i32, (tip[1] / c) as i32);
        let reach = (260.0 * self.sc) as u32;
        let ants: HashSet<(i32, i32)> = self.ants_seen.iter().copied().collect();
        let mut prev: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
        let mut dist: HashMap<(i32, i32), u32> = HashMap::new();
        let mut q = VecDeque::new();
        // Start from the snout tip and any tunnel near it (it pushed through loose sand).
        prev.insert(tc, tc);
        dist.insert(tc, 0);
        q.push_back(tc);
        let r = 10;
        for dy in -r..=r {
            for dx in -r..=r {
                let n = (tc.0 + dx, tc.1 + dy);
                if dx * dx + dy * dy <= r * r && self.tunnels.contains(&n) && !prev.contains_key(&n) {
                    prev.insert(n, tc);
                    dist.insert(n, ((dx * dx + dy * dy) as f32).sqrt() as u32);
                    q.push_back(n);
                }
            }
        }
        let mut found = None;
        let mut far = Vec::new();
        while let Some(p) = q.pop_front() {
            let d = dist[&p];
            if ants.contains(&p) || ants.contains(&(p.0, p.1 - 1)) {
                found = Some(p);
                break;
            }
            if d > 30 && rng.next() % 16 == 0 {
                far.push(p);
            }
            if d >= reach {
                continue;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let n = (p.0 + dx, p.1 + dy);
                if self.tunnels.contains(&n) && !prev.contains_key(&n) {
                    prev.insert(n, p);
                    dist.insert(n, d + 1);
                    q.push_back(n);
                }
            }
        }
        if found.is_none() {
            // No open tunnel leads to one: the tongue worms through the loose sand to the
            // nearest buried ant, or whips up out of the hole at one on the surface nearby.
            let ey = self.entrance.map_or(tc.1, |e| (e[1] / c) as i32);
            let ec = self.entrance.map_or(tc, |e| ((e[0] / c) as i32, ey));
            let reach = 80.0 * self.sc;
            let close = self
                .ants_seen
                .iter()
                .map(|a| {
                    let under = a.1 > ey + 3;
                    let from = if under { tc } else { ec };
                    (a, under, ((a.0 - from.0).pow(2) + (a.1 - from.1).pow(2)) as f32)
                })
                .filter(|(_, _, d)| *d < reach * reach)
                .min_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((a, under, _)) = close {
                let to = [(a.0 as f32 + 0.5) * c, (a.1 as f32 + 0.5) * c];
                if under {
                    let mid = add(lerp(tip, to, 0.5), [(rng.f() - 0.5) * 8.0 * c, 0.0]);
                    return (vec![tip, mid, to], Some(*a));
                }
                // Out of the hole, a little arc over the sand, down on the ant.
                let top = self.entrance.unwrap_or(tip);
                let mid = add(lerp(top, to, 0.5), [0.0, -(6.0 + 0.12 * len(sub(to, top)) / c) * c]);
                return (vec![tip, top, mid, to], Some(*a));
            }
        }
        let target = found.or_else(|| if far.is_empty() { None } else { Some(far[rng.next() as usize % far.len()]) });
        let Some(mut cur) = target else { return (Vec::new(), None) };
        let mut cells = vec![cur];
        while prev[&cur] != cur {
            cur = prev[&cur];
            cells.push(cur);
        }
        cells.reverse();
        let mut pts = vec![tip];
        // Every other cell is plenty (they are 2 px).
        for (i, p) in cells.iter().enumerate() {
            if i % 2 == 0 || i == cells.len() - 1 {
                pts.push([(p.0 as f32 + 0.5) * c, (p.1 as f32 + 0.5) * c]);
            }
        }
        (pts, found)
    }

    /// Tongue points drawn this frame (along the path, up to the extension).
    fn tongue_points(&self, out: &mut Vec<Particle>) {
        let size = (2.4 * self.sc).max(1.6);
        let step = size * 0.9;
        let total: f32 = self.tongue.windows(2).map(|w| len(sub(w[1], w[0]))).sum();
        let mut left = total * self.tongue_ext;
        for w in self.tongue.windows(2) {
            let l = len(sub(w[1], w[0]));
            let n = ((l.min(left)) / step).ceil() as usize;
            for k in 0..n {
                let p = lerp(w[0], w[1], (k as f32 * step / l.max(1e-3)).min(1.0));
                out.push(Particle { x: p[0], y: p[1], v: TONGUE, size });
            }
            left -= l;
            if left <= 0.0 {
                break;
            }
        }
    }
}

impl Creature for Anteater {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        let sc = self.sc;
        self.t += dt;
        self.state_t += dt;
        self.w_px = env.w_px;
        self.cell = env.cell;
        let st = self.state_t;
        if self.hurry && !matches!(self.state, State::Leave | State::Gone | State::Pull | State::Turn) {
            if matches!(self.state, State::Insert | State::Hunt) {
                self.set(State::Pull);
            } else {
                self.leave();
            }
        }
        let mut suck = None;
        let moving = matches!(self.state, State::Walk | State::Leave);
        self.walk = approach(self.walk, moving as i32 as f32, dt * 5.0);
        let ground = |x: f32| env.ground(x.clamp(0.0, env.w_px - 1.0));
        match self.state {
            State::Walk | State::Leave => {
                let goal = if self.state == State::Leave {
                    self.x + self.facing * 1e6
                } else {
                    *self.waypoints.first().unwrap_or(&self.x)
                };
                let dir = (goal - self.x).signum();
                if self.state == State::Walk && dir != self.facing && (goal - self.x).abs() > 1.0 {
                    self.facing = dir;
                    self.set(State::Turn);
                } else {
                    let sp = match self.state {
                        State::Leave if self.hurry => 700.0,
                        State::Leave => 280.0,
                        // Trot in from the edge; amble while sniffing near the colony.
                        _ if self.entrance.is_none_or(|e| (e[0] - self.x).abs() > 900.0 * sc) => 400.0,
                        _ => 210.0,
                    } * sc;
                    let step = (sp * dt).min((goal - self.x).abs());
                    self.x += step * dir;
                    self.phase += step / (STRIDE * s * 2.0);
                    if self.state == State::Walk && (self.t * 4.0).fract() < dt * 4.0 {
                        let tip = self.snout(ground)[SNOUT_J - 1];
                        self.dust([tip[0], ground(tip[0])], 2, 0.0, rng);
                    }
                    if self.state == State::Leave {
                        // A satisfied flop every so often.
                        let k = (self.state_t * 0.8).fract();
                        self.tail_flop = (k / 0.25).min(1.0) * (1.0 - smooth((k - 0.35) / 0.25)) * if k > 0.35 { 1.0 + 0.25 * ((k - 0.35) * 30.0).sin() * (1.0 - (k - 0.35) / 0.65) } else { 1.0 };
                        if self.x < -350.0 * s || self.x > env.w_px + 350.0 * s {
                            eprintln!("sand-desktop: anteater visit: ate {} ants (wanted {}), petted {} times", self.eaten, self.want, self.pets);
                            self.set(State::Gone);
                        }
                    } else if (goal - self.x).abs() < 1.0 {
                        self.waypoints.remove(0);
                        if self.waypoints.is_empty() {
                            if self.entrance.is_some() {
                                self.set(State::Find);
                            } else {
                                // Nothing here after all.
                                self.leave();
                            }
                        } else {
                            self.set(State::Sniff);
                        }
                    }
                }
            }
            State::Turn => {
                self.turn = approach(self.turn, self.facing, dt / 0.32 * 2.0);
                if self.turn == self.facing {
                    self.set(if self.hurry { State::Leave } else { State::Walk });
                }
            }
            State::Sniff => {
                if (st * 6.0).fract() < dt * 6.0 {
                    let tip = self.snout(ground)[SNOUT_J - 1];
                    self.dust([tip[0], ground(tip[0])], 3, 0.0, rng);
                }
                if st > 0.45 {
                    self.set(State::Walk);
                }
            }
            State::Find => {
                if st < 0.5 && (st * 8.0).fract() < dt * 8.0 {
                    let tip = self.snout(ground)[SNOUT_J - 1];
                    self.dust([tip[0], ground(tip[0])], 3, 0.0, rng);
                }
                if st > 0.5 {
                    self.exclaim = back_out((st - 0.5) / 0.25) * (1.0 - smooth((st - 1.25) / 0.2));
                    self.wide = approach(self.wide, 1.0, dt * 10.0);
                    self.tail_puff = approach(self.tail_puff, 1.0, dt * 8.0);
                }
                if st > 1.45 {
                    self.exclaim = 0.0;
                    self.set(State::Dig);
                }
            }
            State::Dig => {
                self.wide = approach(self.wide, 0.3, dt * 2.0);
                self.tail_puff = approach(self.tail_puff, 0.3, dt);
                let prev = self.strike_t;
                self.strike_t += dt * 3.6;
                // Each claw strike (twice per cycle: left, right) bites into the mound.
                if (prev * 2.0).floor() != (self.strike_t * 2.0).floor() {
                    if let Some(e) = self.entrance {
                        let x = e[0] - self.facing * 14.0 * s + (rng.f() - 0.5) * 24.0 * s;
                        let gy = ground(x);
                        suck = Some(Suck { x: x / env.cell, y: (gy + 4.0 * s) / env.cell, r: 13.0 * sc / env.cell * 2.0, max: 80 });
                        self.dust([x, gy], 6, 0.5, rng);
                    }
                }
                if st > 2.6 {
                    self.set(State::Insert);
                    self.ants_at_start = self.ants_seen.len();
                    let n = self.ants_at_start as f32;
                    self.want = ((n * self.appetite).round() as u32).clamp(1, (self.ants_at_start.saturating_sub(2)).max(1) as u32);
                    if let Some(e) = self.entrance {
                        self.dust([e[0], ground(e[0])], 10, 0.3, rng);
                    }
                }
            }
            State::Insert => {
                self.ins = approach(self.ins, 1.0, dt / 0.6);
                self.wide = approach(self.wide, 0.0, dt * 3.0);
                if (st * 9.0).fract() < dt * 9.0 {
                    if let Some(e) = self.entrance {
                        self.dust([e[0], ground(e[0])], 2, 0.0, rng);
                    }
                }
                if self.ins >= 1.0 {
                    self.set(State::Hunt);
                    self.flick_t = 0.0;
                    self.tongue.clear();
                }
            }
            State::Hunt => {
                self.hunt_t += dt;
                let prev = self.flick_t;
                self.flick_t += dt;
                const OUT: f32 = 0.09;
                const BACK: f32 = 0.21;
                const CYCLE: f32 = 0.33;
                if prev == 0.0 || self.flick_t >= CYCLE {
                    self.flick_t = if prev == 0.0 { 1e-4 } else { self.flick_t - CYCLE };
                    // Reset by every gulp (in `ants`).
                    if prev != 0.0 {
                        self.misses += 1;
                    }
                    let tip = self.snout(ground)[SNOUT_J - 1];
                    let (mut path, ant) = self.aim(tip, rng);
                    if path.is_empty() {
                        // Nothing open down there: a flick into the loose sand anyway.
                        path = vec![tip, add(tip, mul(self.shaft, (30.0 + 30.0 * rng.f()) * s))];
                    }
                    self.tongue = path;
                    self.tongue_ant = ant;
                    self.bit = false;
                }
                let k = self.flick_t;
                self.tongue_ext = if k < OUT { smooth(k / OUT) } else if k < BACK { 1.0 - smooth((k - OUT - 0.03) / (BACK - OUT - 0.03)) } else { 0.0 };
                if k >= OUT && !self.bit {
                    self.bit = true;
                    self.pending_bite = self.tongue_ant;
                }
                if self.eaten >= self.want || self.misses >= 8 || self.hunt_t > 10.0 {
                    self.set(State::Pull);
                }
            }
            State::Pull => {
                self.tongue.clear();
                self.ins = approach(self.ins, 0.0, dt / 0.35);
                if self.ins <= 0.0 && st > 0.4 {
                    if let Some(e) = self.entrance {
                        self.dust([e[0], ground(e[0]) - 4.0 * s], 14, 0.6, rng);
                    }
                    if self.hurry {
                        self.leave();
                    } else {
                        self.set(State::Lick);
                    }
                }
            }
            State::Lick => {
                self.lick = st;
                if st > 1.5 {
                    self.lick = 0.0;
                    self.set(State::Burp);
                }
            }
            State::Burp => {
                if st >= 0.45 && st - dt < 0.45 {
                    let tip = self.snout(ground)[SNOUT_J - 1];
                    for _ in 0..14 {
                        let v = self.grain(rng);
                        let a = -0.6 + (rng.f() - 0.5) * 1.2;
                        let sp = (60.0 + rng.f() * 120.0) * sc;
                        self.flyers.dust(tip, [self.facing * a.cos() * sp, a.sin() * sp], v, 2.4 * sc.max(0.7));
                    }
                }
                if st > 0.45 {
                    self.tail_flop = ((st - 0.45) / 0.2).min(1.0) * (1.0 - smooth((st - 0.75) / 0.3));
                }
                if st > 1.15 {
                    self.leave();
                }
            }
            State::Rear => {
                let up = smooth(st / 0.35) * (1.0 - smooth((st - 1.35) / 0.35));
                self.tilt = -1.0 * up + 0.04 * (self.t * 9.0).sin() * up;
                self.wide = up;
                if st > 1.7 {
                    self.tilt = 0.0;
                    let f = self.flat([HIPS[3][0], 0.0]);
                    self.dust(f, 10, 0.2, rng);
                    let r = self.resume;
                    self.set(match r {
                        State::Insert | State::Hunt | State::Pull => State::Insert,
                        State::Turn => State::Walk,
                        r => r,
                    });
                }
            }
            State::Gone => {}
        }
        if self.state != State::Turn {
            self.turn = approach(self.turn, self.facing, dt * 6.0);
        }
        // Stand on the sand: hind feet planted, the body tips with the slope.
        let g0 = ground(self.x + HIPS[2][0] * s * self.facing);
        let g1 = ground(self.x + HIPS[3][0] * s * self.facing);
        let slope = ((g1 - g0) / ((HIPS[3][0] - HIPS[2][0]) * s)).atan().clamp(-0.35, 0.35);
        if self.state != State::Rear {
            let lean = match self.state {
                State::Dig => 0.08,
                State::Insert | State::Hunt => 0.14 * self.ins,
                State::Leave => 0.05 * (self.t * 5.5).sin(),
                _ => 0.0,
            };
            self.tilt = approach(self.tilt, lean + slope * 0.8, dt * 1.5);
        }
        if !matches!(self.state, State::Find | State::Dig) {
            self.tail_puff = approach(self.tail_puff, 0.0, dt * 0.8);
        }
        if !matches!(self.state, State::Leave | State::Burp) {
            self.tail_flop = approach(self.tail_flop, 0.0, dt * 3.0);
        }
        if !matches!(self.state, State::Find | State::Dig | State::Insert | State::Rear) {
            self.wide = approach(self.wide, 0.0, dt * 3.0);
        }
        if !matches!(self.state, State::Insert | State::Hunt | State::Pull | State::Rear) {
            self.ins = approach(self.ins, 0.0, dt * 3.0);
        }
        if self.state == State::Rear {
            self.ins = 0.0;
            self.tongue.clear();
        }
        self.gulp_t += dt / 0.35;
        self.root_y = approach(self.root_y, g0, 500.0 * sc * dt);
        // Blinks (contented squint while hunting).
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink = 1.0;
            self.next_blink = 1.5 + rng.f() * 2.5;
        }
        self.blink = approach(self.blink, 0.0, dt * 8.0);
        self.sj = self.snout(ground);
        let tip = self.sj[SNOUT_J - 1];
        self.flyers.update(dt, env, tip, 400.0 * sc, 900.0 * sc);
        self.step_tail(dt);
        self.update_hit();
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        let s = self.sc;
        for g in grains {
            if self.recent.len() < 128 {
                self.recent.push(g[2]);
            } else {
                let i = rng.next() as usize % 128;
                self.recent[i] = g[2];
            }
        }
        // Claws rip the mound: most of it flies back between the legs, some pours down the
        // shaft (the top of the tunnels caves in).
        let Some(e) = self.entrance else { return };
        let ec = ((e[0] / cell) as i32, (e[1] / cell) as i32);
        let mut near: Vec<(i32, i32)> = self.tunnels.iter().filter(|c| (c.0 - ec.0).abs() < 14 && c.1 - ec.1 < 36).copied().collect();
        near.sort_by_key(|c| (c.0 - ec.0).abs() + (c.1 - ec.1).abs() * 2);
        for (i, g) in grains.iter().enumerate() {
            if i % 3 == 0 && !near.is_empty() {
                let c = near[self.collapse_i % near.len()];
                self.collapse_i += 1;
                self.extra_drops.push(((c.0 as f32 + 0.5) * cell, (c.1 as f32 + 0.5) * cell, g[2]));
            } else {
                let pos = [(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell - 4.0 * s];
                // Low and flat, under the belly and out behind.
                let vel = [-self.facing * (280.0 + rng.f() * 380.0) * s, -(60.0 + rng.f() * 170.0) * s];
                self.flyers.throw(pos, vel, g[2], 3.0 * s.max(0.7));
            }
        }
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        let f = self.facing;
        rig.on = id_of("anteater");
        let b = self.world([BODY[0], BODY[1]]);
        let swell = if self.state == State::Burp { 1.0 + 0.06 * smooth(self.state_t / 0.4) * (1.0 - smooth((self.state_t - 0.45) / 0.15)) } else { 1.0 };
        let k = if self.turn.abs() < 0.25 { 0.25 } else { self.turn.abs() };
        rig.body = [b[0], b[1], BODY[2] * s * k, BODY[3] * s * swell];
        let fs = if self.turn.abs() < 0.25 { 0.25 * self.turn.signum() } else { self.turn };
        let squint = match self.state {
            State::Lick => 0.85,
            State::Hunt => 0.45,
            State::Burp if self.state_t > 0.4 && self.state_t < 0.8 => 1.0,
            _ => 0.0,
        };
        rig.misc = [self.tilt * f, fs, self.blink.max(squint), 2.2];
        let h = self.head();
        rig.head = [h[0], h[1], HEAD_R * s, self.wide];
        let nb = self.world(NECK);
        rig.cheek = [nb[0], nb[1], 34.0 * s, if self.gulp_t < 1.0 { 1.0 - self.gulp_t } else { -1.0 }];
        let sj = self.sj;
        for (i, p) in sj.iter().enumerate() {
            let t = i as f32 / (SNOUT_J - 1) as f32;
            rig.trunk[i] = [p[0], p[1], (15.0 - 10.0 * t) * s, 0.0];
        }
        let (tb, tj) = self.tail();
        rig.tail = [tb[0], tb[1], self.tail_puff, 0.0];
        let puff = 1.0 + 0.3 * self.tail_puff;
        for (i, p) in tj.iter().enumerate() {
            rig.trunk[SNOUT_J + i] = [p[0], p[1], TAIL_R[i] * s * puff, 0.0];
        }
        rig.trunk[0][3] = (self.ins > 0.01) as i32 as f32;
        rig.trunk[1][3] = self.exclaim;
        let ex = add(h, [-f * 6.0 * s, -64.0 * s]);
        rig.trunk[2][3] = ex[0];
        rig.trunk[3][3] = ex[1];
        let claws = match self.state {
            State::Dig => 1.0,
            State::Rear => smooth(self.state_t / 0.3) * (1.0 - smooth((self.state_t - 1.35) / 0.3)),
            _ => 0.0,
        };
        rig.trunk[4][3] = claws;
        rig.trunk[5][3] = self.t % 64.0;
        let ear = self.world([HEAD[0] - 16.0, HEAD[1] - 20.0]);
        let ear = add(ear, sub(h, self.world(HEAD)));
        rig.ear = [ear[0], ear[1], 7.0 * s, 0.0];
        let eye = add(h, [f * 7.0 * s, -6.0 * s]);
        rig.eye = [eye[0], eye[1], 4.2 * s, 0.0];
        // Legs: hip to paw with a joint, front elbows forward, hind hocks back.
        let paws = self.paws();
        for (i, hip) in HIPS.iter().enumerate() {
            let hw = self.world(*hip);
            rig.legs[i] = [hw[0], hw[1], paws[i][0], paws[i][1]];
            let toward = if i % 2 == 1 { f } else { -f };
            rig.set_knee(i, leg_joint(hw, paws[i], LEG_LEN * s * 0.5, LEG_LEN * s * 0.5, toward));
        }
        rig.leg_r = [17.0 * s, 11.0 * s, 0.0, 0.0];
        // Coat: grey-brown, nudged toward the theme; black stripe, cream edges and legs.
        rig.body_col = mix3([0.52, 0.47, 0.42], pal.brown, 0.14);
        rig.dark_col = [0.06, 0.05, 0.05, 1.0];
        rig.ear_col = mix3([0.9, 0.86, 0.78], pal.yellow, 0.06);
        rig.tip_col = mix3([1.0, 0.86, 0.3], pal.accent, 0.25);
        // Bounding box.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        grow(b, BODY[2] * s + 12.0 * s);
        grow(h, HEAD_R * s + 20.0 * s);
        for p in &sj {
            grow(*p, 18.0 * s);
        }
        for (i, p) in tj.iter().enumerate() {
            grow(*p, TAIL_R[i] * s * puff * 1.7 + 8.0 * s);
        }
        for l in &rig.legs {
            grow([l[0], l[1]], 20.0 * s);
            grow([l[2], l[3]], 30.0 * s);
        }
        if self.exclaim > 0.01 {
            grow(ex, 40.0 * s);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        // Tongue: down the tunnels while hunting, or curling round the snout tip (licking).
        if self.state == State::Hunt && self.tongue_ext > 0.0 {
            self.tongue_points(particles);
        }
        if self.state == State::Lick {
            // Two big laps: out past the tip, up and back over the snout.
            let tip = sj[SNOUT_J - 1];
            let size = (2.4 * self.sc).max(1.6);
            let lap = (self.lick / 0.65).fract();
            let ext = (lap * PI).sin();
            if self.lick < 1.3 {
                let c = [tip, add(tip, [f * 50.0 * s, -10.0 * s]), add(tip, [f * 22.0 * s, -80.0 * s]), add(tip, [-f * 52.0 * s, -46.0 * s])];
                let n = (40.0 * ext) as usize;
                for i in 0..n {
                    let u = i as f32 / 40.0;
                    let a = lerp(lerp(c[0], c[1], u), lerp(c[1], c[2], u), u);
                    let b = lerp(lerp(c[1], c[2], u), lerp(c[2], c[3], u), u);
                    let p = lerp(a, b, u);
                    particles.push(Particle { x: p[0], y: p[1], v: TONGUE, size });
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
        format!("anteater {:?}, ate {} of {} ants, pets {}", self.state, self.eaten, self.want, self.pets)
    }

    fn name(&self) -> &'static str {
        "anteater"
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
        if held || matches!(self.state, State::Gone | State::Rear) {
            return;
        }
        self.pets += 1;
        self.resume = self.state;
        if matches!(self.state, State::Insert | State::Hunt | State::Pull) {
            let e = self.entrance.unwrap_or([self.x, self.root_y]);
            let mut rng = Rng::new((self.t * 1000.0) as u64 + self.pets as u64);
            self.dust(e, 10, 0.5, &mut rng);
        }
        self.set(State::Rear);
    }

    fn foot_width(&self) -> f32 {
        16.0 * self.s
    }

    fn feet(&self) -> Vec<[f32; 2]> {
        let paws = self.paws();
        // Front paws spread wide while rearing are in the air.
        if self.state == State::Rear { vec![paws[0], paws[2]] } else { paws.to_vec() }
    }

    fn pets(&self) -> u32 {
        self.pets
    }

    fn ants(&mut self, seen: &AntSight) -> AntHunt {
        let c = seen.cell;
        let e = [(seen.entrance.0 as f32 + 0.5) * c, seen.entrance.1 as f32 * c];
        if self.entrance.is_none() {
            // First sight of the colony: come in from the nearer side, if there is room to
            // stand there.
            let need = (HEAD[0] + BODY[2] + 230.0) * self.s;
            let near = if e[0] < self.w_px * 0.5 { 1.0 } else { -1.0 };
            let f = if e[0] < need { -1.0 } else if e[0] > self.w_px - need { 1.0 } else { near };
            let off = self.x < 0.0 || self.x > self.w_px;
            if f != self.facing && off {
                self.facing = f;
                self.turn = f;
                self.x = if f > 0.0 { -260.0 * self.s } else { self.w_px + 260.0 * self.s };
            }
            self.entrance = Some(e);
            if self.state == State::Walk {
                self.plan_route(e);
            }
        } else if let Some(old) = self.entrance.as_mut() {
            // The column stays; its surface may move.
            old[1] = e[1];
        }
        self.tunnels = seen.tunnels.iter().copied().collect();
        self.ants_seen = seen.ants.clone();
        if seen.eaten > 0 {
            self.eaten += seen.eaten;
            self.gulp_t = 0.0;
            self.misses = 0;
        }
        // The shaft: where the tunnels go down from the entrance.
        let (ex, ey) = seen.entrance;
        let mut acc = [0.0f32; 2];
        let mut n = 0;
        for &(x, y) in &seen.tunnels {
            if y > ey + 10 && y < ey + 34 && (x - ex).abs() < 22 {
                acc = add(acc, [x as f32 - ex as f32, y as f32 - ey as f32]);
                n += 1;
            }
        }
        if n > 0 {
            let d = mul(acc, 1.0 / len(acc).max(1e-3));
            self.shaft = if d[1] > 0.5 { d } else { [0.0, 1.0] };
        }
        let mut hunt = AntHunt::default();
        if matches!(self.state, State::Insert | State::Hunt) {
            let tip = self.sj[SNOUT_J - 1];
            hunt.scare = Some((tip[0] / c, tip[1] / c));
        }
        if let Some(b) = self.pending_bite.take() {
            // The ant may have moved a step or two since it was aimed at.
            let near = seen.ants.iter().min_by_key(|a| (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)).filter(|a| (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2) < 144);
            let at = near.copied().unwrap_or(b);
            hunt.eat = Some((at.0 as f32, at.1 as f32, 3.0));
        }
        hunt
    }

    fn hunts_ants(&self) -> bool {
        self.state != State::Gone
    }
}
