// Falling sand on a Margolus neighbourhood: each invocation owns one 2x2 block and only writes
// inside it, so grains are never duplicated or lost. Block offsets alternate every step.
// Cells: 0 empty, 1 wall, >= 2 grain.

struct Params {
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    seed: u32,
    repose: u32,
    _p1: u32,
    _p2: u32,
};

@group(0) @binding(0) var<storage, read_write> grid: array<u32>;
@group(0) @binding(1) var<storage, read_write> moved: atomic<u32>;
@group(0) @binding(2) var<uniform> p: Params;

fn hash(x: u32) -> u32 {
    var v = x;
    v ^= v >> 16u;
    v *= 0x7feb352du;
    v ^= v >> 15u;
    v *= 0x846ca68bu;
    v ^= v >> 16u;
    return v;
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

fn sticky(v: u32) -> bool {
    if p.repose >= 3u {
        return true;
    }
    if p.repose == 2u {
        return (hash((v & 0x7fffffffu) ^ 0x5bd1e995u) & 1u) == 1u;
    }
    return false;
}

@compute @workgroup_size(8, 8)
fn step(@builtin(global_invocation_id) id: vec3<u32>) {
    let bx = i32(id.x) * 2 - i32(p.ox);
    let by = i32(id.y) * 2 - i32(p.oy);
    if bx >= i32(p.w) || by >= i32(p.h) {
        return;
    }
    let r = hash(id.x * 73856093u ^ id.y * 19349663u ^ p.seed);
    // Random mirror so slides have no left/right bias.
    var lx = bx;
    var rx = bx + 1;
    if (r & 1u) == 1u {
        lx = bx + 1;
        rx = bx;
    }
    let a0 = cell_at(lx, by);
    let b0 = cell_at(rx, by);
    let c0 = cell_at(lx, by + 1);
    let d0 = cell_at(rx, by + 1);
    if !sand(a0) && !sand(b0) {
        return;
    }
    var a = a0;
    var b = b0;
    var c = c0;
    var d = d0;

    // Packed grains (pressed groove walls) hang on while both sideways neighbours are filled,
    // like damp sand; the outer neighbour lies in another block (read-only, see below).
    let hold_a = packed(a0) && b0 != 0u && cell_at(2 * lx - rx, by) != 0u;
    let hold_b = packed(b0) && a0 != 0u && cell_at(2 * rx - lx, by) != 0u;

    // Straight down.
    if sand(a) && c == 0u && !hold_a {
        c = a;
        a = 0u;
    }
    if sand(b) && d == 0u && !hold_b {
        d = b;
        b = 0u;
    }
    // Diagonal slide with an angle of repose. A "sticky" grain only slides when the cell under
    // the target is open too (2:1 slopes hold); a loose one slides whenever the target is open
    // (45 deg). repose 1: all loose; 2: grains are sticky by a per-grain coin flip, giving
    // rough natural slopes between the two; 3: all sticky. Packed grains never slide. The cells
    // outside the block belong to neighbouring blocks; a stale read only changes timing, never
    // conservation, since each block writes only its own cells.
    if sand(a) && !packed(a) && c != 0u && d == 0u && b != 1u && (!sticky(a) || cell_at(rx, by + 2) == 0u) {
        d = a;
        a = 0u;
    } else if sand(b) && !packed(b) && d != 0u && c == 0u && a != 1u && (!sticky(b) || cell_at(lx, by + 2) == 0u) {
        c = b;
        b = 0u;
    }

    if a != a0 || b != b0 || c != c0 || d != d0 {
        cell_put(lx, by, a);
        cell_put(rx, by, b);
        cell_put(lx, by + 1, c);
        cell_put(rx, by + 1, d);
        atomicAdd(&moved, 1u);
    }
}
