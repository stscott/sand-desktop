// Draws the grid as soft, shaded sand. Output is premultiplied alpha.

struct U {
    w: u32,
    h: u32,
    cell: f32,
    opacity: f32,
    accent_strength: f32,
    hidden: u32,
    _p0: f32,
    _p1: f32,
    brown: vec4<f32>,
    yellow: vec4<f32>,
    orange: vec4<f32>,
    accent: vec4<f32>,
};

@group(0) @binding(0) var<storage, read> grid: array<u32>;
@group(0) @binding(1) var<uniform> u: U;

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
        return 1u;
    }
    return grid[u32(y) * u.w + u32(x)];
}

fn filled(x: i32, y: i32) -> bool {
    return cellv(x, y) >= 2u;
}

// Fade a convex corner: 1 inside, 0 outside a quarter circle of radius rad around `c`.
fn corner(f: vec2<f32>, c: vec2<f32>, rad: f32) -> f32 {
    let d = length(f - c);
    return 1.0 - smoothstep(rad - 0.12, rad + 0.12, d);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if u.hidden != 0u {
        return vec4<f32>(0.0);
    }
    let cp = pos.xy / u.cell;
    let cx = i32(floor(cp.x));
    let cy = i32(floor(cp.y));
    let v = cellv(cx, cy);
    if v < 2u {
        return vec4<f32>(0.0);
    }
    let f = fract(cp);
    let up = filled(cx, cy - 1);
    let dn = filled(cx, cy + 1) || cellv(cx, cy + 1) == 1u;
    let lf = filled(cx - 1, cy);
    let rt = filled(cx + 1, cy);

    // Soft silhouette: round exposed corners.
    var alpha = 1.0;
    let rad = 0.5;
    if !up && !lf && f.x < rad && f.y < rad {
        alpha *= corner(f, vec2<f32>(rad, rad), rad);
    }
    if !up && !rt && f.x > 1.0 - rad && f.y < rad {
        alpha *= corner(f, vec2<f32>(1.0 - rad, rad), rad);
    }
    if !dn && !lf && f.x < rad && f.y > 1.0 - rad {
        alpha *= corner(f, vec2<f32>(rad, 1.0 - rad), rad);
    }
    if !dn && !rt && f.x > 1.0 - rad && f.y > 1.0 - rad {
        alpha *= corner(f, vec2<f32>(1.0 - rad, 1.0 - rad), rad);
    }
    if alpha <= 0.002 {
        return vec4<f32>(0.0);
    }

    // Grain colour: brown -> orange -> yellow mix, per-grain brightness, rare accent glints.
    let h = hash(v & 0x7fffffffu);
    let t = f32(h & 255u) / 255.0;
    var col: vec3<f32>;
    if t < 0.5 {
        col = mix(u.brown.rgb, u.orange.rgb, t * 2.0);
    } else {
        col = mix(u.orange.rgb, u.yellow.rgb, (t - 0.5) * 2.0);
    }
    let bright = 0.86 + 0.24 * f32((h >> 8u) & 255u) / 255.0;
    col *= bright;
    // Pressed (packed) groove walls read slightly darker, like damp sand.
    if v >= 0x80000000u {
        col *= 0.78;
    }
    let acc = f32((h >> 16u) & 255u) / 255.0;
    col = mix(col, u.accent.rgb, u.accent_strength * acc * acc);

    // Fine per-pixel speckle so it reads as grain, not flat pixels.
    let px = vec2<u32>(pos.xy);
    let sp = f32(hash(px.x * 1973u + px.y * 9277u + (v & 0xffffu)) & 255u) / 255.0;
    col *= 0.94 + 0.12 * sp;

    // Depth shading: deeper sand is darker; exposed tops catch light.
    var depth = 0.0;
    for (var k = 1; k <= 6; k++) {
        if filled(cx, cy - k) {
            depth += 1.0;
        } else {
            break;
        }
    }
    col *= 1.0 - 0.045 * depth;
    if !up {
        col = mix(col, vec3<f32>(1.0), 0.22 * (1.0 - f.y));
    }
    if !lf {
        col = mix(col, vec3<f32>(1.0), 0.10 * (1.0 - f.x));
    }
    if !rt {
        col *= 1.0 - 0.18 * f.x;
    }
    if !dn {
        col *= 1.0 - 0.25 * f.y;
    }

    let a = alpha * u.opacity;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}
