// Deco: overlapping fan motifs (rows of half-discs, each lower row over the one above) drawn in
// gold lines on a dark ground, the dark filled with an own-coloured grain's hue (dissolved
// windows fill the fans in their colours). A bold double gold line runs along the surface;
// the gold dims a little in shade.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let mid = vec2<f32>(c.cell) + 0.5;
    let gold = vec3<f32>(0.86, 0.67, 0.28) * (0.8 + 0.3 * sand_light(mid).x);
    let dark = vec3<f32>(0.05, 0.07, 0.07);
    if s.r < 0.56 && s.r > 0.28 {
        return vec4<f32>(select(dark, gold * 1.1, s.r > 0.47 || s.r < 0.37), 1.0);
    }
    if sand_cover(c, s) < 0.5 {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    var fill = dark;
    if v != 0u && (v & 0x40000000u) == 0u {
        fill = sand_colour(v);
    }
    // Fans of radius R: row j has centres at y = j * R / 2, offset by R / 2 on odd rows; the
    // lowest row covering the pixel (centre below it) is on top.
    let r = 24.0;
    let p = c.p;
    let j0 = i32(floor(p.y / (0.5 * r)));
    for (var j = j0 + 2; j >= j0; j--) {
        let off = select(0.0, 0.5 * r, (j & 1) == 1);
        let cy = f32(j) * 0.5 * r;
        if cy < p.y {
            continue;
        }
        let cx = round((p.x - off) / r) * r + off;
        let d = length(p - vec2<f32>(cx, cy));
        if d < r {
            let ring = fract(d / (r / 4.0));
            let on = ring < 0.25 || d > r - 2.0;
            return vec4<f32>(select(fill, gold, on), 1.0);
        }
    }
    return vec4<f32>(fill, 1.0);
}
