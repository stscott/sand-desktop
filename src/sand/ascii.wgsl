
// Ascii: the dunes as text. Character cells are 2 blocks wide and 4 tall (blocks of
// SAND_BLOCK cells); a cell is sand when its middle is. Surface cells get `^` on a peak,
// `_` on a slope and `~` on the flat; below, `. : ~ ^ #` by the normal look's brightness.
// Glyphs take the grain's colour (dark ones lifted toward the theme foreground) on a dimmed
// background cell.
var<private> SAND_FONT: array<u32, 6> = array<u32, 6>(0x8000000u, 0x400080u, 0x2aa000u, 0x8a880u, 0x15f52beau, 0x3e000000u);

// Whether glyph `g` lights position `q` (px) of a character cell 6gp wide and 12gp tall.
fn sand_glyph(g: u32, q: vec2<f32>, gp: f32) -> bool {
    let gx = i32(floor(q.x / gp));
    let gy = i32(floor((q.y - 1.5 * gp) / (1.5 * gp)));
    if gx < 0 || gx > 4 || gy < 0 || gy > 5 {
        return false;
    }
    return ((SAND_FONT[g] >> u32(gy * 5 + 4 - gx)) & 1u) == 1u;
}

// The sand grain in the middle of character cell `k` (cells are `cs` sand cells), or 0.
fn ascii_grain(k: vec2<i32>, cs: vec2<i32>) -> u32 {
    let m = k * cs + cs / 2;
    if sand_shade(vec2<f32>(m)).r < 0.4 {
        return 0u;
    }
    return sand_block_grain(m - vec2<i32>(1), 2);
}

fn sand_style(c: SandPx) -> vec4<f32> {
    let b = i32(SAND_BLOCK);
    let cs = vec2<i32>(2 * b, 4 * b);
    let k = vec2<i32>(floor(vec2<f32>(c.cell) / vec2<f32>(cs)));
    let v = ascii_grain(k, cs);
    var g: u32;
    if v == 0u {
        // Loose falling grains: small dots where they are, like a stray `.`.
        let w = cellv(c.cell.x, c.cell.y);
        if w == 0u || length(c.f - vec2<f32>(0.5)) > 0.45 {
            return vec4<f32>(0.0);
        }
        return vec4<f32>(sand_colour(w), 1.0);
    } else if ascii_grain(k - vec2<i32>(0, 1), cs) == 0u {
        let open = u32(ascii_grain(k - vec2<i32>(1, 0), cs) == 0u) + u32(ascii_grain(k + vec2<i32>(1, 0), cs) == 0u);
        g = select(select(2u, 5u, open == 1u), 3u, open == 2u);
    } else {
        let l = luma(sand_colour(v)) * sand_tone(vec2<f32>(k * cs + cs / 2));
        g = u32(clamp((l - 0.15) / 0.55, 0.0, 1.0) * 4.99);
    }
    let cw = f32(cs.x) * u.cell;
    let q = c.p - vec2<f32>(k * cs) * u.cell;
    if sand_glyph(g, q, cw / 6.0) {
        let col = sand_colour(v);
        return vec4<f32>(mix(col, u.ink.rgb, clamp((0.35 - luma(col)) / 0.35, 0.0, 1.0) * 0.8), 1.0);
    }
    return vec4<f32>(u.paper.rgb * 0.5, 0.5);
}
