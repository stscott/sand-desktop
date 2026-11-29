// Monet: the sand painted in short brush dabs. Horizontal strokes (like light on water) on a
// fixed grid, turning to follow the slope near the surface; each takes the sand tone under its
// centre broken with colour: cool violet-blue strokes in shade, bright warm highlights along
// the lit surface, own-coloured grains (dissolved windows) as vivid dabs. A faint canvas weave.
fn monet_sand_hash(i: vec2<f32>) -> vec4<f32> {
    let v = vec2<u32>(vec2<i32>(i) + vec2<i32>(65536));
    let h = hash(v.x * 73856093u ^ v.y * 19349663u ^ 0x3du);
    return vec4<f32>(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u), f32(h >> 24u)) / 255.0;
}

fn sand_style(c: SandPx) -> vec4<f32> {
    let cs = vec2<f32>(7.0, 4.0);
    let cell = floor(c.p / cs);
    var best = -1.0;
    var col = vec3<f32>(0.0);
    for (var j = 0; j < 9; j++) {
        let ci = cell + vec2<f32>(f32(j % 3 - 1), f32(j / 3 - 1));
        let h = monet_sand_hash(ci);
        let q = (ci + 0.5 + (h.xy - 0.5) * 0.8) * cs;
        let qc = q / u.cell;
        let s = sand_shade(qc);
        if s.r < 0.45 || h.y <= best {
            continue;
        }
        // Along the slope near the surface, level deeper in.
        let gx = sand_shade(qc + vec2<f32>(1.5, 0.0)).r - sand_shade(qc - vec2<f32>(1.5, 0.0)).r;
        let gy = sand_shade(qc + vec2<f32>(0.0, 1.5)).r - sand_shade(qc - vec2<f32>(0.0, 1.5)).r;
        var dir = vec2<f32>(1.0, 0.0);
        let gl = length(vec2<f32>(gx, gy));
        if gl > 0.05 {
            var t = vec2<f32>(-gy, gx) / gl;
            t = select(t, -t, t.x < 0.0);
            dir = normalize(mix(dir, t, smoothstep(0.05, 0.3, gl)));
        }
        let a = (h.z - 0.5) * 0.35;
        let sd = vec2<f32>(dir.x * cos(a) - dir.y * sin(a), dir.x * sin(a) + dir.y * cos(a));
        let d = c.p - q;
        let along = dot(d, sd);
        let across = dot(d, vec2<f32>(-sd.y, sd.x));
        let len = 7.0 + 4.0 * h.w;
        let wid = 3.0 + h.x;
        if length(vec2<f32>(max(abs(along) - 0.5 * (len - wid), 0.0), across)) > 0.5 * wid {
            continue;
        }
        best = h.y;
        let v = cellv(i32(floor(qc.x)), i32(floor(qc.y)));
        let lit = sand_light(floor(qc) + 0.5).x;
        let tone = (0.62 + 0.55 * lit) * (1.0 - 0.32 * s.g);
        var k: vec3<f32>;
        if v != 0u && (v & 0x40000000u) == 0u {
            // Own-coloured grains: vivid dabs.
            let g = sand_colour(v);
            k = mix(vec3<f32>(luma(g)), g, 1.4) * (0.85 + 0.3 * h.w);
        } else {
            k = mix(u.orange.rgb, u.yellow.rgb, 0.3 + 0.5 * h.x) * tone;
            if (tone < 0.62 && h.w > 0.45) || h.w > 0.9 {
                // Cool shadow strokes.
                k = mix(k, vec3<f32>(0.42, 0.38, 0.72) * max(tone, 0.5), 0.35 + 0.2 * h.z);
            } else if s.r < 0.75 && lit > 0.5 {
                // Bright warm highlights along the lit surface.
                k = mix(k, vec3<f32>(1.0, 0.94, 0.72), 0.55 * h.z + 0.2);
            }
            k += (vec3<f32>(h.y, h.w, h.x) - 0.5) * 0.08;
        }
        col = k * (0.95 + 0.06 * sin(across * 3.0 + h.z * 6.0));
    }
    let s0 = sand_shade(vec2<f32>(c.cell) + c.f);
    if best < 0.0 {
        if sand_cover(c, s0) < 0.5 {
            return vec4<f32>(0.0);
        }
        // Underpainting between dabs.
        let v = sand_near(c);
        col = sand_flat(v) * sand_tone(vec2<f32>(c.cell) + 0.5) * 0.9;
    }
    let t = vec2<f32>(sin(c.p.x * 2.1), sin(c.p.y * 2.1));
    col *= 0.96 + 0.04 * select(t.x, t.y, fract(floor(c.p.x / 3.0) * 0.5 + floor(c.p.y / 3.0) * 0.5) < 0.25);
    return vec4<f32>(col, 1.0);
}
