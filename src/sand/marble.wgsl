
// Marble: a polished marble slab. Cream stone, faintly warmed by the theme sand, with grey and
// faint warm veins running on through the whole body (`marble_veins` in render.wgsl, fixed to
// the sand grid, not per grain); shaded by the surface light, a bright polished line along the
// dune surface with a sheen on slopes facing the light, darker deeper in. Own-coloured grains
// are coloured stone inlay: their hue, veined. A loose grain is a small faceted marble chip.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let cover = sand_cover(c, s);
    if cover <= 0.003 {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    let own = v != 0u && (v & 0x40000000u) == 0u;
    let ve = marble_veins(cp / 24.0);
    var col: vec3<f32>;
    if own {
        let ic = sand_colour(v);
        col = mix(ic, ic * 0.55, 0.6 * ve.x);
        col = mix(col, vec3<f32>(0.95, 0.93, 0.88), 0.18 * ve.y);
    } else {
        let sand = mix(u.orange.rgb, u.yellow.rgb, 0.4);
        col = marble_stone(ve) * mix(vec3<f32>(1.0), sand / max(luma(sand), 0.05), 0.12);
    }
    let body = smoothstep(0.30, 0.50, s.r);
    if body < 0.5 {
        // A loose chip: a small irregular polygon in the cell, one flat shade per facet.
        let h = hash(v & 0xffffffu);
        let q = c.f - vec2<f32>(0.5);
        let ang = atan2(q.y, q.x) + f32(h & 255u) / 40.0;
        let facet = floor(ang / 1.2566371);
        let r = 0.36 + 0.1 * f32(hash(h + u32(facet + 8.0)) & 255u) / 255.0;
        if length(q) > r {
            return vec4<f32>(0.0);
        }
        let fa = (facet + 0.5) * 1.2566371 - f32(h & 255u) / 40.0;
        col *= 0.85 + 0.25 * dot(vec2<f32>(cos(fa), sin(fa)), vec2<f32>(-0.6, -0.8));
        return vec4<f32>(col, 1.0);
    }
    let sl = sand_light(cp);
    col *= 0.76 + 0.34 * sl.x;
    // Polished: a bright line along the surface and a sheen where it faces the light.
    let top = smoothstep(0.9, 0.55, s.r) * smoothstep(0.3, 0.5, s.r);
    col = mix(col, vec3<f32>(1.0), 0.4 * top);
    col += vec3<f32>(0.22) * pow(sl.x, 10.0);
    col *= 1.0 - 0.2 * s.g;
    return vec4<f32>(col, cover);
}
