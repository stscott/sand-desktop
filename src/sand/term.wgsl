
// Term: the normal soft sand shape, but every cell is one flat colour from the theme's 16
// terminal colours (`u.ansi`, shared with the term visitor style): the grain's colour snapped to the
// perceptually nearest one (Oklab), shown as its bright twin where the light hits and its
// normal twin in shadow. Terminal black (the theme background) is left out so sand never
// vanishes into the desktop. Window-coloured grains snap too.
fn term_nearest(c: vec3<f32>) -> u32 {
    let l = oklab(c);
    var best = 1u;
    var bd = 1e9;
    for (var i = 1u; i < 16u; i++) {
        let d = oklab(u.ansi[i].rgb) - l;
        let e = dot(d, d);
        if e < bd {
            bd = e;
            best = i;
        }
    }
    return best;
}

fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    var v = cellv(c.cell.x, c.cell.y);
    let body = smoothstep(0.30, 0.50, s.r);
    let bead = select(0.0, 1.0 - smoothstep(0.40, 0.62, length(c.f - vec2<f32>(0.5))), v != 0u);
    let alpha = max(body, bead);
    if alpha <= 0.003 {
        return vec4<f32>(0.0);
    }
    if v == 0u {
        let o = vec2<i32>(select(-1, 1, c.f.x > 0.5), select(-1, 1, c.f.y > 0.5));
        v = max(max(cellv(c.cell.x, c.cell.y + o.y), cellv(c.cell.x + o.x, c.cell.y)), cellv(c.cell.x + o.x, c.cell.y + o.y));
        if v == 0u {
            return vec4<f32>(0.0);
        }
    }
    // Theme grains snap from most of the way to the sand's mean tone, so most share one colour and a
    // few stray to its neighbours instead of a confetti of every nearby colour.
    var col = sand_colour(v);
    if (v & 0x40000000u) != 0u {
        col = mix(col, mix(u.orange.rgb, u.yellow.rgb, 0.4), 0.8);
    }
    var i = term_nearest(col);
    // Light and shade by cell: bright twin when lit, normal twin in shadow or deep down.
    let mid = vec2<f32>(c.cell) + 0.5;
    let lit = sand_light(mid).x;
    let deep = sand_shade(mid).g;
    if i >= 1u && i <= 7u && lit > 0.75 && deep < 0.5 {
        i += 8u;
    } else if i >= 9u && (lit < 0.35 || deep > 0.8) {
        i -= 8u;
    }
    return vec4<f32>(u.ansi[i].rgb, alpha);
}
