
// Blueprint: the dune surface as a glowing contour line in the theme accent over a faint
// translucent fill, with thin contour lines 10, 20 and 30 cells below the surface. Lone
// grains are small accent dots.
fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    let a = u.accent.rgb;
    // The line where the blurred surface crosses its edge, a soft glow outside it.
    let line = 1.0 - smoothstep(0.03, 0.08, abs(s.r - 0.4));
    let glow = smoothstep(0.04, 0.4, s.r) * (1.0 - step(0.4, s.r)) * 0.35;
    var col = mix(a, vec3<f32>(1.0), 0.45 * line);
    var alpha = max(line, glow);
    if s.r >= 0.4 {
        alpha = max(alpha, 0.2);
        let d = sand_depth(c.cell, 31);
        if cellv(c.cell.x, c.cell.y) != 0u && d > 0 && d % 10 == 0 && c.f.y < 0.5 {
            alpha = max(alpha, 0.55);
        }
    } else if cellv(c.cell.x, c.cell.y) != 0u {
        alpha = max(alpha, 0.7 * (1.0 - smoothstep(0.25, 0.45, length(c.f - vec2<f32>(0.5)))));
    }
    return vec4<f32>(col, alpha);
}
