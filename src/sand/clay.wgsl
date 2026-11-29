
// Clay: a soft, lumpy, matte surface. Flat sand tones (own-coloured grains keep theirs) lit
// with wrapped, chalky light on a surface bumped by fixed noise a few cells across, a broad
// soft highlight along the top, and gentle darkening deeper in.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let cover = sand_cover(c, s);
    if cover <= 0.003 {
        return vec4<f32>(0.0);
    }
    let v = sand_near(c);
    var col = mix(u.orange.rgb, u.yellow.rgb, 0.4);
    if v != 0u && (v & 0x40000000u) == 0u {
        col = sand_colour(v);
    }
    let lp = cp / 4.0;
    let e = 0.25;
    let bx = sand_noise(lp + vec2<f32>(e, 0.0)) - sand_noise(lp - vec2<f32>(e, 0.0));
    let by = sand_noise(lp + vec2<f32>(0.0, e)) - sand_noise(lp - vec2<f32>(0.0, e));
    let gx = sand_shade(cp + vec2<f32>(1.0, 0.0)).r - sand_shade(cp - vec2<f32>(1.0, 0.0)).r;
    let gy = sand_shade(cp + vec2<f32>(0.0, 1.0)).r - sand_shade(cp - vec2<f32>(0.0, 1.0)).r;
    let n = normalize(vec3<f32>(-gx - 0.35 * bx, -gy - 0.35 * by, 0.6));
    let l = normalize(vec3<f32>(-0.5, -0.8, 0.6));
    col *= 0.55 + 0.5 * (0.5 + 0.5 * dot(n, l));
    let top = smoothstep(0.9, 0.5, s.r) * smoothstep(0.3, 0.5, s.r);
    col = mix(col, vec3<f32>(1.0), 0.22 * top);
    col *= 1.0 - 0.22 * s.g;
    return vec4<f32>(col, cover);
}
