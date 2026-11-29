
// Mosaic: a floor of stone tesserae SAND_BLOCK cells across, on the same grid and with the
// same tile shapes as the mosaic visitors (`mosaic_tile`, `mosaic_finish` in render.wgsl).
// Theme sand becomes muted sand-coloured stone, an odd tile lighter or darker; own-coloured
// grains take the nearest natural stone. The top four tile rows under the dune surface are a
// classical border that follows the surface: a cream fillet over a dark Greek key on cream.
// Loose grains are single tesserae. The mortar shows only between tiles, not along the open
// surface.
fn sand_style(c: SandPx) -> vec4<f32> {
    let b = i32(SAND_BLOCK);
    let ti = c.cell / vec2<i32>(b);
    let o = ti * b;
    let v = sand_block_grain(o, b);
    if v == 0u {
        return vec4<f32>(0.0);
    }
    let t = SAND_BLOCK * u.cell;
    let uv = (c.p - vec2<f32>(o) * u.cell) / t;
    let h = mosaic_grid_id(ti);
    let tl = mosaic_tile(uv, h);
    // Mortar towards an empty neighbour tile is open air: the tile edge fades out instead.
    var a = 1.0;
    if tl.x > 0.0 {
        let side = select(vec2<i32>(0, select(-1, 1, uv.y > 0.5)), vec2<i32>(select(-1, 1, uv.x > 0.5), 0), abs(uv.x - 0.5) > abs(uv.y - 0.5));
        if sand_block_grain(o + side * b, b) == 0u {
            a = clamp(0.5 - tl.x * t, 0.0, 1.0);
            if a <= 0.003 {
                return vec4<f32>(0.0);
            }
        }
    }
    var st: vec3<f32>;
    if (v & 0x40000000u) == 0u {
        st = mosaic_stone(sand_colour(v));
    } else {
        // Muted sand-coloured stone, an odd tile lighter or darker.
        let base = mix(u.orange.rgb, u.yellow.rgb, 0.4);
        let k = hash(v & 0xffffffu) & 15u;
        st = mix(vec3<f32>(luma(base)), base, 0.65) * select(select(1.0, 0.82, k == 0u), 1.12, k == 1u);
        if v >= 0x80000000u {
            st *= 0.8;
        }
    }
    // The border band: tile rows 0-3 under the surface (smoothed over three tile columns, so the
    // key runs along the dune instead of breaking at every step), on supported sand only.
    let cx = o.x + b / 2;
    let n = 4 * b;
    let sy = f32(mosaic_surface(cx - b, o.y, n) + mosaic_surface(cx, o.y, n) + mosaic_surface(cx + b, o.y, n)) / 3.0;
    let row = max(i32(floor((f32(o.y) + 0.5 * SAND_BLOCK - sy) / SAND_BLOCK)), 0);
    if row < 4 && sand_block_grain(o + vec2<i32>(0, b), b) != 0u {
        // A cream fillet over a Greek key three tiles deep and six long: rows of the motif as bit
        // masks over the columns.
        var keys = array<u32, 4>(0u, 0x1fu, 0x11u, 0x1du);
        let col = u32(((ti.x % 6) + 6) % 6);
        let dark = ((keys[row] >> col) & 1u) == 1u;
        st = select(MOSAIC_STONES[1], MOSAIC_STONES[7], dark);
    } else {
        st *= 1.0 - 0.16 * sand_shade(vec2<f32>(f32(cx), f32(o.y) + 0.5 * SAND_BLOCK)).g;
    }
    return vec4<f32>(mosaic_finish(st, tl, h, c.p, t), a);
}

// The top of the sand in column `x` near row `y` (cells): up the pile from `y` if it is sand,
// else down to the first grain, at most `n` cells either way.
fn mosaic_surface(x: i32, y: i32, n: i32) -> i32 {
    if cellv(x, y) != 0u {
        for (var k = 1; k <= n; k++) {
            if cellv(x, y - k) == 0u {
                return y - k + 1;
            }
        }
        return y - n;
    }
    for (var k = 1; k <= n; k++) {
        if cellv(x, y + k) != 0u {
            return y + k;
        }
    }
    return y + n;
}
