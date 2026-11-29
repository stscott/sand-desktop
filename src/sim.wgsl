// Falling sand on a Margolus neighbourhood: each invocation owns one 2x2 block and only writes
// inside it, so grains are never duplicated or lost. Block offsets cycle every pass.
// Cells: 0 empty, >= 2 grain (bit 31 = packed by carving, bits 24-28 = fall speed). Out of
// bounds reads as solid (1).
//
// Cells inside a window rect are slippery glass tilted toward the window's nearer side edge
// (and slightly down): grains there never rest, they slide off. Elsewhere normal sand rules.
//
// Reads of cells outside the block belong to neighbouring blocks; a stale read only changes
// timing, never conservation, since every block writes only its own cells.

struct Params {
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    seed: u32,
    wind: f32,
    loose: f32,
    slip: f32,
    // 0 normally; ramps to 1 when activity has gone on too long, damping every sideways move
    // so the field is guaranteed to come to rest.
    friction: f32,
    slope: f32,
    // 1: a fall-only pass (just gravity for airborne grains off the glass), extra passes
    // that let fast grains fall faster than the full rules run.
    fall_only: u32,
    _p1: u32,
};

struct Win {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
};

struct Wins {
    n: u32,
    _p0: u32,
    _p1: u32,
    _p2: u32,
    r: array<Win, 64>,
};

@group(0) @binding(0) var<storage, read_write> grid: array<u32>;
@group(0) @binding(1) var<storage, read_write> moved: atomic<u32>;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var<storage, read> wins: Wins;

fn hash(x: u32) -> u32 {
    var v = x;
    v ^= v >> 16u;
    v *= 0x7feb352du;
    v ^= v >> 15u;
    v *= 0x846ca68bu;
    v ^= v >> 16u;
    return v;
}

fn unit(h: u32) -> f32 {
    return f32(h >> 8u) / 16777216.0;
}

fn inb(x: i32, y: i32) -> bool {
    return x >= 0 && y >= 0 && x < i32(p.w) && y < i32(p.h);
}

fn cell_at(x: i32, y: i32) -> u32 {
    if !inb(x, y) {
        return 1u;
    }
    return grid[u32(y) * p.w + u32(x)];
}

fn cell_put(x: i32, y: i32, v: u32) {
    if inb(x, y) {
        grid[u32(y) * p.w + u32(x)] = v;
    }
}

fn sand(v: u32) -> bool {
    return v >= 2u;
}

fn packed(v: u32) -> bool {
    return v >= 0x80000000u;
}

// Gravity: a falling grain's speed (0..VMAX) lives in bits 24-28 and travels with it. Every
// pass (the full Margolus passes and the extra fall-only ones) it drops with probability
// (speed + 1) / (VMAX + 1), so it starts slowly and speeds up to one cell per pass; while
// airborne the speed rises by one with probability GAIN per pass (~0.3 s from rest to full
// speed, about 2200 px/s at cell_px 2). Landing resets it.
const VSHIFT: u32 = 24u;
const VMASK: u32 = 0x1f000000u;
const VMAX: u32 = 31u;
const GAIN: f32 = 0.1;

fn speed(v: u32) -> u32 {
    return (v & VMASK) >> VSHIFT;
}

fn with_speed(v: u32, s: u32) -> u32 {
    return (v & ~VMASK) | (s << VSHIFT);
}

// One airborne pass for grain `v`: whether it drops this pass, and its new value.
fn gravity(v: u32, h: u32) -> vec2<u32> {
    let s = speed(v);
    let drop = unit(h) * f32(VMAX + 1u) < f32(s + 1u);
    let up = select(0u, 1u, unit(hash(h ^ 0x3c6ef372u)) < GAIN);
    return vec2<u32>(select(0u, 1u, drop), with_speed(v, min(s + up, VMAX)));
}

// Speed of a grain `v` that stays put over `below`: none on a resting support, the falling
// support's speed if that is faster.
fn settle_speed(v: u32, below: u32) -> u32 {
    if !sand(v) || below == 0u {
        return v;
    }
    let s = select(0u, max(speed(v), speed(below)), sand(below) && speed(below) != 0u);
    return select(v, with_speed(v, s), s != speed(v));
}

// Loose grains creep over 1-cell steps (holding ~27 deg); the rest stop at 45 deg. The mix
// gives a rough ~30-34 deg angle of repose.
fn loose(v: u32) -> bool {
    return unit(hash((v & 0x60ffffffu) ^ 0x5bd1e995u)) < p.loose;
}

// 0: not on a window; -1/+1: glass tilting left/right; 2: glass tilting straight down
// (window spans the whole width). The last window listed (topmost) wins.
fn slip_dir(x: i32, y: i32) -> i32 {
    var s = 0;
    for (var i = 0u; i < wins.n; i++) {
        let r = wins.r[i];
        if x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1 {
            let left_open = r.x0 > 0;
            let right_open = r.x1 < i32(p.w);
            if left_open && (!right_open || x * 2 < r.x0 + r.x1) {
                s = -1;
            } else if right_open {
                s = 1;
            } else {
                s = 2;
            }
        }
    }
    return s;
}

// Grains pouring off a window's side keep some sideways momentum: airborne grains within
// MARGIN cells outside a side edge (from the window's top down to MARGIN below it) drift
// outward, strongest right at the edge. Returns (direction, strength 0..1).
const MARGIN: i32 = 48;
fn edge_drift(x: i32, y: i32) -> vec2<f32> {
    var best = vec2<f32>(0.0, 0.0);
    for (var i = 0u; i < wins.n; i++) {
        let r = wins.r[i];
        if y < r.y0 || y >= r.y1 + MARGIN {
            continue;
        }
        if x < r.x0 && x >= r.x0 - MARGIN {
            let s = 1.0 - f32(r.x0 - x) / f32(MARGIN);
            if s > best.y { best = vec2<f32>(-1.0, s); }
        } else if x >= r.x1 && x < r.x1 + MARGIN {
            let s = 1.0 - f32(x - r.x1 + 1) / f32(MARGIN);
            if s > best.y { best = vec2<f32>(1.0, s); }
        }
    }
    return best;
}

@compute @workgroup_size(8, 8)
fn step(@builtin(global_invocation_id) id: vec3<u32>) {
    let bx = i32(id.x) * 2 - i32(p.ox);
    let by = i32(id.y) * 2 - i32(p.oy);
    if bx >= i32(p.w) || by >= i32(p.h) {
        return;
    }
    let r = hash(id.x * 73856093u ^ id.y * 19349663u ^ p.seed);
    // Random mirror so moves have no left/right bias.
    var lx = bx;
    var rx = bx + 1;
    if (r & 1u) == 1u {
        lx = bx + 1;
        rx = bx;
    }
    let dir = rx - lx;
    let a0 = cell_at(lx, by);
    let b0 = cell_at(rx, by);
    if !sand(a0) && !sand(b0) {
        return;
    }
    let c0 = cell_at(lx, by + 1);
    let d0 = cell_at(rx, by + 1);
    var a = a0;
    var b = b0;
    var c = c0;
    var d = d0;

    let sa = slip_dir(lx, by);
    let sb = slip_dir(rx, by);

    if p.fall_only != 0u {
        if sa == 0 && sand(a) && !packed(a) && c == 0u {
            let g = gravity(a, hash(r ^ 0x9e3779b9u));
            a = g.y;
            if g.x == 1u { c = a; a = 0u; }
        }
        if sb == 0 && sand(b) && !packed(b) && d == 0u {
            let g = gravity(b, hash(r ^ 0x7f4a7c15u));
            b = g.y;
            if g.x == 1u { d = b; b = 0u; }
        }
        a = settle_speed(a, c);
        b = settle_speed(b, d);
        if a != a0 || b != b0 {
            cell_put(lx, by, a);
            cell_put(rx, by, b);
            cell_put(lx, by + 1, c);
            cell_put(rx, by + 1, d);
            atomicAdd(&moved, 1u);
        }
        return;
    }
    let ease = 1.0 - p.friction;
    let go = unit(hash(r ^ 0x27d4eb2fu)) < p.slip * ease;
    let tilt_down = unit(hash(r ^ 0x165667b1u)) < 0.4;
    let fall = unit(hash(r ^ 0x85ebca6bu)) < 0.6;

    // Glass: unsupported grains slide along the tilted pane, mostly sideways with a slight
    // downward tilt. Supported grains (on a heap) only move downhill toward the edge: into
    // the diagonal below, or sideways when the ground drops away just beyond. So every move
    // loses height or heads for a drop, and a heap jammed against a window comes to rest.
    if sa != 0 && sand(a) && go {
        let free = c == 0u;
        if sa == 2 {
            if free { c = a; a = 0u; }
        } else if sa == dir {
            if d == 0u && (tilt_down || !free) {
                d = a; a = 0u;
            } else if b == 0u && (free || cell_at(rx + dir, by + 1) == 0u) {
                b = a; a = 0u;
            } else if d == 0u {
                d = a; a = 0u;
            } else if free {
                c = a; a = 0u;
            }
        } else if free && fall {
            c = a; a = 0u;
        }
    }
    if sb != 0 && sand(b) && go {
        let free = d == 0u;
        if sb == 2 {
            if free { d = b; b = 0u; }
        } else if sb == -dir {
            if c == 0u && (tilt_down || !free) {
                c = b; b = 0u;
            } else if a == 0u && (free || cell_at(lx - dir, by + 1) == 0u) {
                a = b; b = 0u;
            } else if c == 0u {
                c = b; b = 0u;
            } else if free {
                d = b; b = 0u;
            }
        } else if free && fall {
            d = b; b = 0u;
        }
    }

    // Desktop sand (grains whose cell is not glass).
    // Desktop sand rules apply off the glass, and to glass grains that could not slide but
    // are supported from below (a heap grown up into a window rests like a heap).
    let da = sand(a) && a == a0 && (sa == 0 || c != 0u);
    let db = sand(b) && b == b0 && (sb == 0 || d != 0u);
    // Packed grains (pressed groove walls) hang on while both sideways neighbours are filled.
    let hold_a = packed(a) && b != 0u && cell_at(lx - dir, by) != 0u;
    let hold_b = packed(b) && a != 0u && cell_at(rx + dir, by) != 0u;
    var a_moved = false;
    // Free fall, fanning out a little so pouring streams spread into curtains instead of
    // queueing in one column.
    let roll = unit(hash(r ^ 0x4cf5ad43u));
    var fan_a = roll < 0.25 * ease;
    var fan_b = fan_a;
    if (da || db) && wins.n > 0u {
        let ea = edge_drift(lx, by);
        let eb = edge_drift(rx, by);
        if ea.y > 0.0 {
            fan_a = i32(ea.x) == dir && roll < 0.25 + 0.7 * ea.y;
        }
        if eb.y > 0.0 {
            fan_b = i32(eb.x) == -dir && roll < 0.25 + 0.7 * eb.y;
        }
    }
    if da && c == 0u && !hold_a {
        let g = gravity(a, hash(r ^ 0x9e3779b9u));
        a = g.y;
        if g.x == 1u {
            if fan_a && d == 0u {
                d = a;
            } else {
                c = a;
            }
            a = 0u;
            a_moved = true;
        }
    }
    var b_moved = false;
    if db && d == 0u && !hold_b {
        let g = gravity(b, hash(r ^ 0x7f4a7c15u));
        b = g.y;
        if g.x == 1u {
            if fan_b && c == 0u {
                c = b;
            } else {
                d = b;
            }
            b = 0u;
            b_moved = true;
        }
    }
    // Diagonal slide off a 2-cell drop (45 deg), probabilistic so slopes come out rough.
    let slide = unit(hash(r ^ 0x68e31da4u)) < 0.85 * ease;
    if da && !a_moved && slide && !packed(a) && c != 0u && d == 0u {
        d = a;
        a = 0u;
    } else if db && !b_moved && slide && !packed(b) && d != 0u && c == 0u {
        c = b;
        b = 0u;
    } else if da && sa == 0 && sb == 0 && !a_moved && !packed(a) && b == 0u && c != 0u && d != 0u && loose(a) {
        // Surface creep: step sideways onto the neighbour when the ground keeps falling away
        // one column further (a 1-cell step over 2 columns is steeper than ~27 deg).
        if cell_at(rx + dir, by + 1) == 0u && cell_at(rx + dir, by) == 0u
            && unit(hash(r ^ 0x1b873593u)) < 0.9 * ease {
            b = a;
            a = 0u;
        }
    }

    // Landed: a grain resting on something that is not itself falling has no fall speed. A
    // grain held up by a falling one takes on its speed, so a dense clump accelerates as a
    // body instead of peeling off one grain at a time from the bottom.
    a = settle_speed(a, c);
    b = settle_speed(b, d);

    if a != a0 || b != b0 || c != c0 || d != d0 {
        cell_put(lx, by, a);
        cell_put(rx, by, b);
        cell_put(lx, by + 1, c);
        cell_put(rx, by + 1, d);
        atomicAdd(&moved, 1u);
    }
}
