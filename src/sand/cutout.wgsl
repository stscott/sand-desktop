
// Cutout: stacked layers of torn construction paper. Sand is cut into flat bands by depth
// below the surface (yellow, orange, brown, dark brown), each band's top edge torn by fixed
// noise, with a small drop shadow under the edge of the layer above. Own-coloured grains
// (dissolved windows, coloured layers) are scraps of their own colour.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let tear = sand_noise(vec2<f32>(c.p.x / 9.0, 3.0)) - 0.5;
    if s.r + tear * 0.18 < 0.42 && cellv(c.cell.x, c.cell.y) == 0u {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    if v != 0u && (v & 0x40000000u) == 0u {
        return vec4<f32>(sand_colour(v), 1.0);
    }
    let band = 12.0;
    let d = f32(sand_depth(c.cell, 48)) + c.f.y + 3.0 * (sand_noise(vec2<f32>(c.p.x / 14.0, f32(c.cell.y / 12))) - 0.5);
    let layer = u32(clamp(floor(d / band), 0.0, 3.0));
    var col = select(select(select(u.brown.rgb * 0.7, u.brown.rgb, layer < 3u), u.orange.rgb, layer < 2u), u.yellow.rgb, layer < 1u);
    if layer > 0u && layer < 4u && d - f32(layer) * band < 1.2 {
        col *= 0.6;
    }
    return vec4<f32>(col, 1.0);
}
