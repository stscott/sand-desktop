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
// Half-height of the sun's disc per cell of distance: how fast a shadow's edge softens.
const DALI_PENUMBRA: f32 = 0.03;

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
    // Long shadow: a surface cell (and the band under it) is in shade when sand to its left
    // rises above the line toward the low sun. The sun has a size, so the shadow's edge
    // softens with distance from the dune casting it (a hard on/off per column cuts the band
    // into vertical stripes). The march runs to the screen edge, steps growing with distance:
    // cut short, a tall dune's shadow would end in a false lit patch with a hard seam.
    if depth < 24 {
        let top = c.cell.y - depth;
        // The surface height from the blurred occupancy around the top cell, so the ray's
        // start doesn't jump a cell or more between neighbouring columns of a ragged surface.
        var fill = 0.0;
        for (var k = -8; k <= 8; k++) {
            fill += sand_shade(vec2<f32>(f32(c.cell.x) + 0.5, f32(top + k) + 0.5)).r;
        }
        let surf = f32(top) + 9.0 - fill;
        var lit = 1.0;
        // Marched over the blurred surface, starting a few cells up so single grains and
        // ripples don't cast stripes.
        var d = 4.0;
        for (var i = 0; i < 400; i++) {
            let x = f32(c.cell.x) + 0.5 - d;
            let y = surf - 2.5 - d * DALI_SUN;
            let pen = min(1.0 + d * DALI_PENUMBRA, 8.0);
            if x < 0.0 || y < -pen {
                break;
            }
            // The share of the sun's disc (y - pen .. y + pen) behind sand, from taps no more
            // than two cells apart so it changes smoothly from column to column.
            let n = i32(ceil(pen));
            var o = 0.0;
            for (var t = -n; t <= n; t++) {
                o += smoothstep(0.45, 0.75, sand_shade(vec2<f32>(x, y + pen * f32(t) / f32(n))).r);
            }
            o *= smoothstep(4.0, 24.0, d) / f32(2 * n + 1);
            lit = min(lit, 1.0 - o);
            if lit <= 0.0 {
                break;
            }
            d += max(2.0, d * 0.04);
        }
        let fade = 1.0 - f32(depth) / 24.0;
        col = mix(col, mix(col * 0.55, vec3<f32>(0.2, 0.25, 0.42), 0.4), 0.85 * fade * (1.0 - lit));
    }
    return vec4<f32>(col, cover);
}
