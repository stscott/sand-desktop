// Ant colony cell operations and the colony snapshot.
// - apply_ops: applies queued operations in order (one invocation; there are only a few):
//   take a grain (result: its value, or 0 if the cell was empty), put a grain (result 1 if the
//   cell was empty and now holds it, else 0), pack a wall (set the damp-sand flag), drop a
//   grain (a creature put it back: the cell, or the first free one up to 12 cells above).
// - extract: copies the colony rectangle of the grid into a compact buffer for the CPU.

struct P {
    nops: u32,
    gw: u32,
    gh: u32,
    _p: u32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
};

@group(0) @binding(0) var<storage, read_write> grid: array<atomic<u32>>;
@group(0) @binding(1) var<uniform> p: P;
@group(0) @binding(2) var<storage, read> ops: array<vec4<u32>>;
// results[0..256): op results; results[256..): the colony rectangle.
@group(0) @binding(3) var<storage, read_write> results: array<u32>;

fn cell(x: u32, y: u32) -> i32 {
    if x >= p.gw || y >= p.gh {
        return -1;
    }
    return i32(y * p.gw + x);
}

@compute @workgroup_size(1)
fn apply_ops() {
    for (var k = 0u; k < p.nops; k++) {
        let op = ops[k];
        let i = cell(op.x, op.y);
        var r = 0u;
        if i >= 0 {
            let v = atomicLoad(&grid[i]);
            if op.z == 1u {
                if v != 0u {
                    atomicStore(&grid[i], 0u);
                    r = v & 0x7fffffffu;
                }
            } else if op.z == 2u {
                if v == 0u {
                    atomicStore(&grid[i], op.w);
                    r = 1u;
                }
            } else if op.z == 3u {
                if v != 0u {
                    atomicStore(&grid[i], v | 0x80000000u);
                }
            } else if op.z == 4u {
                for (var k2 = 0u; k2 < 12u && op.y >= k2; k2++) {
                    let j = cell(op.x, op.y - k2);
                    if j >= 0 && atomicLoad(&grid[j]) == 0u {
                        atomicStore(&grid[j], op.w);
                        r = 1u;
                        break;
                    }
                }
            }
        }
        results[k] = r;
    }
}

@compute @workgroup_size(8, 8)
fn extract(@builtin(global_invocation_id) id: vec3<u32>) {
    if i32(id.x) >= p.w || i32(id.y) >= p.h {
        return;
    }
    let x = p.x0 + i32(id.x);
    let y = p.y0 + i32(id.y);
    var v = 1u;
    if x >= 0 && y >= 0 {
        let i = cell(u32(x), u32(y));
        if i >= 0 {
            v = atomicLoad(&grid[i]);
        }
    }
    results[256u + id.y * u32(p.w) + id.x] = v;
}
