//! CPU-side grid edits. The GPU owns the live grid; for rare edits (window rects changed,
//! carving) the grid is read back, edited here race-free, and uploaded again.
//! Cell values: 0 = empty, 1 = wall (window), >= 2 = a grain (low 31 bits are its colour seed).
//! Bit 31 marks a grain packed by carving: like pressed damp sand it holds a groove's shape
//! while it has sideways support.

pub const EMPTY: u32 = 0;
pub const WALL: u32 = 1;
pub const PACKED: u32 = 1 << 31;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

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
        2 + self.next() % 0x7FFF_FFF0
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
        self.idx(x, y).map_or(WALL, |i| self.data[i])
    }
    #[inline]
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

    pub fn grains(&self) -> usize {
        self.data.iter().filter(|&&v| v >= 2).count()
    }

    /// A rolling dune along the bottom plus a light dusting that will fall. Window rects are
    /// walls from the start; the dune fills each column up to the first wall.
    pub fn initial(w: i32, h: i32, density: f32, rects: &[CellRect], rng: &mut Rng) -> Grid {
        let mut g = Grid { w, h, data: vec![EMPTY; (w * h) as usize] };
        for r in rects {
            for y in r.y0.max(0)..r.y1.min(h) {
                for x in r.x0.max(0)..r.x1.min(w) {
                    g.data[(y * w + x) as usize] = WALL;
                }
            }
        }
        let total = density * (w * h) as f32;
        let avg = total * 0.88 / w as f32;
        let tau = std::f32::consts::TAU;
        let (p1, p2, p3) = (rng.f() * tau, rng.f() * tau, rng.f() * tau);
        for x in 0..w {
            let u = x as f32 / w as f32;
            let k = 1.0
                + 0.45 * (u * tau * 1.3 + p1).sin()
                + 0.25 * (u * tau * 3.1 + p2).sin()
                + 0.10 * (u * tau * 7.7 + p3).sin();
            let col = (avg * k.max(0.15)).round() as i32;
            for y in ((h - col.min(h))..h).rev() {
                if g.get(x, y) == WALL {
                    break;
                }
                let v = rng.grain();
                g.set(x, y, v);
            }
        }
        let dust = (total * 0.12) as usize;
        for _ in 0..dust {
            let x = (rng.next() % w as u32) as i32;
            let y = (rng.next() % (h as u32 * 4 / 5).max(1)) as i32;
            let v = rng.grain();
            g.put_if_empty(x, y, v);
        }
        g
    }

    /// Replace all walls with `rects`; grains under new walls are pushed out of the nearest
    /// side (or burst upward), never deleted. Grains on walls that vanished simply fall.
    pub fn apply_obstacles(&mut self, rects: &[CellRect], rng: &mut Rng) {
        let mut old_walls = Vec::new();
        for (k, c) in self.data.iter_mut().enumerate() {
            if *c == WALL {
                *c = EMPTY;
                old_walls.push(k);
            }
        }
        let mut displaced = Vec::new();
        for (i, r) in rects.iter().enumerate() {
            for y in r.y0.max(0)..r.y1.min(self.h) {
                for x in r.x0.max(0)..r.x1.min(self.w) {
                    let k = (y * self.w + x) as usize;
                    let v = self.data[k];
                    if v >= 2 {
                        displaced.push((x, y, i, v));
                    }
                    self.data[k] = WALL;
                }
            }
        }
        for (x, y, i, v) in displaced {
            self.push_out(x, y, rects[i], v, rng);
        }
        // Packed sand above a vanished wall must not float: unpack it, column by column, from
        // the lowest vanished row up.
        let mut vanished = vec![-1i32; self.w as usize];
        for k in old_walls {
            if self.data[k] != WALL {
                let (x, y) = (k as i32 % self.w, k as i32 / self.w);
                vanished[x as usize] = vanished[x as usize].max(y);
            }
        }
        for (x, &ymax) in vanished.iter().enumerate() {
            for y in 0..=ymax {
                let k = y as usize * self.w as usize + x;
                if self.data[k] >= 2 {
                    self.data[k] &= !PACKED;
                }
            }
        }
    }

    fn push_out(&mut self, x: i32, y: i32, r: CellRect, v: u32, rng: &mut Rng) {
        // (distance, dir) for left, right, up.
        let mut dirs = [
            (x - r.x0, 0u8),
            (r.x1 - 1 - x, 1u8),
            (y - r.y0, 2u8),
        ];
        // Random tie-break, then nearest first.
        if rng.next() & 1 == 1 {
            dirs.swap(0, 1);
        }
        dirs.sort_by_key(|d| d.0);
        for &(_, d) in &dirs {
            match d {
                0 | 1 => {
                    let (sx, dx) = if d == 0 { (r.x0 - 1, -1) } else { (r.x1, 1) };
                    let mut px = sx;
                    let mut reach = 0;
                    for _ in 0..12 {
                        match self.try_put(px, y, v) {
                            Some(true) => return,
                            Some(false) => {}
                            None => break,
                        }
                        reach += 1;
                        px += dx;
                    }
                    if reach == 0 {
                        continue;
                    }
                    // Row is packed beside the window: heap it up near the rim, spread over a
                    // few columns so it slumps into a slope instead of a single tower. The walk
                    // stops at other windows rather than tunnelling through them.
                    let cx = sx + dx * (rng.next() % reach as u32) as i32;
                    for yy in (0..y).rev() {
                        match self.try_put(cx, yy, v) {
                            Some(true) => return,
                            Some(false) => {}
                            None => break,
                        }
                    }
                }
                _ => {
                    for yy in (0..r.y0).rev() {
                        match self.try_put(x, yy, v) {
                            Some(true) => return,
                            Some(false) => {}
                            None => break,
                        }
                    }
                }
            }
        }
        self.place_anywhere(x, y, v);
    }

    /// Some(true): placed; Some(false): cell holds sand (keep walking); None: wall or edge.
    fn try_put(&mut self, x: i32, y: i32, v: u32) -> Option<bool> {
        let i = self.idx(x, y)?;
        match self.data[i] {
            EMPTY => {
                self.data[i] = v;
                Some(true)
            }
            WALL => None,
            _ => Some(false),
        }
    }

    /// Last resort: nearest empty cell by ring search. Never deletes a grain.
    fn place_anywhere(&mut self, x: i32, y: i32, v: u32) {
        for rad in 1..self.w.max(self.h) {
            for dy in -rad..=rad {
                for dx in [-rad, rad] {
                    if self.put_if_empty(x + dx, y + dy, v) {
                        return;
                    }
                }
            }
            for dx in -rad + 1..rad {
                for dy in [-rad, rad] {
                    if self.put_if_empty(x + dx, y + dy, v) {
                        return;
                    }
                }
            }
        }
    }

    /// Carve a groove of radius `r` cells along a->b (cell coords). Grains in the groove move
    /// to its rims.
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
                if v < 2 {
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
                // Packed solid sideways: pile it on the surface beside the groove, spread thinly
                // over a wide band of columns away from the edge so it does not pour back in.
                let mut dir = if nx.abs() > 0.2 { nx.signum() } else if rng.next() & 1 == 0 { 1.0 } else { -1.0 };
                'rims: for _ in 0..2 {
                    let off = r + 3.0 + rng.f() * 8.0 * r;
                    let cx = (qx + dir * off).floor() as i32;
                    for yy in (0..=y).rev() {
                        if closest(cx as f32 + 0.5, yy as f32 + 0.5).0 <= r {
                            continue;
                        }
                        match self.try_put(cx, yy, v) {
                            Some(true) => {
                                placed = true;
                                break 'rims;
                            }
                            Some(false) => {}
                            None => break,
                        }
                    }
                    dir = -dir;
                }
            }
            if !placed {
                self.place_anywhere(x, y, v);
            }
        }
        // Press the groove walls: grains just outside the groove become packed.
        for y in y0..=y1 {
            for x in x0..=x1 {
                let k = (y * self.w + x) as usize;
                if self.data[k] >= 2 {
                    let d = closest(x as f32 + 0.5, y as f32 + 0.5).0;
                    if d > r && d <= r + 2.5 {
                        self.data[k] |= PACKED;
                    }
                }
            }
        }
    }
}
