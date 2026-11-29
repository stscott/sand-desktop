
// Mono: 1-bit sand in the theme's foreground (ink) and background (paper) at cell resolution.
// The top cell of every column is a solid ink surface line; below it the normal look's
// brightness is ordered-dithered (Bayer 4x4) between ink and paper. Lone grains are ink.
fn sand_style(c: SandPx) -> vec4<f32> {
    let v = cellv(c.cell.x, c.cell.y);
    if v == 0u {
        return vec4<f32>(0.0);
    }
    if cellv(c.cell.x, c.cell.y - 1) == 0u {
        return vec4<f32>(u.ink.rgb, 1.0);
    }
    let mid = vec2<f32>(c.cell) + 0.5;
    let l = luma(sand_flat(v)) * sand_tone(mid);
    let ci = vec2<u32>(c.cell & vec2<i32>(3));
    let t = (BAYER[ci.y * 4u + ci.x] + 0.5) / 16.0;
    return vec4<f32>(select(u.paper.rgb, u.ink.rgb, clamp((l - 0.12) / 0.6, 0.0, 1.0) > t), 1.0);
}
