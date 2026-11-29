
// Blueprint: the dune surface as a glowing contour line in the theme accent over a faint
// fill, with thinner, dimmer depth contours 10, 20 and 30 cells below it. Sand only a few
// cells thick gets no contour: a sheet (sliding on glass, a loose fall) is a faint tint with
// one line along its lower, leading edge, and lone airborne grains are small accent dots.
// Lines are measured in pixels from a level of the occupancy smoothed over a few cells, so
// they keep one on-screen width at any slope and follow the dune, not the cell steps.

// The occupancy smoothed over a few more cells at cell coordinates `c` (cell centres on whole
// numbers), and its gradient per cell.
fn bp_field(c: vec2<f32>) -> vec3<f32> {
    var f = 0.0;
    var g = vec2<f32>(0.0);
    for (var j = -1; j <= 1; j++) {
        for (var i = -1; i <= 1; i++) {
            let o = vec2<f32>(f32(i), f32(j)) * 1.5;
            let w = f32((2 - abs(i)) * (2 - abs(j)));
            let r = sand_shade(c + 0.5 + o).r;
            f += w * r;
            g += w * r * o;
        }
    }
    return vec3<f32>(f / 16.0, g / 18.0);
}

// Signed pixels from the field's `level` (positive inside the sand).
fn bp_dist(s: vec3<f32>, level: f32) -> f32 {
    return (s.x - level) / max(length(s.yz), 1e-3) * u.cell;
}

// Coverage of a line `w` px wide at signed distance `d` px, antialiased over a pixel.
fn bp_line(d: f32, w: f32) -> f32 {
    return 1.0 - smoothstep(0.5 * w - 0.5, 0.5 * w + 0.5, abs(d));
}

fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f - 0.5;
    let s = bp_field(cp);
    let d = bp_dist(s, 0.5);
    // Into the sand.
    let n = s.yz / max(length(s.yz), 1e-3);
    // How thick the sand is (occupancy 4 cells in from the surface point nearest this pixel),
    // and whether its air side is open (4 cells out), so holes inside a fall get no contour.
    let dc = clamp(d / u.cell, -6.0, 6.0);
    let thick = smoothstep(0.45, 0.8, sand_shade(cp + 0.5 + n * (4.0 - dc)).r);
    let air = max(sand_shade(cp + 0.5 - n * (4.0 + dc)).r, sand_shade(cp + 0.5 - n * (9.0 + dc)).r);
    let open = 1.0 - smoothstep(0.15, 0.4, air);
    let w = 2.4 * clamp(u.cell / 2.0, 1.0, 2.0);

    // A faint fill, and the surface: the primary line with its glow outside.
    let fill = 0.2 * smoothstep(0.12, 0.45, s.x);
    let line = bp_line(d, w) * thick * open;
    let glow = 0.4 * exp(-max(-d - 0.5 * w, 0.0) / (1.6 * w)) * step(d, 0.0) * thick * open;
    // Depth contours: the surface shifted down, thin and dim.
    var contour = 0.0;
    if s.x > 0.9 && thick > 0.0 {
        for (var k = 1; k <= 3; k++) {
            let sd = bp_field(cp - vec2<f32>(0.0, 10.0 * f32(k)));
            contour = max(contour, bp_line(bp_dist(sd, 0.5), 1.2) * smoothstep(0.9, 0.97, s.x));
        }
        contour *= 0.5 * thick;
    }
    // Thin sand: a line along the lower (leading) edge of a sheet (not a loose clump), and
    // dots for lone grains.
    let thin = 1.0 - thick;
    let de = bp_dist(s, 0.16);
    let dce = clamp(de / u.cell, -6.0, 6.0);
    let sheet = smoothstep(0.22, 0.4, bp_field(cp + n * (3.0 - dce)).x);
    let edge = bp_line(de, 1.4) * smoothstep(0.25, 0.75, -n.y) * sheet * thin * 0.7;
    var dot = 0.0;
    if cellv(c.cell.x, c.cell.y) != 0u {
        let lone = 1.0 - smoothstep(0.25, 0.45, sand_shade(cp + 0.5).r);
        dot = 0.85 * (1.0 - smoothstep(0.3, 0.45, length(c.f - vec2<f32>(0.5)))) * lone * thin;
    }

    // Lines keep their brightness over a window (drawn at the lower window opacity).
    let lift = select(1.0, u.opacity / max(u.win_opacity, 0.05), over_window(c.cell.x, c.cell.y));
    let lines = min(max(max(line, contour), max(edge, dot)) * lift, 1.0);
    let a = max(max(lines, glow * lift), fill);
    let col = mix(u.accent.rgb, vec3<f32>(1.0), 0.45 * line);
    return vec4<f32>(col, a);
}
