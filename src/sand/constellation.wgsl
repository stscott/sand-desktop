
// Constellation: the sand as a star field. Each grain cell may hold one tiny star (hashed per
// cell, fixed: no twinkle), denser and brighter toward the surface like the Milky Way band,
// over a faint haze; the top grain of every column is a soft line of brighter stars tracing the
// dune. A star takes its grain's colour toward white, so dissolved windows and coloured layers
// still show, and the haze is tinted by them too. Loose grains are single stars. Over windows everything is fainter still.
fn sand_style(c: SandPx) -> vec4<f32> {
    let v = cellv(c.cell.x, c.cell.y);
    let cp = vec2<f32>(c.cell) + c.f;
    let s = sand_shade(cp);
    // The faint haze of the band: strongest just under the surface.
    var alpha = smoothstep(0.3, 0.5, s.r) * (0.13 + 0.15 * (1.0 - s.g));
    var col = mix(u.accent.rgb, sand_colour(max(v, sand_near(c))), 0.75) * 0.85;
    // A soft glow along the dune edge under its line of stars.
    alpha = max(alpha, 0.14 * (1.0 - smoothstep(0.02, 0.12, abs(s.r - 0.4))));
    if v != 0u {
        let h = hash(u32(c.cell.x) * 73856093u ^ u32(c.cell.y) * 19349663u);
        let r0 = f32(h & 1023u) / 1023.0;
        let r1 = f32((h >> 10u) & 1023u) / 1023.0;
        let surface = cellv(c.cell.x, c.cell.y - 1) == 0u;
        let loose = cellv(c.cell.x, c.cell.y + 1) == 0u && c.cell.y + 1 < i32(u.h);
        let d = f32(sand_depth(c.cell, 40));
        let band = exp(-d / 14.0);
        // Chance of a star here and how bright it is.
        var p = 0.1 + 0.35 * band;
        var mag = (0.35 + 0.65 * r1 * r1) * (0.55 + 0.45 * band);
        if surface {
            p = 0.75;
            mag = max(mag, 0.55 + 0.25 * r1);
        }
        if loose {
            p = 1.0;
            mag = 0.8;
        }
        if r0 < p {
            // Faint stars are one pixel of the cell; brighter ones fill it (1-2 px).
            let px = vec2<u32>(floor(c.f * u.cell));
            let pick = vec2<u32>((h >> 20u) & 1u, (h >> 21u) & 1u);
            let n = u32(max(u.cell, 1.0));
            let one = px.x == min(pick.x, n - 1u) && px.y == min(pick.y, n - 1u);
            if mag > 0.5 || one {
                let k = select(0.7, 1.0, one) * min(mag * 1.3, 1.0);
                col = mix(min(sand_colour(v) * 1.15, vec3<f32>(1.0)), vec3<f32>(1.0), 0.1 + 0.3 * mag * mag);
                alpha = max(alpha, k);
            }
        }
    }
    if over_window(c.cell.x, c.cell.y) {
        alpha *= 0.6;
    }
    return vec4<f32>(col, alpha);
}
