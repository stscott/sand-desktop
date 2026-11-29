
// Crt: a monochrome LCD in four shades of the theme accent. Blocks of SAND_BLOCK cells are
// the LCD dots, each one of the four shades by the normal look's brightness, with a thin
// darker grid between dots and every other pixel row dimmed like a scanline.
fn sand_style(c: SandPx) -> vec4<f32> {
    let b = i32(SAND_BLOCK);
    let o = (c.cell / vec2<i32>(b)) * b;
    let v = sand_block_grain(o, b);
    if v == 0u {
        return vec4<f32>(0.0);
    }
    let mid = vec2<f32>(o) + 0.5 * SAND_BLOCK;
    let l = luma(sand_flat(v)) * sand_tone(mid);
    let k = u32(clamp((l - 0.12) / 0.55, 0.0, 1.0) * 3.99);
    let a = u.accent.rgb;
    var col = select(select(select(mix(a, vec3<f32>(1.0), 0.45), a, k < 3u), a * 0.55, k < 2u), a * 0.25, k < 1u);
    // The grid between LCD dots, and scanlines.
    let q = c.p - vec2<f32>(o) * u.cell;
    if q.x < 1.0 || q.y < 1.0 {
        col *= 0.55;
    }
    if (u32(c.p.y) & 1u) == 1u {
        col *= 0.8;
    }
    return vec4<f32>(col, 1.0);
}
