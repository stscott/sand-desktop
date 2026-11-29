//! CPU-side grid edits. The GPU owns the live grid; for rare edits (carving, pouring,
//! dissolving a window) the grid is read back, edited here race-free, and uploaded again.
//!
//! Cell values: 0 = empty. A grain always has `OCC` set, so every grain is >= 2.
//! - `PAL` set: palette grain; the low 24 bits are a colour seed, tinted from the theme.
//! - `PAL` clear: the low 24 bits are the grain's own RGB (e.g. from a dissolved window).
//! - `PACKED`: pressed groove wall (holds shape while it has sideways support).
//!
//! The colour travels with the value through every move, so it needs no separate channel.

pub const EMPTY: u32 = 0;
pub const OCC: u32 = 1 << 29;
pub const PAL: u32 = 1 << 30;
pub const PACKED: u32 = 1 << 31;

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    pub fn f(&mut self) -> f32 {
        (self.next() >> 8) as f32 / (1u32 << 24) as f32
    }
    pub fn grain(&mut self) -> u32 {
        OCC | PAL | (self.next() & 0xFF_FFFF)
    }
}

pub struct Grid {
    pub w: i32,
    pub h: i32,
    pub data: Vec<u32>,
}

impl Grid {
    #[inline]
    fn idx(&self, x: i32, y: i32) -> Option<usize> {
        (x >= 0 && y >= 0 && x < self.w && y < self.h).then(|| (y * self.w + x) as usize)
    }
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u32 {
        self.idx(x, y).map_or(OCC, |i| self.data[i])
    }
    fn set(&mut self, x: i32, y: i32, v: u32) {
        if let Some(i) = self.idx(x, y) {
            self.data[i] = v;
        }
    }
    fn put_if_empty(&mut self, x: i32, y: i32, v: u32) -> bool {
        match self.idx(x, y) {
            Some(i) if self.data[i] == EMPTY => {
                self.data[i] = v;
                true
            }
            _ => false,
        }
    }

    /// Clear the packed (damp) flag in a rect (x0, y0, x1, y1 cells): tunnels there collapse.
    pub fn unpack(&mut self, r: [i32; 4]) {
        for y in r[1].max(0)..r[3].min(self.h) {
            for x in r[0].max(0)..r[2].min(self.w) {
                let k = (y * self.w + x) as usize;
                if self.data[k] != EMPTY {
                    self.data[k] &= !PACKED;
                }
            }
        }
    }

    pub fn grains(&self) -> usize {
        self.data.iter().filter(|&&v| v != EMPTY).count()
    }

    /// Asymmetric dunes from summed crests (long gentle windward slope, steep lee face toward
    /// the wind direction `wind_dir`), plus fine noise and a light dusting that will fall.
    pub fn initial(w: i32, h: i32, density: f32, wind_dir: f32, rng: &mut Rng) -> Grid {
        let mut g = Grid { w, h, data: vec![EMPTY; (w * h) as usize] };
        let total = density * (w * h) as f32;
        let avg = total * 0.9 / w as f32;
        let mut prof = vec![avg * 0.25; w as usize];
        let crests = 5 + (rng.next() % 3) as i32;
        for k in 0..crests {
            let c = (k as f32 + 0.2 + rng.f() * 0.6) / crests as f32 * w as f32;
            let hgt = avg * (0.9 + rng.f() * 1.3);
            let windward = hgt * (3.5 + rng.f() * 2.5); // ~10-16 deg
            let lee = hgt * 1.6; // ~32 deg
            for x in 0..w {
                // Distance measured along the wind: upwind of the crest is windward.
                let dx = (x as f32 - c) * wind_dir.signum();
                let y = if dx <= 0.0 {
                    let t = (1.0 + dx / windward).max(0.0);
                    hgt * t * t * (3.0 - 2.0 * t) // eased
                } else {
                    let t = (1.0 - dx / lee).max(0.0);
                    hgt * t.powf(0.8)
                };
                prof[x as usize] = prof[x as usize].max(avg * 0.25 + y);
            }
        }
        // Fine ripples from two octaves of value noise.
        let noise = |rng: &mut Rng, period: usize, amp: f32| -> Vec<f32> {
            let n = w as usize / period + 2;
            let pts: Vec<f32> = (0..n).map(|_| (rng.f() - 0.5) * amp).collect();
            (0..w as usize)
                .map(|x| {
                    let i = x / period;
                    let t = (x % period) as f32 / period as f32;
                    let t = t * t * (3.0 - 2.0 * t);
                    pts[i] * (1.0 - t) + pts[i + 1] * t
                })
                .collect()
        };
        let n1 = noise(rng, 48, avg * 0.25);
        let n2 = noise(rng, 11, avg * 0.06);
        let sum: f32 = prof.iter().sum();
        let scale = total * 0.9 / sum.max(1.0);
        for x in 0..w {
            let col = ((prof[x as usize] * scale + n1[x as usize] + n2[x as usize]).max(1.0))
                .round() as i32;
            for y in (h - col.min(h))..h {
                let v = rng.grain();
                g.set(x, y, v);
            }
        }
        let dust = (total * 0.1) as usize;
        for _ in 0..dust {
            let x = (rng.next() % w as u32) as i32;
            let y = (rng.next() % (h as u32 * 3 / 4).max(1)) as i32;
            let v = rng.grain();
            g.put_if_empty(x, y, v);
        }
        g
    }

    /// Nearest empty cell by ring search, up to `max_r`. Returns false if none.
    fn place_near(&mut self, x: i32, y: i32, v: u32, max_r: i32) -> bool {
        if self.put_if_empty(x, y, v) {
            return true;
        }
        for rad in 1..=max_r {
            for dy in -rad..=rad {
                for dx in [-rad, rad] {
                    if self.put_if_empty(x + dx, y + dy, v) {
                        return true;
                    }
                }
            }
            for dx in -rad + 1..rad {
                for dy in [-rad, rad] {
                    if self.put_if_empty(x + dx, y + dy, v) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Drop a heap of `amount` palette grains as a loose blob centred on (x, y).
    pub fn pour(&mut self, x: f32, y: f32, amount: usize, rng: &mut Rng) -> usize {
        let rad = (amount as f32 / std::f32::consts::PI).sqrt() * 1.25;
        let mut placed = 0;
        for _ in 0..amount * 2 {
            if placed >= amount {
                break;
            }
            let a = rng.f() * std::f32::consts::TAU;
            let d = rad * rng.f().sqrt();
            let v = rng.grain();
            if self.put_if_empty((x + a.cos() * d) as i32, (y + a.sin() * d) as i32, v) {
                placed += 1;
            }
        }
        placed
    }

    /// Insert dissolved window grains (cell coords, value) where their pixel was, so the window
    /// reads as turning into sand in place. Occupied targets take the nearest free cell close by.
    pub fn insert(&mut self, grains: &[(i32, i32, u32)]) -> usize {
        grains.iter().filter(|&&(x, y, v)| self.place_near(x, y, v, 3)).count()
    }

    /// Split a dissolving window (origin x0,y0; cw x ch cells; colour per cell) into `n`
    /// release bands that crumble from the bottom up in clumps. `density`: fraction of cells
    /// that become a grain. Also returns the window image for the render shader to show until
    /// each cell crumbles: per cell `(band + 1) << 24 | rgb`, band relative to this dissolve.
    #[allow(clippy::too_many_arguments)]
    pub fn crumble_bands(x0: i32, y0: i32, cw: i32, ch: i32, n: usize, density: f32, rgb: impl Fn(i32, i32) -> u32, rng: &mut Rng) -> (Vec<Vec<(i32, i32, u32)>>, Vec<u32>) {
        let mut bands = vec![Vec::new(); n];
        let mut ghost = vec![0u32; (cw * ch).max(0) as usize];
        let seed = rng.next();
        for y in 0..ch {
            for x in 0..cw {
                let up = 1.0 - (y as f32 + 0.5) / ch as f32;
                let clump = value_noise(x as f32 / 14.0, y as f32 / 14.0, seed);
                let t = (0.55 * up + 0.32 * clump + 0.13 * rng.f()).clamp(0.0, 0.999);
                let band = (t * n as f32) as usize;
                let c = rgb(x, y) & 0xFF_FFFF;
                ghost[(y * cw + x) as usize] = ((band as u32 + 1) << 24) | c;
                if rng.f() < density {
                    bands[band].push((x0 + x, y0 + y, OCC | c));
                }
            }
        }
        (bands, ghost)
    }

    /// Remove up to `n` random palette grains (new coloured grains take their place in the
    /// budget). Returns how many were removed.
    pub fn cull_palette(&mut self, n: usize, rng: &mut Rng) -> usize {
        let len = self.data.len() as u32;
        let mut removed = 0;
        for _ in 0..n * 8 {
            if removed >= n {
                break;
            }
            let i = (rng.next() % len) as usize;
            if self.data[i] & PAL != 0 {
                self.data[i] = EMPTY;
                removed += 1;
            }
        }
        removed
    }

    /// Carve a groove of radius `r` cells along a->b (cell coords). Grains in the groove move
    /// to its rims; the groove walls get packed.
    pub fn carve(&mut self, a: (f32, f32), b: (f32, f32), r: f32, rng: &mut Rng) {
        let (sx, sy) = (b.0 - a.0, b.1 - a.1);
        let len2 = sx * sx + sy * sy;
        let closest = |px: f32, py: f32| -> (f32, f32, f32) {
            let t = if len2 > 1e-6 {
                (((px - a.0) * sx + (py - a.1) * sy) / len2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let (qx, qy) = (a.0 + sx * t, a.1 + sy * t);
            (((px - qx).powi(2) + (py - qy).powi(2)).sqrt(), qx, qy)
        };
        let pad = r.ceil() as i32 + 4;
        let x0 = (a.0.min(b.0) as i32 - pad).max(0);
        let x1 = (a.0.max(b.0) as i32 + pad).min(self.w - 1);
        let y0 = (a.1.min(b.1) as i32 - pad).max(0);
        let y1 = (a.1.max(b.1) as i32 + pad).min(self.h - 1);
        let mut taken = Vec::new();
        for y in y0..=y1 {
            for x in x0..=x1 {
                let v = self.get(x, y);
                if v == EMPTY {
                    continue;
                }
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let (d, qx, qy) = closest(cx, cy);
                if d <= r {
                    self.set(x, y, EMPTY);
                    taken.push((x, y, v, cx - qx, cy - qy, qx, qy));
                }
            }
        }
        let len = len2.sqrt();
        for (x, y, v, mut nx, mut ny, qx, qy) in taken {
            let nl = (nx * nx + ny * ny).sqrt();
            if nl < 1e-3 {
                if len > 1e-3 {
                    let s = if rng.next() & 1 == 0 { 1.0 } else { -1.0 };
                    nx = -sy / len * s;
                    ny = sx / len * s;
                } else {
                    let ang = rng.f() * std::f32::consts::TAU;
                    nx = ang.cos();
                    ny = ang.sin();
                }
            } else {
                nx /= nl;
                ny /= nl;
            }
            let mut placed = false;
            'sides: for sign in [1.0f32, -1.0] {
                let mut t = 0.0;
                while t < 3.0 * r + 8.0 {
                    let px = qx + nx * sign * (r + 0.75 + t);
                    let py = qy + ny * sign * (r + 0.75 + t);
                    let (ix, iy) = (px.floor() as i32, py.floor() as i32);
                    if closest(ix as f32 + 0.5, iy as f32 + 0.5).0 > r && self.put_if_empty(ix, iy, v)
                    {
                        placed = true;
                        break 'sides;
                    }
                    t += 0.7;
                }
            }
            if !placed {
                // Packed solid sideways: spray it onto the surface beside the groove, spread
                // thinly over a wide band of columns so it does not pour back in.
                let mut dir = if nx.abs() > 0.2 { nx.signum() } else if rng.next() & 1 == 0 { 1.0 } else { -1.0 };
                'rims: for _ in 0..2 {
                    let off = r + 3.0 + rng.f() * 8.0 * r;
                    let cx = (qx + dir * off).floor() as i32;
                    for yy in (0..=y).rev() {
                        if closest(cx as f32 + 0.5, yy as f32 + 0.5).0 <= r {
                            continue;
                        }
                        if self.idx(cx, yy).is_none() {
                            break;
                        }
                        if self.put_if_empty(cx, yy, v) {
                            placed = true;
                            break 'rims;
                        }
                    }
                    dir = -dir;
                }
            }
            if !placed {
                self.place_near(x, y, v, self.w.max(self.h));
            }
        }
        // Press the groove walls: grains just outside the groove become packed.
        for y in y0..=y1 {
            for x in x0..=x1 {
                let k = (y * self.w + x) as usize;
                if self.data[k] != EMPTY {
                    let d = closest(x as f32 + 0.5, y as f32 + 0.5).0;
                    if d > r && d <= r + 2.5 {
                        self.data[k] |= PACKED;
                    }
                }
            }
        }
    }
}

/// Smooth 2D value noise in 0..1 (bilinear between hashed lattice points).
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let lattice = |ix: i32, iy: i32| {
        let mut h = (ix as u32).wrapping_mul(0x9E37_79B1) ^ (iy as u32).wrapping_mul(0x85EB_CA77) ^ seed;
        h ^= h >> 15;
        h = h.wrapping_mul(0x2C1B_3C6D);
        h ^= h >> 12;
        (h & 0xFFFF) as f32 / 65535.0
    };
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - ix as f32, y - iy as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = lattice(ix, iy) + (lattice(ix + 1, iy) - lattice(ix, iy)) * sx;
    let bottom = lattice(ix, iy + 1) + (lattice(ix + 1, iy + 1) - lattice(ix, iy + 1)) * sx;
    top + (bottom - top) * sy
}
