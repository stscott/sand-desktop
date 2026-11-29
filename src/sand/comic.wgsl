
// Comic: flat colour from a few sand tones (own-coloured grains keep theirs), halftone dots
// in shadowed sand that grow with the shade, and a black inked outline along the surface.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    if s.r < 0.5 && s.r > 0.26 {
        return vec4<f32>(vec3<f32>(0.06), 1.0);
    }
    if sand_cover(c, s) < 0.5 {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    var col = mix(u.orange.rgb, u.yellow.rgb, 0.45);
    if v != 0u && (v & 0x40000000u) == 0u {
        col = sand_colour(v);
    }
    let mid = vec2<f32>(c.cell) + 0.5;
    let shadow = clamp((0.55 - sand_light(mid).x) * 2.5 + 0.35 * sand_shade(mid).g - 0.2, 0.0, 1.0);
    // Halftone on a 45-degree grid of 7 px.
    let r = vec2<f32>(c.p.x + c.p.y, c.p.x - c.p.y) * 0.7071 / 7.0;
    let d = length(fract(r) - vec2<f32>(0.5));
    if d < 0.55 * sqrt(shadow) {
        col *= 0.55;
    }
    return vec4<f32>(col, 1.0);
}
