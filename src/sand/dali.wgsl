// Dali: a vast, smooth, flat-lit desert plain. No grain texture: theme sand is one smooth
// gradient from warm ochre at the surface to deep umber further down, with a sharp bright
// horizon-like line along the top, and long hard shadows thrown to the right by the dunes
// under a low sun from the left. Own-coloured grains are smooth inlaid colour, shaded only by
// the same depth gradient.

// Cells of depth over which the gradient reaches umber.
const DALI_DEPTH: i32 = 96;
// The low sun's rise per cell, looking left from a surface point (shadows reach 1/0.2 times
// a dune's height to its right).
const DALI_SUN: f32 = 0.2;

fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let v = sand_near(c);
    let own = v != 0u && (v & 0x40000000u) == 0u;
    // Crisp cell edges for the surface line: the soft cover of `fs` only for loose grains.
    let solid = cellv(c.cell.x, c.cell.y) != 0u;
    let cover = select(sand_cover(c, s), 1.0, solid);
    if cover <= 0.003 || v == 0u {
        return vec4<f32>(0.0);
    }
    let depth = sand_depth(c.cell, DALI_DEPTH);
    let t = f32(depth) / f32(DALI_DEPTH);
    let ochre = mix(mix(u.yellow.rgb, u.orange.rgb, 0.45), vec3<f32>(0.88, 0.64, 0.34), 0.5);
    let umber = mix(u.brown.rgb, vec3<f32>(0.36, 0.22, 0.12), 0.6) * 0.75;
    let k = smoothstep(0.0, 1.0, sqrt(t));
    var col = mix(ochre, umber, k);
    if own {
        col = sand_colour(v) * mix(1.0, 0.7, k);
    }
    // The bright horizon line along the top (theme sand only; loose grains keep their colour).
    if !own && depth == 0 && cellv(c.cell.x, c.cell.y - 1) == 0u {
        col = mix(col, vec3<f32>(1.0, 0.95, 0.82), 0.75);
    } else if !own && depth == 1 {
        col = mix(col, vec3<f32>(1.0, 0.92, 0.75), 0.25);
    }
    // Long hard shadow: a surface cell (and the band under it) is in shade when sand to its
    // left rises above the line toward the low sun.
    if depth < 24 {
        let top = c.cell.y - depth;
        var lit = true;
        // Marched over the blurred surface, starting a few cells up so single grains and
        // ripples don't cast stripes.
        for (var i = 2; i < 160; i++) {
            let x = f32(c.cell.x) + 0.5 - f32(i * 2);
            let y = f32(top) - 2.5 - f32(i * 2) * DALI_SUN;
            if y < 0.0 || x < 0.0 {
                break;
            }
            if sand_shade(vec2<f32>(x, y)).r > 0.6 {
                lit = false;
                break;
            }
        }
        if !lit {
            let fade = 1.0 - f32(depth) / 24.0;
            col = mix(col, mix(col * 0.55, vec3<f32>(0.2, 0.25, 0.42), 0.4), 0.85 * fade);
        }
    }
    return vec4<f32>(col, cover);
}
