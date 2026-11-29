//! What the dali and psychedelic visitor styles need beyond the creature's own rig, filled
//! into [`Rig::geo`] each frame by the zoo:
//!
//! - dali: the ground line under the visitor and how its legs are drawn longer. The shader
//!   stretches the bottom `leg_frac` of the visitor's height by `stretch` (raising everything
//!   above it), thins it, lets the body's underside droop in drips and casts a long shadow
//!   across the sand. The elephant instead walks on stilt legs of its own (its rig, chosen
//!   when a visit starts), so only the drips and shadow apply to it. The clickable box and
//!   petting follow the raised body.
//! - psychedelic: the visit's running time, for colour bands that flow while it is on screen,
//!   and which poster palette the visitor wears (each has its own).

use super::{Env, Rig};
use crate::config::VisitorStyle;
use std::cell::Cell;

/// Per visitor: the share of its height that is legs (stretched), the stretch, how much the
/// legs thin (per side, as a share of its height), and the height (share) above which its
/// underside drips.
fn legs(name: &str) -> (f32, f32, f32, f32) {
    match name {
        "camel" => (0.42, 1.5, 0.018, 0.46),
        "ostrich" => (0.42, 1.3, 0.003, 0.46),
        "cat" => (0.3, 1.7, 0.016, 0.33),
        "pug" => (0.28, 1.8, 0.014, 0.31),
        "anteater" => (0.3, 1.7, 0.016, 0.33),
        "beetle" => (0.42, 1.5, 0.004, 0.45),
        "rake" => (0.4, 1.5, 0.008, 0.43),
        // Stilts of its own.
        "elephant" => (0.0, 1.0, 0.0, 0.62),
        _ => (0.0, 1.0, 0.0, 0.3),
    }
}

/// Psychedelic: the visitor's palette number in the shader (`psy_pal_col`), plus one; 0 picks
/// one from its body colour.
fn psy_palette(name: &str) -> f32 {
    let order = ["cat", "elephant", "pug", "ostrich", "beetle", "anteater", "camel", "sandworm", "rake"];
    order.iter().position(|&n| n == name).map_or(0.0, |i| i as f32 + 1.0)
}

pub struct StyleGeo {
    style: VisitorStyle,
    /// Seconds into the visit.
    t: f32,
    /// Ground line under the visitor: a point (x, y) and its slope (dy/dx), and the visitor's
    /// height above it (smoothed so the raised body doesn't bounce with every step); h = 0
    /// until it has been measured.
    line: [f32; 3],
    h: f32,
    /// The visitor's own drawn box last frame (before the style grew it).
    last: Cell<[f32; 4]>,
}

impl StyleGeo {
    pub fn new(style: VisitorStyle) -> StyleGeo {
        StyleGeo { style, t: 0.0, line: [0.0; 3], h: 0.0, last: Cell::new([0.0; 4]) }
    }

    pub fn set_style(&mut self, style: VisitorStyle) {
        self.style = style;
    }

    /// A new visitor walks in.
    pub fn begin(&mut self) {
        self.t = 0.0;
        self.h = 0.0;
        self.last.set([0.0; 4]);
    }

    pub fn update(&mut self, dt: f32, env: &Env) {
        self.t += dt;
        let b = self.last.get();
        if self.style != VisitorStyle::Dali || b[2] <= b[0] {
            return;
        }
        // Least-squares line through the sand surface under the box.
        let n = 9;
        let (mut sx, mut sy, mut sxx, mut sxy) = (0.0, 0.0, 0.0, 0.0);
        for k in 0..n {
            let x = b[0] + (b[2] - b[0]) * k as f32 / (n - 1) as f32;
            let y = env.ground(x.clamp(0.0, env.w_px - 1.0));
            sx += x;
            sy += y;
            sxx += x * x;
            sxy += x * y;
        }
        let nf = n as f32;
        let (mx, my) = (sx / nf, sy / nf);
        let var = sxx / nf - mx * mx;
        let slope = if var > 1.0 { ((sxy / nf - mx * my) / var).clamp(-0.45, 0.45) } else { 0.0 };
        self.line = [mx, my, slope];
        let target = (my - b[1]).max(1.0);
        self.h = if self.h <= 0.0 { target } else { self.h + (target - self.h) * (dt * 1.5).min(1.0) };
    }

    /// Leg zone height, stretch and the lift of everything above it (px), for `name`.
    fn stretch(&self, name: &str) -> (f32, f32, f32) {
        let (frac, m, _, _) = legs(name);
        let lz = frac * self.h;
        (lz, m, (m - 1.0) * lz)
    }

    fn active(&self) -> bool {
        self.style == VisitorStyle::Dali && self.h > 0.0
    }

    /// After the creature drew its rig: fill `rig.geo` and grow the box to the raised body.
    pub fn apply(&self, rig: &mut Rig, name: &str) {
        self.last.set(rig.bbox);
        rig.geo[1][3] = self.t;
        if self.style == VisitorStyle::Psychedelic {
            rig.geo[2][1] = psy_palette(name);
        }
        if !self.active() {
            return;
        }
        let (_, _, thin, drip) = legs(name);
        let (lz, m, lift) = self.stretch(name);
        let [x, y, slope] = self.line;
        rig.geo[0] = [x, y, slope, lz];
        rig.geo[1] = [m, (thin * self.h).max(0.0), drip * self.h, self.t];
        rig.geo[2] = [self.h, 0.0, 0.0, 0.0];
        rig.bbox[1] -= lift;
    }

    /// The clickable box of the visitor as drawn.
    pub fn hitbox(&self, b: [f32; 4], name: &str) -> [f32; 4] {
        if !self.active() {
            return b;
        }
        [b[0], b[1] - self.stretch(name).2, b[2], b[3]]
    }

    /// A point on the visitor as drawn, back on its rig.
    pub fn unwarp(&self, at: (f32, f32), name: &str) -> (f32, f32) {
        if !self.active() {
            return at;
        }
        let (lz, m, lift) = self.stretch(name);
        let base = self.line[1] + self.line[2] * (at.0 - self.line[0]);
        let h = base - at.1;
        let hs = if h <= 0.0 { h } else if h < m * lz { h / m } else { h - lift };
        (at.0, base - hs)
    }
}
