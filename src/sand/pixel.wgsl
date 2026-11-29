
// Pixel: flat blocks of SAND_BLOCK cells. Theme sand is one flat tone with a sparse lighter
// or darker block (from the grain in it); own-coloured grains (dissolved windows, coloured
// layers) keep their colour. The light falls in three flat bands, buried sand steps a band
// darker, and the stepped dune edge gets a one-block darker surface line.
fn sand_style(c: SandPx) -> vec4<f32> {
    let b = i32(SAND_BLOCK);
    let o = (c.cell / vec2<i32>(b)) * b;
    let v = sand_block_grain(o, b);
    if v == 0u {
        return vec4<f32>(0.0);
    }
    var col: vec3<f32>;
    if (v & 0x40000000u) == 0u {
        col = sand_colour(v);
    } else {
        let h = hash(v & 0xffffffu) & 15u;
        col = mix(u.orange.rgb, u.yellow.rgb, 0.4) * select(select(1.0, 0.86, h == 0u), 1.12, h == 1u);
        if v >= 0x80000000u {
            col *= 0.8;
        }
    }
    let mid = vec2<f32>(o) + 0.5 * SAND_BLOCK;
    let lit = sand_light(mid).x;
    col *= select(select(0.8, 0.94, lit > 0.4), 1.06, lit > 0.7);
    col *= 1.0 - 0.12 * floor(sand_shade(mid).g * 2.99);
    // Surface: open above and sand below (lone falling blocks stay plain).
    if sand_block_grain(o - vec2<i32>(0, b), b) == 0u && sand_block_grain(o + vec2<i32>(0, b), b) != 0u {
        col *= 0.55;
    }
    return vec4<f32>(col, 1.0);
}
