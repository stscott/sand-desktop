//! The pug: trots in with a bouncy gait and a wagging curly tail, sniffs a heap (nose
//! twitching, little dust puffs), digs with its front paws (sand flies back between its legs),
//! licks and gobbles a modest amount, sneezes a puff of sand back out of its nose, maybe does a
//! zoomie, and trots off. It can be petted: happy ^^ eyes, fast wag, tongue out, hearts, and a
//! belly-up roll when petted a lot.
//!
//! Like the elephant, the rig is defined in local pixels for a right-facing pug standing on
//! y = 0 (y grows downward), scaled by `scale`; the shader draws it from world positions.

use super::{Creature, Emotes, Env, Flyers, Particle, Rig, Spec, Suck, id_of, leg_joint, tilt};
use crate::config::{Config, Palette};
use crate::grid::Rng;

pub const SPEC: Spec = Spec {
    name: "pug",
    wgsl: include_str!("pug.wgsl"),
    surprise: true,
    default_visits_per_hour: 0.0,
    spawn,
};

/// Config: `pug_scale` (1 = about 190 px tall at 4K), `pug_appetite` (grains per visit).
fn spawn(env: &Env, cfg: &Config, rng: &mut Rng) -> Box<dyn Creature> {
    let scale = cfg.num("pug_scale", 1.0).clamp(0.4, 3.0);
    let appetite = cfg.num("pug_appetite", 5000.0).clamp(100.0, 100_000.0) as u32;
    Box::new(Pug::new(env, scale, appetite, rng))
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
fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 4] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, 1.0]
}

// Local rig (right-facing, feet at y = 0, before scaling).
// Short, stocky legs: the body sits low.
const BODY: [f32; 4] = [0.0, -80.0, 80.0, 54.0];
const HEAD: [f32; 3] = [82.0, -116.0, 46.0];
const MUZZLE: [f32; 3] = [116.0, -100.0, 23.0];
const EAR: [f32; 4] = [62.0, -152.0, 15.0, 23.0];
const EYE: [f32; 3] = [104.0, -126.0, 11.5];
const MOUTH: [f32; 3] = [124.0, -86.0, 9.0];
const NOSE: V2 = [139.0, -108.0];
/// Tail base: on the rump, so the curl sits on the body rather than floating above it.
const TAIL: V2 = [-60.0, -104.0];
/// Hips: far back, far front, near back, near front.
const HIPS: [V2; 4] = [[-48.0, -50.0], [46.0, -50.0], [-36.0, -46.0], [58.0, -46.0]];
/// Leg length over standing height: short stubby legs stand nearly straight and bend only as
/// a paw lifts.
const LEG_SLACK: f32 = 1.03;
/// Diagonal pairs trot together.
const LEG_PHASE: [f32; 4] = [0.0, 0.5, 0.5, 0.0];
const STRIDE: f32 = 34.0;
/// Pivot (body centre) for the belly-up roll, and where it rests when rolled.
const PIVOT: V2 = [0.0, -80.0];
/// The body pitches nose-down about the rear hips while eating (the rump stays up).
const REAR: V2 = [-42.0, -48.0];
const PIVOT_ROLLED: V2 = [0.0, -56.0];
const TROT: f32 = 380.0;
/// The dig: both front paws rake across one spot (local x), alternating, one scrape each
/// DIG_SCRAPE seconds; the dug sand lands in a spoil heap between and behind the hind legs.
const DIG_X: f32 = 80.0;
const DIG_SCRAPE: f32 = 0.15;
/// A lick shaves a thin slice where the tongue tip touches (a cap of a circle, local px: about
/// 32 px wide, LICK_DEPTH deep), so each lick leaves a shallow dent that does not cave straight
/// back in; licks deepen it gradually.
const LICK_R: f32 = 32.0;
const LICK_DEPTH: f32 = 4.0;
/// The tongue works across a small span, moving LICK_STEP (local px) each lick, so one spot
/// does not turn into a steep pit.
const LICK_STEP: f32 = 7.0;
const LICK_SWEEP: [f32; 6] = [0.0, 1.0, 2.0, 1.0, 0.0, -1.0];
const GRAVITY: f32 = 900.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Enter,
    Sniff,
    Dig,
    Eat,
    Sneeze,
    Zoomie,
    Pet,
    Roll,
    Exit,
    Gone,
}

pub struct Pug {
    s: f32,
    x: f32,
    root_y: f32,
    /// Ground slope under it (radians): the whole body tilts with the sand.
    slope: f32,
    facing: f32,
    phase: f32,
    walk: f32,
    speed: f32,
    t: f32,
    state: State,
    state_t: f32,
    /// State to go back to after petting.
    resume: State,
    stand_x: f32,
    appetite: u32,
    eaten: u64,
    dry_t: f32,
    /// The current bite got its grains (sucks are read back asynchronously).
    bitten: bool,
    bite_t: f32,
    /// Ground under the hole and behind the hind feet at the last scrape: (x, y) pixels each.
    dig_ground: [f32; 4],
    /// The last suck was a dig scrape (its grains may arrive after the state moved on to Eat).
    dig_suck: bool,
    tongue: f32,
    flick: f32,
    head_dip: f32,
    /// Face in the food (0..1), and how far the head reaches down to the surface (local px).
    eat: f32,
    reach: f32,
    nose_twitch: f32,
    happy: f32,
    blink: f32,
    next_blink: f32,
    wag_fast: f32,
    roll: f32,
    zoom_to: f32,
    zoom_legs: u8,
    look_at: Option<V2>,
    look_until: f32,
    pets: u32,
    session_pets: u32,
    pet_t: f32,
    hold_from: Option<f32>,
    hurry: bool,
    sneezed: bool,
    w_px: f32,
    ground_at_mouth: f32,
    /// Licks so far: picks where along LICK_SWEEP the tongue touches.
    licks: usize,
    recent: Vec<u32>,
    flyers: Flyers,
    emotes: Emotes,
    hit: [f32; 4],
}

impl Pug {
    pub fn new(env: &Env, scale: f32, appetite: u32, rng: &mut Rng) -> Pug {
        let s = scale;
        let margin = 320.0 * s;
        let (hx, _) = env.best_heap(margin, (env.w_px - margin).max(margin + 1.0));
        let facing = if hx < env.w_px * 0.5 { 1.0 } else { -1.0 };
        let x = if facing > 0.0 { -260.0 * s } else { env.w_px + 260.0 * s };
        let mut p = Pug {
            s,
            x,
            root_y: env.ground(x.clamp(0.0, env.w_px - 1.0)),
            slope: 0.0,
            facing,
            phase: rng.f(),
            walk: 1.0,
            speed: TROT,
            t: 0.0,
            state: State::Enter,
            state_t: 0.0,
            resume: State::Enter,
            stand_x: hx - facing * 128.0 * s,
            appetite,
            eaten: 0,
            dry_t: 0.0,
            bitten: false,
            bite_t: 0.0,
            dig_ground: [0.0; 4],
            dig_suck: false,
            tongue: 0.0,
            flick: 0.0,
            head_dip: 0.0,
            eat: 0.0,
            reach: 0.0,
            nose_twitch: 0.0,
            happy: 0.0,
            blink: 0.0,
            next_blink: 2.0,
            wag_fast: 0.0,
            roll: 0.0,
            zoom_to: 0.0,
            zoom_legs: 0,
            look_at: None,
            look_until: 0.0,
            pets: 0,
            session_pets: 0,
            pet_t: 0.0,
            hold_from: None,
            hurry: false,
            sneezed: false,
            w_px: env.w_px,
            ground_at_mouth: env.h_px,
            licks: 0,
            recent: Vec::new(),
            flyers: Flyers::default(),
            emotes: Emotes::default(),
            hit: [0.0; 4],
        };
        p.update_hit();
        p
    }

    fn set(&mut self, s: State) {
        self.state = s;
        self.state_t = 0.0;
    }

    /// Roll angle (0 upright, π on its back), eased.
    fn roll_angle(&self) -> f32 {
        smooth(self.roll) * std::f32::consts::PI
    }

    /// Bounce while trotting, a wiggle while petted.
    fn bob(&self) -> f32 {
        let trot = -(2.0 * std::f32::consts::PI * self.phase).sin().abs() * 7.0 * self.walk;
        let wiggle = if self.state == State::Pet { 2.0 * (self.t * 22.0).sin() } else { 0.0 };
        trot + wiggle
    }

    /// Local (right-facing, unscaled) point to world pixels, through the roll.
    fn world(&self, l: V2) -> V2 {
        let r = self.roll_angle();
        let piv = lerp(PIVOT, PIVOT_ROLLED, smooth(self.roll));
        let q = add(rot(sub(l, PIVOT), -r), piv);
        let wig = if self.state == State::Pet { 3.0 * (self.t * 22.0).sin() } else { 0.0 };
        let d = tilt([(q[0] + wig) * self.s * self.facing, (q[1] + self.bob()) * self.s], self.slope);
        [self.x + d[0], self.root_y + d[1]]
    }

    /// Paws (world): short and stocky, a trot cycle; digging scrapes the near front paw;
    /// eating splays the front paws with the shoulders down; rolled over they wiggle in the air.
    fn paws(&self) -> [V2; 4] {
        let wig = (self.t * 18.0).sin();
        let e = smooth(self.eat);
        let mut out = [[0.0; 2]; 4];
        for (i, hip) in HIPS.iter().enumerate() {
            let a = 2.0 * std::f32::consts::PI * (self.phase + LEG_PHASE[i]);
            let mut foot = [hip[0] + a.sin() * 16.0 * self.walk, -(a.cos().max(0.0)) * 10.0 * self.walk];
            if self.state == State::Dig && i % 2 == 1 {
                foot = self.dig_paw(i == 3);
            }
            if i % 2 == 1 {
                foot[0] += e * if i == 3 { 14.0 } else { -6.0 };
            }
            if self.roll > 0.0 {
                foot = lerp(foot, [hip[0] + 8.0 * (wig + i as f32).sin(), hip[1] + 44.0], smooth(self.roll));
            }
            let mut fw = self.world(foot);
            if self.roll <= 0.0 {
                // Never below the (tilted) sand line under the paw.
                fw[1] = fw[1].min(self.world([foot[0], 2.0])[1]);
            }
            out[i] = fw;
        }
        out
    }

    /// Head offset (local): lowered to sniff, dig and eat; tipped back before a sneeze.
    fn head_off(&self) -> V2 {
        let sneeze_back = if self.state == State::Sneeze && self.state_t < 0.55 { smooth(self.state_t / 0.55) } else { 0.0 };
        let snap = if self.state == State::Sneeze && self.state_t >= 0.55 { (1.0 - (self.state_t - 0.55) / 0.3).max(0.0) } else { 0.0 };
        [6.0 * self.head_dip - 8.0 * sneeze_back + 10.0 * snap, 26.0 * self.head_dip - 10.0 * sneeze_back + 6.0 * snap]
    }

    /// Body pitch (radians, + = nose down) while eating.
    fn pitch(&self) -> f32 {
        0.24 * smooth(self.eat)
    }

    /// Head pitch: the body's plus the head tipping nose-down into the food.
    fn head_pitch(&self) -> f32 {
        self.pitch() + 0.62 * smooth(self.eat)
    }

    /// A body point (local) through the eating pitch.
    fn pitched(&self, l: V2) -> V2 {
        add(rot(sub(l, REAR), self.pitch()), REAR)
    }

    /// A head point (local, given for the neutral head) through the head offset and pitch.
    fn head_pt(&self, l: V2) -> V2 {
        let h = self.head_off();
        let e = smooth(self.eat);
        // Snuffling: a little bob per bite.
        let bob = if self.state == State::Eat { (self.bite_t / 0.32 * 2.0 * std::f32::consts::PI).sin() * 4.0 * e } else { 0.0 };
        let c = add(self.pitched([HEAD[0] + h[0], HEAD[1] + h[1]]), [4.0 * e - 0.5 * bob, e * self.reach + bob]);
        add(c, rot(sub(l, [HEAD[0], HEAD[1]]), self.head_pitch()))
    }

    fn mouth(&self) -> V2 {
        self.world(self.head_pt([MOUTH[0], MOUTH[1]]))
    }

    /// Where the darting tongue tip touches the sand this lick.
    fn lick_tip(&self) -> V2 {
        let dart = rot([1.0, 0.3], self.head_pitch());
        let reach = add(mul(dart, 13.0), [LICK_STEP * LICK_SWEEP[self.licks % LICK_SWEEP.len()], 0.0]);
        self.world(add(self.head_pt([MOUTH[0], MOUTH[1]]), reach))
    }

    fn nose(&self) -> V2 {
        self.world(self.head_pt(NOSE))
    }

    /// The dig spot: under the front paws as they rake.
    fn paw(&self) -> V2 {
        self.world([DIG_X, 0.0])
    }

    /// A front paw (local) while digging: reach forward lifted, then touch down at the front
    /// of the spot and rake back across it. The near paw scrapes on even DIG_SCRAPE ticks, the
    /// far one on odd ticks; a scrape starts at touchdown.
    fn dig_paw(&self, near: bool) -> V2 {
        let ph = (self.state_t / (2.0 * DIG_SCRAPE) + if near { 0.5 } else { 0.0 }).fract();
        if ph < 0.5 {
            let u = ph / 0.5;
            [DIG_X - 12.0 + 24.0 * smooth(u), -12.0 * (u * std::f32::consts::PI).sin()]
        } else {
            [DIG_X + 12.0 - 24.0 * (ph - 0.5) / 0.5, 0.0]
        }
    }

    fn update_hit(&mut self) {
        let s = self.s;
        let pts = [
            self.world(self.pitched([BODY[0] - BODY[2] - 6.0, BODY[1] - BODY[3]])),
            self.world(self.pitched([BODY[0] + BODY[2], BODY[1] + BODY[3]])),
            self.world(self.head_pt([HEAD[0], HEAD[1] - HEAD[2] - 22.0])),
            self.world(self.head_pt([NOSE[0] + 8.0, NOSE[1]])),
            self.world(self.pitched([TAIL[0] - 12.0, TAIL[1] - 14.0])),
            self.world([HIPS[0][0], 0.0]),
            self.world([HIPS[3][0] + 12.0, 0.0]),
        ];
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for p in pts {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
        let m = 4.0 * s;
        self.hit = [b[0] - m, b[1] - m, b[2] + m, b[3] + m];
    }

    fn grain(&self, rng: &mut Rng) -> u32 {
        self.recent.get(rng.next() as usize % self.recent.len().max(1)).copied().unwrap_or(0x6000_0000 | (rng.next() & 0xFF_FFFF))
    }

    fn dust(&mut self, at: V2, n: usize, rng: &mut Rng) {
        for _ in 0..n {
            let a = std::f32::consts::PI * (1.1 + rng.f() * 0.8);
            let sp = (30.0 + rng.f() * 60.0) * self.s;
            let v = self.grain(rng);
            self.flyers.dust(at, [a.cos() * sp, a.sin() * sp], v, 2.0 * self.s.max(0.7));
        }
    }

    fn burst_hearts(&mut self, n: usize, rng: &mut Rng) {
        let h = self.head_off();
        for _ in 0..n {
            let at = self.world([HEAD[0] + h[0] + (rng.f() - 0.5) * 60.0, HEAD[1] + h[1] - 40.0 - rng.f() * 20.0]);
            self.emotes.heart(at, rng.f() * std::f32::consts::TAU);
        }
    }

    /// After a mouthful (or petting): what next.
    fn after_eating(&mut self, rng: &mut Rng) {
        if self.hurry {
            self.leave();
        } else if !self.sneezed && self.eaten > 0 {
            self.set(State::Sneeze);
        } else if self.zoom_legs == 0 && rng.f() < 0.5 {
            self.start_zoomie();
        } else {
            self.leave();
        }
    }

    fn start_zoomie(&mut self) {
        let s = self.s;
        let away = if self.x < self.w_px * 0.5 { 1.0 } else { -1.0 };
        self.facing = away;
        self.zoom_to = (self.x + away * 520.0 * s).clamp(160.0 * s, self.w_px - 160.0 * s);
        self.zoom_legs = 1;
        self.set(State::Zoomie);
    }

    fn leave(&mut self) {
        self.facing = if self.x < self.w_px * 0.5 { -1.0 } else { 1.0 };
        self.set(State::Exit);
    }
}

impl Creature for Pug {
    fn update(&mut self, dt: f32, env: &Env, rng: &mut Rng) -> Option<Suck> {
        let dt = dt.min(0.05);
        let s = self.s;
        self.t += dt;
        self.state_t += dt;
        self.w_px = env.w_px;
        if self.hurry && !matches!(self.state, State::Exit | State::Gone) {
            self.leave();
        }
        let moving = matches!(self.state, State::Enter | State::Exit | State::Zoomie);
        self.walk = approach(self.walk, moving as i32 as f32, dt * 5.0);
        if moving {
            let goal = match self.state {
                State::Exit => self.x + self.facing * 1e6,
                State::Zoomie => self.zoom_to,
                _ => self.stand_x,
            };
            let sp = match self.state {
                State::Zoomie => 950.0,
                _ if self.hurry => 900.0,
                _ => self.speed,
            };
            let step = (sp * s * dt).min((goal - self.x).abs());
            if (goal - self.x).abs() > 0.5 {
                self.facing = (goal - self.x).signum();
            }
            self.x += step * (goal - self.x).signum();
            self.phase += step / (STRIDE * s * 2.0);
            match self.state {
                State::Exit => {
                    if self.x < -300.0 * s || self.x > env.w_px + 300.0 * s {
                        eprintln!("sand-desktop: pug visit: ate {} grains, petted {} times", self.eaten, self.pets);
                        self.set(State::Gone);
                    }
                }
                State::Zoomie => {
                    if (goal - self.x).abs() < 1.0 {
                        if self.zoom_legs == 1 {
                            // And back again.
                            self.zoom_legs = 2;
                            self.zoom_to = (self.x - self.facing * 520.0 * s).clamp(160.0 * s, self.w_px - 160.0 * s);
                            self.dust(self.world([0.0, 0.0]), 8, rng);
                        } else {
                            self.leave();
                        }
                    }
                }
                _ => {
                    if (goal - self.x).abs() < 1.0 {
                        self.set(State::Sniff);
                    }
                }
            }
        } else if self.walk > 0.0 {
            self.phase += dt * 0.8;
        }
        // Stand on the sand: the body follows the ground under the hips.
        let gx0 = self.x + HIPS[2][0] * s * self.facing;
        let gx1 = self.x + HIPS[3][0] * s * self.facing;
        let g = 0.5 * (env.ground(gx0.clamp(0.0, env.w_px - 1.0)) + env.ground(gx1.clamp(0.0, env.w_px - 1.0)));
        self.root_y = if self.root_y == 0.0 { g } else { approach(self.root_y, g, 600.0 * s * dt) };
        self.slope = approach(self.slope, env.slope(gx0.min(gx1), gx0.max(gx1)), 2.5 * dt);

        let mut suck = None;
        let dip = matches!(self.state, State::Sniff | State::Dig | State::Eat) as i32 as f32;
        self.head_dip = approach(self.head_dip, dip, dt * 4.0);
        self.eat = approach(self.eat, (self.state == State::Eat) as i32 as f32, dt * 3.0);
        if self.state == State::Eat {
            // Reach down until the nose is on the surface (it follows the sand as it goes).
            let n = self.nose();
            let err = (env.ground(n[0].clamp(0.0, env.w_px - 1.0)) - 1.0 * s - n[1]) / s;
            self.reach = (self.reach + err * (12.0 * dt).min(1.0)).clamp(-20.0, 70.0);
        } else {
            self.reach = approach(self.reach, 0.0, 120.0 * dt);
        }
        self.nose_twitch = if self.state == State::Sniff { (self.t * 38.0).sin() } else { approach(self.nose_twitch, 0.0, dt * 4.0) };
        let mut want_happy = matches!(self.state, State::Pet | State::Roll) as i32 as f32;
        let mut want_tongue = want_happy;
        self.wag_fast = approach(self.wag_fast, want_happy, dt * 4.0);
        match self.state {
            State::Sniff => {
                if (self.state_t * 3.3).fract() < dt * 3.3 {
                    let n = self.nose();
                    self.dust([n[0], env.ground(n[0])], 3, rng);
                }
                if self.state_t > 1.6 {
                    self.set(State::Dig);
                }
            }
            State::Dig => {
                let tick = (self.state_t / DIG_SCRAPE).floor();
                if tick != ((self.state_t - dt) / DIG_SCRAPE).floor() {
                    // A paw touches down: scoop from right under it.
                    let p = self.paw();
                    let gy = env.ground(p[0].clamp(0.0, env.w_px - 1.0));
                    let bx = self.world([-60.0, 0.0])[0];
                    self.dig_ground = [p[0], gy, bx, env.ground(bx.clamp(0.0, env.w_px - 1.0))];
                    suck = Some(Suck { x: p[0] / env.cell, y: (gy + 5.0 * s) / env.cell, r: 13.0 * s / env.cell, max: 60 });
                    self.dig_suck = true;
                }
                if self.state_t > 2.4 {
                    self.set(State::Eat);
                    self.dry_t = 0.0;
                }
            }
            State::Eat => {
                self.bite_t += dt;
                // Face in the food: a snuffling bite, the tongue tip darting out briefly.
                let k = ((self.bite_t - 0.08) / 0.14).clamp(0.0, 1.0);
                self.flick = (k * std::f32::consts::PI).sin();
                want_tongue = self.flick;
                if self.bite_t >= 0.16 && !self.bitten && self.eat > 0.8 {
                    let x = self.lick_tip()[0].clamp(0.0, env.w_px - 1.0);
                    let gy = env.ground(x);
                    self.ground_at_mouth = gy;
                    let left = self.appetite as u64 - self.eaten.min(self.appetite as u64);
                    // The scoop's circle sits above the surface along its normal, so it shaves
                    // an even, shallow layer parallel to the local slope instead of notching it.
                    let span = 10.0 * s;
                    let sl = (env.ground((x + span).min(env.w_px - 1.0)) - env.ground((x - span).max(0.0))) / (2.0 * span);
                    let up = mul([sl, -1.0], 1.0 / (1.0 + sl * sl).sqrt());
                    let c = add([x, gy], mul(up, (LICK_R - LICK_DEPTH) * s));
                    suck = Some(Suck { x: c[0] / env.cell, y: c[1] / env.cell, r: LICK_R * s / env.cell, max: (left as u32).clamp(1, (100.0 * s * s) as u32) });
                    self.dig_suck = false;
                    if !self.bitten && (self.bite_t - dt) < 0.16 {
                        let n = self.nose();
                        self.dust([n[0], gy], 2, rng);
                    }
                }
                if self.bite_t >= 0.32 {
                    self.bite_t = 0.0;
                    self.bitten = false;
                    self.licks += 1;
                }
                self.dry_t += dt;
                if self.eaten >= self.appetite as u64 || self.state_t > 10.0 || self.dry_t > 2.0 {
                    self.flick = 0.0;
                    self.after_eating(rng);
                }
            }
            State::Sneeze => {
                want_happy = if self.state_t < 0.55 { 1.0 } else { 0.0 };
                if self.state_t >= 0.55 && !self.sneezed {
                    self.sneezed = true;
                    // The snort: about a tenth of what it ate comes back out of its nose.
                    let n = ((self.eaten as f32 * 0.10) as usize).min(900);
                    let nose = self.nose();
                    for _ in 0..n {
                        let a = -0.35 - rng.f() * 0.6;
                        let sp = (180.0 + rng.f() * 420.0) * s;
                        let v = self.grain(rng);
                        self.flyers.throw(nose, [self.facing * a.cos() * sp, a.sin() * sp], v, 3.4 * s.max(0.7));
                    }
                    self.dust(nose, 14, rng);
                    eprintln!("sand-desktop: pug sneezed {n} grains back out");
                }
                if self.state_t > 1.3 {
                    if self.zoom_legs == 0 && rng.f() < 0.5 && !self.hurry {
                        self.start_zoomie();
                    } else {
                        self.leave();
                    }
                }
            }
            State::Pet => {
                self.pet_t += dt;
                if (self.t * 2.5).fract() < dt * 2.5 && self.hold_from.is_some() {
                    self.burst_hearts(1, rng);
                }
                if self.hold_from.is_some_and(|h| self.t - h > 1.5) || self.session_pets >= 3 {
                    self.session_pets = 0;
                    self.hold_from = None;
                    self.set(State::Roll);
                } else if self.pet_t > 1.8 {
                    let r = self.resume;
                    self.session_pets = 0;
                    self.set(r);
                }
            }
            State::Roll => {
                self.roll = if self.state_t < 2.0 { approach(self.roll, 1.0, dt / 0.5) } else { approach(self.roll, 0.0, dt / 0.5) };
                if (self.t * 2.0).fract() < dt * 2.0 {
                    self.burst_hearts(1, rng);
                }
                if self.state_t > 2.0 && self.roll <= 0.0 {
                    let r = self.resume;
                    self.set(r);
                }
            }
            _ => {}
        }
        if self.state != State::Roll {
            self.roll = approach(self.roll, 0.0, dt / 0.5);
        }
        self.happy = approach(self.happy, want_happy, dt * 6.0);
        self.tongue = if self.state == State::Eat { want_tongue } else { approach(self.tongue, want_tongue, dt * 5.0) };
        // Blinks.
        self.next_blink -= dt;
        if self.next_blink <= 0.0 {
            self.blink = 1.0;
            self.next_blink = 2.0 + rng.f() * 3.0;
        }
        self.blink = approach(self.blink, 0.0, dt * 8.0);
        if self.look_at.is_some() && self.t > self.look_until {
            self.look_at = None;
        }

        // Particles: eaten grains into the mouth, flying grains land back in the sand, dust fades.
        let mouth = self.mouth();
        self.flyers.update(dt, env, mouth, 520.0 * s, GRAVITY * s);
        self.emotes.update(dt, s);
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
        if self.dig_suck {
            // Dug sand flicks back between the legs in short, low arcs and lands in a spoil heap
            // from just behind the hole to just behind the hind feet.
            let g = GRAVITY * s;
            let [x0, g0, x1, g1] = self.dig_ground;
            for gr in grains {
                let pos = [(gr[0] as f32 + 0.5) * cell, (gr[1] as f32 + 0.5) * cell - 4.0 * s];
                let local = 30.0 - 125.0 * rng.f().powf(0.8);
                let tx = self.x + local * s * self.facing;
                let k = if (x1 - x0).abs() > 1.0 { (tx - x0) / (x1 - x0) } else { 0.0 };
                let dy = g0 + (g1 - g0) * k - pos[1];
                let mut vy = -(150.0 + rng.f() * 90.0) * s;
                if vy * vy + 2.0 * g * dy < 0.0 {
                    // Uphill: throw just high enough.
                    vy = -(2.0 * g * -dy).sqrt() * 1.15 - 20.0 * s;
                }
                let t = (-vy + (vy * vy + 2.0 * g * dy).max(0.0).sqrt()) / g;
                let vel = [(tx - pos[0]) / t.max(0.05), vy];
                self.flyers.throw(pos, vel, gr[2], 3.4 * s.max(0.7));
            }
        } else {
            self.dry_t = 0.0;
            self.bitten = true;
            self.eaten += grains.len() as u64;
            for (i, g) in grains.iter().enumerate() {
                if i % 3 == 0 {
                    let pos = [(g[0] as f32 + 0.5) * cell, (g[1] as f32 + 0.5) * cell];
                    self.flyers.eat(pos, g[2], 3.0 * s.max(0.7));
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
        let hp = |l: V2| self.head_pt(l);
        rig.on = id_of("pug");
        let r = self.roll_angle();
        let pb = self.pitch() * f;
        let ph = self.head_pitch() * f;
        let b = self.world(self.pitched([BODY[0], BODY[1]]));
        rig.body = [b[0], b[1], BODY[2] * s, BODY[3] * s];
        let hd = self.world(hp([HEAD[0], HEAD[1]]));
        rig.head = [hd[0], hd[1], HEAD[2] * s, 18.0 * s];
        let mz = self.world(hp([MUZZLE[0], MUZZLE[1]]));
        rig.cheek = [mz[0], mz[1], MUZZLE[2] * s, self.nose_twitch];
        let er = self.world(hp([EAR[0], EAR[1]]));
        let ear_flop = 0.55 + 0.12 * (self.t * 9.0).sin() * self.walk - 0.25 * self.happy;
        rig.ear = [er[0], er[1], EAR[2] * s, EAR[3] * s];
        rig.misc = [ear_flop * f - r * f + ph, f, self.blink * (1.0 - self.happy), 2.2];
        let ey = self.world(hp([EYE[0], EYE[1]]));
        rig.eye = [ey[0], ey[1], EYE[2] * s, 0.0];
        // Body and head pitch (world radians) for the shader.
        rig.trunk[0] = [pb, ph, 0.0, 0.0];
        // Pupils look at the pointer (or ahead).
        let look = match self.look_at {
            Some(t) => {
                let d = sub(t, ey);
                mul(d, 1.0 / len(d).max(1.0))
            }
            None => [f * 0.4, if self.head_dip > 0.5 { 0.5 } else { 0.0 }],
        };
        rig.tusk = [look[0] * EYE[2] * s * 0.32, look[1] * EYE[2] * s * 0.32, self.happy, self.tongue];
        // Legs: hip to paw with a joint that points backward on all four.
        let paws = self.paws();
        for (i, hip) in HIPS.iter().enumerate() {
            let hw = self.world(self.pitched(*hip));
            rig.legs[i] = [hw[0], hw[1], paws[i][0], paws[i][1]];
            let toward = -self.facing;
            let len = -hip[1] * LEG_SLACK * s;
            rig.set_knee(i, leg_joint(hw, paws[i], len * 0.5, len * 0.5, toward));
        }
        rig.leg_r = [17.0 * s, 15.0 * s, 0.0, 0.0];
        let tb = self.world(self.pitched(TAIL));
        let wag = (self.t * (8.0 + 22.0 * self.wag_fast)).sin() * (0.25 + 0.25 * self.wag_fast);
        rig.tail = [tb[0], tb[1], wag * f - r * f + pb, 15.0 * s];
        let m = self.mouth();
        let open = if self.state == State::Eat { 0.25 + 0.45 * self.flick } else { 0.6 * self.tongue };
        rig.mouth = [m[0], m[1], MOUTH[2] * s, open];
        // Tongue tip: lolling while happy; while eating just the tip darts out (pug-sized).
        let loll = add(m, [f * 6.0 * s, 20.0 * s]);
        let lick = self.lick_tip();
        let tip = if self.state == State::Eat { lerp(m, lick, self.flick) } else { lerp(m, loll, self.tongue) };
        rig.trunk[11] = [tip[0], tip[1], 5.5 * s, 0.0];
        // Coat: fawn tinted a little toward the theme, black mask and ears, pink tongue.
        let theme = [(pal.orange[0] + pal.yellow[0]) * 0.5, (pal.orange[1] + pal.yellow[1]) * 0.5, (pal.orange[2] + pal.yellow[2]) * 0.5];
        rig.body_col = mix3([0.86, 0.71, 0.51], theme, 0.12);
        rig.dark_col = mix3([0.11, 0.09, 0.09], [pal.brown[0], pal.brown[1], pal.brown[2]], 0.12);
        rig.ear_col = [0.93, 0.47, 0.55, 1.0];
        rig.tip_col = pal.accent;
        // Bounding box: body, head, tail, legs and hearts.
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        let mut grow = |p: V2, r: f32| {
            lo = [lo[0].min(p[0] - r), lo[1].min(p[1] - r)];
            hi = [hi[0].max(p[0] + r), hi[1].max(p[1] + r)];
        };
        grow(b, BODY[2].max(BODY[3]) * s + 6.0 * s);
        grow(hd, HEAD[2] * s + 30.0 * s);
        grow(mz, MUZZLE[2] * s + 30.0 * s);
        grow(tb, 34.0 * s);
        grow(tip, 10.0 * s);
        for l in &rig.legs {
            grow([l[2], l[3]], 16.0 * s);
        }
        for p in self.emotes.points() {
            grow(p, 16.0 * s);
        }
        rig.bbox = [lo[0] - 4.0, lo[1] - 4.0, hi[0] + 4.0, hi[1] + 4.0];
        self.flyers.draw(particles);
        self.emotes.draw(particles, s);
    }

    fn eaten(&self) -> u64 {
        self.eaten
    }

    fn finished(&self) -> bool {
        self.state == State::Gone
    }

    fn status(&self) -> String {
        format!("pug {:?}, eaten {} of {}, pets {}", self.state, self.eaten, self.appetite, self.pets)
    }

    fn danger(&self) -> Option<(f32, f32, f32)> {
        matches!(self.state, State::Dig | State::Eat).then(|| {
            let p = self.paw();
            (p[0], p[1], 40.0 * self.s)
        })
    }

    fn name(&self) -> &'static str {
        "pug"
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
        if matches!(self.state, State::Gone) {
            return;
        }
        self.look_at = Some([at.0, at.1]);
        self.look_until = self.t + 2.0;
        if held {
            self.hold_from.get_or_insert(self.t);
            self.pet_t = 0.0;
            return;
        }
        self.pets += 1;
        self.session_pets += 1;
        self.pet_t = 0.0;
        if !matches!(self.state, State::Pet | State::Roll) {
            // Resume what it was doing; mid-trot in or out it carries on afterwards.
            self.resume = match self.state {
                State::Sneeze | State::Zoomie => State::Exit,
                s => s,
            };
            self.set(State::Pet);
        }
        let mut rng = Rng::new((self.t * 1000.0) as u64 + self.pets as u64);
        self.burst_hearts(4, &mut rng);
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
        18.0 * self.s
    }

    fn feet(&self) -> Vec<[f32; 2]> {
        if self.roll > 0.0 { Vec::new() } else { self.paws().to_vec() }
    }

    fn pets(&self) -> u32 {
        self.pets
    }
}
