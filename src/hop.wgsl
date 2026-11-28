// Wind saltation: exposed surface grains on the windward side occasionally hop a few cells
// downwind and land as airborne grains. One invocation per cell; a hop claims its landing
// cell with compare-exchange (only an empty cell can be claimed) and only then clears its own
// cell, which no other invocation writes while it holds a grain. Grains are conserved.

struct Params {
    w: u32,
    h: u32,
    ox: u32,
    oy: u32,
    seed: u32,
    wind: f32,
    loose: f32,
    _p: u32,
};

@group(0) @binding(0) var<storage, read_write> grid: array<atomic<u32>>;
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
    if unit(r) >= abs(p.wind) * 0.03 {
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
    // Sheltered if the ground a few cells upwind stands higher (in the lee of a crest).
    if load(x - 3 * dir, y - 1) != 0u || load(x - 5 * dir, y - 2) != 0u {
        return;
    }
    let len = 2 + i32((r >> 4u) % 4u);
    let lift = 1 + i32((r >> 9u) % 2u);
    let j = idx(x + dir * len, y - lift);
    if j < 0 {
        return;
    }
    if atomicCompareExchangeWeak(&grid[j], 0u, v).exchanged {
        atomicStore(&grid[i], 0u);
        atomicAdd(&moved, 1u);
    }
}
