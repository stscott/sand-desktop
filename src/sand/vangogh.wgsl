// Van Gogh: long thick impasto strokes in flowing bands. Near the surface they follow the dune
// slope; deeper in they curl into swirls (a fixed curl-noise field), ochre and gold with
// blue-violet shadow strokes, each with a ridge highlight on its lit edge and shadow on the
// other. A bright rhythmic dash line of chrome yellow runs along the surface; own-coloured
// grains (dissolved windows) are vivid strokes of their colour.
fn vg_sand_hash(i: vec2<f32>) -> vec4<f32> {
    let v = vec2<u32>(vec2<i32>(i) + vec2<i32>(65536));
    let h = hash(v.x * 73856093u ^ v.y * 19349663u ^ 0x7au);
    return vec4<f32>(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u), f32(h >> 24u)) / 255.0;
}

fn vg_sand_flow(p: vec2<f32>) -> vec2<f32> {
    var v = vec2<f32>(0.0);
    for (var o = 0; o < 2; o++) {
        let sc = select(60.0, 24.0, o == 1);
        let e = 1.0 / sc;
        let x = p / sc;
        let dx = sand_noise(x + vec2<f32>(e, 0.0)) - sand_noise(x - vec2<f32>(e, 0.0));
        let dy = sand_noise(x + vec2<f32>(0.0, e)) - sand_noise(x - vec2<f32>(0.0, e));
        v += vec2<f32>(dy, -dx) * select(1.0, 0.5, o == 1) * sc;
    }
    let l = length(v);
    return select(vec2<f32>(1.0, 0.0), v / l, l > 1e-4);
}

fn sand_style(c: SandPx) -> vec4<f32> {
    let cp = vec2<f32>(c.cell) + c.f;
    let s0 = sand_shade(cp);
    // The surface: a rhythmic line of bright dashes.
    if s0.r < 0.55 && s0.r > 0.36 {
        let dash = fract((c.p.x + 6.0 * sand_noise(c.p / 30.0)) / 13.0);
        let yel = select(vec3<f32>(1.0, 0.6, 0.12), vec3<f32>(1.0, 0.88, 0.25), dash < 0.62);
        let ridge = select(1.0, 1.18, s0.r > 0.5);
        return vec4<f32>(min(yel * ridge, vec3<f32>(1.0)), 1.0);
    }
    let cs = 6.0;
    let cell = floor(c.p / cs);
    var best = -1.0;
    var col = vec3<f32>(0.0);
    for (var j = 0; j < 25; j++) {
        let ci = cell + vec2<f32>(f32(j % 5 - 2), f32(j / 5 - 2));
        let h = vg_sand_hash(ci);
        if h.y <= best {
            continue;
        }
        let q = (ci + 0.5 + (h.xy - 0.5) * 0.8) * cs;
        let qc = q / u.cell;
        let s = sand_shade(qc);
        if s.r < 0.5 {
            continue;
        }
        let gx = sand_shade(qc + vec2<f32>(2.0, 0.0)).r - sand_shade(qc - vec2<f32>(2.0, 0.0)).r;
        let gy = sand_shade(qc + vec2<f32>(0.0, 2.0)).r - sand_shade(qc - vec2<f32>(0.0, 2.0)).r;
        var f = vg_sand_flow(q);
        let gl = length(vec2<f32>(gx, gy));
        // Slope bands near the surface, swirls once buried.
        let w = clamp(smoothstep(0.03, 0.25, gl) + 1.0 - smoothstep(0.1, 0.45, s.g), 0.0, 1.0);
        var t = select(vec2<f32>(1.0, 0.0), vec2<f32>(-gy, gx) / gl, gl > 1e-3);
        t = select(t, -t, dot(t, f) < 0.0);
        f = normalize(mix(f, t, w) + vec2<f32>(1e-4, 0.0));
        let a = (h.z - 0.5) * 0.25;
        let sd = vec2<f32>(f.x * cos(a) - f.y * sin(a), f.x * sin(a) + f.y * cos(a));
        let d = c.p - q;
        let along = dot(d, sd);
        let across = dot(d, vec2<f32>(-sd.y, sd.x));
        let len = 14.0 + 8.0 * h.w;
        let wid = 4.0 + 1.5 * h.x;
        if length(vec2<f32>(max(abs(along) - 0.5 * (len - wid), 0.0), across)) > 0.5 * wid {
            continue;
        }
        best = h.y;
        let v = cellv(i32(floor(qc.x)), i32(floor(qc.y)));
        let tone = sand_tone(floor(qc) + 0.5);
        var k: vec3<f32>;
        if v != 0u && (v & 0x40000000u) == 0u {
            let g = sand_colour(v);
            k = mix(vec3<f32>(luma(g)), g, 1.5) * (0.85 + 0.3 * h.w);
        } else {
            let ochre = mix(vec3<f32>(0.78, 0.52, 0.16), vec3<f32>(0.95, 0.75, 0.25), h.x);
            k = mix(ochre, mix(u.orange.rgb, u.yellow.rgb, 0.5), 0.35) * tone;
            if (tone < 0.62 && h.w > 0.4) || h.w > 0.88 {
                k = mix(k, mix(vec3<f32>(0.18, 0.24, 0.62), vec3<f32>(0.36, 0.28, 0.62), h.z) * max(tone, 0.55), 0.55);
            }
            k += (vec3<f32>(h.w, h.y, h.x) - 0.5) * 0.1;
        }
        let up = select(1.0, -1.0, dot(vec2<f32>(-sd.y, sd.x), vec2<f32>(-0.6, -0.8)) < 0.0);
        let e = across / (0.5 * wid) * up;
        k = select(k, k * 1.2 + 0.08, e > 0.55);
        k = select(k, k * 0.62, e < -0.6);
        col = k * (0.93 + 0.08 * sin(across * 4.0 + h.z * 6.0));
    }
    if best < 0.0 {
        if sand_cover(c, s0) < 0.5 {
            return vec4<f32>(0.0);
        }
        col = sand_flat(sand_near(c)) * sand_tone(vec2<f32>(c.cell) + 0.5) * 0.85;
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
