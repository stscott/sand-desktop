// Psychedelic: a 1960s poster marbling through the sand body. Swirling paisley bands
// (stripes bent by fixed domain warping, fixed to the screen) in saturated complementary
// pairs, their hue drifting with depth and position, a bright band along the surface. An
// own-coloured grain turns the hue by its own, so dissolved windows still stand apart. Nothing
// moves: no time input.

// Saturated colours in bands that alternate complementary pairs: magenta/green,
// orange/blue, yellow/violet.
fn sand_psy_band(i: i32) -> vec3<f32> {
    switch ((i % 6) + 6) % 6 {
        case 0: { return vec3<f32>(1.0, 0.12, 0.72); }
        case 1: { return vec3<f32>(0.18, 0.92, 0.32); }
        case 2: { return vec3<f32>(1.0, 0.52, 0.06); }
        case 3: { return vec3<f32>(0.12, 0.38, 1.0); }
        case 4: { return vec3<f32>(1.0, 0.9, 0.12); }
        default: { return vec3<f32>(0.58, 0.16, 0.95); }
    }
}

fn sand_psy_hue(c: vec3<f32>) -> f32 {
    let mx = max(c.r, max(c.g, c.b));
    let mn = min(c.r, min(c.g, c.b));
    let d = mx - mn;
    if d < 1e-4 {
        return 0.0;
    }
    var h: f32;
    if mx == c.r {
        h = (c.g - c.b) / d;
    } else if mx == c.g {
        h = 2.0 + (c.b - c.r) / d;
    } else {
        h = 4.0 + (c.r - c.g) / d;
    }
    return fract(h / 6.0);
}

fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let cover = sand_cover(c, s);
    if cover <= 0.003 {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    let depth = sand_depth(c.cell, 40);
    // Marbled swirl: two rounds of domain warping on screen-fixed noise.
    var q = c.p / 260.0;
    q += 1.6 * (vec2<f32>(sand_noise(q * 1.3), sand_noise(q * 1.3 + vec2<f32>(5.2, 1.3))) - 0.5);
    q += 0.8 * (vec2<f32>(sand_noise(q * 2.7 + vec2<f32>(1.7, 9.2)), sand_noise(q * 2.7 + vec2<f32>(8.3, 2.8))) - 0.5);
    var ph = 3.0 * length(q - floor(q) - 0.5) + 1.4 * q.x + f32(depth) / 26.0;
    // Own-coloured grains turn the bands by their own hue.
    if v != 0u && (v & 0x40000000u) == 0u {
        let g = sand_colour(v);
        ph += 6.0 * sand_psy_hue(g) + 2.0 * luma(g);
    }
    let x = ph * 3.0;
    let i = i32(floor(x));
    let f = fract(x);
    // Crisp bands, a thin soft seam between them.
    var col = mix(sand_psy_band(i), sand_psy_band(i + 1), smoothstep(0.92, 1.0, f));
    // Each band a little brighter in its middle, like a printed swirl.
    col *= 0.82 + 0.18 * sin(3.14159 * f);
    // Darker deeper down, so the dunes keep their shape.
    col *= 1.0 - 0.3 * s.g;
    // A bright band along the surface.
    if depth <= 1 && cellv(c.cell.x, c.cell.y - depth - 1) == 0u {
        col = mix(col, vec3<f32>(1.0, 0.97, 0.75), select(0.45, 0.85, depth == 0));
    }
    return vec4<f32>(col, cover);
}
