// Van Gogh: thick oil paint laid with a loaded brush. Flat, broad strokes of varied length
// (short stabs and long drags) with squared, ragged ends, tapering as the brush lifts, slightly
// bent, running along long sweeping currents (a large-scale curl-noise field) that follow the
// dune slope near the surface. Strokes come in three passes: a dark complementary
// underpainting showing through the gaps, the main ochre and gold strokes, then a few bright
// impasto accents; a stroke laid over another casts a soft shadow onto it. Inside each stroke,
// bristle streaks run along it with two or three hues dragged together and small speculars on
// the ridges. A bright rhythmic dash line of chrome yellow runs along the surface; own-coloured
// grains (dissolved windows) are strokes of their colour, dark ones lifted into deep
// ultramarine and Prussian blue with lighter cobalt and a few pale strokes.
fn vg_sand_hash(i: vec2<f32>) -> vec4<f32> {
    let v = vec2<u32>(vec2<i32>(i) + vec2<i32>(65536));
    let h = hash(v.x * 73856093u ^ v.y * 19349663u ^ 0x7au);
    return vec4<f32>(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u), f32(h >> 24u)) / 255.0;
}

fn vg_sand_flow(p: vec2<f32>) -> vec2<f32> {
    var v = vec2<f32>(0.0);
    for (var o = 0; o < 2; o++) {
        let sc = select(220.0, 90.0, o == 1);
        let e = 1.0 / sc;
        let x = p / sc;
        let dx = sand_noise(x + vec2<f32>(e, 0.0)) - sand_noise(x - vec2<f32>(e, 0.0));
        let dy = sand_noise(x + vec2<f32>(0.0, e)) - sand_noise(x - vec2<f32>(0.0, e));
        v += vec2<f32>(dy, -dx) * select(1.0, 0.3, o == 1) * sc;
    }
    // A steady drift so the currents sweep rather than curl everywhere.
    v += vec2<f32>(0.7, 0.0);
    let l = length(v);
    return select(vec2<f32>(1.0, 0.0), v / l, l > 1e-4);
}

// One brush stroke at `d` from its centre along `dir`: x the signed distance (px, < 0 inside),
// y the position across it (-1..1), z how far along it (0 at the loaded start, 1 where the
// brush lifts), w this bristle's hash.
fn vg_sand_brush(d: vec2<f32>, dir: vec2<f32>, h: vec4<f32>, len: f32, wid: f32) -> vec4<f32> {
    let al = dot(d, dir);
    let ac = dot(d, vec2<f32>(-dir.y, dir.x)) - (h.z - 0.5) * 0.016 * al * al;
    let t = clamp(al / len + 0.5, 0.0, 1.0);
    let w = 0.5 * wid * (1.0 - 0.45 * t * t);
    let v = ac / w;
    let nb = 5.0 + floor(h.w * 4.0);
    let bi = floor((clamp(v, -0.999, 0.999) + 1.0) * 0.5 * nb);
    let bh = fract(sin(bi * 12.9898 + h.x * 78.233) * 43758.5453);
    // Squared, ragged ends: each bristle runs out at its own length.
    let de = abs(al) - (0.5 * len + (bh - 0.5) * 3.0);
    return vec4<f32>(max(de, abs(ac) - w), v, t, bh);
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
    let cs = 7.0;
    let cell = floor(c.p / cs);
    var best = -1.0;
    var shadow = -1.0;
    var col = vec3<f32>(0.0);
    for (var j = 0; j < 25; j++) {
        let ci = cell + vec2<f32>(f32(j % 5 - 2), f32(j / 5 - 2));
        let h = vg_sand_hash(ci);
        // Layer: underpainting, main strokes, impasto accents.
        let layer = select(select(1.0, 0.0, h.y < 0.3), 2.0, h.y > 0.97);
        let pri = layer + h.x * 0.99;
        if pri <= best && pri <= shadow {
            continue;
        }
        let q = (ci + 0.5 + (h.xy - 0.5) * 0.9) * cs;
        let qc = q / u.cell;
        let s = sand_shade(qc);
        if s.r < 0.5 {
            continue;
        }
        let gx = sand_shade(qc + vec2<f32>(2.0, 0.0)).r - sand_shade(qc - vec2<f32>(2.0, 0.0)).r;
        let gy = sand_shade(qc + vec2<f32>(0.0, 2.0)).r - sand_shade(qc - vec2<f32>(0.0, 2.0)).r;
        var f = vg_sand_flow(q);
        let gl = length(vec2<f32>(gx, gy));
        // Along the slope near the surface, the currents once buried.
        let w = clamp(smoothstep(0.03, 0.25, gl) + 1.0 - smoothstep(0.1, 0.5, s.g), 0.0, 1.0);
        var t = select(vec2<f32>(1.0, 0.0), vec2<f32>(-gy, gx) / gl, gl > 1e-3);
        t = select(t, -t, dot(t, f) < 0.0);
        f = normalize(mix(f, t, w) + vec2<f32>(1e-4, 0.0));
        let a = (h.z - 0.5) * 0.3;
        let sd = vec2<f32>(f.x * cos(a) - f.y * sin(a), f.x * sin(a) + f.y * cos(a));
        // Short stabs, middling strokes and long drags; accents short and fat.
        var len = select(16.0 + 20.0 * h.w * h.w, 7.0 + 5.0 * h.w, fract(h.z * 9.7) < 0.2);
        var wid = 4.0 + 4.5 * fract(h.x * 7.13);
        if layer > 1.5 {
            len *= 0.6;
            wid *= 0.9;
        }
        let d = c.p - q;
        // The shadow a stroke casts down-right onto what lies under it.
        if pri > shadow && vg_sand_brush(d - vec2<f32>(1.0, 1.4), sd, h, len, wid).x < 0.0 {
            shadow = pri;
        }
        let st = vg_sand_brush(d, sd, h, len, wid);
        if st.x >= 0.0 || pri <= best {
            continue;
        }
        best = pri;
        let v = cellv(i32(floor(qc.x)), i32(floor(qc.y)));
        let tone = sand_tone(floor(qc) + 0.5);
        var k: vec3<f32>;
        var k2: vec3<f32>;
        if v != 0u && (v & 0x40000000u) == 0u {
            let g = sand_colour(v);
            if luma(g) < 0.22 {
                // Dark window grains: deep ultramarine and Prussian blue, lighter cobalt, a few pale.
                let deep = mix(vec3<f32>(0.05, 0.12, 0.34), vec3<f32>(0.14, 0.2, 0.62), h.w);
                k = select(deep, vec3<f32>(0.26, 0.42, 0.82), fract(h.z * 5.3) > 0.75);
                k = select(k, vec3<f32>(0.68, 0.78, 0.92), layer > 1.5);
                k = mix(k, k + g, 0.5);
                k2 = mix(k, vec3<f32>(0.1, 0.3, 0.45), 0.35);
            } else {
                k = mix(vec3<f32>(luma(g)), g, 1.5) * (0.8 + 0.35 * h.w);
                k2 = k * vec3<f32>(1.08, 1.0, 0.86);
                if layer < 0.5 {
                    k = k * 0.55 + vec3<f32>(0.03, 0.04, 0.12);
                } else if layer > 1.5 {
                    k = mix(k, vec3<f32>(1.0, 0.95, 0.8), 0.45);
                }
            }
        } else {
            let ochre = mix(vec3<f32>(0.76, 0.5, 0.16), vec3<f32>(0.95, 0.76, 0.26), h.x);
            k = mix(ochre, mix(u.orange.rgb, u.yellow.rgb, 0.5), 0.35) * tone * (0.85 + 0.25 * h.w);
            k2 = mix(k, vec3<f32>(0.9, 0.42, 0.14) * tone, 0.4);
            if layer < 0.5 {
                // Underpainting: blue-violet and burnt sienna.
                k = mix(vec3<f32>(0.2, 0.2, 0.5), vec3<f32>(0.42, 0.22, 0.12), h.w) * (0.6 + 0.5 * tone);
                k2 = k * vec3<f32>(0.85, 0.95, 1.15);
            } else if (tone < 0.62 && h.w > 0.5) || h.w > 0.9 {
                k = mix(k, mix(vec3<f32>(0.2, 0.26, 0.62), vec3<f32>(0.38, 0.3, 0.62), h.z) * max(tone, 0.6), 0.5);
                k2 = mix(k, vec3<f32>(0.2, 0.42, 0.4), 0.3);
            } else if layer > 1.5 {
                k = mix(vec3<f32>(1.0, 0.86, 0.3), vec3<f32>(1.0, 0.95, 0.72), h.z);
                k2 = vec3<f32>(1.0, 0.7, 0.2);
            }
        }
        // Temperature shifts between neighbouring strokes.
        k += vec3<f32>(0.05, 0.015, -0.05) * (h.z * 2.0 - 1.0);
        // Broken colour: bristles drag two or three hues side by side.
        var kc = select(k, k2, st.w > 0.6);
        kc = select(kc, mix(k, vec3<f32>(1.0, 0.95, 0.75), 0.3), st.w > 0.9);
        // Bristle grooves, a faint streak along each, and small speculars on loaded ridges.
        let nb = 5.0 + floor(h.w * 4.0);
        let bf = fract((st.y + 1.0) * 0.5 * nb);
        let ridge = smoothstep(0.0, 0.3, bf) * smoothstep(1.0, 0.7, bf);
        kc *= 0.84 + 0.14 * ridge + (st.w - 0.5) * 0.1 + 0.03 * sin(dot(d, sd) * 0.8 + st.w * 6.0);
        kc = select(kc, kc + 0.1, ridge > 0.9 && st.w > 0.7 && st.z < 0.6);
        col = kc;
    }
    if best < 0.0 {
        if sand_cover(c, s0) < 0.5 {
            return vec4<f32>(0.0);
        }
        col = sand_flat(sand_near(c)) * sand_tone(vec2<f32>(c.cell) + 0.5);
        // Gaps in the body show the dark underpainting; loose grains keep their colour.
        col = select(col * 0.85, mix(col * 0.5, vec3<f32>(0.12, 0.12, 0.3), 0.5), s0.r >= 0.5);
    } else if shadow > best {
        col *= 0.78;
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}
