//! The cat: struts in on a confident catwalk (tail up in a question mark), notices the sand
//! and freezes (eyes go huge, pupils dilate, tail puffs), sniffs it, turns in a circle once or
//! twice, digs a little hole with its front paws (sand flicks back between its legs), then
//! squats over it with a deadpan, half-lidded stare at you and holds it, and leaves a small
//! cartoon poop (1-3 nuggets, a couple of faint stink lines).
//! Then it turns round and buries it in an absurd frenzy: rapid back-leg kicks that throw big
//! arcs of sand far across the screen. A final sniff, and it stalks off with its tail straight
//! up and a little prance. It moves sand around and eats nothing.
//!
//! Petting: it ignores you completely (blank stare, one ear flicks). Held or repeated petting
//! earns one slow blink and a slight lean into your hand, then it carries on. Its eyes follow
//! the pointer.
//!
//! The rig is defined in local pixels for a right-facing cat standing on y = 0 (y down),
//! scaled by `scale`; `fx` is the body's displayed facing. Turns are walked round toward the
//! viewer: `yaw_b`/`yaw_h` (body and head yaw, 0 = side-on, π/2 = face-on) swing the head
//! round ahead of the body, which foreshortens (`fx` = facing × cos yaw) on a small forward arc,
//! while the face features are placed on the head by azimuth so they stay coherent throughout.

use super::{Creature, Dangle, Env, Flyers, ObjectKind, Particle, Rig, Spec, Suck, TRUNK_JOINTS, WorldObject, id_of, leg_joint, tilt};
use crate::config::{Config, Palette};
use crate::grid::Rng;
use std::f32::consts::PI;

pub const SPEC: Spec = Spec { name: "cat", wgsl: include_str!("cat.wgsl"), surprise: true, default_visits_per_hour: 6.0, spawn };

/// Config: `cat_scale` (1 = about 210 px nose to rump at 4K), `cat_kick` (grains per bury
/// kick), `cat_circles` (0 = one or two at random).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("cat_scale", 1.1).clamp(0.4, 3.0);
    let kick = cfg.num("cat_kick", 70.0).clamp(0.0, 400.0) as u32;
    let circles = cfg.num("cat_circles", 0.0).clamp(0.0, 3.0) as u32;
    Box::new(Cat::new(env, scale, kick, circles, rng))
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
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

/// Body pose (local): haunch and chest centres, head centre, head tilt (radians, + = chin down).
#[derive(Clone, Copy)]
struct Pose {
    haunch: V2,
    chest: V2,
    head: V2,
    tilt: f32,
}

impl Pose {
    fn blend(&self, o: &Pose, k: f32) -> Pose {
        Pose { haunch: lerp(self.haunch, o.haunch, k), chest: lerp(self.chest, o.chest, k), head: lerp(self.head, o.head, k), tilt: self.tilt + (o.tilt - self.tilt) * k }
    }
}

const WALK: Pose = Pose { haunch: [-42.0, -74.0], chest: [42.0, -74.0], head: [82.0, -104.0], tilt: 0.05 };
const ALERT: Pose = Pose { haunch: [-42.0, -76.0], chest: [40.0, -82.0], head: [74.0, -124.0], tilt: -0.08 };
const SNIFF: Pose = Pose { haunch: [-42.0, -76.0], chest: [44.0, -62.0], head: [98.0, -44.0], tilt: 0.35 };
const DIG: Pose = Pose { haunch: [-44.0, -80.0], chest: [42.0, -60.0], head: [86.0, -76.0], tilt: 0.25 };
const SQUAT: Pose = Pose { haunch: [-34.0, -42.0], chest: [32.0, -88.0], head: [60.0, -132.0], tilt: -0.05 };
const BURY: Pose = Pose { haunch: [-44.0, -90.0], chest: [40.0, -56.0], head: [80.0, -70.0], tilt: 0.2 };
const PRANCE: Pose = Pose { haunch: [-42.0, -76.0], chest: [42.0, -82.0], head: [80.0, -118.0], tilt: -0.12 };

const HAUNCH_R: f32 = 34.0;
const CHEST_R: f32 = 28.0;
const HEAD_R: f32 = 31.0;
const TAIL_LEN: f32 = 132.0;
const STRIDE: f32 = 30.0;
/// Front leg length over standing height: nearly straight standing, folding as the paw lifts.
const FRONT_SLACK: f32 = 1.04;
/// Share of the front leg above its joint: short, so the joint sits close to the body.
const FRONT_UPPER: f32 = 0.35;
/// Lateral gait: far hind, far front, near hind, near front.
const LEG_PHASE: [f32; 4] = [0.0, 0.25, 0.5, 0.75];
const WALK_SPEED: f32 = 390.0;
/// The side-on head is drawn in 3/4 view: its yaw toward the viewer (radians).
const PHI0: f32 = 0.86;
/// Face features on the head, by azimuth: eyes (radius, ± spread), muzzle radius, ears and
/// whisker clumps (± spread).
const EYE_R: f32 = 30.0;
const EYE_SPREAD: f32 = 0.41;
const MUZZLE_R: f32 = 34.0;
const EAR_SPREAD: f32 = 0.9;
const WHISKER_SPREAD: f32 = 0.86;
/// How far the head leads the body in a turn (radians), the forward arc walked (local px), and
/// the near and far legs' sideways offset (seen as the body swings end-on).
const HEAD_LEAD: f32 = 0.6;
const TURN_ARC: f32 = 24.0;
const LEG_SIDE: f32 = 9.0;
/// How firmly the tail holds its pose against gravity and the body's moves (see `Dangle`);
/// puffed up it holds firmer.
const TAIL_HOLD: f32 = 1200.0;

/// Tail shape: base angle (from +x, right-facing; -π/2 is straight up), curl along it, tip
/// hook, sway amplitude and frequency, puff (fluffed up).
#[derive(Clone, Copy)]
struct Tail {
    a0: f32,
    curl: f32,
    hook: f32,
    wave: f32,
    freq: f32,
    puff: f32,
}

impl Tail {
    fn toward(&mut self, o: &Tail, k: f32) {
        self.a0 += (o.a0 - self.a0) * k;
        self.curl += (o.curl - self.curl) * k;
        self.hook += (o.hook - self.hook) * k;
        self.wave += (o.wave - self.wave) * k;
        self.freq += (o.freq - self.freq) * k;
        self.puff += (o.puff - self.puff) * k;
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Enter,
    Notice,
    Sniff,
    Circle,
    Dig,
    Squat,
    /// Turn its back on the hole.
    TurnAway,
    Bury,
    /// Turn back to inspect the work.
    TurnBack,
    FinalSniff,
    /// Turn away again, then leave.
    TurnOff,
    Exit,
    Gone,
}

pub struct Cat {
    s: f32,
    x: f32,
    root_y: f32,
    /// Ground slope under it (radians): the whole body tilts with the sand.
    slope: f32,
    /// Facing sign (+1 right; during a turn, the facing it started from), displayed body facing
    /// (foreshortens through 0 in turns), and the body and head yaw in a turn (radians).
    facing: f32,
    fx: f32,
    yaw_b: f32,
    yaw_h: f32,
    phase: f32,
    walk: f32,
    t: f32,
    state: State,
    state_t: f32,
    stand_x: f32,
    hole_x: f32,
    circles: u32,
    pose: Pose,
    tail: Tail,
    widen: f32,
    dilate: f32,
    smug: f32,
    blink: f32,
    next_blink: f32,
    ear_flick: f32,
    ear_twitch: f32,
    next_twitch: f32,
    head_turn: f32,
    sniff_tw: f32,
    dig_t: f32,
    kicks: u32,
    kick_grains: u32,
    moved: u64,
    look_at: Option<V2>,
    look_until: f32,
    stare_until: f32,
    pets: u32,
    pet_times: Vec<f32>,
    hold_from: Option<f32>,
    /// Slow blink and lean (seconds into it; < 0 = not happening), and when it may happen again.
    melt: f32,
    melt_dir: f32,
    melt_ok_at: f32,
    hurry: bool,
    w_px: f32,
    recent: Vec<u32>,
    flyers: Flyers,
    hit: [f32; 4],
    poop: Option<Poop>,
    /// The tail as it hangs and swings, and its joints after the root (world px).
    tail_dangle: Dangle<{ TRUNK_JOINTS - 1 }>,
    tail_j: [V2; TRUNK_JOINTS - 1],
}

/// The poop it leaves: registered as a world object, then buried by the kicks.
struct Poop {
    id: u32,
    x: f32,
    /// Where it lies (bottom, px) and the sand surface over it now.
    y: f32,
    ground: f32,
    n: u32,
    born: f32,
    registered: bool,
    buried: bool,
}

const MELT: f32 = 2.4;

impl Cat {
    pub fn new(env: &Env, scale: f32, kick_grains: u32, circles: u32, rng: &mut Rng) -> Cat {
        let s = scale;
        let margin = 360.0 * s;
        let (hx, _) = env.best_heap(margin, (env.w_px - margin).max(margin + 1.0));
        let facing = if hx < env.w_px * 0.5 { 1.0 } else { -1.0 };
        let x = if facing > 0.0 { -260.0 * s } else { env.w_px + 260.0 * s };
        let circles = if circles == 0 { 1 + (rng.f() < 0.5) as u32 } else { circles };
        let mut c = Cat {
            s,
            x,
            root_y: env.ground(x.clamp(0.0, env.w_px - 1.0)),
            slope: 0.0,
            facing,
            fx: facing,
            yaw_b: 0.0,
            yaw_h: 0.0,
            phase: rng.f(),
            walk: 1.0,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            stand_x: hx - facing * 80.0 * s,
            hole_x: hx,
            circles,
            pose: WALK,
            tail: Tail { a0: -1.75, curl: 1.3, hook: 1.2, wave: 0.2, freq: 2.0, puff: 0.0 },
            widen: 0.0,
            dilate: 0.2,
            smug: 0.0,
            blink: 0.0,
            next_blink: 2.5,
            ear_flick: 1.0,
            ear_twitch: 1.0,
            next_twitch: 3.0,
            head_turn: 0.0,
            sniff_tw: 0.0,
            dig_t: 0.0,
            kicks: 0,
            kick_grains,
            moved: 0,
            look_at: None,
            look_until: 0.0,
            stare_until: 0.0,
            pets: 0,
            pet_times: Vec::new(),
            hold_from: None,
            melt: -1.0,
            melt_dir: 1.0,
            melt_ok_at: 0.0,
            hurry: false,
            w_px: env.w_px,
            recent: Vec::new(),
            flyers: Flyers::default(),
            hit: [0.0; 4],
            poop: None,
            tail_dangle: Dangle::default(),
            tail_j: [[0.0; 2]; TRUNK_JOINTS - 1],
        };
        c.update_hit();
        let pose = c.tail_pose();
        c.tail_j = std::array::from_fn(|i| pose[i + 1]);
        c
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    fn leave(&mut self) {
        self.set(State::Exit);
    }

    /// Body bob (local px): catwalk shoulder roll, a prance on the way out, the squat sink.
    fn bob(&self) -> f32 {
        let w = (2.0 * PI * self.phase * 2.0).sin();
        match self.state {
            State::Exit => -(2.0 * PI * self.phase).sin().abs() * 11.0 * self.walk,
            State::Circle => -(2.0 * PI * self.phase * 2.0).sin().abs() * 4.0,
            State::Notice => {
                // A tiny startled hop.
                let k = ((self.state_t - 0.3) / 0.25).clamp(0.0, 1.0);
                -(k * PI).sin() * 10.0
            }
            _ => w * 2.5 * self.walk,
        }
    }

    /// Lean into a pet (local px forward/back, in the direction of the hand).
    fn lean(&self) -> f32 {
        if self.melt < 0.0 { 0.0 } else { (self.melt / MELT * PI).sin() * 9.0 * self.melt_dir }
    }

    /// Local px with x already screen-signed (facing and turn applied) to world px.
    fn place(&self, sx: f32, y: f32) -> V2 {
        let d = tilt([sx * self.s, (y + self.bob()) * self.s], self.slope);
        [self.x + self.facing * TURN_ARC * self.yaw_b.sin() * self.s + d[0], self.root_y + d[1]]
    }

    fn world(&self, l: V2) -> V2 {
        self.place((l[0] + self.lean()) * self.fx, l[1])
    }

    /// A body point `z` local px toward the viewer (side-on): spreads the near and far legs as
    /// the body swings end-on in a turn.
    fn world_side(&self, l: V2, z: f32) -> V2 {
        self.place((l[0] + self.lean()) * self.fx - self.facing * self.yaw_b.sin() * z, l[1])
    }

    /// Head yaw for placing face features: PHI0 side-on (3/4 view), π/2 face-on, π - PHI0 side-on
    /// the other way, 3π/2 facing away.
    fn psi(&self) -> f32 {
        self.yaw_h + PHI0 * self.yaw_h.cos()
    }

    /// A point on the head, offset (screen-signed px, local y) from its centre; the head swings
    /// round on the neck ahead of the body.
    fn head_pt(&self, dx: f32, dy: f32) -> V2 {
        let (h, c) = (self.pose.head, self.pose.chest);
        let sx = self.facing * ((c[0] + self.lean()) * self.yaw_b.cos() + (h[0] - c[0]) * self.yaw_h.cos());
        self.place(sx + dx, h[1] + dy)
    }

    /// Where the tail leaves the rump (world px).
    fn tail_root(&self) -> V2 {
        self.world(add(self.pose.haunch, [-24.0, -18.0]))
    }

    /// The tail as posed (world px joints from the root): its shape for the state, swaying,
    /// the tip twitching in the squat.
    fn tail_pose(&self) -> [V2; TRUNK_JOINTS] {
        let tl = self.tail;
        let seg = TAIL_LEN / (TRUNK_JOINTS - 1) as f32;
        let twitch_tip = if self.state == State::Squat { (self.t * 7.0).sin() * 0.5 } else { 0.0 };
        let mut at = add(self.pose.haunch, [-24.0, -18.0]);
        std::array::from_fn(|i| {
            let u = i as f32 / (TRUNK_JOINTS - 1) as f32;
            let w = self.world(at);
            let a = tl.a0 + tl.curl * u + tl.hook * u.powi(4) * 2.0 + tl.wave * (self.t * tl.freq - u * 3.0).sin() * u + twitch_tip * u.powi(5);
            at = add(at, [a.cos() * seg, a.sin() * seg]);
            w
        })
    }

    fn muzzle_w(&self) -> V2 {
        self.head_pt(self.facing * MUZZLE_R * self.psi().cos(), 12.0 + 6.0 * self.pose.tilt)
    }

    /// Hips (local): far hind, far front, near hind, near front.
    fn hips(&self) -> [V2; 4] {
        let (h, c) = (self.pose.haunch, self.pose.chest);
        [add(h, [-4.0, 14.0]), add(c, [-4.0, 12.0]), add(h, [6.0, 16.0]), add(c, [4.0, 14.0])]
    }

    /// Feet and hind hocks (local).
    fn feet(&self) -> ([V2; 4], [V2; 2]) {
        let hips = self.hips();
        let mut feet = [[0.0; 2]; 4];
        let mut hocks = [[0.0; 2]; 2];
        let squat = smooth((self.pose.haunch[1] + 74.0) / 32.0);
        for i in 0..4 {
            let hip = hips[i];
            let hind = i % 2 == 0;
            let a = 2.0 * PI * (self.phase + LEG_PHASE[i]);
            let base_x = if hind { hip[0] - 4.0 } else { hip[0] + 2.0 };
            let mut foot = [base_x + a.sin() * STRIDE * self.walk, -(a.cos().max(0.0)) * 14.0 * self.walk];
            match self.state {
                State::Dig if !hind => {
                    // Front paws scrape alternately: reach forward, rake back.
                    let k = self.state_t * 2.0 * PI * 3.2 + if i == 3 { 0.0 } else { PI };
                    foot = [hip[0] + 16.0 + 16.0 * k.sin(), -12.0 * k.cos().max(0.0)];
                }
                State::Bury if hind => {
                    // Frantic back kicks, legs alternating.
                    let k = (self.state_t * 2.0 * PI * 4.6 + if i == 2 { 0.0 } else { PI }).sin();
                    let e = k.max(0.0);
                    foot = [hip[0] - 14.0 - 46.0 * e, -4.0 - 22.0 * e * e];
                }
                State::Squat if !hind => foot = [hip[0] + 4.0, 0.0],
                _ => {}
            }
            if hind {
                // Hock: behind and up from the foot; lies on the ground in a squat.
                let up = [foot[0] - 12.0, foot[1] - 24.0];
                let down = [foot[0] - 26.0, foot[1] - 5.0];
                let mut hk = lerp(up, down, squat);
                if self.state == State::Bury {
                    // Leg stretched out straight behind on a kick.
                    hk = lerp(hip, foot, 0.55);
                    hk[1] -= 6.0;
                }
                hocks[i / 2] = hk;
            }
            feet[i] = foot;
        }
        (feet, hocks)
    }

    fn update_hit(&mut self) {
        let s = self.s;
        let p = self.pose;
        let pts = [
            self.world(add(p.haunch, [-HAUNCH_R, -HAUNCH_R])),
            self.world(add(p.chest, [CHEST_R, 0.0])),
            self.world(add(p.head, [-HEAD_R, -HEAD_R - 26.0])),
            self.world(add(p.head, [HEAD_R + 6.0, HEAD_R])),
            self.world([p.haunch[0], 0.0]),
            self.world([p.chest[0], 0.0]),
        ];
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for q in pts {
            b = [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])];
        }
        let m = 4.0 * s;
        self.hit = [b[0] - m, b[1] - m, b[2] + m, b[3] + m];
    }

    fn grain(&self, rng: &mut Rng) -> u32 {
        self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(0x6000_0000 | (rng.next() & 0xFF_FFFF))
    }

    fn dust(&mut self, at: V2, n: usize, spread: f32, rng: &mut Rng) {
        for _ in 0..n {
            let a = PI * (1.05 + rng.f() * 0.9);
            let sp = (30.0 + rng.f() * 70.0) * spread * self.s;
            let v = self.grain(rng);
            self.flyers.dust(at, [a.cos() * sp, a.sin() * sp], v, 2.2 * self.s.max(0.7));
        }
    }

    /// Target pose and tail for the current state.
    fn targets(&self) -> (Pose, Tail, f32) {
        let tl = |a0, curl, hook, wave, freq, puff| Tail { a0, curl, hook, wave, freq, puff };
        match self.state {
            State::Enter => (WALK, tl(-1.75, 1.3, 1.2, 0.18, 2.0, 0.0), 6.0),
            State::Notice => {
                if self.state_t < 0.3 {
                    // Frozen mid-stride, leaning in.
                    (WALK.blend(&SNIFF, 0.12), tl(-1.75, 1.3, 1.2, 0.0, 2.0, 0.0), 14.0)
                } else {
                    (ALERT, tl(-1.62, 0.15, 0.3, 0.02, 3.0, 1.0), 16.0)
                }
            }
            State::Sniff | State::FinalSniff => (SNIFF, tl(-2.55, 0.9, 0.8, 0.3, 1.6, 0.0), 6.0),
            State::Circle => (WALK.blend(&SNIFF, 0.3), tl(-2.0, 1.1, 1.0, 0.35, 3.0, 0.0), 8.0),
            State::Dig => (DIG, tl(-2.3, 0.8, 1.0, 0.25, 2.0, 0.0), 7.0),
            State::Squat => (SQUAT, tl(-2.92, 0.05, 0.0, 0.0, 6.0, 0.0), 5.0),
            State::TurnAway | State::TurnBack | State::TurnOff => (WALK.blend(&ALERT, 0.3), tl(-2.1, 0.8, 0.8, 0.2, 3.0, 0.0), 8.0),
            State::Bury => (BURY, tl(-1.85, 0.4, 0.4, 0.9, 9.0, 0.0), 10.0),
            State::Exit | State::Gone => (PRANCE, tl(-1.6, 0.05, 1.7, 0.06, 3.0, 0.0), 6.0),
        }
    }

    fn turn(&mut self, dur: f32, halves: f32) -> bool {
        let u = (self.state_t / dur).min(1.0);
        self.yaw_b = PI * halves * smooth(u);
        self.yaw_h = self.yaw_b + HEAD_LEAD * (PI * u).sin();
        self.fx = self.facing * self.yaw_b.cos();
        if u >= 1.0 {
            if (halves as i32) % 2 == 1 {
                // Turned round: the far legs are now the near ones (keep their gait).
                self.facing = -self.facing;
                self.phase += 0.5;
            }
            self.yaw_b = 0.0;
            self.yaw_h = 0.0;
            self.fx = self.facing;
            true
        } else {
            false
        }
    }

    /// Where the hind paws kick (world px): under the hind paws at rest.
    fn kick_point(&self) -> V2 {
        let h = self.hips()[2];
        self.world([h[0] - 4.0, 0.0])
    }
}

impl Creature for Cat {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        self.t += dt;
        self.w_px = env.w_px;
        if self.hurry && !matches!(self.state, State::Exit | State::Gone) {
            self.fx = self.facing;
            self.yaw_b = 0.0;
            self.yaw_h = 0.0;
            self.leave();
        }
        if self.melt >= 0.0 {
            // Slow blink and lean: everything else waits.
            self.melt += dt;
            if self.melt >= MELT {
                self.melt = -1.0;
                self.melt_ok_at = self.t + 4.0;
            }
        } else {
            self.state_t += dt;
        }
        let paused = self.melt >= 0.0;

        let shuffle_to = match self.state {
            State::Squat => Some(self.hole_x + self.facing * 34.0 * s),
            State::Bury => Some(self.hole_x + self.facing * 64.0 * s),
            State::FinalSniff => Some(self.hole_x - self.facing * 112.0 * s),
            _ => None,
        };
        let shuffling = !paused && shuffle_to.is_some_and(|g| (g - self.x).abs() > 1.5);
        let moving = matches!(self.state, State::Enter | State::Exit) && !paused;
        self.walk = approach(self.walk, (moving || shuffling) as i32 as f32, dt * 6.0);
        if let (Some(g), true) = (shuffle_to, shuffling) {
            let step = (260.0 * s * dt).min((g - self.x).abs());
            self.x += step * (g - self.x).signum();
            self.phase += step / (STRIDE * s * 2.2);
        }
        let mut suck = None;
        if moving {
            let goal = if self.state == State::Exit { self.x + self.facing * 1e6 } else { self.stand_x };
            let sp = if self.hurry { 950.0 } else if self.state == State::Exit { 340.0 } else { WALK_SPEED };
            let step = (sp * s * dt).min((goal - self.x).abs());
            self.x += step * (goal - self.x).signum();
            self.phase += step / (STRIDE * s * 2.2);
            if self.state == State::Exit {
                if self.x < -320.0 * s || self.x > env.w_px + 320.0 * s {
                    eprintln!("sand-desktop: cat visit: moved {} grains, kicked {} times, petted {} times", self.moved, self.kicks, self.pets);
                    self.set(State::Gone);
                }
            } else if (goal - self.x).abs() < 1.0 {
                self.set(State::Notice);
            }
        }
        if !paused {
            match self.state {
                State::Notice => {
                    self.widen = approach(self.widen, if self.state_t > 0.3 { 1.0 } else { 0.0 }, dt * 9.0);
                    if self.state_t > 1.5 {
                        self.set(State::Sniff);
                    }
                }
                State::Sniff | State::FinalSniff => {
                    if (self.state_t * 3.0).fract() < dt * 3.0 {
                        let m = self.muzzle_w();
                        self.dust([m[0] + self.fx * 14.0 * s, env.ground(m[0])], 3, 0.8, rng);
                    }
                    let dur = if self.state == State::Sniff { 1.6 } else { 1.3 };
                    if self.state_t > dur {
                        if self.state == State::Sniff {
                            self.set(State::Circle);
                        } else {
                            self.set(State::TurnOff);
                        }
                    }
                }
                State::Circle => {
                    let dur = 1.15 * self.circles as f32;
                    self.phase += dt * 2.2;
                    self.turn(dur, 2.0 * self.circles as f32);
                    if self.state_t >= dur {
                        self.set(State::Dig);
                    }
                }
                State::Dig => {
                    self.dig_t += dt;
                    if self.dig_t > 0.13 {
                        self.dig_t = 0.0;
                        // The hole is under the front paws: fixed where they first scrape, and
                        // each scrape takes sand at the tip of the paw that's raking (on the
                        // ground), kept to the hole.
                        let (feet, _) = self.feet();
                        let hips = self.hips();
                        if self.state_t < 0.2 {
                            self.hole_x = self.world([hips[3][0] + 16.0, 0.0])[0];
                        }
                        let paw = if feet[3][1] > feet[1][1] { feet[3] } else { feet[1] };
                        let tip = self.world([paw[0] + 6.0, 0.0])[0];
                        let x = self.hole_x + (tip - self.hole_x).clamp(-10.0 * s, 10.0 * s);
                        let gy = env.ground(x);
                        suck = Some(Suck { x: x / env.cell, y: (gy + 5.0 * s) / env.cell, r: 11.0 * s / env.cell, max: 36 });
                    }
                    if self.state_t > 2.3 {
                        self.set(State::Squat);
                    }
                }
                State::Squat => {
                    // The deed (it keeps staring at you).
                    if self.state_t > 3.1 && self.poop.is_none() && !self.hurry {
                        let x = self.hole_x;
                        let y = env.ground(x);
                        let n = 1 + rng.next() % 3;
                        self.poop = Some(Poop { id: rng.next() | 1, x, y, ground: y, n, born: self.t, registered: false, buried: false });
                        eprintln!("sand-desktop: the cat left a poop ({n} nuggets) at x {x:.0}");
                    }
                    if self.state_t > 3.6 {
                        self.set(State::TurnAway);
                    }
                }
                State::TurnAway => {
                    self.phase += dt * 2.0;
                    if self.turn(0.42, 1.0) {
                        self.set(State::Bury);
                    }
                }
                State::Bury => {
                    // One kick per leg per cycle (4.6 Hz each, alternating).
                    let per = 1.0 / (4.6 * 2.0);
                    self.dig_t += dt;
                    if self.dig_t >= per {
                        self.dig_t -= per;
                        self.kicks += 1;
                        // Sand is raked from just in front of the hind paws (beside the hole, not
                        // out of it) and thrown back over it.
                        let p = self.kick_point();
                        let gy = env.ground(p[0]);
                        if self.kick_grains > 0 {
                            suck = Some(Suck { x: p[0] / env.cell, y: (gy + 5.0 * s) / env.cell, r: 24.0 * s / env.cell, max: self.kick_grains });
                        }
                        self.dust([p[0], gy], 5, 2.5, rng);
                    }
                    if self.state_t > 3.2 {
                        self.set(State::TurnBack);
                    }
                }
                State::TurnBack => {
                    self.phase += dt * 2.0;
                    if self.turn(0.38, 1.0) {
                        self.set(State::FinalSniff);
                    }
                }
                State::TurnOff => {
                    self.phase += dt * 2.0;
                    if self.turn(0.38, 1.0) {
                        self.leave();
                    }
                }
                _ => {}
            }
        }
        if !matches!(self.state, State::Notice) {
            self.widen = approach(self.widen, 0.0, dt * 1.2);
        }
        // Pupils: dilated when it spots the sand, slits in the smug squat.
        let want_dilate = match self.state {
            State::Notice | State::Sniff if self.state_t < 1.4 || self.state == State::Notice => 1.0,
            State::Bury => 0.85,
            State::Squat => 0.12,
            _ => 0.3,
        };
        self.dilate = approach(self.dilate, want_dilate, dt * if want_dilate > self.dilate { 6.0 } else { 1.2 });
        let want_smug = match self.state {
            State::Squat => smooth((self.state_t - 0.5) / 0.6) * 0.55,
            State::FinalSniff => 0.25,
            State::Exit => 0.35,
            _ => 0.0,
        }
        .max(if self.t < self.stare_until { 0.18 } else { 0.0 });
        self.smug = approach(self.smug, want_smug, dt * 2.0);
        // In the squat it slowly turns its eyes to you, holds, and looks away again.
        let want_turn = if self.state == State::Squat && self.state_t > 1.1 && self.state_t < 3.3 { 1.0 } else { 0.0 };
        self.head_turn = approach(self.head_turn, want_turn, dt * 1.6);

        // Ease the body and tail toward the state's pose.
        let (pose, tail, rate) = self.targets();
        let k = 1.0 - (-rate * dt).exp();
        self.pose = self.pose.blend(&pose, k);
        self.tail.toward(&tail, k);
        self.sniff_tw = if matches!(self.state, State::Sniff | State::FinalSniff) { (self.t * 34.0).sin() } else { approach(self.sniff_tw, 0.0, dt * 4.0) };

        // Stand on the sand: the body follows the ground under its feet.
        let hips = self.hips();
        let gx0 = self.x + hips[2][0] * s * self.fx;
        let gx1 = self.x + hips[3][0] * s * self.fx;
        let g = 0.5 * (env.ground(gx0.clamp(0.0, env.w_px - 1.0)) + env.ground(gx1.clamp(0.0, env.w_px - 1.0)));
        self.root_y = approach(self.root_y, g, 600.0 * s * dt);
        self.slope = approach(self.slope, env.slope(gx0.min(gx1), gx0.max(gx1)), 2.5 * dt);

        // Blinks and idle ear twitches.
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink = 1.0;
            self.next_blink = 2.5 + rng.f() * 3.5;
        }
        self.blink = approach(self.blink, 0.0, dt * 7.0);
        self.next_twitch -= dt;
        if self.next_twitch <= 0.0 {
            self.ear_twitch = 0.0;
            self.next_twitch = 2.0 + rng.f() * 4.0;
        }
        self.ear_twitch += dt;
        self.ear_flick += dt;
        if self.look_at.is_some() && self.t > self.look_until {
            self.look_at = None;
        }
        if let Some(h) = self.hold_from
            && self.t - h > 0.7
            && self.melt < 0.0
            && self.t >= self.melt_ok_at
        {
            self.melt = 0.0;
        }

        let g = 1500.0 * s;
        self.flyers.update(dt, env, [0.0, 0.0], 0.0, g);
        // The poop: sand piling over it buries it; at the latest when the kicking ends.
        let after_bury = matches!(self.state, State::TurnBack | State::FinalSniff | State::TurnOff | State::Exit | State::Gone);
        if let Some(pp) = &mut self.poop {
            pp.ground = env.ground(pp.x);
            // It lies on the sand: if the sand under it goes, it goes down with it.
            pp.y = pp.y.max(pp.ground);
            if !pp.buried && (pp.y - pp.ground > 42.0 * s || after_bury || self.hurry) {
                pp.buried = true;
            }
        }
        // The tail: its posed shape, held by muscle against gravity (firmer puffed up), lagging
        // and swinging with the body's moves.
        let pose = self.tail_pose();
        let rest: [V2; TRUNK_JOINTS - 1] = std::array::from_fn(|i| sub(pose[i + 1], pose[i]));
        self.tail_j = self.tail_dangle.step(pose[0], &rest, TAIL_HOLD + 1500.0 * self.tail.puff, dt);
        self.update_hit();
        suck
    }

    fn sucked(&mut self, grains: &[[u32; 4]], cell: f32, rng: &mut Rng) {
        for g in grains {
            if self.recent.len() < 128 {
                self.recent.push(g[2]);
            } else {
                let i = rng.next() as usize % 128;
                self.recent[i] = g[2];
            }
        }
        let s = self.s;
        let back = -self.fx.signum();
        let size = 3.4 * s.max(0.7);
        let g = 1500.0 * s;
        let bury = self.state == State::Bury;
        for gr in grains {
            let pos = [(gr[0] as f32 + 0.5) * cell, (gr[1] as f32 + 0.5) * cell - 4.0 * s];
            let aim = if self.poop.is_some() { 0.65 } else { 0.3 };
            let (mut vx, vy) = if bury && rng.f() < aim {
                // Some of it actually lands on the hole (on the poop, to bury it).
                let vy = -(260.0 + rng.f() * 160.0) * s;
                match &self.poop {
                    Some(pp) => ((pp.x + (rng.f() - 0.5) * 24.0 * s - pos[0]) / (2.0 * -vy / g), vy),
                    None => ((self.hole_x + (rng.f() - 0.5) * 30.0 * s - pos[0]) / (2.0 * -vy / g), vy),
                }
            } else if bury {
                // The rest in big arcs, far across the screen.
                let sp = (650.0 + rng.f() * 900.0) * s;
                let a = 0.55 + rng.f() * 0.6;
                (back * a.cos() * sp, -a.sin() * sp)
            } else {
                // Dug sand: short low flicks back between its own legs, landing just behind
                // the front paws (under the belly, never further than a stride).
                let vy = -(150.0 + rng.f() * 80.0) * s;
                let land = self.hole_x + back * (30.0 + rng.f() * 50.0) * s;
                ((land - pos[0]) / (2.0 * -vy / g), vy)
            };
            // Keep it on the screen: land no further than the edge.
            let t_fly = 2.0 * -vy / g;
            let land = pos[0] + vx * t_fly;
            if land < 30.0 || land > self.w_px - 30.0 {
                let lim = if land < 30.0 { 30.0 + rng.f() * 200.0 } else { self.w_px - 30.0 - rng.f() * 200.0 };
                vx = (lim - pos[0]) / t_fly.max(0.05);
            }
            self.flyers.throw(pos, [vx, vy], gr[2], size);
        }
        self.moved += grains.len() as u64;
    }

    fn draw(&self, rig: &mut Rig, particles: &mut Vec<Particle>, pal: &Palette) {
        if self.state == State::Gone {
            return;
        }
        let s = self.s;
        let p = self.pose;
        rig.on = id_of("cat");
        // Lean into a pet: the head tilts toward the hand.
        let melt_k = if self.melt < 0.0 { 0.0 } else { (self.melt / MELT * PI).sin() };
        let hc = self.head_pt(0.0, 0.0);
        let ha = self.world(p.haunch);
        let ch = self.world(p.chest);
        rig.body = [ha[0], ha[1], ch[0], ch[1]];
        rig.leg_r = [HAUNCH_R * s, CHEST_R * s, 8.5 * s, 9.5 * s];
        // Head facing on screen (±1 in the usual 3/4 profile, 0 face-on) and how much of the face
        // shows (none facing away, mid-circle).
        let psi = self.psi();
        let hs = (self.facing * psi.cos() / PHI0.cos()).clamp(-1.0, 1.0);
        let face = smooth((psi.sin() + 0.1) / 0.4);
        rig.head = [hc[0], hc[1], HEAD_R * s, (p.tilt + 0.22 * melt_k * self.melt_dir) * hs];
        let mz = self.muzzle_w();
        rig.cheek = [mz[0], mz[1], 14.0 * s * (0.35 + 0.65 * face), self.sniff_tw];
        // Ears: near ear flicks when petted, either may twitch idly; perk when alert, a bit
        // back while digging and burying.
        let flick = if self.ear_flick < 0.5 { (self.ear_flick * 40.0).sin() * 0.55 * (1.0 - self.ear_flick / 0.5) } else { 0.0 };
        let twitch = if self.ear_twitch < 0.3 { (self.ear_twitch * 30.0).sin() * 0.3 * (1.0 - self.ear_twitch / 0.3) } else { 0.0 };
        let back = match self.state {
            State::Bury => -0.45,
            State::Dig => -0.2,
            _ => 0.0,
        } + 0.15 * self.widen;
        rig.ear = [-flick + back, twitch * 0.6 + back * 0.7, 30.0 * s * (1.0 + 0.12 * self.widen), 0.0];
        rig.misc = [self.head_turn, hs, self.blink.max(self.slow_blink()), 2.2];
        // Eyes: placed on the head by azimuth (3/4 view side-on), the nearer one in the near
        // slot, smaller as they go round the side, hidden facing away; widened on noticing.
        let er = 8.5 * s * (1.0 + 0.4 * self.widen);
        let tilt_y = 6.0 * p.tilt;
        let eye = |a: f32| {
            let d = a.sin();
            let r = er * (0.82 + 0.18 * (d - 0.43) / 0.525).min(1.0) * smooth(d / 0.3);
            (self.head_pt(self.facing * EYE_R * a.cos(), -4.5 + tilt_y), r, d)
        };
        let (mut near, mut far) = (eye(psi + EYE_SPREAD), eye(psi - EYE_SPREAD));
        if far.2 > near.2 {
            std::mem::swap(&mut near, &mut far);
        }
        let (ne, fe) = (near.0, far.0);
        rig.eye = [ne[0], ne[1], near.1, self.dilate];
        rig.tail = [fe[0], fe[1], far.1, 0.0];
        // Pupils: the pointer, or blank at you while ignoring a pet, or at you in the squat,
        // or ahead (down at the sand when the head is low).
        let look = if self.t < self.stare_until {
            [0.0, 0.0]
        } else if let Some(t) = self.look_at {
            let d = sub(t, ne);
            mul(d, 1.0 / len(d).max(1.0))
        } else if self.head_turn > 0.01 {
            lerp([hs * 0.5, 0.0], [-hs * 0.15, 0.05], smooth(self.head_turn))
        } else {
            [hs * 0.5, if p.tilt > 0.2 { 0.5 } else { 0.0 }]
        };
        rig.tusk = [look[0] * er * 0.35, look[1] * er * 0.3, self.smug, self.widen];
        let (feet, hocks) = self.feet();
        let hips = self.hips();
        // Paws never below the (tilted) sand line under them.
        let floor = |l: V2| self.world([l[0], 1.0])[1];
        // Near legs toward the viewer, far legs away; past end-on in a turn they swap sides.
        let side = |i: usize| if i >= 2 { LEG_SIDE } else { -LEG_SIDE };
        let mut legs = [[0.0; 4]; 4];
        let mut knees = [[0.0; 2]; 4];
        for i in 0..4 {
            let hw = self.world_side(hips[i], side(i));
            let mut fw = self.world_side(feet[i], side(i));
            fw[1] = fw[1].min(floor(feet[i]));
            legs[i] = [hw[0], hw[1], fw[0], fw[1]];
            // Front legs: nearly straight standing, folding backward as the paw lifts, the
            // joint close to the body (a short upper leg). The hind legs have their hocks.
            if i % 2 == 1 {
                let len = -hips[i][1] * FRONT_SLACK;
                knees[i] = self.world_side(leg_joint(hips[i], feet[i], len * FRONT_UPPER, len * (1.0 - FRONT_UPPER), -1.0), side(i));
            }
        }
        let mut h0 = self.world_side(hocks[0], -LEG_SIDE);
        let mut h1 = self.world_side(hocks[1], LEG_SIDE);
        h0[1] = h0[1].min(floor(hocks[0]));
        h1[1] = h1[1].min(floor(hocks[1]));
        if self.yaw_b.cos() < 0.0 {
            legs.swap(0, 2);
            legs.swap(1, 3);
            knees.swap(1, 3);
            std::mem::swap(&mut h0, &mut h1);
        }
        rig.legs = legs;
        rig.set_knee(1, knees[1]);
        rig.set_knee(3, knees[3]);
        rig.mouth = [h0[0], h0[1], h1[0], h1[1]];
        // Tail: the posed root, then the joints as they hang and swing (see `update`).
        let tl = self.tail;
        let root = self.tail_root();
        for i in 0..TRUNK_JOINTS {
            let u = i as f32 / (TRUNK_JOINTS - 1) as f32;
            let r = (8.5 - 2.5 * u) * (1.0 + 0.9 * tl.puff) * s;
            let w = if i == 0 { root } else { self.tail_j[i - 1] };
            rig.trunk[i] = [w[0], w[1], r, tl.puff];
        }
        // Spare tail-joint w's carry the turn to the shader: body facing, far and near ear
        // directions (screen x), the two whisker clumps' screen x, how much face and chest bib
        // show, tail in front (facing away).
        let ear = |a: f32| self.facing * (0.68 * a.cos() - 0.39 * psi.cos());
        let (ea, eb) = (psi - EAR_SPREAD, psi + EAR_SPREAD);
        let (far_ear, near_ear) = if ea.sin() < eb.sin() { (ear(ea), ear(eb)) } else { (ear(eb), ear(ea)) };
        rig.trunk[1][3] = self.fx;
        rig.trunk[2][3] = far_ear;
        rig.trunk[3][3] = near_ear;
        rig.trunk[4][3] = self.facing * (psi - WHISKER_SPREAD).cos();
        rig.trunk[5][3] = self.facing * (psi + WHISKER_SPREAD).cos();
        rig.trunk[6][3] = face;
        rig.trunk[7][3] = smooth((self.yaw_b.sin() + 0.5) / 0.4);
        rig.trunk[8][3] = (self.yaw_b.sin() < -0.3) as i32 as f32;
        // Coat: a ginger tabby nudged toward the theme; white bib and muzzle; pink nose and inner
        // ears; green-gold eyes.
        let theme = [pal.orange[0], pal.orange[1], pal.orange[2]];
        rig.body_col = mix3([0.92, 0.6, 0.3], theme, 0.25);
        rig.dark_col = mix3([0.12, 0.07, 0.05], [pal.brown[0], pal.brown[1], pal.brown[2]], 0.15);
        rig.ear_col = [0.95, 0.56, 0.62, 1.0];
        rig.tip_col = mix3([0.62, 0.8, 0.2], [pal.accent[0], pal.accent[1], pal.accent[2]], 0.15);
        // Bounding box.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |q: V2, r: f32| {
            lo = [lo[0].min(q[0] - r), lo[1].min(q[1] - r)];
            hi = [hi[0].max(q[0] + r), hi[1].max(q[1] + r)];
        };
        grow(ha, (HAUNCH_R + 6.0) * s);
        grow(ch, (CHEST_R + 6.0) * s);
        grow(hc, (HEAD_R + 40.0) * s);
        grow(mz, 50.0 * s);
        for j in &rig.trunk {
            grow([j[0], j[1]], j[2] + 6.0 * s);
        }
        for l in &rig.legs {
            grow([l[2], l[3]], 14.0 * s);
        }
        grow(h0, 12.0 * s);
        grow(h1, 12.0 * s);
        // The poop (behind the cat): xy and nuggets, the sand surface over it, stink lines.
        if let Some(pp) = self.poop.as_ref().filter(|pp| !pp.buried) {
            let age = self.t - pp.born;
            let stink = smooth(age / 0.4) * (1.0 - smooth((age - 1.8) / 0.6));
            // The kicked sand covers it from the bottom up (the clip line rises over the kicking).
            let covering = if self.state == State::Bury { smooth((self.state_t - 0.3) / 2.4) } else { 0.0 };
            let clip = pp.ground - 50.0 * s * covering;
            rig._p = [pp.n, stink.to_bits(), clip.to_bits()];
            rig.ear[3] = pp.x;
            rig.tail[3] = pp.y;
            grow([pp.x, pp.y - 30.0 * s], 34.0 * s);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        self.flyers.draw(particles);
    }

    fn eaten(&self) -> u64 {
        0
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }

    fn status(&self) -> String {
        let poop = self.poop.as_ref().map(|pp| format!(", poop under {:.0} px of sand{}", pp.y - pp.ground, if pp.buried { " (buried)" } else { "" }));
        format!("cat {:?}, moved {} grains, kicks {}, pets {}{}", self.state, self.moved, self.kicks, self.pets, poop.unwrap_or_default())
    }

    fn danger(&self) -> Option<(f32, f32, f32)> {
        match self.state {
            State::Dig => Some((self.hole_x, self.root_y, 50.0 * self.s)),
            State::Bury => {
                let p = self.kick_point();
                Some((p[0], p[1], 90.0 * self.s))
            }
            _ => None,
        }
    }

    fn name(&self) -> &'static str {
        "cat"
    }

    fn hurry(&mut self) {
        self.hurry = true;
    }

    fn drops(&mut self) -> Vec<(f32, f32, u32)> {
        self.flyers.take_drops()
    }

    fn hitbox(&self) -> Option<[f32; 4]> {
        (self.state != State::Gone).then_some(self.hit)
    }

    fn pet(&mut self, at: (f32, f32), held: bool) {
        if self.state == State::Gone {
            return;
        }
        // Utterly unimpressed: a blank stare and one ear flick.
        self.stare_until = self.t + 1.8;
        self.look_at = None;
        self.melt_dir = if (at.0 - self.x) * self.fx >= 0.0 { 1.0 } else { -1.0 };
        if held {
            self.hold_from.get_or_insert(self.t);
            return;
        }
        self.pets += 1;
        if self.ear_flick > 0.35 {
            self.ear_flick = 0.0;
        }
        let t = self.t;
        self.pet_times.retain(|&p| t - p < 2.5);
        self.pet_times.push(t);
        if self.pet_times.len() >= 2 && self.melt < 0.0 && self.t >= self.melt_ok_at {
            // Fine. One slow blink.
            self.melt = 0.0;
            self.pet_times.clear();
        }
    }

    fn look(&mut self, at: Option<(f32, f32)>) {
        match at {
            Some(p) => {
                self.look_at = Some([p.0, p.1]);
                self.look_until = self.t + 1.5;
            }
            None => self.hold_from = None,
        }
    }

    fn foot_width(&self) -> f32 {
        14.0 * self.s
    }

    fn feet(&self) -> Vec<[f32; 2]> {
        let (feet, _) = Cat::feet(self);
        feet.iter().map(|f| self.world(*f)).collect()
    }

    fn pets(&self) -> u32 {
        self.pets
    }

    fn objects(&mut self, objs: &mut Vec<WorldObject>) {
        let Some(pp) = &mut self.poop else { return };
        if !pp.registered {
            pp.registered = true;
            objs.push(WorldObject { kind: ObjectKind::Poop, id: pp.id, x: pp.x, y: pp.y, buried: false, size: pp.n });
        }
        if pp.buried {
            if let Some(o) = objs.iter_mut().find(|o| o.id == pp.id) {
                o.buried = true;
            }
        }
    }
}

impl Cat {
    /// The slow blink's lid (0 open .. 1 shut): close slowly, hold, open slowly.
    fn slow_blink(&self) -> f32 {
        if self.melt < 0.0 {
            return 0.0;
        }
        let u = self.melt;
        if u < 0.25 {
            0.0
        } else if u < 1.0 {
            smooth((u - 0.25) / 0.75)
        } else if u < 1.4 {
            1.0
        } else {
            1.0 - smooth((u - 1.4) / 0.8)
        }
    }
}
