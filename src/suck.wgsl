// A creature's suck: grains within a radius of a point are removed from the grid and appended
// (position and value, so they keep their colours) to a small list the CPU reads back and
// turns into particles. At most `max` grains per dispatch; the rest stay put.

struct SuckP {
    x: f32,
    y: f32,
    r: f32,
    max: u32,
    w: u32,
    h: u32,
    x0: i32,
    y0: i32,
};

struct Out {
    count: atomic<u32>,
    _p0: u32,
    _p1: u32,
    _p2: u32,
    items: array<vec4<u32>>,
};

@group(0) @binding(0) var<storage, read_write> grid: array<atomic<u32>>;
@group(0) @binding(1) var<uniform> sp: SuckP;
@group(0) @binding(2) var<storage, read_write> out: Out;

@compute @workgroup_size(8, 8)
fn suck(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = sp.x0 + i32(id.x);
    let y = sp.y0 + i32(id.y);
    if x < 0 || y < 0 || x >= i32(sp.w) || y >= i32(sp.h) {
        return;
    }
    let d = vec2<f32>(f32(x) + 0.5 - sp.x, f32(y) + 0.5 - sp.y);
    if dot(d, d) > sp.r * sp.r {
        return;
    }
    let i = y * i32(sp.w) + x;
    let v = atomicLoad(&grid[i]);
    if v == 0u {
        return;
    }
    let k = atomicAdd(&out.count, 1u);
    if k >= sp.max {
        return;
    }
    if atomicCompareExchangeWeak(&grid[i], v, 0u).exchanged {
        out.items[k] = vec4<u32>(u32(x), u32(y), v, 1u);
    } else {
        out.items[k] = vec4<u32>(0u, 0u, 0u, 0u);
    }
}
