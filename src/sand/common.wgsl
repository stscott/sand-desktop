
// ---------------------------------------------------------------------------------------
// Sand styles (src/sand.rs): appended to the render shader for any style but normal, with
// only that style's `fn sand_style(c: SandPx) -> vec4<f32>` after it. The style returns a
// straight (not premultiplied) colour and its coverage; `fs_sand` applies the sand / window
// opacity and blends over whatever shows underneath, exactly as `fs` does. Nothing here may
// depend on time: settled sand must draw the same every frame.

struct SandPx {
    // Pixel position on the whole surface, and its cell.
    p: vec2<f32>,
    cell: vec2<i32>,
    // Position inside the cell (0..1).
    f: vec2<f32>,
};

// The shade texture at cell coordinates `c` (fractional): r = blurred occupancy, g = how
// buried (sand in the 12 cells above), b = occupancy.
fn sand_shade(c: vec2<f32>) -> vec4<f32> {
    return textureSampleLevel(shade, samp, c / vec2<f32>(f32(u.w), f32(u.h)), 0.0);
}

// A grain's display colour (groove walls darker), as `fs` draws it before lighting.
fn sand_colour(v: u32) -> vec3<f32> {
    var col = grain_colour(v);
    if v >= 0x80000000u {
        col *= 0.8;
    }
    return col;
}

// How much the surface at cell coordinates `c` faces the top-left light (0..1), from the
// blurred occupancy as in `fs`, and the upward slope term used for its rim.
fn sand_light(c: vec2<f32>) -> vec2<f32> {
    let gx = sand_shade(c + vec2<f32>(1.0, 0.0)).r - sand_shade(c - vec2<f32>(1.0, 0.0)).r;
    let gy = sand_shade(c + vec2<f32>(0.0, 1.0)).r - sand_shade(c - vec2<f32>(0.0, 1.0)).r;
    let n = normalize(vec3<f32>(-gx, -gy, 0.45));
    let l = normalize(vec3<f32>(-0.5, -0.8, 0.6));
    return vec2<f32>(max(dot(n, l), 0.0), gy);
}

// The first grain in the `b`x`b` block of cells at `o` (scanning from the middle), or 0.
fn sand_block_grain(o: vec2<i32>, b: i32) -> u32 {
    let m = b / 2;
    for (var j = 0; j < b; j++) {
        for (var i = 0; i < b; i++) {
            let v = cellv(o.x + (i + m) % b, o.y + (j + m) % b);
            if v != 0u {
                return v;
            }
        }
    }
    return 0u;
}

// Cells of sand straight above cell `c` before the first gap, up to `n`.
fn sand_depth(c: vec2<i32>, n: i32) -> i32 {
    for (var k = 1; k <= n; k++) {
        if cellv(c.x, c.y - k) == 0u {
            return k - 1;
        }
    }
    return n;
}

@fragment
fn fs_sand(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if u.hidden != 0u {
        return vec4<f32>(0.0);
    }
    let gpos = pos.xy + u.view.xy;
    let cp = gpos / u.cell;
    let cx = i32(floor(cp.x));
    let cy = i32(floor(cp.y));
    let k = u.cut;
    if cx >= k.x && cx < k.z && cy >= k.y && cy < k.w {
        return vec4<f32>(0.0);
    }
    let c = sand_style(SandPx(gpos, vec2<i32>(cx, cy), fract(cp)));
    if c.a <= 0.003 {
        return under(gpos, cx, cy);
    }
    let op = select(u.opacity, u.win_opacity, over_window(cx, cy));
    let a = c.a * op;
    let sand = vec4<f32>(clamp(c.rgb, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
    if a < 0.999 {
        return sand + under(gpos, cx, cy) * (1.0 - a);
    }
    return sand;
}

// A grain's colour from a few flat tones: theme grains pick brown, orange or yellow (or the
// accent for strongly tinted ones) without the per-grain brightness jitter; own-coloured
// grains (dissolved windows, poured colours) keep their colour.
fn sand_flat_colour(v: u32) -> vec3<f32> {
    if (v & 0x40000000u) == 0u {
        return sand_colour(v);
    }
    let h = hash(v & 0xffffffu);
    let t = f32(h & 255u) / 255.0;
    var col = select(select(u.yellow.rgb, u.orange.rgb, t < 0.62), u.brown.rgb, t < 0.3);
    let acc = f32((h >> 16u) & 255u) / 255.0;
    if u.accent_strength * acc * acc > 0.12 {
        col = mix(col, u.accent.rgb, 0.5);
    }
    if v >= 0x80000000u {
        col *= 0.8;
    }
    return col;
}

// Smooth value noise in 0..1 (fixed, never animated), one bump per unit of `p`.
fn sand_noise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let h = sand_hash4(i);
    return mix(mix(h.x, h.y, w.x), mix(h.z, h.w, w.x), w.y);
}

fn sand_hash4(i: vec2<i32>) -> vec4<f32> {
    let a = vec2<u32>(i);
    let k = vec4<u32>(
        hash(a.x * 7919u + a.y * 104729u),
        hash((a.x + 1u) * 7919u + a.y * 104729u),
        hash(a.x * 7919u + (a.y + 1u) * 104729u),
        hash((a.x + 1u) * 7919u + (a.y + 1u) * 104729u),
    );
    return vec4<f32>(k & vec4<u32>(255u)) / 255.0;
}

// The soft body coverage `fs` draws at this pixel (blurred surface, plus a dot per grain).
fn sand_cover(c: SandPx, s: vec4<f32>) -> f32 {
    let body = smoothstep(0.30, 0.50, s.r);
    let bead = select(0.0, 1.0 - smoothstep(0.40, 0.62, length(c.f - vec2<f32>(0.5))), cellv(c.cell.x, c.cell.y) != 0u);
    return max(body, bead);
}

// The grain shown at a cell: its own, else a neighbour's (fringe of the soft surface), or 0.
fn sand_near(c: SandPx) -> u32 {
    var v = cellv(c.cell.x, c.cell.y);
    if v == 0u {
        let o = vec2<i32>(select(-1, 1, c.f.x > 0.5), select(-1, 1, c.f.y > 0.5));
        v = max(max(cellv(c.cell.x, c.cell.y + o.y), cellv(c.cell.x + o.x, c.cell.y)), cellv(c.cell.x + o.x, c.cell.y + o.y));
    }
    return v;
}

// The normal look's brightness factor at a cell: light from the top-left, darker when buried.
fn sand_tone(mid: vec2<f32>) -> f32 {
    return (0.62 + 0.55 * sand_light(mid).x) * (1.0 - 0.32 * sand_shade(mid).g);
}

// A grain's colour with theme sand evened out to one tone (own-coloured grains keep theirs),
// for styles that shade by brightness and would otherwise turn grain jitter into noise.
fn sand_flat(v: u32) -> vec3<f32> {
    if (v & 0x40000000u) == 0u {
        return sand_colour(v);
    }
    return mix(u.orange.rgb, u.yellow.rgb, 0.4) * select(1.0, 0.8, v >= 0x80000000u);
}
