// Surface passes that move grains beyond a 2x2 block, made conservative with atomics: a move
// claims its landing cell with compare-exchange (only an empty cell can be claimed) and only
// then clears its own cell, which no other invocation writes while it holds a grain.
//
// - hop: wind saltation. Exposed surface grains on the windward side occasionally hop a few
//   cells downwind and land as airborne grains.
// - heights + relax: avalanche relaxation. `heights` measures each column's resting pile
//   (the contiguous run of grains from the floor up; airborne grains don't count). `relax`
//   moves a column's top grain onto its lower neighbour when the pile is steeper than the
//   angle of repose over the next few columns, so a pile fed by a stream spreads out to
//   ~30-34 degrees instead of growing into a spike.

struct Params {
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    seed: u32,
    wind: f32,
    loose: f32,
    slip: f32,
    friction: f32,
    slope: f32,
    _p0: u32,
    _p1: u32,
};

@group(0) @binding(0) var<storage, read_write> grid: array<atomic<u32>>;
@group(0) @binding(1) var<storage, read_write> moved: atomic<u32>;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var<storage, read_write> heights: array<u32>;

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

fn idx(x: i32, y: i32) -> i32 {
    if x < 0 || y < 0 || x >= i32(p.w) || y >= i32(p.h) {
        return -1;
    }
    return y * i32(p.w) + x;
}

fn load(x: i32, y: i32) -> u32 {
    let i = idx(x, y);
    if i < 0 {
        return 1u;
    }
    return atomicLoad(&grid[i]);
}

fn try_move(i: i32, j: i32, v: u32) -> bool {
    if atomicCompareExchangeWeak(&grid[j], 0u, v).exchanged {
        atomicStore(&grid[i], 0u);
        atomicAdd(&moved, 1u);
        return true;
    }
    return false;
}

@compute @workgroup_size(8, 8)
fn hop(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = i32(id.x);
    let y = i32(id.y);
    let i = idx(x, y);
    if i < 0 || p.wind == 0.0 {
        return;
    }
    let r = hash(id.x * 2654435761u ^ id.y * 40503u ^ p.seed ^ 0x9e3779b9u);
    // Cheap rejection first: only a small fraction of cells even try.
    if unit(r) >= abs(p.wind) * 0.03 * (1.0 - p.friction) {
        return;
    }
    let v = atomicLoad(&grid[i]);
    if v < 2u || v >= 0x80000000u {
        return;
    }
    let dir = select(-1, 1, p.wind > 0.0);
    // Resting surface grain, open above, exposed on the upwind side (windward slope or flat);
    // grains on the lee face are sheltered by the crest.
    if load(x, y - 1) != 0u || load(x, y + 1) == 0u || load(x - dir, y) != 0u {
        return;
    }
    if load(x - 3 * dir, y - 1) != 0u || load(x - 5 * dir, y - 2) != 0u {
        return;
    }
    let len = 2 + i32((r >> 4u) % 4u);
    let lift = 1 + i32((r >> 9u) % 2u);
    let j = idx(x + dir * len, y - lift);
    if j >= 0 {
        try_move(i, j, v);
    }
}

@compute @workgroup_size(64)
fn heights_pass(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w {
        return;
    }
    var n = 0u;
    var y = i32(p.h) - 1;
    while y >= 0 && atomicLoad(&grid[y * i32(p.w) + i32(id.x)]) != 0u {
        n += 1u;
        y -= 1;
    }
    heights[id.x] = n;
    // Window-coloured grains in the column (palette flag clear): what creatures eat first.
    var colored = 0u;
    for (var yy = i32(p.h) - 1; yy > y - 64 && yy >= 0; yy--) {
        let v = atomicLoad(&grid[yy * i32(p.w) + i32(id.x)]);
        if v != 0u && (v & 0x40000000u) == 0u {
            colored += 1u;
        }
    }
    heights[p.w + id.x] = colored;
}

fn col_h(x: i32) -> f32 {
    if x < 0 || x >= i32(p.w) {
        return 1e9; // screen edges act as walls
    }
    return f32(heights[x]);
}

const REACH: i32 = 12;
const ROUND: i32 = 40;
const SAG: f32 = 3.5;

// Fixed per-column variation of the angle of repose: two octaves of smooth value noise (no
// per-column white noise, which let single columns stand steeper than their neighbours and
// poke out as needles), so slopes settle gently uneven instead of as straight-sided cones.
// It depends on the column only, so the field still comes to rest.
fn smooth_noise(x: i32, period: f32, salt: u32) -> f32 {
    let fx = f32(x) / period;
    let i = u32(floor(fx));
    let t = fract(fx);
    let s = t * t * (3.0 - 2.0 * t);
    return mix(unit(hash(i * 0x9e3779b9u ^ salt)), unit(hash((i + 1u) * 0x9e3779b9u ^ salt)), s);
}

fn column_slope(x: i32) -> f32 {
    return p.slope * (0.8 + 0.3 * smooth_noise(x, 37.0, 0u) + 0.08 * smooth_noise(x, 9.0, 0x5bd1e995u));
}

@compute @workgroup_size(64)
fn relax(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = i32(id.x);
    if x >= i32(p.w) {
        return;
    }
    let h = f32(heights[x]);
    if h < 1.0 {
        return;
    }
    let r = hash(id.x * 0x27d4eb2fu ^ p.seed ^ 0x51ed270bu);
    if unit(r) >= 0.7 * (1.0 - p.friction) {
        return;
    }
    // Excess over the angle of repose, looking up to REACH columns each way along ground that
    // keeps falling away (no tunnelling through a ridge). The grain avalanches to the column
    // where the excess is largest. Close to the local floor the allowed angle eases off, so a
    // dune's foot settles slightly concave instead of meeting the ground at a kink.
    var hmin = h;
    for (var k = -2 * REACH; k <= 2 * REACH; k += 3) {
        hmin = min(hmin, col_h(x + k));
    }
    let foot = 0.55 + 0.45 * clamp((h - hmin) / 40.0, 0.0, 1.0);
    let slope = column_slope(x) * foot;
    var best = 0.0;
    var dir = 0;
    var reach = 0;
    for (var s = -1; s <= 1; s += 2) {
        for (var k = 1; k <= REACH; k++) {
            let hk = col_h(x + s * k);
            if hk > h - 1.0 {
                break; // ground at our level or higher: stop looking this way
            }
            let excess = h - hk - f32(k) * slope;
            if excess > best + select(0.0, 0.01, dir != 0) {
                best = excess;
                dir = s;
                reach = k;
            }
        }
    }
    if dir == 0 || best <= 1.0 {
        // Within the angle of repose. A column more than 2 cells above both neighbours is a
        // needle: shed half the excess toward the lower side.
        let hl = col_h(x - 1);
        let hr = col_h(x + 1);
        let hi = max(hl, hr);
        if hi < 1e8 && h - hi > 2.0 {
            dir = select(1, -1, hl < hr);
            reach = 0;
            for (var k = 1; k <= 4; k++) {
                if col_h(x + dir * k) > h - 1.0 {
                    break;
                }
                reach = k;
            }
            best = h - hi; // n = half of it
        } else {
            // Round off sharp crests and shoulders: where the column stands more than SAG
            // above the mean of the ground ROUND columns away (a crest tighter than a
            // ~30-column radius), shed one grain a few columns down the lower side.
            let m = 0.25 * (col_h(x - ROUND) + col_h(x + ROUND) + col_h(x - ROUND / 2) + col_h(x + ROUND / 2));
            if m > 1e8 || h - m <= SAG {
                return;
            }
            dir = select(1, -1, hl < hr);
            reach = 0;
            for (var k = 1; k <= 6; k++) {
                if col_h(x + dir * k) > h - 1.0 {
                    break;
                }
                reach = k;
            }
            best = 2.0; // one grain
        }
        if reach == 0 {
            return;
        }
    }
    // Slump: move the top n grains of this column down the slope, spread over the downhill run
    // (grain t to the column `reach - t % reach` away, farthest first) instead of dumped on one
    // column, which used to leave needles until the next pass. Each lands on that column's
    // pile (the first free cell above its resting surface, always below the grain's own row,
    // so every move goes downhill). A slab still lets a tall spike collapse in a few steps.
    let n = i32(clamp(best * 0.5, 1.0, 24.0));
    let top = i32(p.h) - i32(h);
    for (var t = 0; t < n; t++) {
        let y = top + t;
        let i = idx(x, y);
        let v = atomicLoad(&grid[i]);
        if v < 2u || v >= 0x80000000u {
            break; // empty (already moved) or a packed groove wall
        }
        let k = reach - t % reach;
        let xl = x + dir * k;
        // Don't raise a column above the slope line from this one (keeps both at or below
        // the angle of repose): it may hold at most h - k * slope - 1.
        let cap = h - f32(k) * slope - 1.0;
        var land = i32(p.h) - i32(col_h(xl)) - 1;
        var placed = false;
        while land > y && f32(i32(p.h) - land) <= cap + 1.0 {
            let j = idx(xl, land);
            land -= 1;
            if j >= 0 && try_move(i, j, v) {
                placed = true;
                break;
            }
        }
        if !placed {
            break;
        }
    }
}
