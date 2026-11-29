
// Woodcut: two inks, the theme's yellow as paper and a near-black brown as ink. A bold ink
// line follows the surface, and diagonal hatching thickens with shade and depth, crossed
// where it is darkest. Own-coloured grains (dissolved windows, coloured layers) tint the
// paper with their colour, like a hand-coloured print.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let ink = u.brown.rgb * 0.25;
    if s.r < 0.52 && s.r > 0.32 {
        return vec4<f32>(ink, 1.0);
    }
    if sand_cover(c, s) < 0.5 {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    var paper = u.yellow.rgb;
    if v != 0u && (v & 0x40000000u) == 0u {
        paper = sand_colour(v);
    }
    let mid = vec2<f32>(c.cell) + 0.5;
    let dark = clamp((0.6 - sand_light(mid).x) * 1.8 + 0.3 * sand_shade(mid).g, 0.0, 1.0);
    // Hatching in 6 px strokes, wobbling a little along their length.
    let w = sand_noise(c.p / 23.0) * 1.5;
    let h1 = fract((c.p.x + c.p.y + w) / 6.0);
    let h2 = fract((c.p.x - c.p.y + w) / 6.0);
    let on = h1 < 0.12 + 0.7 * dark || (dark > 0.45 && h2 < 0.2 + 0.5 * (dark - 0.45));
    return vec4<f32>(select(paper, ink, on), 1.0);
}
