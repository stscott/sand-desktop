// The elephant's drawing (appended to render.wgsl; called by the generated fs_creature
// dispatch). Rig fields as named: body, head, cheek, ear, misc = (ear angle, facing, blink,
// outline), eye (w = 1: stilt legs, the dali style), tusk, legs, leg_r (hip, foot radius, tail
// joint 1), tail (base, tip; joint 2 in _p1, _p2 as f32 bits), trunk joints, mouth, colours.
// The flank skin of hind leg `i`: a fold from the belly line ahead of the thigh down to the
// front of the knee, so the belly meets the leg without a gap.
fn el_fold(p: vec2<f32>, i: u32, r_hip: f32) -> f32 {
    let facing = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let knee = leg_knee(i);
    let belly = knee + vec2<f32>(facing * 1.9 * r_hip, -1.1 * r_hip);
    return sd_cone(p, belly, knee + vec2<f32>(facing * 0.2 * r_hip, 0.0), 0.75 * r_hip, 0.6 * r_hip);
}

// A stilt leg (rig.eye.w = 1, the dali style): very long and spindly, like a crane fly's.
// Hip to knee (a thin thigh out of the body), knee to the lowest joint (front: the wrist,
// rig.trunk[0..3].w; hind: the hock, rig.trunk[4..7].w), then down to a pointed tip barely
// touching the sand. Small knobbly joints at uneven spacing along the way, each segment kinked
// very slightly backward; the leg tapers to almost nothing.
fn el_stilt(p: vec2<f32>, i: u32) -> f32 {
    let s = rig.leg_r.x / 33.0;
    let facing = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let hip = rig.legs[i].xy;
    let foot = rig.legs[i].zw + vec2<f32>(0.0, -5.0 * s);
    let knee = leg_knee(i);
    let k = select(select(6u, 4u, i == 0u), select(2u, 0u, i == 1u), i % 2u == 1u);
    let low = vec2<f32>(rig.trunk[k].w, rig.trunk[k + 1u].w);
    // Backward (away from facing), across each segment.
    let a = low - knee;
    var na = normalize(vec2<f32>(-a.y, a.x) + vec2<f32>(0.0, 1e-4));
    na *= select(1.0, -1.0, na.x * facing > 0.0);
    let b = foot - low;
    var nb = normalize(vec2<f32>(-b.y, b.x) + vec2<f32>(0.0, 1e-4));
    nb *= select(1.0, -1.0, nb.x * facing > 0.0);
    let j1 = mix(knee, low, 0.36) + na * 0.014 * length(a);
    let j2 = mix(knee, low, 0.71) + na * 0.008 * length(a);
    let j3 = mix(low, foot, 0.27) + nb * 0.012 * length(b);
    let j4 = mix(low, foot, 0.61) + nb * 0.007 * length(b);
    let m = 0.7;
    var d = sd_cone(p, hip, knee, 13.0 * s, max(3.6 * s, m));
    d = min(d, sd_cone(p, knee, j1, max(3.2 * s, m), max(2.8 * s, m)));
    d = min(d, sd_cone(p, j1, j2, max(2.7 * s, m), max(2.4 * s, m)));
    d = min(d, sd_cone(p, j2, low, max(2.3 * s, m), max(2.1 * s, m)));
    d = min(d, sd_cone(p, low, j3, max(2.0 * s, m), max(1.7 * s, m)));
    d = min(d, sd_cone(p, j3, j4, max(1.6 * s, m), max(1.2 * s, m)));
    d = min(d, sd_cone(p, j4, foot, max(1.1 * s, m), m * 0.6));
    // Knobbly joints.
    d = min(d, sd_circle(p, knee, 5.2 * s));
    d = min(d, sd_circle(p, j1, max(3.7 * s, 1.0)));
    d = min(d, sd_circle(p, j2, max(3.2 * s, 1.0)));
    d = min(d, sd_circle(p, low, max(3.9 * s, 1.0)));
    d = min(d, sd_circle(p, j3, max(2.7 * s, 0.9)));
    return min(d, sd_circle(p, j4, max(2.1 * s, 0.8)));
}

// The monument floating on the stilt elephant's back (dali): foot (rig.trunk[8..9].w),
// height and half-width (rig.trunk[10..11].w), tilting with the body. A generic stepped
// plinth, a tall tapering shaft and a pointed cap. Returns (distance, x across, height up).
fn el_obelisk(p: vec2<f32>) -> vec3<f32> {
    let foot = vec2<f32>(rig.trunk[8].w, rig.trunk[9].w);
    let h = rig.trunk[10].w;
    let w = rig.trunk[11].w;
    let o = rot(p - foot, -bitcast<f32>(rig._p0));
    let x = abs(o.x);
    let y = -o.y;
    var d = max(x - 1.55 * w, max(-y, y - 0.045 * h));
    d = min(d, max(x - 1.22 * w, max(0.045 * h - y, y - 0.095 * h)));
    let ws = mix(w, 0.6 * w, clamp((y - 0.095 * h) / (0.8 * h), 0.0, 1.0));
    d = min(d, max(x - ws, max(0.095 * h - y, y - 0.895 * h)));
    let wc = 0.64 * w * clamp((h - y) / (0.105 * h), 0.0, 1.0);
    d = min(d, max((x - wc) * 0.95, max(0.895 * h - y, y - h)));
    return vec3<f32>(d, o.x, y);
}

// An elephant leg. Hind: hip, knee, foot. Front: hip (high in the shoulder), elbow, wrist
// (rig.trunk[0..1].w for leg 1, [2..3].w for leg 3), foot. Thick columns that barely taper;
// the foot pad is a little wider than the wrist.
fn el_leg(p: vec2<f32>, i: u32, r_hip: f32, r_foot: f32) -> f32 {
    if rig.eye.w > 0.5 {
        return el_stilt(p, i);
    }
    if i % 2u == 0u {
        // Hind: a broad thigh with the flank skin running down to the knee.
        return smin(sd_leg(p, i, r_hip * 1.35, r_foot), el_fold(p, i, r_hip), 0.5 * r_hip);
    }
    let hip = rig.legs[i].xy;
    let foot = rig.legs[i].zw;
    let elbow = leg_knee(i);
    let k = select(2u, 0u, i == 1u);
    let wrist = vec2<f32>(rig.trunk[k].w, rig.trunk[k + 1u].w);
    let re = mix(r_hip, r_foot, 0.3);
    let rw = r_foot * 0.9;
    var d = smin(sd_cone(p, hip, elbow, r_hip, re), sd_cone(p, elbow, wrist, re, rw), 0.3 * re);
    return smin(d, sd_cone(p, wrist, foot + vec2<f32>(0.0, -0.2 * r_foot), rw, r_foot * 1.08), 0.3 * rw);
}

fn fs_elephant(p: vec2<f32>) -> vec4<f32> {
    let s = rig.leg_r.x / 33.0;
    let stilts = rig.eye.w > 0.5;
    let facing = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let body = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let outline = rig.misc.w;
    var col = vec4<f32>(0.0);

    // Far legs, a shade darker (in shadow behind the body).
    let lr = rig.leg_r;
    let dfar = min(
        el_leg(p, 0u, lr.x, lr.y),
        el_leg(p, 1u, lr.x, lr.y),
    );
    if dfar < 2.0 {
        var c = mix(body, dark, 0.45);
        c = mix(c, dark * 0.8, smoothstep(-outline, -0.5, dfar));
        col = over(col, c, cov(dfar));
    }

    // Tail: a rope through its joints, thinning to a tuft along the last link.
    let t0 = rig.tail.xy;
    let t1 = rig.leg_r.zw;
    let t2 = vec2<f32>(bitcast<f32>(rig._p1), bitcast<f32>(rig._p2));
    let t3 = rig.tail.zw;
    let tdir = normalize(t3 - t2 + vec2<f32>(0.0, 1e-4));
    let tq = p - (t3 + tdir * 8.0 * s);
    var dtail = smin(sd_cone(p, t0, t1, 6.5 * s, 5.5 * s), sd_cone(p, t1, t2, 5.5 * s, 4.5 * s), 2.0 * s);
    dtail = smin(dtail, sd_cone(p, t2, t3, 4.5 * s, 3.5 * s), 2.0 * s);
    dtail = min(dtail, sd_ellipse(vec2<f32>(dot(tq, vec2<f32>(-tdir.y, tdir.x)), dot(tq, tdir)), vec2<f32>(0.0), vec2<f32>(7.0 * s, 11.0 * s)));
    if dtail < 2.0 {
        col = over(col, mix(dark, dark * 0.7, smoothstep(-outline, 0.0, dtail)), cov(dtail));
    }

    // Main silhouette: body, head, cheek, near legs and trunk, smoothly joined.
    // The body in its own (slope-tilted) frame.
    let pb = rig.body.xy + rot(p - rig.body.xy, -bitcast<f32>(rig._p0));
    var d = sd_ellipse(pb, rig.body.xy, rig.body.zw);
    let bc = rig.body.xy;
    let br = rig.body.zw;
    if stilts {
        // Lean and bony: shoulder and hip bones, a ridge of vertebrae along the back, and
        // loose skin sagging in folds under the belly.
        d = smin(d, sd_circle(pb, bc + vec2<f32>(0.5 * br.x * facing, -0.72 * br.y), 0.4 * br.y), 8.0 * s);
        d = smin(d, sd_circle(pb, bc + vec2<f32>(-0.62 * br.x * facing, -0.62 * br.y), 0.36 * br.y), 8.0 * s);
        for (var n = 0; n < 7; n++) {
            let fx = -0.6 + 0.17 * f32(n);
            let top = bc + vec2<f32>(fx * br.x * facing, -br.y * sqrt(1.0 - fx * fx) - 1.0 * s);
            d = min(d, sd_circle(pb, top, 4.5 * s));
        }
        for (var n = 0; n < 3; n++) {
            let fx = -0.42 + 0.38 * f32(n) + 0.05 * f32(n * n);
            let fold = bc + vec2<f32>(fx * br.x * facing, (0.84 - 0.05 * f32(n)) * br.y);
            d = smin(d, sd_ellipse(pb, fold, vec2<f32>(0.15 * br.x, (0.24 - 0.04 * f32(n)) * br.y)), 10.0 * s);
        }
    }
    d = smin(d, sd_circle(p, rig.head.xy, rig.head.z), rig.head.w);
    d = smin(d, sd_circle(p, rig.cheek.xy, rig.cheek.z), 10.0 * s);
    let dl2 = el_leg(p, 2u, lr.x, lr.y);
    let dl3 = el_leg(p, 3u, lr.x, lr.y);
    d = smin(d, min(dl2, dl3), 12.0 * s);
    var dtr = 1e9;
    var seg = 0.0;
    for (var i = 0; i < 11; i++) {
        let a = rig.trunk[i];
        let b = rig.trunk[i + 1];
        let di = sd_cone(p, a.xy, b.xy, a.z, b.z);
        if di < dtr {
            dtr = di;
            let ab = b.xy - a.xy;
            seg = f32(i) + clamp(dot(p - a.xy, ab) / max(dot(ab, ab), 1e-3), 0.0, 1.0);
        }
    }
    d = smin(d, dtr, 9.0 * s);
    if d < 2.0 {
        var c = body;
        // Light from above: brighter back, darker belly and legs.
        let top = rig.body.y - rig.body.w;
        let k = clamp((p.y - top) / (rig.body.w * 3.2), 0.0, 1.0);
        c *= 1.12 - 0.34 * k;
        // Soft sheen along the back.
        let hl = sd_ellipse(pb, rig.body.xy + vec2<f32>(-0.15 * rig.body.z * facing, -0.62 * rig.body.w), vec2<f32>(0.55 * rig.body.z, 0.2 * rig.body.w));
        c = mix(c, c * 1.22, (1.0 - smoothstep(-18.0 * s, 14.0 * s, hl)) * 0.7);
        // Trunk: wrinkle bands and an accent-tinted tip.
        if dtr < d + 1.5 {
            let band = fract(seg * 2.2);
            c *= 1.0 - 0.12 * (1.0 - smoothstep(0.0, 0.18, band)) * smoothstep(-6.0 * s, -1.0, -abs(dtr + 4.0 * s));
            c = mix(c, rig.tip_col.rgb, smoothstep(8.5, 10.8, seg) * 0.8);
        }
        // Leg creases where the near legs meet the body, and shading low on the legs. The
        // hind crease follows the thigh only and fades out over the flank fold, which is the
        // same skin as the belly (no seam).
        if dl3 < 0.0 {
            c *= 1.0 - 0.10 * smoothstep(-2.0 * s, 0.0, dl3);
        }
        let dthigh = sd_leg(p, 2u, lr.x * 1.35, lr.y);
        if dthigh < 0.0 && rig.eye.w < 0.5 {
            c *= 1.0 - 0.10 * smoothstep(-2.0 * s, 0.0, dthigh) * smoothstep(-2.0 * s, 8.0 * s, el_fold(p, 2u, lr.x));
        }
        if stilts && dtr > d + 1.5 {
            // Bony form: ribs across the flank, wrinkles low on the legs and belly folds.
            let bq = (pb - bc) / br;
            let ribs = (1.0 - smoothstep(0.55, 0.95, length(bq - vec2<f32>(0.2 * facing, 0.0))));
            c *= 1.0 - 0.09 * ribs * smoothstep(0.35, 0.9, sin(bq.x * facing * 26.0 + bq.y * 3.0));
            let low = smoothstep(0.4, 1.1, bq.y);
            c *= 1.0 - 0.07 * low * smoothstep(0.2, 1.0, sin(bq.y * 40.0 + 6.0 * sin(bq.x * 9.0)));
            c *= 1.0 + 0.12 * (1.0 - smoothstep(-0.95, -0.55, bq.y));
            // An ornate saddle cloth over the back: crimson with a gold border and lozenges,
            // its lower edge hanging in scallops.
            let cq = vec2<f32>((pb.x - bc.x) * facing, pb.y - bc.y);
            let sc = 18.0 * s;
            let fs = fract(cq.x / sc) * 2.0 - 1.0;
            let yb = 0.08 * br.y + 6.0 * s * sqrt(max(1.0 - fs * fs, 0.0));
            let dc = max(max(-0.56 * br.x - cq.x, cq.x - 0.26 * br.x), cq.y - yb);
            if dc < 1.0 {
                var cc = vec3<f32>(0.5, 0.09, 0.11) * (0.8 + 0.35 * (1.0 - smoothstep(-br.y, 0.2 * br.y, cq.y)));
                let lz = abs(fract((cq.x + cq.y) / (14.0 * s)) - 0.5) + abs(fract((cq.x - cq.y) / (14.0 * s)) - 0.5);
                cc = mix(cc, vec3<f32>(0.62, 0.16, 0.14), 0.5 * smoothstep(0.42, 0.5, lz));
                cc = mix(cc, vec3<f32>(0.86, 0.66, 0.28), smoothstep(-4.5 * s, -3.0 * s, dc) * 0.9);
                c = mix(c, cc, cov(dc));
            }
        }
        // Rosy cheek.
        let dch = sd_circle(p, rig.cheek.xy + vec2<f32>(-4.0 * s * facing, -2.0 * s), rig.cheek.z * 0.55);
        c = mix(c, mix(c, rig.ear_col.rgb * 1.15, 0.6), (1.0 - smoothstep(-8.0 * s, 6.0 * s, dch)) * (0.35 + 0.35 * rig.cheek.w));
        // Ambient occlusion toward the silhouette edge, then a dark outline.
        c *= 1.0 - 0.14 * smoothstep(-22.0 * s, 0.0, d);
        c = mix(c, dark * 0.75, smoothstep(-outline, -0.3, d));
        col = over(col, c, cov(d));
    }

    if stilts {
        // Gold tassels on cords from the saddle cloth's scallops.
        let cq = vec2<f32>((pb.x - bc.x) * facing, pb.y - bc.y);
        let sc = 18.0 * s;
        let tx = (floor(cq.x / sc) + 0.5) * sc;
        if tx > -0.56 * br.x && tx < 0.26 * br.x {
            let y0 = 0.08 * br.y + 6.0 * s;
            let dt = min(sd_cone(cq, vec2<f32>(tx, y0), vec2<f32>(tx, y0 + 6.0 * s), 0.9 * s, 0.9 * s), sd_cone(cq, vec2<f32>(tx, y0 + 6.0 * s), vec2<f32>(tx, y0 + 13.0 * s), 1.6 * s, 3.2 * s));
            if dt < 1.0 {
                col = over(col, vec3<f32>(0.84, 0.62, 0.24) * (1.05 - 0.4 * clamp((cq.x - tx) / (3.0 * s) + 0.5, 0.0, 1.0)), cov(dt));
            }
        }
        // The monument, floating just above the saddle: pale stone lit from the left, the
        // right face in shade, the step tops catching the light.
        let ob = el_obelisk(p);
        if ob.x < 1.0 {
            let hh = rig.trunk[10].w;
            var c = vec3<f32>(0.82, 0.75, 0.62);
            let ridge = rig.trunk[11].w * 0.12;
            c *= mix(1.06, 0.66, smoothstep(ridge - 1.0, ridge + 1.0, ob.y));
            c *= 1.0 + 0.12 * (1.0 - smoothstep(0.0, 2.0 * s, abs(ob.z - 0.045 * hh))) + 0.12 * (1.0 - smoothstep(0.0, 2.0 * s, abs(ob.z - 0.095 * hh)));
            c *= 0.9 + 0.12 * clamp(ob.z / hh, 0.0, 1.0);
            col = over(col, c, cov(ob.x));
        }
    }

    // Toenails on the near feet (stilt feet have none).
    for (var i = select(2, 4, rig.eye.w > 0.5); i < 4; i++) {
        let foot = rig.legs[i].zw;
        for (var n = 0; n < 3; n++) {
            let nc = foot + vec2<f32>((f32(n) - 0.6) * 0.42 * lr.y * facing, 0.62 * lr.y);
            let dn = max(sd_circle(p, nc, 0.26 * lr.y), el_leg(p, u32(i), lr.x, lr.y));
            if dn < 1.0 {
                col = over(col, vec3<f32>(0.86, 0.82, 0.74) * (0.75 + 0.5 * body.r), cov(dn));
            }
        }
    }

    // Tusk.
    let dtu = sd_cone(p, rig.tusk.xy, rig.tusk.zw, 6.0 * s, 3.0 * s);
    if dtu < 2.0 {
        col = over(col, mix(vec3<f32>(0.95, 0.92, 0.84), vec3<f32>(0.6, 0.57, 0.5), smoothstep(-2.0, 0.0, dtu)), cov(dtu));
    }

    // Mouth (open while the sand goes in, and while chewing).
    if rig.mouth.w > 0.02 {
        let dm = sd_ellipse(p, rig.mouth.xy, vec2<f32>(rig.mouth.z * 1.1, rig.mouth.z * 0.75 * rig.mouth.w));
        col = over(col, vec3<f32>(0.32, 0.1, 0.12), cov(dm));
    }

    // Ear, in front of the head, with a lighter accent-tinted inside.
    let q = rot(p - rig.ear.xy, -rig.misc.x);
    let de = sd_ellipse(q, vec2<f32>(0.0), rig.ear.zw);
    if de < 2.0 {
        var c = body * (1.02 - 0.15 * clamp(q.y / rig.ear.w * 0.5 + 0.5, 0.0, 1.0));
        let di = sd_ellipse(q, vec2<f32>(-0.06 * rig.ear.z * facing, 0.06 * rig.ear.w), rig.ear.zw * vec2<f32>(0.7, 0.74));
        c = mix(c, rig.ear_col.rgb, (1.0 - smoothstep(-6.0 * s, 4.0 * s, di)) * 0.8);
        // Pixel style: the rim a solid line one block wide instead of a broken thin one.
        // Stilts (dali): no rim, the ear shaded darker toward its lower edge instead.
        let rim = select(select(smoothstep(-outline, -0.3, de), step(-0.75 * px_block(), de), pixel_style()), 0.25 * smoothstep(-12.0 * s, 0.0, de), stilts);
        c = mix(c, dark * 0.75, rim);
        col = over(col, c, cov(de));
    }

    // Eye with a highlight; it blinks. Pixel style: a dark block eye with a 1-block glint.
    let er = rig.eye.z;
    if styled_eyes() {
        let e = px_eye(p, rig.eye.xy, er, vec2<f32>(-facing, -1.0), vec3<f32>(0.08, 0.06, 0.07), vec3<f32>(0.95), rig.misc.z, body * 0.8);
        col = select(col, e, e.a > 0.0);
        return col;
    }
    let deye = sd_ellipse(p, rig.eye.xy, vec2<f32>(er, max(er * (1.0 - 0.92 * rig.misc.z), 0.6)));
    if deye < 2.0 {
        col = over(col, vec3<f32>(0.08, 0.06, 0.07), cov(deye));
        let dhl = sd_circle(p, rig.eye.xy + vec2<f32>(-0.3 * er * facing, -0.38 * er), er * 0.36);
        col = over(col, vec3<f32>(0.95), cov(dhl) * (1.0 - rig.misc.z));
    }
    return col;
}
