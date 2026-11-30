//! Constellation style: the stars a visitor is drawn with, read from its posed [`Rig`]. Every
//! creature reuses the rig's slots differently, so each has its own short star list here; the
//! render shader draws the stars, the lines between them and a faint outline behind.
//!
//! `rig.stars[i]` = (x, y, magnitude 0..1, w): w % 100 is the star it joins (index + 1, 0 =
//! none) and w / 100 a face radius in pixels: the outline is drawn clearer within it so eyes
//! and mouths still read;
//! `rig.twinkle.x` = seconds the visitor has been drawn (the twinkle clock).

use super::{REGISTRY, Rig};

pub const STARS: usize = 24;

type V2 = [f32; 2];

/// Magnitudes: eyes brightest, then head, feet and tips, then the in-between joints.
const EYE: f32 = 1.0;
const HEAD: f32 = 0.85;
const TIP: f32 = 0.6;
const JOINT: f32 = 0.35;
const FAINT: f32 = 0.25;

struct Chart<'a> {
    rig: &'a mut Rig,
    n: usize,
}

impl Chart<'_> {
    /// Add a star joined to `to` (an index from an earlier `star`), returning its index.
    fn star(&mut self, p: V2, mag: f32, to: Option<usize>) -> usize {
        if self.n >= STARS || mag <= 0.0 || !(p[0].is_finite() && p[1].is_finite()) {
            return to.unwrap_or(usize::MAX);
        }
        let link = to.filter(|&j| j < self.n).map_or(0.0, |j| j as f32 + 1.0);
        self.rig.stars[self.n] = [p[0], p[1], mag.min(1.0), link];
        self.n += 1;
        self.n - 1
    }

    /// Draw the outline clearer within `radius` pixels of star `i` (a face).
    fn face(&mut self, i: usize, radius: f32) {
        if i < self.n {
            self.rig.stars[i][3] += 100.0 * radius.round().clamp(1.0, 600.0);
        }
    }

    /// hip -> knee -> foot (a straight leg's knee is the midpoint), joined to `to`.
    fn leg(&mut self, hip: V2, knee: V2, foot: V2, to: Option<usize>, dim: f32) {
        let knee = if knee == [0.0, 0.0] { mid(hip, foot) } else { knee };
        let h = self.star(hip, JOINT * dim, to);
        let k = self.star(knee, JOINT * dim, Some(h));
        self.star(foot, TIP * dim, Some(k));
    }
}

fn xy(v: [f32; 4]) -> V2 {
    [v[0], v[1]]
}

fn zw(v: [f32; 4]) -> V2 {
    [v[2], v[3]]
}

fn mid(a: V2, b: V2) -> V2 {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

fn knee(rig: &Rig, leg: usize) -> V2 {
    let k = rig.knees[leg / 2];
    if leg % 2 == 0 { xy(k) } else { zw(k) }
}

/// Fill `rig.stars` for the creature the rig shows (after its `draw`).
pub fn chart(rig: &mut Rig, age: f32) {
    rig.stars = [[0.0; 4]; STARS];
    rig.twinkle = [age % 1000.0, 0.0, 0.0, 0.0];
    let Some(name) = (rig.on as usize).checked_sub(1).and_then(|i| REGISTRY.get(i)).map(|s| s.name) else {
        return;
    };
    let r = *rig;
    let mut c = Chart { rig, n: 0 };
    match name {
        "elephant" => elephant(&mut c, &r),
        "pug" => pug(&mut c, &r),
        "cat" => cat(&mut c, &r),
        "ostrich" => ostrich(&mut c, &r),
        "beetle" => beetle(&mut c, &r),
        "anteater" => anteater(&mut c, &r),
        "camel" => camel(&mut c, &r),
        "sandworm" => sandworm(&mut c, &r),
        "rake" => rake(&mut c, &r),
        _ => {}
    }
}

/// The four-legged rigs (legs = hip, foot; far hind, far front, near hind, near front): the
/// near hips make the spine, far hips hang off them.
fn quadruped(c: &mut Chart, r: &Rig, tail_base: V2) -> (usize, usize) {
    let tb = c.star(tail_base, JOINT, None);
    let rump = c.star(xy(r.legs[2]), JOINT, Some(tb));
    let withers = c.star(xy(r.legs[3]), JOINT, Some(rump));
    let k2 = c.star(knee(r, 2).map_or_mid(xy(r.legs[2]), zw(r.legs[2])), JOINT, Some(rump));
    c.star(zw(r.legs[2]), TIP, Some(k2));
    let k3 = c.star(knee(r, 3).map_or_mid(xy(r.legs[3]), zw(r.legs[3])), JOINT, Some(withers));
    c.star(zw(r.legs[3]), TIP, Some(k3));
    c.leg(xy(r.legs[0]), knee(r, 0), zw(r.legs[0]), Some(rump), 0.7);
    c.leg(xy(r.legs[1]), knee(r, 1), zw(r.legs[1]), Some(withers), 0.7);
    (tb, withers)
}

trait OrMid {
    fn map_or_mid(self, a: V2, b: V2) -> V2;
}

impl OrMid for V2 {
    fn map_or_mid(self, a: V2, b: V2) -> V2 {
        if self == [0.0, 0.0] { mid(a, b) } else { self }
    }
}

fn elephant(c: &mut Chart, r: &Rig) {
    let (tb, withers) = quadruped(c, r, xy(r.tail));
    let t2 = [f32::from_bits(r._p[1]), f32::from_bits(r._p[2])];
    let tm = c.star(t2, FAINT, Some(tb));
    c.star(zw(r.tail), TIP, Some(tm));
    let h = c.star(xy(r.head), HEAD, Some(withers));
    c.face(h, r.head[2] * 1.5);
    c.star(xy(r.eye), EYE, Some(h));
    c.star(xy(r.ear), FAINT, Some(h));
    c.star(zw(r.tusk), FAINT, Some(h));
    let mut prev = h;
    for i in [3, 7, 11] {
        prev = c.star(xy(r.trunk[i]), if i == 11 { TIP } else { JOINT }, Some(prev));
    }
}

fn pug(c: &mut Chart, r: &Rig) {
    let (tb, withers) = quadruped(c, r, xy(r.tail));
    // The curled tail: a star on the curl above the base.
    let a = r.tail[2];
    c.star([r.tail[0] + a.sin() * r.tail[3], r.tail[1] - a.cos() * r.tail[3]], TIP * 0.8, Some(tb));
    let h = c.star(xy(r.head), HEAD, Some(withers));
    c.face(h, r.head[2] * 1.6);
    c.star(xy(r.eye), EYE, Some(h));
    let m = c.star(xy(r.cheek), JOINT, Some(h));
    c.star(xy(r.mouth), FAINT, Some(m));
    c.star(xy(r.ear), FAINT, Some(h));
}

fn cat(c: &mut Chart, r: &Rig) {
    // Spine: tail root, haunch, chest, head; legs: hips with hocks (hind) or knees (front).
    let root = c.star(xy(r.trunk[0]), JOINT, None);
    let haunch = c.star(xy(r.body), JOINT, Some(root));
    let chest = c.star(zw(r.body), JOINT, Some(haunch));
    let h = c.star(xy(r.head), HEAD, Some(chest));
    c.face(h, r.head[2] * 1.7);
    c.star(xy(r.eye), EYE * (r.eye[2] / (r.eye[2] + 2.0)).max(0.3), Some(h));
    if r.tail[2] > 1.0 {
        c.star(xy(r.tail), EYE * 0.8 * r.tail[2] / (r.tail[2] + 2.0), Some(h));
    }
    c.star(xy(r.cheek), FAINT, Some(h));
    c.leg(xy(r.legs[2]), zw(r.mouth), zw(r.legs[2]), Some(haunch), 1.0);
    c.leg(xy(r.legs[3]), knee(r, 3), zw(r.legs[3]), Some(chest), 1.0);
    c.leg(xy(r.legs[0]), xy(r.mouth), zw(r.legs[0]), Some(haunch), 0.7);
    c.leg(xy(r.legs[1]), knee(r, 1), zw(r.legs[1]), Some(chest), 0.7);
    let mut prev = root;
    for i in [4, 8, 11] {
        prev = c.star(xy(r.trunk[i]), if i == 11 { TIP } else { FAINT }, Some(prev));
    }
}

fn ostrich(c: &mut Chart, r: &Rig) {
    let buried = r.mouth[3] > 0.5;
    let tail = c.star(xy(r.tail), TIP * 0.8, None);
    let body = c.star(xy(r.body), JOINT, Some(tail));
    let mut prev = body;
    // Buried, the neck goes into the sand below the clip line; its stars go out there.
    let shown = |p: V2| !buried || p[1] < r.mouth[1];
    for i in [0, 4, 8] {
        if shown(xy(r.trunk[i])) {
            prev = c.star(xy(r.trunk[i]), JOINT, Some(prev));
        }
    }
    if shown(xy(r.head)) {
        let h = c.star(xy(r.head), HEAD, Some(prev));
        c.face(h, r.head[2] * 2.2);
        c.star(xy(r.eye), EYE, Some(h));
        c.star(zw(r.cheek), FAINT, Some(h));
    }
    for (leg, dim) in [(2, 1.0), (0, 0.7)] {
        let hip = c.star(xy(r.legs[leg]), JOINT * dim, Some(body));
        let k = c.star(zw(r.legs[leg]), JOINT * dim, Some(hip));
        let f = c.star(xy(r.legs[leg + 1]), TIP * dim, Some(k));
        c.star(zw(r.legs[leg + 1]), FAINT * dim, Some(f));
    }
}

fn anteater(c: &mut Chart, r: &Rig) {
    // Tail plume joints trunk[7..12] (base to tip), snout trunk[0..7] (face to tip).
    let (tb, withers) = quadruped(c, r, xy(r.tail));
    let tm = c.star(xy(r.trunk[9]), FAINT, Some(tb));
    c.star(xy(r.trunk[11]), TIP, Some(tm));
    let neck = c.star(xy(r.cheek), FAINT, Some(withers));
    let h = c.star(xy(r.head), HEAD, Some(neck));
    c.face(h, r.head[2] * 1.8);
    c.star(xy(r.eye), EYE, Some(h));
    let s = c.star(xy(r.trunk[3]), FAINT, Some(h));
    // The snout tip sinks into the sand while it eats; its star goes out with it.
    if r.trunk[0][3] < 0.5 {
        c.star(xy(r.trunk[6]), TIP, Some(s));
    }
}

fn camel(c: &mut Chart, r: &Rig) {
    // Tail rope: root, tail.zw, trunk[9].zw, tip trunk[10].zw; knees trunk[7..11].xy.
    let tip = c.star(zw(r.trunk[10]), TIP, None);
    let tm = c.star(zw(r.trunk[9]), FAINT, Some(tip));
    let tb = c.star(xy(r.tail), JOINT, Some(tm));
    let rump = c.star(xy(r.legs[2]), JOINT, Some(tb));
    let hump = c.star(xy(r.trunk[11]), HEAD * 0.8, Some(rump));
    let withers = c.star(xy(r.legs[3]), JOINT, Some(hump));
    for (leg, top, dim) in [(2, rump, 1.0), (3, withers, 1.0), (0, rump, 0.7), (1, withers, 0.7)] {
        let start = if dim < 1.0 { c.star(xy(r.legs[leg]), JOINT * dim, Some(top)) } else { top };
        let k = c.star(xy(r.trunk[7 + leg]), JOINT * dim, Some(start));
        c.star(zw(r.legs[leg]), TIP * dim, Some(k));
    }
    let mut prev = withers;
    for i in [0, 3, 6] {
        prev = c.star(xy(r.trunk[i]), JOINT, Some(prev));
    }
    let h = c.star(xy(r.head), EYE, Some(prev));
    c.face(h, r.head[2] * 1.6);
    let m = c.star(xy(r.mouth), TIP, Some(h));
    c.face(m, r.mouth[2] * 2.0);
}

/// The beetle draws in its local frame (right-facing, y down, before scaling).
fn beetle(c: &mut Chart, r: &Rig) {
    let (s, fs, sq, ang) = (r.body[3], r.misc[0], r.misc[1], r.body[2]);
    let sg = if fs >= 0.0 { 1.0 } else { -1.0 };
    let (sn, cs) = (sg * ang).sin_cos();
    let w = |l: V2| -> V2 {
        let q = [l[0] * fs * s, l[1] * sq * s];
        [r.body[0] + cs * q[0] - sn * q[1], r.body[1] + sn * q[0] + cs * q[1]]
    };
    let rear = c.star(w([-34.0, 2.0]), TIP * 0.8, None);
    let dome = c.star(w([-8.0, -21.0]), JOINT, Some(rear));
    let thorax = c.star(w([17.0, -12.0]), JOINT, Some(dome));
    let h = c.star(w([31.0, 4.0]), HEAD, Some(thorax));
    c.face(h, 16.0 * s);
    c.star(w([31.5, -0.5]), EYE, Some(h));
    let aa = -0.75 + r.misc[2] * 1.5 + r.ear[0];
    c.star(w([37.0 + 15.0 * aa.cos(), 1.0 + 15.0 * aa.sin()]), FAINT, Some(h));
    // Near legs (knee, foot in legs[3], tail, mouth); hips as in beetle.wgsl.
    let hips: [V2; 3] = [[20.0, 10.0], [6.0, 12.0], [-10.0, 12.0]];
    for (i, slot) in [r.legs[3], r.tail, r.mouth].into_iter().enumerate() {
        let hp = c.star(w(hips[i]), FAINT, Some(if i == 0 { thorax } else { dome }));
        let k = c.star(w(xy(slot)), FAINT, Some(hp));
        c.star(w(zw(slot)), JOINT, Some(k));
    }
    // The ball: a ring of stars round its rim.
    if r.head[2] > 1.0 {
        let (bx, by, br, rot) = (r.head[0], r.head[1], r.head[2], r.head[3]);
        let mut first = None;
        let mut prev = None;
        for k in 0..5 {
            let a = rot + k as f32 * 1.2566;
            let p = [bx + a.cos() * br * 0.8, by + a.sin() * br * r.cheek[1].max(0.3) * 0.8];
            let i = c.star(p, if k == 0 { TIP } else { FAINT }, prev);
            first.get_or_insert(i);
            prev = Some(i);
        }
        if let (Some(f), Some(l)) = (first, prev) {
            // Close the ring: the first star joins the last.
            if f < c.n && l < c.n {
                c.rig.stars[f][3] = l as f32 + 1.0;
            }
        }
    }
}

/// The dredger (local frame: right-facing, origin bottom centre) and, above the sand, the worm.
fn sandworm(c: &mut Chart, r: &Rig) {
    if r.cheek[2] > 0.5 {
        let s = r.body[3];
        let f = if r.misc[0] >= 0.0 { 1.0 } else { -1.0 };
        let (sn, cs) = (f * r.body[2]).sin_cos();
        let w = |l: V2| -> V2 {
            let q = [l[0] * f * s, l[1] * s];
            [r.body[0] + cs * q[0] - sn * q[1], r.body[1] + sn * q[0] + cs * q[1]]
        };
        let back = c.star(w([-240.0, -36.0]), TIP, None);
        let front = c.star(w([200.0, -36.0]), TIP, Some(back));
        let hull = c.star(w([140.0, -206.0]), JOINT, Some(front));
        let stern = c.star(w([-268.0, -206.0]), JOINT, Some(back));
        let h1 = c.star(w([-142.0, -300.0]), JOINT, Some(stern));
        let h2 = c.star(w([112.0, -300.0]), JOINT, Some(h1));
        if hull < c.n && h2 < c.n {
            c.rig.stars[hull][3] = h2 as f32 + 1.0;
        }
        let cab = c.star(w([-262.0, -272.0]), FAINT, Some(stern));
        c.star(w([-205.0, -290.0]), EYE * (0.6 + 0.4 * r.misc[2]), Some(cab));
        let boom = c.star(w([250.0, -45.0]), TIP, Some(front));
        c.star(w([72.0, -316.0]), JOINT, Some(boom));
    }
    if r.ear[3] > 0.05 {
        // The lost wheel: a hub and a ring of four rim stars turning with it.
        let (x, y, turn, alpha) = (r.ear[0], r.ear[1], r.ear[2], r.ear[3]);
        let rad = 27.0 * r.body[3];
        let hub = c.star([x, y], HEAD * alpha, None);
        let mut prev = None;
        let mut first = None;
        for k in 0..4 {
            let a = turn + k as f32 * std::f32::consts::FRAC_PI_2;
            let i = c.star([x + a.cos() * rad, y + a.sin() * rad], JOINT * alpha, prev.or(Some(hub)));
            first.get_or_insert(i);
            prev = Some(i);
        }
        if let (Some(f), Some(l)) = (first, prev)
            && f < c.n
            && l < c.n
        {
            c.rig.stars[f][3] = l as f32 + 1.0;
        }
    }
    if r.tusk[1] > 0.5 {
        // Sand surface heights: legs = 16 values at leg_r.x + k * leg_r.y.
        let ground = |x: f32| {
            let k = ((x - r.leg_r[0]) / r.leg_r[1].max(1.0)).round().clamp(0.0, 15.0) as usize;
            r.legs[k / 4][k % 4]
        };
        let joint = |i: usize| -> V2 { if i % 2 == 0 { xy(r.trunk[i / 2]) } else { zw(r.trunk[i / 2]) } };
        let mut prev = None;
        for i in (0..24).step_by(3) {
            let p = joint(i);
            if p[1] > ground(p[0]) - 4.0 || p == [0.0, 0.0] {
                prev = None;
                continue;
            }
            let mag = if i == 0 { EYE } else { 0.55 + 0.35 * (1.0 - i as f32 / 24.0) };
            let k = c.star(p, mag, prev);
            if i == 0 {
                c.face(k, r.tusk[2] * 2.6);
            }
            prev = Some(k);
        }
    }
}

fn rake(c: &mut Chart, r: &Rig) {
    // trunk: 0 tread centre (half-width), 1 body, 2 head, 3 antenna tip, 4 antenna base,
    // 5 shoulder.xy elbow.zw, 6 hand, 8 rake handle top, 9 rake head (half-width).
    let t = r.trunk;
    let hw = t[0][2];
    let ta = c.star([t[0][0] - hw, t[0][1]], TIP, None);
    let tb = c.star([t[0][0] + hw, t[0][1]], TIP, Some(ta));
    let body = c.star(xy(t[1]), JOINT, Some(tb));
    if ta < c.n && body < c.n {
        c.rig.stars[ta][3] = body as f32 + 1.0;
    }
    // The head star stays small: the screen face behind it carries the expression.
    let h = c.star(xy(t[2]), FAINT, Some(body));
    let dx = [t[4][0] - t[2][0], t[4][1] - t[2][1]];
    c.face(h, 2.2 * (dx[0] * dx[0] + dx[1] * dx[1]).sqrt());
    let base = c.star(xy(t[4]), FAINT, Some(h));
    c.star(xy(t[3]), EYE * (0.7 + 0.3 * t[3][2]), Some(base));
    let sh = c.star(xy(t[5]), FAINT, Some(body));
    let el = c.star(zw(t[5]), FAINT, Some(sh));
    let hand = c.star(xy(t[6]), JOINT, Some(el));
    let top = c.star(xy(t[8]), FAINT, Some(hand));
    let head = c.star(xy(t[9]), JOINT, Some(top));
    let rhw = t[9][2];
    c.star([t[9][0] - rhw, t[9][1]], TIP * 0.8, Some(head));
    c.star([t[9][0] + rhw, t[9][1]], TIP * 0.8, Some(head));
}
