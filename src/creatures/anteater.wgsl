// The giant anteater's drawing (appended to render.wgsl; called by the generated fs_creature
// dispatch). Rig fields: body ellipse, misc = (body tilt, facing with turn squash, blink,
// outline), head = (xy, r, eyes wide), cheek = (neck base xy, neck r, gulp bulge 1..0 along
// the snout or < 0), trunk[0..7].xyz = snout joints (face to tip), trunk[7..12].xyz = tail
// plume joints (base to tip), trunk[0].w = snout in the sand (hide it where the grid has
// grains), trunk[1..4].w = "!" (scale, x, y), trunk[4].w = claws out, trunk[5].w = time;
// tail = (base xy, puff, _), ear, eye, legs (hip, foot: far back, far front, near back, near
// front), leg_r = (hip r, foot r). Colours: body coat, dark black, ear cream, tip "!" yellow.
// The tongue is drawn with particles.

fn ae_in_sand(p: vec2<f32>) -> bool {
    let c = vec2<i32>(floor(p / u.cell));
    return cellv(c.x, c.y) != 0u;
}

fn ae_hash(p: vec2<f32>) -> f32 {
    return f32(hash(u32(i32(p.x) + 4096) * 7919u + u32(i32(p.y) + 4096) * 104729u) & 1023u) / 1023.0;
}

// Leg with a knuckle-walking fist (front) or a flat foot (back), claws curling out.
fn ae_leg(p: vec2<f32>, i: u32, front: bool, f: f32, s: f32) -> f32 {
    let lr = rig.leg_r;
    let l = rig.legs[i];
    var d = sd_leg(p, i, lr.x, lr.y);
    if front {
        d = smin(d, sd_circle(p, l.zw + vec2<f32>(f * 3.0 * s, -1.0 * s), lr.y * 1.15), 3.0 * s);
    } else {
        d = smin(d, sd_ellipse(p, l.zw + vec2<f32>(f * 5.0 * s, 1.0 * s), vec2<f32>(lr.y * 1.5, lr.y * 0.7)), 3.0 * s);
    }
    return d;
}

// Big curved front claws: tucked under the fist (walking on knuckles) or out as hooks.
fn ae_claws(p: vec2<f32>, l: vec4<f32>, f: f32, s: f32, out: f32) -> f32 {
    var d = 1e5;
    let fist = l.zw;
    let ax = normalize(l.zw - l.xy + vec2<f32>(0.0, 1e-3));
    for (var i = 0; i < 3; i++) {
        let fi = f32(i);
        // Tucked: short hooks pointing back under the fist. Out: long hooks forward and down.
        let tuck_a = fist + vec2<f32>(f * (3.0 - fi * 4.0) * s, 8.0 * s);
        let tuck_b = tuck_a + vec2<f32>(-f * 10.0 * s, 1.5 * s);
        let o0 = fist + ax * 8.0 * s + vec2<f32>(f * (fi * 5.0 - 2.0) * s, fi * 3.0 * s);
        let o1 = o0 + ax * (20.0 - 3.0 * fi) * s + vec2<f32>(f * 9.0 * s, 0.0);
        let o2 = o1 + ax * 10.0 * s + vec2<f32>(-f * 10.0 * s, 5.0 * s);
        let a0 = mix(tuck_a, o0, out);
        let a1 = mix(mix(tuck_a, tuck_b, 0.5), o1, out);
        let a2 = mix(tuck_b, o2, out);
        let w = mix(1.0, 1.5, out);
        d = min(d, min(sd_cone(p, a0, a1, 3.4 * s * w, 2.4 * s * w), sd_cone(p, a1, a2, 2.4 * s * w, 0.6 * s)));
    }
    return d;
}

fn fs_anteater(p: vec2<f32>) -> vec4<f32> {
    let s = rig.body.w / 54.0;
    let f = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let coat = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let cream = rig.ear_col.rgb;
    // Pixel style: no drawn rims (the pixel pass outlines the silhouette) and flat fur.
    let pix = pixel_style();
    let ol = select(rig.misc.w, 0.4, pix);
    let tm = rig.trunk[5].w;
    let claws = rig.trunk[4].w;
    var col = vec4<f32>(0.0);

    // Far legs, in shadow.
    for (var i = 0; i < 2; i++) {
        let l = rig.legs[i];
        let front = i == 1;
        let d = ae_leg(p, u32(i), front, f, s);
        if d < 2.0 {
            var c = select(coat * 0.55, cream * 0.62, front);
            if front {
                // Black wrist band.
                let t = clamp(dot(p - l.xy, l.zw - l.xy) / max(dot(l.zw - l.xy, l.zw - l.xy), 1.0), 0.0, 1.0);
                c = mix(c, dark, smoothstep(0.55, 0.6, t) * (1.0 - smoothstep(0.78, 0.83, t)));
            }
            c = mix(c, dark, smoothstep(-ol, -0.3, d));
            col = over(col, c, cov(d));
        }
        if front {
            let dc = ae_claws(p, l, f, s, claws);
            col = over(col, mix(vec3<f32>(0.55, 0.5, 0.45), dark, smoothstep(-1.2, -0.2, dc)), cov(dc));
        }
    }

    // Plume tail: a huge brush, long hair hanging below, swaying.
    var dt = 1e5;
    var prev = rig.tail.xy;
    for (var i = 7; i < 12; i++) {
        let j = rig.trunk[i];
        // Hair hangs: each joint is an ellipse sagging below the spine.
        let sag = vec2<f32>(0.0, j.z * 0.35);
        let de = sd_ellipse(p, j.xy + sag, vec2<f32>(j.z * 0.95, j.z * 1.05));
        dt = smin(dt, min(de, sd_cone(p, prev, j.xy, j.z * 0.45, j.z * 0.45)), 10.0 * s);
        prev = j.xy;
    }
    if dt < 30.0 * s {
        // Shaggy edge: strands.
        let q = p - rig.tail.xy;
        // Long hair: strands of a few widths, waving a little.
        let wave = sin(q.y * 0.08 / s + tm * 2.0) * 2.0;
        let strand = 0.5 + 0.3 * sin(q.x * 0.55 / s + wave) + 0.2 * sin(q.x * 1.37 / s + wave * 1.7 + 1.3);
        let dts = dt - 6.0 * s * strand * smoothstep(-14.0 * s, 0.0, dt);
        if dts < 2.0 {
            // Dark brown-grey hair, grizzled lighter at the edges, a dark core (pixel style:
            // flat, the core and edge as two tones).
            let sc = select(strand, 0.5, pix);
            var c = mix(coat * 0.58, coat * 0.74, sc);
            c = mix(c, coat * 0.42, (1.0 - smoothstep(-22.0 * s, -6.0 * s, dts)) * 0.5);
            c = mix(c, min(coat * 1.3, vec3<f32>(1.0)), smoothstep(-7.0 * s, 0.0, dts) * 0.6 * sc);
            c = mix(c, dark, smoothstep(-ol, -0.3, dts));
            col = over(col, c, cov(dts));
        }
    }

    // Body, neck and head as one shape.
    let nb = rig.cheek;
    let h = rig.head;
    var d = sd_ellipse(rot(p - rig.body.xy, -rig.misc.x), vec2<f32>(0.0), rig.body.zw);
    d = smin(d, sd_cone(p, nb.xy, h.xy, nb.z, h.z * 0.95), 16.0 * s);
    d = smin(d, sd_circle(p, h.xy, h.z), 6.0 * s);
    // A shaggy back line (pixel style: left smooth, the spikes come out as a dark comb).
    let ang = atan2(p.y - rig.body.y, (p.x - rig.body.x) * f);
    d -= 2.5 * s * (0.5 + 0.5 * sin(ang * 22.0)) * step(p.y, rig.body.y) * select(1.0, 0.0, pix) * ripple_w(d, 8.0 * s);
    if d < 2.0 {
        var c = coat;
        let top = rig.body.y - rig.body.w;
        let k = clamp((p.y - top) / (rig.body.w * 2.2), 0.0, 1.0);
        c *= 1.12 - 0.3 * k;
        // Fur strokes.
        let fq = rot(p - rig.body.xy, 0.5 * f);
        c *= 0.93 + 0.1 * select(sin(fq.x * 0.9 / s + sin(fq.y * 0.3 / s) * 2.0), 0.7, pix);
        // The diagonal shoulder stripe: black, edged in cream, from the throat up over the
        // shoulder to a point on the back.
        let bq = rot(p - rig.body.xy, -rig.misc.x);
        let a = vec2<f32>(f * 1.15 * rig.body.z, 0.15 * rig.body.w);
        let b = vec2<f32>(-f * 0.25 * rig.body.z, -1.05 * rig.body.w);
        let ab = b - a;
        let t = clamp(dot(bq - a, ab) / dot(ab, ab), 0.0, 1.0);
        let dist = length(bq - a - ab * t);
        let wdt = mix(0.36, 0.05, t) * rig.body.w;
        let edge = 0.16 * rig.body.w * (1.0 - 0.6 * t);
        let side = dot(bq - a, vec2<f32>(-ab.y, ab.x) * f);
        // Cream border only on the back-lower side, like the real thing.
        c = mix(c, cream, (1.0 - smoothstep(wdt + edge - 1.5, wdt + edge, dist)) * step(0.0, -side) );
        c = mix(c, cream * 0.95, (1.0 - smoothstep(wdt + edge * 0.6 - 1.5, wdt + edge * 0.6, dist)) * step(0.0, side));
        c = mix(c, dark, 1.0 - smoothstep(wdt - 1.5, wdt, dist));
        // Face a touch paler.
        c = mix(c, coat * 1.12, (1.0 - smoothstep(0.0, h.z * 1.2, length(p - h.xy))) * 0.6);
        c *= 1.0 - 0.1 * smoothstep(-12.0 * s, 0.0, d);
        c = mix(c, dark, smoothstep(-ol, -0.3, d));
        col = over(col, c, cov(d));
    }

    // Snout: long and tapered, slightly darker at the tip; hidden in the sand.
    let hide = rig.trunk[0].w > 0.5 && ae_in_sand(p);
    if !hide {
        var ds = 1e5;
        for (var i = 0; i < 6; i++) {
            let a = rig.trunk[i];
            let b = rig.trunk[i + 1];
            ds = min(ds, sd_cone(p, a.xy, b.xy, a.z, b.z));
        }
        // Gulp: a lump runs up the snout.
        if nb.w >= 0.0 {
            let fi = nb.w * 6.0;
            let i0 = i32(floor(fi));
            let ja = rig.trunk[clamp(i0, 0, 6)];
            let jb = rig.trunk[clamp(i0 + 1, 0, 6)];
            let gp = mix(ja.xy, jb.xy, fract(fi));
            ds = smin(ds, sd_circle(p, gp, mix(ja.z, jb.z, fract(fi)) * 1.6), 4.0 * s);
        }
        ds = smin(ds, sd_circle(p, h.xy, h.z * 0.9), 8.0 * s);
        if ds < 2.0 {
            let tip = rig.trunk[6].xy;
            let base = rig.trunk[0].xy;
            let t = clamp(dot(p - base, tip - base) / max(dot(tip - base, tip - base), 1.0), 0.0, 1.0);
            var c = mix(coat * 1.12, coat * 0.7, smoothstep(0.55, 1.0, t));
            c *= 1.05 - 0.15 * smoothstep(-6.0 * s, 0.0, ds);
            c = mix(c, dark, smoothstep(-ol, -0.3, ds));
            col = over(col, c, cov(ds));
            // Nose pad and a tiny mouth line under it.
            col = over(col, dark, cov(sd_circle(p, tip, rig.trunk[6].z * 0.9)));
        }
    }

    // Tiny round ear.
    let de = sd_circle(p, rig.ear.xy, rig.ear.z);
    if de < 2.0 {
        var c = coat * 0.9;
        c = mix(c, coat * 0.55, 1.0 - smoothstep(-rig.ear.z, -rig.ear.z * 0.3, de));
        c = mix(c, dark, smoothstep(-ol, -0.3, de));
        col = over(col, c, cov(de));
    }

    // Small eye; wide with a white ring when startled; it blinks and squints. Pixel style: a
    // dark block eye with a white glint up front; startled, a white eye with a dark pupil.
    let er = rig.eye.z * (1.0 + 0.5 * h.w);
    let ry = max(er * (1.0 - 0.95 * rig.misc.z), 0.6);
    if styled_eyes() {
        let look = vec2<f32>(f, -1.0);
        var e: vec4<f32>;
        if h.w > 0.5 {
            e = px_eye(p, rig.eye.xy, er * 1.8, vec2<f32>(f, 0.0), vec3<f32>(0.97), dark, rig.misc.z, coat * 0.8);
        } else {
            e = px_eye(p, rig.eye.xy, er, look, dark, vec3<f32>(1.0), rig.misc.z, coat * 0.8);
        }
        col = select(col, e, e.a > 0.0);
    } else {
        if h.w > 0.05 {
            let dw = sd_ellipse(p, rig.eye.xy, vec2<f32>(er * 1.8, max(ry * 1.8, 0.6)));
            col = over(col, vec3<f32>(0.97), cov(dw) * h.w);
            col = over(col, dark, cov(abs(dw) - 0.9 * s) * h.w);
        }
        let dey = sd_ellipse(p, rig.eye.xy, vec2<f32>(er, ry));
        col = over(col, dark, cov(dey));
        col = over(col, vec3<f32>(1.0), cov(sd_circle(p, rig.eye.xy + vec2<f32>(-0.3, -0.35) * er, er * 0.35)) * (1.0 - rig.misc.z));
    }

    // Near legs.
    for (var i = 2; i < 4; i++) {
        let l = rig.legs[i];
        let front = i == 3;
        let dl = ae_leg(p, u32(i), front, f, s);
        if dl < 2.0 {
            var c = select(coat * 0.72, cream, front);
            let t = clamp(dot(p - l.xy, l.zw - l.xy) / max(dot(l.zw - l.xy, l.zw - l.xy), 1.0), 0.0, 1.0);
            if front {
                c = mix(c, dark, smoothstep(0.55, 0.6, t) * (1.0 - smoothstep(0.78, 0.83, t)));
            }
            c *= 1.0 - 0.12 * smoothstep(-8.0 * s, 0.0, dl);
            c = mix(c, dark, smoothstep(-ol, -0.3, dl));
            col = over(col, c, cov(dl));
        }
        if front {
            let dc = ae_claws(p, l, f, s, claws);
            col = over(col, mix(vec3<f32>(0.75, 0.7, 0.62), dark, smoothstep(-1.2, -0.2, dc)), cov(dc));
        }
    }

    // "!" over its head.
    let xs = rig.trunk[1].w;
    if xs > 0.01 {
        let xp = vec2<f32>(rig.trunk[2].w, rig.trunk[3].w);
        let q = (p - xp) / max(xs, 0.05);
        let dbar = sd_cone(q, vec2<f32>(0.0, -26.0 * s), vec2<f32>(0.0, 2.0 * s), 6.5 * s, 4.0 * s);
        let ddot = sd_circle(q, vec2<f32>(0.0, 14.0 * s), 5.0 * s);
        let dx = min(dbar, ddot) * max(xs, 0.05);
        col = over(col, dark, cov(dx - 2.2 * s));
        col = over(col, rig.tip_col.rgb, cov(dx));
    }
    return col;
}
