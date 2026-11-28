// Draws the grid as a soft, lit sand surface. Output is premultiplied alpha.

struct U {
    w: u32,
    h: u32,
    cell: f32,
    opacity: f32,
    win_opacity: f32,
    accent_strength: f32,
    hidden: u32,
    _p0: u32,
    brown: vec4<f32>,
    yellow: vec4<f32>,
    orange: vec4<f32>,
    accent: vec4<f32>,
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

@group(0) @binding(0) var<storage, read> grid: array<u32>;
@group(0) @binding(1) var<uniform> u: U;
@group(0) @binding(2) var shade: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<storage, read> wins: Wins;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn hash(x: u32) -> u32 {
    var v = x;
    v ^= v >> 16u;
    v *= 0x7feb352du;
    v ^= v >> 15u;
    v *= 0x846ca68bu;
    v ^= v >> 16u;
    return v;
}

fn cellv(x: i32, y: i32) -> u32 {
    if x < 0 || y < 0 || x >= i32(u.w) || y >= i32(u.h) {
        return 0u;
    }
    return grid[u32(y) * u.w + u32(x)];
}

fn grain_colour(v: u32) -> vec3<f32> {
    let seed = v & 0xffffffu;
    if (v & 0x40000000u) == 0u {
        // Own colour (dissolved window pixel).
        return vec3<f32>(f32((seed >> 16u) & 255u), f32((seed >> 8u) & 255u), f32(seed & 255u)) / 255.0;
    }
    let h = hash(seed);
    let t = f32(h & 255u) / 255.0;
    var col: vec3<f32>;
    if t < 0.5 {
        col = mix(u.brown.rgb, u.orange.rgb, t * 2.0);
    } else {
        col = mix(u.orange.rgb, u.yellow.rgb, (t - 0.5) * 2.0);
    }
    col *= 0.88 + 0.22 * f32((h >> 8u) & 255u) / 255.0;
    let acc = f32((h >> 16u) & 255u) / 255.0;
    return mix(col, u.accent.rgb, u.accent_strength * acc * acc);
}

fn over_window(x: i32, y: i32) -> bool {
    for (var i = 0u; i < wins.n; i++) {
        let r = wins.r[i];
        if x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1 {
            return true;
        }
    }
    return false;
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if u.hidden != 0u {
        return vec4<f32>(0.0);
    }
    let cp = pos.xy / u.cell;
    let cx = i32(floor(cp.x));
    let cy = i32(floor(cp.y));
    let f = fract(cp);
    let dims = vec2<f32>(f32(u.w), f32(u.h));
    let uv = cp / dims;
    let s = textureSampleLevel(shade, samp, uv, 0.0);

    var v = cellv(cx, cy);
    // Smooth body from the blurred occupancy, plus a round dot for every grain so single
    // falling grains stay visible.
    let body = smoothstep(0.30, 0.50, s.r);
    let bead = select(0.0, 1.0 - smoothstep(0.40, 0.62, length(f - vec2<f32>(0.5))), v != 0u);
    let alpha = max(body, bead);
    if alpha <= 0.003 {
        return vec4<f32>(0.0);
    }
    if v == 0u {
        // Fringe pixel of the smoothed surface: borrow a neighbour's grain colour.
        let o = vec2<i32>(select(-1, 1, f.x > 0.5), select(-1, 1, f.y > 0.5));
        v = max(max(cellv(cx, cy + o.y), cellv(cx + o.x, cy)), cellv(cx + o.x, cy + o.y));
        if v == 0u {
            v = 0x40000000u | 0x20000000u | (hash(u32(cx) * 31u + u32(cy)) & 0xffffffu);
        }
    }
    var col = grain_colour(v);
    if v >= 0x80000000u {
        col *= 0.8; // packed groove wall, like damp sand
    }

    // Sub-cell speckle so cells never read as flat squares.
    let px = vec2<u32>(pos.xy);
    let sp = f32(hash(px.x * 1973u + px.y * 9277u + (v & 0xffffu)) & 255u) / 255.0;
    col *= 0.92 + 0.16 * sp;

    // Lighting from the top-left on the blurred surface normal.
    let t = 1.0 / dims;
    let gx = textureSampleLevel(shade, samp, uv + vec2<f32>(t.x, 0.0), 0.0).r
        - textureSampleLevel(shade, samp, uv - vec2<f32>(t.x, 0.0), 0.0).r;
    let gy = textureSampleLevel(shade, samp, uv + vec2<f32>(0.0, t.y), 0.0).r
        - textureSampleLevel(shade, samp, uv - vec2<f32>(0.0, t.y), 0.0).r;
    let n = normalize(vec3<f32>(-gx, -gy, 0.45));
    let l = normalize(vec3<f32>(-0.5, -0.8, 0.6));
    col *= 0.62 + 0.55 * max(dot(n, l), 0.0);
    // Brighter rim on exposed, upward-facing surface grains; darker deeper down.
    let rim = smoothstep(0.85, 0.45, s.r) * smoothstep(0.0, 0.25, gy);
    col = mix(col, vec3<f32>(1.0), 0.18 * rim);
    col *= 1.0 - 0.32 * s.g;

    let op = select(u.opacity, u.win_opacity, over_window(cx, cy));
    let a = alpha * op;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}
