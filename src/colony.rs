//! An ant farm in the sand. A few ants arrive, pick a spot, and dig: a shaft down from an
//! entrance, branching tunnels and chambers. Every grain they dig is carried up one at a time
//! and dropped beside the entrance, building a mound. The colony grows slowly (more ants,
//! more tunnels) up to a cap.
//!
//! Ants run on the CPU at a low tick rate against a snapshot of the colony's rectangle of the
//! grid (read back from the GPU). They change the grid only through a few cell operations
//! (take a grain, put a grain, pack a wall) applied on the GPU, and only ever leave grains
//! where they rest, so no simulation steps are needed while the ants work. Tunnel walls are
//! packed (the carve's damp-sand flag) so they hold; when sand is disturbed the walls unpack
//! and the tunnels collapse, and the ants dig them out again.

use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};

use crate::grid::Rng;

pub const OP_TAKE: u32 = 1;
pub const OP_PUT: u32 = 2;
pub const OP_PACK: u32 = 3;
/// A creature puts a grain back (the cell or the first free one above it).
pub const OP_DROP: u32 = 4;
/// A foot presses the sand at a column: its surface grain moves to the top of the column in
/// the value (the print's rim), leaving a dent.
pub const OP_PRESS: u32 = 5;
pub const MAX_OPS: usize = 256;
pub const MAX_ANTS_DRAWN: usize = 128;

/// A cell operation for the GPU: x, y (cells), op, value.
pub type Op = [u32; 4];

/// Ant sprite for the render shader (pixels).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct AntSprite {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub phase: f32,
    pub carry: u32,
    pub size: f32,
    pub _p: [f32; 2],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
enum Task {
    /// Walking in from the edge of the colony area.
    Arrive,
    /// Heading to a tunnel cell to dig.
    ToDig,
    /// Carrying a grain up to the mound.
    ToMound,
    /// Nothing to do: stroll on the surface near the entrance.
    Idle,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ant {
    x: i32,
    y: i32,
    /// Last move direction (for drawing).
    dx: i32,
    dy: i32,
    carry: u32,
    task: Task,
    #[serde(skip)]
    path: Vec<(i32, i32)>,
    target: Option<(i32, i32)>,
    phase: f32,
    stuck: u32,
    /// Running from a hunter (its path leads up and out, away from the scare point).
    #[serde(skip)]
    scared: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Colony {
    /// Rectangle of the grid the colony lives in (cells).
    pub x0: i32,
    pub y0: i32,
    pub w: i32,
    pub h: i32,
    pub entrance: (i32, i32),
    /// Tunnel cells planned, in dig order (outward from the entrance).
    plan: Vec<(i32, i32)>,
    dug: HashSet<(i32, i32)>,
    pub ants: Vec<Ant>,
    pub dug_total: u64,
    branches: u32,
    max_ants: usize,
    mound_flip: bool,
    #[serde(skip)]
    pending: Vec<(usize, Op)>,
    /// A hunter's request for the next tick: the ant nearest (x, y), if within r cells, is
    /// eaten.
    #[serde(skip)]
    pub bite: Option<(f32, f32, f32)>,
    /// While set, the ants flee up out of the colony and scatter on the surface away from
    /// this point (cells).
    #[serde(skip)]
    pub scare: Option<(f32, f32)>,
    /// Ants eaten since the hunter last asked ([`Colony::take_eaten`]).
    #[serde(skip)]
    eaten: u32,
    /// Ants lost to hunters, not yet replaced (one comes back per 60 grains dug).
    #[serde(default)]
    lost: u32,
    /// The surface row (cells) of every grid column, for ants that fled the colony's rect
    /// and run on the open sand (empty: they cannot leave it).
    #[serde(skip)]
    pub ground: Vec<i32>,
}

/// Snapshot of the colony rectangle (cells, row-major) as last read back.
pub struct View<'a> {
    pub cells: &'a [u32],
    pub x0: i32,
    pub y0: i32,
    pub w: i32,
    pub h: i32,
}

impl View<'_> {
    fn get(&self, x: i32, y: i32) -> u32 {
        let (lx, ly) = (x - self.x0, y - self.y0);
        if lx < 0 || ly < 0 || lx >= self.w || ly >= self.h {
            return 1; // outside the snapshot: treat as solid
        }
        self.cells[(ly * self.w + lx) as usize]
    }
    fn filled(&self, x: i32, y: i32) -> bool {
        self.get(x, y) != 0
    }
    /// An ant can stand in an empty cell that touches sand (walls, floor or ceiling).
    fn walkable(&self, x: i32, y: i32) -> bool {
        if self.filled(x, y) || x <= self.x0 || x >= self.x0 + self.w - 1 || y <= self.y0 {
            return false;
        }
        (-1..=1).any(|dy| (-1..=1).any(|dx| (dx != 0 || dy != 0) && self.filled(x + dx, y + dy)))
    }
    /// Topmost grain row of column x within the view (the surface), or the view's bottom.
    fn surface(&self, x: i32) -> i32 {
        for y in self.y0..self.y0 + self.h {
            if self.filled(x, y) {
                return y;
            }
        }
        self.y0 + self.h
    }
}

fn rasterize_disc(out: &mut Vec<(i32, i32)>, cx: f32, cy: f32, rx: f32, ry: f32) {
    let (x0, x1) = ((cx - rx).floor() as i32, (cx + rx).ceil() as i32);
    let (y0, y1) = ((cy - ry).floor() as i32, (cy + ry).ceil() as i32);
    for y in y0..=y1 {
        for x in x0..=x1 {
            let (dx, dy) = ((x as f32 + 0.5 - cx) / rx, (y as f32 + 0.5 - cy) / ry);
            if dx * dx + dy * dy <= 1.0 {
                out.push((x, y));
            }
        }
    }
}

fn rasterize_tunnel(out: &mut Vec<(i32, i32)>, a: (f32, f32), b: (f32, f32), r: f32) {
    let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1.0);
    let n = (len * 2.0) as i32 + 1;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        rasterize_disc(out, a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, r, r);
    }
}

impl Colony {
    /// Found a colony at grid column `ex` whose sand surface is at row `ey`, inside a grid of
    /// `gw` x `gh` cells, with `depth` cells of sand below the surface there.
    pub fn found(ex: i32, ey: i32, depth: i32, gw: i32, gh: i32, max_ants: usize, rng: &mut Rng) -> Colony {
        let w = 300.min(gw);
        let h = (depth + 70).clamp(80, 320).min(gh);
        let x0 = (ex - w / 2).clamp(0, gw - w);
        let y0 = (ey - 50).clamp(0, gh - h);
        let mut c = Colony {
            x0,
            y0,
            w,
            h,
            entrance: (ex, ey),
            plan: Vec::new(),
            dug: HashSet::new(),
            ants: Vec::new(),
            dug_total: 0,
            branches: 0,
            max_ants,
            mound_flip: false,
            pending: Vec::new(),
            bite: None,
            scare: None,
            eaten: 0,
            lost: 0,
            ground: Vec::new(),
        };
        // Shaft: from the entrance down at a steep slant, to most of the way to the floor.
        let deep = (depth as f32 * 0.7).clamp(14.0, 120.0);
        let slant = if rng.next() & 1 == 0 { 0.35 } else { -0.35 };
        let mut plan = Vec::new();
        let mut p = (ex as f32 + 0.5, ey as f32 - 0.5);
        let segs = 4;
        for k in 0..segs {
            let q = (p.0 + slant * deep / segs as f32 + (rng.f() - 0.5) * 6.0, ey as f32 + deep * (k + 1) as f32 / segs as f32);
            rasterize_tunnel(&mut plan, p, q, 3.3);
            p = q;
        }
        c.plan = plan;
        c.order_plan();
        for _ in 0..3 {
            c.add_ant(rng);
        }
        c
    }

    /// Re-sort the plan outward from the entrance (by distance along planned cells).
    fn order_plan(&mut self) {
        let set: HashSet<(i32, i32)> = self.plan.iter().copied().collect();
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        let mut q = VecDeque::new();
        // Start from the planned cells nearest the entrance.
        let start = *self
            .plan
            .iter()
            .min_by_key(|c| (c.0 - self.entrance.0).abs() + (c.1 - self.entrance.1).abs())
            .unwrap_or(&self.entrance);
        q.push_back(start);
        seen.insert(start);
        while let Some(c) = q.pop_front() {
            order.push(c);
            for (dx, dy) in [(0, 1), (1, 0), (-1, 0), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let n = (c.0 + dx, c.1 + dy);
                if set.contains(&n) && seen.insert(n) {
                    q.push_back(n);
                }
            }
        }
        self.plan = order;
    }

    /// Grow the plan with another branch ending in a chamber.
    fn grow(&mut self, view: &View, rng: &mut Rng) {
        if self.branches >= 10 || self.plan.is_empty() {
            return;
        }
        // Branch from a random point on the deeper half of the dug tunnels.
        let dug: Vec<(i32, i32)> = self.plan.iter().filter(|c| self.dug.contains(c)).copied().collect();
        if dug.len() < 20 {
            return;
        }
        let from = dug[dug.len() / 3 + (rng.next() as usize % (dug.len() * 2 / 3).max(1))];
        let side = if rng.next() & 1 == 0 { 1.0 } else { -1.0 };
        let len = 14.0 + rng.f() * 26.0;
        let ang = (0.15 + rng.f() * 0.5) * std::f32::consts::FRAC_PI_2; // below horizontal
        let to = (from.0 as f32 + side * len * ang.cos(), from.1 as f32 + len * ang.sin());
        let floor = (self.y0 + self.h) as f32 - 4.0;
        if to.1 > floor || (to.0 as i32) < self.x0 + 12 || (to.0 as i32) > self.x0 + self.w - 12 {
            return;
        }
        let mut cells = Vec::new();
        rasterize_tunnel(&mut cells, (from.0 as f32 + 0.5, from.1 as f32 + 0.5), to, 3.0);
        rasterize_disc(&mut cells, to.0, to.1, 12.0 + rng.f() * 6.0, 6.0 + rng.f() * 2.0);
        // Keep chambers at least 4 cells under the surface.
        cells.retain(|&(x, y)| y > view.surface(x) + 4 || self.plan.contains(&(x, y)));
        if cells.is_empty() {
            return;
        }
        self.plan.extend(cells);
        let mut seen = HashSet::new();
        self.plan.retain(|c| seen.insert(*c));
        self.order_plan();
        self.branches += 1;
    }

    /// More ants arrive.
    pub fn spawn_more(&mut self, n: usize, rng: &mut Rng) {
        for _ in 0..n {
            if self.ants.len() < self.max_ants {
                self.add_ant(rng);
            }
        }
    }

    fn add_ant(&mut self, rng: &mut Rng) {
        let left = rng.next() & 1 == 0;
        let x = if left { self.x0 + 2 } else { self.x0 + self.w - 3 };
        self.ants.push(Ant {
            x,
            // On the sand if the surface is known (else the next tick drops it there).
            y: self.ground.get(x as usize).map_or(self.y0, |&g| (g - 1).max(self.y0)),
            dx: if left { 1 } else { -1 },
            dy: 0,
            carry: 0,
            task: Task::Arrive,
            path: Vec::new(),
            target: None,
            phase: rng.f(),
            stuck: 0,
            scared: false,
        });
    }

    /// Breadth-first path over walkable cells from `from` to the first cell satisfying `goal`.
    fn path(view: &View, from: (i32, i32), goal: impl Fn(i32, i32) -> bool, limit: usize) -> Option<Vec<(i32, i32)>> {
        let mut prev = std::collections::HashMap::new();
        let mut q = VecDeque::new();
        q.push_back(from);
        prev.insert(from, from);
        while let Some(c) = q.pop_front() {
            if goal(c.0, c.1) && c != from {
                let mut p = vec![c];
                let mut cur = c;
                while prev[&cur] != from {
                    cur = prev[&cur];
                    p.push(cur);
                }
                return Some(p); // reversed: next step is last
            }
            if prev.len() > limit {
                return None;
            }
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let n = (c.0 + dx, c.1 + dy);
                if !prev.contains_key(&n) && view.walkable(n.0, n.1) {
                    prev.insert(n, c);
                    q.push_back(n);
                }
            }
        }
        None
    }

    /// A spot beside the entrance where a dropped grain will rest. Grains go on the lowest
    /// nearby column (weighted toward the entrance), so the spoil builds a cone-shaped mound
    /// instead of towers. The mound is kept gentle (a grain never makes a column stand more
    /// than one cell above the columns two away, unless it fills a hollow) and starts a few
    /// cells out, so when the sand sim runs it does not slump into the entrance.
    fn mound_spot(&mut self, view: &View, rng: &mut Rng) -> Option<(i32, i32)> {
        self.mound_flip = !self.mound_flip;
        let reach = 14 + (self.dug_total as f32).sqrt() as i32;
        let mut best: Option<(f32, i32, i32)> = None;
        for strict in [true, false] {
            for side in [1, -1] {
                for k in (if strict { 9 } else { 14 })..=(if strict { reach } else { reach * 2 }) {
                    let x = self.entrance.0 + side * k;
                    let y = view.surface(x) - 1;
                    if view.filled(x, y) || !view.filled(x, y + 1) {
                        continue;
                    }
                    if self.ants.iter().any(|a| (a.x - x).abs() <= 1 && (a.y - y).abs() <= 1) {
                        continue;
                    }
                    // Only on a column no higher than its neighbours two either side: the
                    // grain makes at most a one-cell step over two columns (~27 deg, the
                    // angle the sand holds).
                    let gentle = [-2, -1, 1, 2].iter().all(|&d| view.surface(x + d) <= y + 1);
                    if strict && !gentle {
                        continue;
                    }
                    let stable = view.filled(x - 1, y + 1) && view.filled(x + 1, y + 1);
                    // Lower ground first (bigger y), closer to the entrance first, stable spots
                    // strongly preferred, a little randomness so both sides grow.
                    let score = y as f32 - 0.55 * k as f32 + if stable { 6.0 } else { 0.0 } + rng.f() * 1.5
                        + if (side == 1) == self.mound_flip { 0.5 } else { 0.0 };
                    if best.is_none_or(|b| score > b.0) {
                        best = Some((score, x, y));
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// One ant tick: move ants, queue cell operations. `flee` is a point (cells) ants run from
    /// (the elephant's trunk), `danger` the radius within which they are sucked up.
    pub fn tick(&mut self, view: &View, rng: &mut Rng, flee: Option<(f32, f32, f32)>) -> Vec<Op> {
        let mut ops: Vec<(usize, Op)> = Vec::new();
        // Collapses: planned cells we dug that are full again need digging out.
        let refilled: Vec<(i32, i32)> = self.dug.iter().filter(|&&(x, y)| view.filled(x, y)).copied().collect();
        for c in refilled {
            self.dug.remove(&c);
        }
        // Sucked up by the trunk.
        if let Some((fx, fy, r)) = flee {
            self.ants.retain(|a| ((a.x as f32 - fx).powi(2) + (a.y as f32 - fy).powi(2)).sqrt() > r);
        }
        // Eaten by a hunter: one ant per bite.
        if let Some((bx, by, r)) = self.bite.take() {
            let d = |a: &Ant| (a.x as f32 - bx).powi(2) + (a.y as f32 - by).powi(2);
            if let Some(k) = (0..self.ants.len()).filter(|&k| d(&self.ants[k]) <= r * r).min_by(|&a, &b| d(&self.ants[a]).total_cmp(&d(&self.ants[b]))) {
                self.ants.remove(k);
                self.eaten += 1;
                self.lost += 1;
            }
        }
        let frontier: Vec<(i32, i32)> = self
            .plan
            .iter()
            .filter(|c| !self.dug.contains(c) && view.filled(c.0, c.1))
            .copied()
            .take(64)
            .collect();
        // The surface over the entrance moved (sand poured on it, or eaten away): dig a new
        // shaft from the current surface down to the old entrance.
        let ex = self.entrance.0;
        let sy = view.surface(ex);
        if (sy - self.entrance.1).abs() > 3 && sy < self.y0 + self.h - 4 {
            let mut cells = Vec::new();
            rasterize_tunnel(&mut cells, (ex as f32 + 0.5, sy as f32 - 0.5), (ex as f32 + 0.5, self.entrance.1 as f32 + 0.5), 3.3);
            for c in cells {
                if !self.plan.contains(&c) {
                    self.plan.push(c);
                }
            }
            self.entrance.1 = sy;
            self.order_plan();
        }
        if frontier.is_empty() || frontier.len() < self.ants.len() {
            self.grow(view, rng);
        }
        let entrance = self.entrance;
        let n_ants = self.ants.len();
        let (x0, w) = (self.x0, self.w);
        let inside = |x: i32| x > x0 + 1 && x < x0 + w - 2;
        let can_leave = !self.ground.is_empty();
        for i in 0..n_ants {
            let mut ant = self.ants[i].clone();
            ant.phase = (ant.phase + 0.37) % 1.0;
            // Out on the open sand beyond the colony (fled from a hunter): run well away,
            // then once it is safe walk home along the surface.
            if !inside(ant.x) {
                let step = match self.scare {
                    Some((sx, _)) => {
                        let away = if ant.x as f32 >= sx { 1 } else { -1 };
                        let far = 160.0 + (i % 6) as f32 * 30.0;
                        if (ant.x as f32 - sx).abs() < far { away * 3 } else { 0 }
                    }
                    None => {
                        if ant.x < entrance.0 { 2 } else { -2 }
                    }
                };
                let gw = self.ground.len().max(2) as i32;
                ant.x = (ant.x + step).clamp(1, gw - 2);
                ant.dx = step.signum();
                ant.dy = 0;
                if let Some(&r) = self.ground.get(ant.x as usize) {
                    ant.y = r - 1;
                }
                if inside(ant.x) {
                    ant.y = view.surface(ant.x) - 1;
                    ant.task = Task::Arrive;
                    ant.scared = false;
                    ant.target = None;
                    ant.path.clear();
                }
                self.ants[i] = ant;
                continue;
            }
            // In the air (new arrivals start at the top of the rect, or the sand fell away
            // under it): land on the first grain below at once rather than drifting down a
            // cell per tick (with the ants asleep between ticks they hung in the air).
            if !view.filled(ant.x, ant.y) && !view.walkable(ant.x, ant.y) {
                let mut y = ant.y.max(self.y0);
                while y < self.y0 + self.h - 1 && !view.filled(ant.x, y + 1) {
                    y += 1;
                }
                ant.y = y;
                ant.path.clear();
            }
            // Covered by sand (a collapse, or a grain landed on us): climb out if there is room
            // next to us, else burrow up through the loose sand toward the surface.
            if view.filled(ant.x, ant.y) {
                let out = [(0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0)]
                    .iter()
                    .map(|&(dx, dy)| (ant.x + dx, ant.y + dy))
                    .find(|&(x, y)| view.walkable(x, y));
                if let Some((x, y)) = out {
                    ant.x = x;
                    ant.y = y;
                    ant.path.clear();
                } else {
                    ant.y -= 1;
                    ant.dx = 0;
                    ant.dy = -1;
                    ant.path.clear();
                }
                self.ants[i] = ant;
                continue;
            }
            // Scared: up and out of the colony, then scatter along the surface.
            if let Some((sx, _)) = self.scare {
                // Out through the side of the colony away from it (if the open sand beyond
                // is known), else to the surface a little way off.
                let far = 60.0 + (i % 6) as f32 * 15.0;
                let left = (ant.x as f32) < sx;
                let goal = |x: i32, y: i32| {
                    y < view.surface(x)
                        && if can_leave { if left { x <= x0 + 3 } else { x >= x0 + w - 4 } } else { (x as f32 - sx).abs() > far }
                };
                if goal(ant.x, ant.y) && can_leave {
                    // Off the edge onto the open sand.
                    ant.x = if left { x0 + 1 } else { x0 + w - 2 };
                    ant.dx = if left { -1 } else { 1 };
                    ant.scared = true;
                    ant.path.clear();
                } else if !goal(ant.x, ant.y) {
                    if !ant.scared || ant.path.is_empty() {
                        ant.scared = true;
                        ant.path = Self::path(view, (ant.x, ant.y), goal, 25_000).unwrap_or_default();
                    }
                    if ant.path.is_empty() {
                        // No way out: scurry away from it along the tunnel.
                        let away = if (ant.x as f32) < sx { -1 } else { 1 };
                        if let Some((x, y)) = [(away, 0), (away, -1), (0, -1), (away, 1)].iter().map(|&(dx, dy)| (ant.x + dx, ant.y + dy)).find(|&(x, y)| view.walkable(x, y)) {
                            ant.dx = x - ant.x;
                            ant.dy = y - ant.y;
                            ant.x = x;
                            ant.y = y;
                        }
                    }
                    for _ in 0..3 {
                        let Some(next) = ant.path.pop() else { break };
                        if !view.walkable(next.0, next.1) {
                            ant.path.clear();
                            break;
                        }
                        ant.dx = next.0 - ant.x;
                        ant.dy = next.1 - ant.y;
                        ant.x = next.0;
                        ant.y = next.1;
                    }
                } else {
                    ant.scared = true;
                    ant.path.clear();
                }
                self.ants[i] = ant;
                continue;
            } else if ant.scared {
                // The danger passed: back to work.
                ant.scared = false;
                ant.path.clear();
                ant.target = None;
            }
            // Run from the trunk.
            if let Some((fx, fy, r)) = flee {
                let d = ((ant.x as f32 - fx).powi(2) + (ant.y as f32 - fy).powi(2)).sqrt();
                if d < r * 3.0 {
                    let away = if (ant.x as f32) < fx { -1 } else { 1 };
                    let n = [(away, 0), (away, -1), (away, 1)].iter().map(|&(dx, dy)| (ant.x + dx, ant.y + dy)).find(|&(x, y)| view.walkable(x, y));
                    if let Some((x, y)) = n {
                        ant.dx = x - ant.x;
                        ant.dy = y - ant.y;
                        ant.x = x;
                        ant.y = y;
                    }
                    ant.path.clear();
                    self.ants[i] = ant;
                    continue;
                }
            }
            match ant.task {
                Task::Arrive => {
                    if ant.path.is_empty() {
                        // Walk to the entrance along the surface.
                        let ex = entrance.0;
                        ant.path = Self::path(view, (ant.x, ant.y), |x, _| (x - ex).abs() <= 1, 40_000).unwrap_or_default();
                        if ant.path.is_empty() {
                            // Not on the surface yet: drop down.
                            if !view.filled(ant.x, ant.y + 1) {
                                ant.y += 1;
                            } else {
                                ant.task = Task::Idle;
                            }
                        }
                    }
                    if ant.path.len() == 1 {
                        ant.task = Task::ToDig;
                    }
                }
                Task::ToDig | Task::Idle => {
                    if ant.carry != 0 {
                        ant.task = Task::ToMound;
                    } else if ant.path.is_empty() {
                        // Nearest undug frontier cell next to open space.
                        let open: HashSet<(i32, i32)> = frontier.iter().copied().collect();
                        let p = Self::path(view, (ant.x, ant.y), |x, y| {
                            [(0, 1), (1, 0), (-1, 0), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)].iter().any(|&(dx, dy)| open.contains(&(x + dx, y + dy)))
                        }, 30_000);
                        match p {
                            Some(p) => {
                                ant.path = p;
                                ant.task = Task::ToDig;
                            }
                            None => {
                                ant.task = Task::Idle;
                                // Stroll near the entrance.
                                let dx = if rng.next() & 1 == 0 { 1 } else { -1 };
                                if view.walkable(ant.x + dx, ant.y) && (ant.x + dx - entrance.0).abs() < 25 {
                                    ant.x += dx;
                                    ant.dx = dx;
                                }
                            }
                        }
                    }
                    if ant.task == Task::ToDig && ant.path.len() <= 1 {
                        // Arrived next to the frontier: dig the adjacent planned cell.
                        let open: HashSet<(i32, i32)> = frontier.iter().copied().collect();
                        let near = [(0, 1), (1, 0), (-1, 0), (1, 1), (-1, 1), (0, -1), (1, -1), (-1, -1)]
                            .iter()
                            .map(|&(dx, dy)| (ant.x + dx, ant.y + dy))
                            .find(|c| open.contains(c));
                        if let Some(c) = near {
                            ops.push((i, [c.0 as u32, c.1 as u32, OP_TAKE, 0]));
                            ant.target = Some(c);
                            ant.path.clear();
                        }
                    }
                }
                Task::ToMound => {
                    if ant.carry == 0 {
                        ant.task = Task::ToDig;
                        ant.target = None;
                    } else {
                        // Pick (or re-check) where to drop, then walk next to it.
                        let spot_ok = |s: (i32, i32)| !view.filled(s.0, s.1) && view.filled(s.0, s.1 + 1);
                        if ant.target.is_none_or(|s| !spot_ok(s)) {
                            ant.target = self.mound_spot(view, rng);
                            ant.path.clear();
                        }
                        if let Some(s) = ant.target {
                            let near = |x: i32, y: i32| (x - s.0).abs() <= 1 && (y - s.1).abs() <= 1 && (x, y) != s;
                            if near(ant.x, ant.y) {
                                ops.push((i, [s.0 as u32, s.1 as u32, OP_PUT, ant.carry]));
                                ant.path.clear();
                            } else if ant.path.is_empty() {
                                ant.path = Self::path(view, (ant.x, ant.y), near, 40_000).unwrap_or_default();
                                if ant.path.is_empty() {
                                    ant.stuck += 1;
                                    ant.target = None;
                                }
                            }
                        }
                    }
                }
            }
            // Follow the path, two cells per tick.
            for _ in 0..2 {
                let Some(next) = ant.path.pop() else { break };
                if view.walkable(next.0, next.1) {
                    ant.dx = next.0 - ant.x;
                    ant.dy = next.1 - ant.y;
                    ant.x = next.0;
                    ant.y = next.1;
                    ant.stuck = 0;
                } else {
                    ant.path.clear();
                    ant.stuck += 1;
                    break;
                }
            }
            if ant.stuck > 40 {
                // Hopelessly stuck (terrain changed under it): start over on the surface.
                ant.stuck = 0;
                ant.x = entrance.0 + if rng.next() & 1 == 0 { 4 } else { -4 };
                ant.y = view.surface(ant.x) - 1;
                ant.task = Task::Idle;
                ant.path.clear();
            }
            self.ants[i] = ant;
        }
        // The ants' own operations first (packs are cut first if there are too many), then
        // packing to help the tunnels hold when the sand sim runs: two cells of wall around every
        // dug cell (planned cells too: an unpacked grain slides into the tunnel, and taking a
        // packed grain works the same), and a rim around the shaft mouth so the surface sand
        // there cannot slide in.
        let mut out: Vec<Op> = ops.iter().map(|(_, op)| *op).collect();
        let mut packed = HashSet::new();
        let mut pack = |out: &mut Vec<Op>, x: i32, y: i32| {
            let in_view = x >= view.x0 && x < view.x0 + view.w && y > view.y0 && y < view.y0 + view.h;
            if out.len() < MAX_OPS && in_view && packed.insert((x, y)) {
                let v = view.get(x, y);
                if v != 0 && v & 0x8000_0000 == 0 {
                    out.push([x as u32, y as u32, OP_PACK, 0]);
                }
            }
        };
        let ring = |c: (i32, i32)| (-2..=2).flat_map(move |dy| (-2..=2).map(move |dx| (c.0 + dx, c.1 + dy)));
        for (_, op) in &ops {
            if op[2] == OP_TAKE {
                for (x, y) in ring((op[0] as i32, op[1] as i32)) {
                    // Just dug: the view does not have it yet; pack what is there.
                    pack(&mut out, x, y);
                }
            }
        }
        let (ex, _) = self.entrance;
        for x in ex - 7..=ex + 7 {
            let s = view.surface(x);
            for y in s..s + 4 {
                pack(&mut out, x, y);
            }
        }
        for &c in &self.dug {
            if out.len() >= MAX_OPS {
                break;
            }
            for (x, y) in ring(c) {
                pack(&mut out, x, y);
            }
        }
        out.truncate(MAX_OPS);
        self.pending = ops;
        out
    }

    /// Results of the last tick's operations, in the order returned by `tick` (packs carry no
    /// result). `results[k]` is the grain taken (0 = nothing) or 1/0 for a put.
    pub fn results(&mut self, ops: &[Op], results: &[u32]) {
        let pending = std::mem::take(&mut self.pending);
        let mut k = 0;
        for (i, op) in pending {
            // Find this op's slot in the submitted list (packs are interleaved).
            while k < ops.len() && ops[k] != op {
                k += 1;
            }
            let r = results.get(k).copied().unwrap_or(0);
            k += 1;
            let Some(ant) = self.ants.get_mut(i) else { continue };
            match op[2] {
                OP_TAKE => {
                    let c = (op[0] as i32, op[1] as i32);
                    if r != 0 {
                        ant.carry = r;
                        ant.task = Task::ToMound;
                        ant.path.clear();
                        self.dug.insert(c);
                        self.dug_total += 1;
                        if self.lost > 0 && self.dug_total % 60 == 0 {
                            self.lost -= 1;
                        }
                    } else {
                        // Already empty: count it as dug.
                        if self.plan.contains(&c) {
                            self.dug.insert(c);
                        }
                    }
                    ant.target = None;
                }
                OP_PUT => {
                    if r != 0 {
                        ant.carry = 0;
                        ant.task = Task::ToDig;
                        ant.path.clear();
                    }
                }
                _ => {}
            }
        }
        // The colony grows: a new ant for every 120 grains dug, up to the cap (ants lost to a
        // hunter come back slowly).
        let want = (3 + (self.dug_total / 120) as usize).saturating_sub(self.lost as usize).min(self.max_ants);
        if self.ants.len() < want {
            let mut rng = Rng::new(self.dug_total ^ 0x9e37_79b9);
            self.add_ant(&mut rng);
        }
    }

    /// One-line summary for logs and `ctl status`.
    pub fn summary(&self) -> String {
        let mut s = format!("{} ants, {} grains dug, {} branches;", self.ants.len(), self.dug_total, self.branches);
        for a in self.ants.iter().take(6) {
            s += &format!(" [{:?} {},{}{}{}]", a.task, a.x, a.y, if a.carry != 0 { " carrying" } else { "" }, if a.stuck > 0 { format!(" stuck{}", a.stuck) } else { String::new() });
        }
        s
    }

    /// Ant sprites (pixels) for drawing; `size` is the sprite scale in pixels (an ant is about
    /// 1.7 × size long).
    pub fn sprites(&self, cell: f32, size: f32) -> Vec<AntSprite> {
        self.ants
            .iter()
            .take(MAX_ANTS_DRAWN)
            .map(|a| {
                let ang = if a.dx == 0 && a.dy == 0 { 0.0 } else { (a.dy as f32).atan2(a.dx as f32) };
                AntSprite {
                    x: (a.x as f32 + 0.5) * cell,
                    // Feet on the floor: the sprite's feet sit 0.42 size below its centre.
                    y: (a.y as f32 + 0.5) * cell - (0.42 * size - 0.5 * cell).max(0.0),
                    angle: ang,
                    phase: a.phase,
                    carry: a.carry,
                    size,
                    _p: [0.0; 2],
                }
            })
            .collect()
    }

    /// Ant positions (cells).
    pub fn ant_cells(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.ants.iter().map(|a| (a.x, a.y))
    }

    /// Dug tunnel cells (open, as of the last tick).
    pub fn tunnel_cells(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.dug.iter().copied()
    }

    /// Some ants are out on the open sand beyond the colony's rect (the full surface has
    /// to redraw to show them).
    pub fn ants_outside(&self) -> bool {
        self.ants.iter().any(|a| a.x <= self.x0 + 1 || a.x >= self.x0 + self.w - 2)
    }

    /// Ants eaten by a hunter since the last call.
    pub fn take_eaten(&mut self) -> u32 {
        std::mem::take(&mut self.eaten)
    }

    /// The colony's rect in cells (x0, y0, x1, y1).
    pub fn rect(&self) -> [i32; 4] {
        [self.x0, self.y0, self.x0 + self.w, self.y0 + self.h]
    }

    /// Whether `rect` (cells) overlaps the colony's entrance area.
    pub fn covered_by(&self, r: &[i32; 4]) -> bool {
        let (ex, ey) = self.entrance;
        ex >= r[0] && ex < r[2] && ey >= r[1] - 4 && ey < r[3]
    }
}
