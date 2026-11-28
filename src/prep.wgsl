// Shading prep at grid resolution: a small blur of occupancy (for the soft surface, edge
// smoothing and normals) and how buried each cell is (sand above it, for darkening).

struct P {
    w: u32,
    h: u32,
};

@group(0) @binding(0) var<storage, read> grid: array<u32>;
@group(0) @binding(1) var out: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> p: P;

fn occ(x: i32, y: i32) -> f32 {
    if x < 0 || x >= i32(p.w) || y >= i32(p.h) {
        return 1.0;
    }
    if y < 0 {
        return 0.0;
    }
    return select(0.0, 1.0, grid[u32(y) * p.w + u32(x)] != 0u);
}

@compute @workgroup_size(8, 8)
fn prep(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= p.w || id.y >= p.h {
        return;
    }
    let x = i32(id.x);
    let y = i32(id.y);
    // 5x5 binomial blur (1 4 6 4 1).
    let k = array<f32, 5>(1.0, 4.0, 6.0, 4.0, 1.0);
    var s = 0.0;
    for (var j = -2; j <= 2; j++) {
        for (var i = -2; i <= 2; i++) {
            s += k[i + 2] * k[j + 2] * occ(x + i, y + j);
        }
    }
    s /= 256.0;
    // Buried-ness: filled fraction of the 12 cells above.
    var above = 0.0;
    for (var j = 1; j <= 12; j++) {
        above += occ(x, y - j);
    }
    textureStore(out, vec2<i32>(x, y), vec4<f32>(s, above / 12.0, occ(x, y), 1.0));
}
