// The camel's drawing (appended to render.wgsl; called by the generated fs_creature dispatch).
// Rig fields: body = centre xy, radii (pitch = bitcast _p0, world radians), trunk[11] = hump
// (xy, r), trunk[0..6] = neck joints (xy, r), trunk[7..10].xy = knees (far hind, far front,
// near hind, near front), legs = hip.xy foot.xy (same order), leg_r = (thigh r, shin r, knee
// r, foot half-width), head = skull (xy, r, pitch), yaw = bitcast _p1 (1 ahead, 0 at you, -1
// back), mouth = snout tip (xy, r, open), cheek = (xy, puff r, chew -1..1), misc = (lid,
// facing (sign; magnitude = turn foreshortening), blink, outline), eye.zw = (eye r, pupil dx),
// tail = root xy, joint 1 xy (joint 2 = trunk[9].zw, tip = trunk[10].zw), tusk = blanket
// (centre x, hem y, hem half width in body frame; tassel swing), _p2 = blanket narrowing over
// the hump crown, ear = note (xy, alpha), second
// note = trunk[7].zw + alpha trunk[8].z. Colours: body coat, dark outline, ear = blanket
// (accent), tip = tassels.

// A musical note (an eighth note), about 24 px tall at scale s, at c (its head).
fn camel_note(p: vec2<f32>, c: vec2<f32>, s: f32) -> f32 {
    let q = rot(p - c, 0.35);
    let head = sd_ellipse(q, vec2<f32>(0.0), vec2<f32>(6.0 * s, 4.5 * s));
    let stem = sd_cone(p, c + vec2<f32>(5.0 * s, -1.0 * s), c + vec2<f32>(5.0 * s, -24.0 * s), 1.4 * s, 1.4 * s);
    let flag = sd_cone(p, c + vec2<f32>(5.0 * s, -24.0 * s), c + vec2<f32>(13.0 * s, -14.0 * s), 1.6 * s, 1.0 * s);
    return min(head, min(stem, flag));
}

fn camel_leg(p: vec2<f32>, i: i32, lr: vec4<f32>, f: f32) -> f32 {
    let hip = rig.legs[i].xy;
    let foot = rig.legs[i].zw;
    let knee = rig.trunk[7 + i].xy;
    var d = sd_cone(p, hip, knee, lr.x, lr.y * 1.1);
    d = smin(d, sd_cone(p, knee, foot, lr.y, lr.y * 0.9), 3.0 * lr.y / 10.0);
    // Knobbly knee.
    d = min(d, sd_circle(p, knee, lr.z));
    // Big padded foot, flat underneath.
    let fc = foot + vec2<f32>(f * lr.w * 0.25, -lr.w * 0.38);
    let df = max(sd_ellipse(p, fc, vec2<f32>(lr.w, lr.w * 0.55)), p.y - foot.y);
    return smin(d, df, 4.0 * lr.y / 10.0);
}

fn fs_camel(p: vec2<f32>) -> vec4<f32> {
    let lr = rig.leg_r;
    let s = lr.y / 10.0;
    let f = select(-1.0, 1.0, rig.misc.y >= 0.0);
    // Body-frame x foreshortening through the turn (the body x radius over its profile radius).
    let kb = max(rig.body.z / (125.0 * s), 0.05);
    let coat = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    // Pixel style: no drawn rims (the pixel pass outlines the silhouette).
    let pix = pixel_style();
    let ol = select(rig.misc.w, 0.4, pix);
    let th = bitcast<f32>(rig._p0);
    let yaw = bitcast<f32>(rig._p1);
    var col = vec4<f32>(0.0);

    // Tail with a tuft.
    let tb = rig.tail.xy;
    let t1 = rig.tail.zw;
    let t2 = rig.trunk[9].zw;
    let tt = rig.trunk[10].zw;
    // A hanging rope: tapering links smoothly joined so it bends, the tuft along the last one.
    var dtl = sd_cone(p, tb, t1, 6.0 * s, 5.0 * s);
    dtl = smin(dtl, sd_cone(p, t1, t2, 5.0 * s, 4.0 * s), 2.0 * s);
    dtl = smin(dtl, sd_cone(p, t2, tt, 4.0 * s, 3.0 * s), 2.0 * s);
    let td = normalize(tt - t2 + vec2<f32>(0.0, 1e-3));
    let tuft = tt + td * 6.0 * s;
    let tq = vec2<f32>(dot(p - tuft, vec2<f32>(td.y, -td.x)), dot(p - tuft, td));
    let dte = sd_ellipse(tq, vec2<f32>(0.0), vec2<f32>(7.0 * s, 13.0 * s));
    let dtu = dte + 1.5 * s * sin(atan2(tq.y, tq.x) * 9.0) * ripple_w(dte, 5.0 * s);
    if min(dtl, dtu) < 2.0 {
        col = over(col, mix(coat * 0.85, dark, smoothstep(-ol, -0.3, dtl)), cov(dtl));
        col = over(col, mix(dark * 1.6, dark, smoothstep(-ol, -0.3, dtu)), cov(dtu));
    }

    // Far legs, in shadow.
    let dfar = min(camel_leg(p, 0, lr, f), camel_leg(p, 1, lr, f));
    if dfar < 2.0 {
        col = over(col, mix(coat * 0.66, dark, smoothstep(-ol, -0.3, dfar)), cov(dfar));
    }

    // Body + hump + neck + near legs + head, smoothly joined.
    let q = rot(p - rig.body.xy, -th);
    let dbody = sd_ellipse(q, vec2<f32>(0.0), rig.body.zw);
    let hp = rig.trunk[11];
    var dtorso = smin(dbody, sd_circle(p, hp.xy, hp.z), 30.0 * s);
    var dneck = 1e9;
    for (var i = 0; i < 6; i++) {
        let a = rig.trunk[i];
        let b = rig.trunk[i + 1];
        dneck = min(dneck, sd_cone(p, a.xy, b.xy, a.z, b.z));
    }
    // Head: skull and snout toward the mouth.
    let sk = rig.head.xy;
    let sr = rig.head.z;
    let mo = rig.mouth.xy;
    let dsk = sd_circle(p, sk, sr);
    let dsn = sd_cone(p, sk, mo, sr * 0.88, rig.mouth.z);
    // Upper lip: split, overhanging, wobbling with the chew.
    let chew = rig.cheek.w;
    let fwd = normalize(mo - sk + vec2<f32>(1e-3));
    // "Up" off the snout, following the head's own screen direction (not the body's facing) and
    // straight up when it looks right at you, so nothing jumps as it turns.
    let hx = f * yaw;
    let up = normalize(mix(vec2<f32>(0.0, -1.0), vec2<f32>(fwd.y, -fwd.x) * select(-1.0, 1.0, hx >= 0.0), min(abs(hx), 1.0)));
    let lipc = mo + fwd * 4.0 * s + up * (3.0 + 1.5 * chew) * s;
    let dlip = sd_ellipse(p, lipc, vec2<f32>(rig.mouth.z * 0.95, rig.mouth.z * 0.7));
    // Lower lip, chewing sideways.
    let lowc = mo - up * (9.0 * s) + fwd * (chew * 4.0 - 4.0) * s;
    let dlow = sd_ellipse(p, lowc, vec2<f32>(rig.mouth.z * 0.75, rig.mouth.z * 0.5));
    var dhead = smin(dsk, dsn, 8.0 * s);
    dhead = smin(dhead, dlip, 3.0 * s);
    dhead = smin(dhead, dlow, 3.0 * s);
    let dnl = min(camel_leg(p, 2, lr, f), camel_leg(p, 3, lr, f));
    var d = smin(dtorso, dneck, 22.0 * s);
    d = smin(d, dnl, 8.0 * s);
    d = smin(d, dhead, 6.0 * s);
    if d < 2.0 {
        var c = coat;
        // Lit from above, a darker belly, a woolly darker hump top.
        let top = hp.y - hp.z;
        c *= 1.1 - 0.25 * clamp((p.y - top) / (rig.body.w * 4.0), 0.0, 1.0);
        let crown = 1.0 - smoothstep(-26.0 * s, 0.0, sd_circle(p, hp.xy, hp.z) + 8.0 * s);
        c = mix(c * 0.86, c, crown);
        // Knee calluses on the near legs (not in pixel style: they come out as stray dots).
        for (var i = 2; i < 4; i++) {
            let dk = sd_circle(p, rig.trunk[7 + i].xy, lr.z * 0.7);
            c = mix(c, c * 0.72, (1.0 - smoothstep(-2.0 * s, 2.0 * s, dk)) * select(0.8, 0.0, pix));
        }
        // Saddle blanket draped over the back and hump, in the body frame (x unforeshortened):
        // its top edge is the torso's own outline, the sides hang down the flank flaring a
        // little, to a wavy hem over the thigh tops. The neck stays in front of it.
        let bq = vec2<f32>(q.x * f / kb, q.y);
        let bl = rig.tusk;
        let wavy = (bl.y + 3.0 * sin(bq.x / (9.0 * s))) * s;
        // Hump crown (HUMP y - r in camel.rs).
        let bcrown = -114.0 * s;
        let bt = clamp((bq.y - bcrown) / (bl.y * s - bcrown), 0.0, 1.0);
        let bhw = (bl.z - bitcast<f32>(rig._p2) * (1.0 - bt) * (1.0 - bt)) * s;
        let front = step(-0.5, dneck - 2.0 * s) * step(-0.5, dnl - 1.0 * s);
        let inb = step(abs(bq.x - bl.x * s), bhw) * step(bq.y, wavy);
        let blanket_mask = inb * step(dtorso, 0.5) * step(-0.5, dneck - 2.0 * s);
        // Tied on (both under the blanket): a girth strap from under the hem down round the
        // barrel to the belly outline, bowing forward as it wraps under; and a breast rope from
        // the blanket's front edge round the base of the neck, over the chest to the outline.
        let gu = max(bq.y - wavy, 0.0) / (40.0 * s);
        let gx = (bl.x + bl.z - 21.0) * s + 7.0 * s * gu * gu;
        let dg = abs(bq.x - gx) - 4.5 * s;
        let girth = (1.0 - smoothstep(-0.6, 0.6, dg)) * step(wavy - 6.0 * s, bq.y) * step(dtorso, 0.0) * front;
        let cr0 = vec2<f32>((bl.x + bl.z - 6.0) * s, -36.0 * s);
        let cr1 = vec2<f32>(104.0 * s, -14.0 * s);
        let cr2 = vec2<f32>(190.0 * s, 20.0 * s);
        let dr = smin(sd_cone(bq, cr0, cr1, 3.4 * s, 3.4 * s), sd_cone(bq, cr1, cr2, 3.4 * s, 3.4 * s), 6.0 * s);
        let rope = (1.0 - smoothstep(-0.6, 0.6, dr)) * step(min(dtorso, dneck), 0.0) * step(-0.5, dnl - 1.0 * s);
        if girth + rope > 0.0 {
            let leather = mix(dark * 1.9, dark * 1.2, smoothstep(-2.0 * s, 0.0, dg));
            var sc = mix(c, leather, girth);
            // Brass buckle on the girth, halfway down the flank (the belly is the body ellipse).
            let belly = rig.body.w * sqrt(max(1.0 - pow(gx / (125.0 * s), 2.0), 0.0));
            let bk = max(abs(bq.x - gx), abs(bq.y - 0.5 * (wavy + belly))) - 5.5 * s;
            sc = mix(sc, rig.tip_col.rgb * 0.85, girth * (1.0 - smoothstep(-0.6, 0.6, abs(bk) - 1.2 * s)));
            // Twisted rope: diagonal light/dark bands (pixel style: one flat tone, no dark rim).
            let tw = select(0.5 + 0.5 * sin((bq.x + bq.y) / (2.2 * s)), 0.6, pix);
            let rc = mix(mix(rig.tip_col.rgb, dark, 0.55), mix(rig.tip_col.rgb, dark, 0.25), tw);
            sc = mix(sc, mix(rc, dark, smoothstep(-1.4 * s, 0.0, dr) * select(1.0, 0.0, pix)), rope);
            c = sc;
        }
        if blanket_mask > 0.0 {
            var bc = rig.ear_col.rgb;
            let edge = min(min(bhw - abs(bq.x - bl.x * s), wavy - bq.y), -dtorso);
            bc = mix(bc * 0.6, bc, smoothstep(5.0 * s, 7.0 * s, edge));
            bc = mix(rig.tip_col.rgb, bc, smoothstep(1.0 * s, 2.5 * s, abs(edge - 11.0 * s)));
            // Folds hanging down the flank below the back.
            bc *= 1.0 - 0.08 * bt * (0.5 + 0.5 * sin(bq.x / (7.0 * s)));
            // Diamond pattern on the flank.
            let dm = abs(bq.x - bl.x * s) + abs(bq.y - (wavy - 34.0 * s)) - 12.0 * s;
            bc = mix(rig.tip_col.rgb, bc, smoothstep(-0.5 * s, 1.0 * s, abs(dm) - 1.5 * s));
            c = mix(c, bc, blanket_mask);
        }
        // Head: brow ridge shading and a nostril slit.
        let ns = mo + fwd * (rig.mouth.z * 0.2) + up * rig.mouth.z * 0.85 - fwd * 6.0 * s;
        let dns = sd_cone(p, ns - fwd * 4.0 * s, ns + fwd * 2.0 * s + up * 3.0 * s, 1.4 * s, 1.0 * s);
        c = mix(c, dark, (1.0 - smoothstep(-0.5, 1.0, dns)) * 0.8);
        // Lip split: a dark notch in the upper lip.
        let notch = sd_cone(p, lipc + fwd * rig.mouth.z * 0.95, lipc + fwd * rig.mouth.z * 0.3, 1.2 * s, 0.6 * s);
        c = mix(c, dark, (1.0 - smoothstep(-0.5, 1.0, notch)) * 0.9 * abs(yaw));
        // Mouth line between the lips (or open, spitting).
        let hw = vec2<f32>(rig.mouth.z * 0.8 * (1.0 - abs(yaw)), 0.0);
        let m0 = mo - up * 5.0 * s - fwd * rig.mouth.z * 0.9 * abs(yaw) - hw;
        let m1 = mo - up * 5.0 * s + fwd * rig.mouth.z * 0.6 * abs(yaw) + hw;
        let ml = sd_cone(p, m0, m1, 1.1 * s, 1.1 * s);
        let mline = 1.0 - smoothstep(-0.5, 1.0, ml);
        c = mix(c, dark, mline * 0.85 * step(rig.mouth.w, 0.5));
        if rig.mouth.w > 0.5 {
            let dmo = sd_ellipse(p, mo + fwd * 6.0 * s - up * 4.0 * s, vec2<f32>(7.0 * s, 5.0 * s));
            c = mix(c, vec3<f32>(0.25, 0.08, 0.08), 1.0 - smoothstep(-1.0, 1.0, dmo));
        }
        c *= 1.0 - 0.1 * smoothstep(-16.0 * s, 0.0, d);
        c = mix(c, dark, smoothstep(-ol, -0.3, d));
        col = over(col, c, cov(d));
    }

    // Puffed cheek: a round ball bulging on the side of the snout before the spit.
    if rig.cheek.z > 0.5 {
        let dc = sd_circle(p, rig.cheek.xy, rig.cheek.z);
        if dc < 2.0 {
            var c = coat * (1.08 - 0.18 * clamp((p.y - rig.cheek.y) / rig.cheek.z * 0.5 + 0.5, 0.0, 1.0));
            let hl = sd_circle(p, rig.cheek.xy + vec2<f32>(-0.3, -0.4) * rig.cheek.z, rig.cheek.z * 0.3);
            c = mix(c, min(c * 1.25, vec3<f32>(1.0)), (1.0 - smoothstep(-2.0 * s, 2.0 * s, hl)) * 0.7);
            c = mix(c, dark, smoothstep(-ol, -0.3, dc));
            col = over(col, c, cov(dc));
        }
    }

    // Tassels hanging from the blanket's bottom edge.
    let bl = rig.tusk;
    for (var i = 0; i < 6; i++) {
        let bx = (bl.x - bl.z + 6.0 + f32(i) * (bl.z * 2.0 - 12.0) / 5.0) * s;
        let by = (bl.y + 3.0 * sin(bx / s / 9.0)) * s;
        let a = rig.body.xy + rot(vec2<f32>(bx * f * kb, by), th);
        let sw = bl.w * sin(f32(i) * 1.7) + bl.w;
        let b = a + rot(vec2<f32>(0.0, 16.0 * s), sw * f);
        // Pixel style: a cord exactly a block thick and a tuft of whole blocks, in their own
        // colour.
        let cr = select(vec2<f32>(1.6 * s, 1.4 * s), vec2<f32>(0.45 * px_block()), pix);
        let tr = select(4.2 * s, max(4.2 * s, 1.1 * px_block()), pix);
        let dt = min(sd_cone(p, a, b, cr.x, cr.y), sd_circle(p, b + rot(vec2<f32>(0.0, 3.0 * s), sw * f), tr));
        if dt < 2.0 {
            col = over(col, mix(rig.tip_col.rgb, dark, smoothstep(-ol * 0.7, -0.2, dt) * select(1.0, 0.0, pix)), cov(dt));
        }
    }

    // Ears: small and round at the back of the skull.
    let ear_x = -yaw * f * sr * 0.55;
    for (var e = 0; e < 2; e++) {
        let side = f32(e) * 2.0 - 1.0;
        let ex = ear_x + side * sr * 0.5 * (1.0 - abs(yaw));
        if e == 0 || abs(yaw) < 0.7 {
            let ec = sk + vec2<f32>(ex, -sr * 0.9);
            let de = sd_ellipse(rot(p - ec, -0.4 * side * (1.0 - abs(yaw)) + 0.3 * yaw * f), vec2<f32>(0.0), vec2<f32>(5.5 * s, 10.0 * s));
            if de < 2.0 {
                col = over(col, mix(coat * 0.9, dark, smoothstep(-ol, -0.3, de)), cov(de));
            }
        }
    }

    // Eyes: droopy, heavy-lidded, long lashes. One in profile, two when it looks at you.
    let er = rig.eye.z;
    let lid = max(rig.misc.x, rig.misc.z);
    for (var e = 0; e < 2; e++) {
        let side = f32(e) * 2.0 - 1.0;
        let vis = select(1.0, 1.0 - smoothstep(0.35, 0.75, abs(yaw)), e == 1);
        if vis < 0.02 {
            continue;
        }
        let base = sk + vec2<f32>(f * yaw * sr * 0.42, -sr * 0.28);
        let ec = base + vec2<f32>(side * sr * 0.42 * (1.0 - abs(yaw)), 0.0);
        let dey = sd_ellipse(p, ec, vec2<f32>(er, er * 0.8));
        if styled_eyes() {
            // Pixel style: whole blocks, a dark heavy lid over the top row, the pupil below it
            // toward the nose; shut, a dark line.
            if vis > 0.5 {
                let look = vec2<f32>(rig.eye.w + f * 0.5 * abs(yaw), 1.0);
                let e = px_eye(p, ec, er, look, vec3<f32>(0.92, 0.88, 0.8), vec3<f32>(0.12, 0.07, 0.04), max(lid, 0.35), dark);
                col = select(col, e, e.a > 0.0);
            }
        } else if dey < 6.0 * s {
            var o = col;
            o = over(o, dark, cov(dey - 1.0) * vis);
            o = over(o, vec3<f32>(0.92, 0.88, 0.8), cov(dey) * vis);
            let pc = ec + vec2<f32>(rig.eye.w, 1.0 * s);
            o = over(o, vec3<f32>(0.12, 0.07, 0.04), cov(max(sd_circle(p, pc, er * 0.62), dey)) * vis);
            o = over(o, vec3<f32>(0.95), cov(max(sd_circle(p, pc + vec2<f32>(-er * 0.25, -er * 0.25), er * 0.18), dey)) * vis);
            // Heavy upper lid down to `lid`, tilted down toward the nose when it judges you
            // (eye.x).
            let inner = select(-side, select(-1.0, 1.0, hx >= 0.0), abs(yaw) > 0.5);
            let ly0 = ec.y - er * 0.8 + 1.6 * er * lid;
            let lyp = ly0 + rig.eye.x * (p.x - ec.x) * inner;
            o = over(o, coat * 0.88, cov(max(dey - 1.0, p.y - lyp)) * vis);
            let edge = max(abs(p.y - lyp) - 1.2 * s, dey - 1.0);
            o = over(o, dark, cov(edge) * vis);
            let ly = ly0;
            // Long lashes from the lid edge, curling down and out.
            for (var k = 0; k < 4; k++) {
                let u = (f32(k) - 1.5) / 1.5;
                let xw = sqrt(max(1.0 - pow((ly - ec.y) / (er * 0.8), 2.0), 0.0)) * er;
                let a0 = vec2<f32>(ec.x + u * xw * 0.9, ly);
                let tipd = vec2<f32>(u * 0.6 + f * yaw * 0.5, 0.75 - 0.25 * lid);
                let dl = sd_cone(p, a0, a0 + normalize(tipd) * 12.0 * s, 1.5 * s, 0.6 * s);
                o = over(o, dark, cov(dl) * vis);
            }
            col = o;
        }
    }

    // Contented notes.
    let ne = rig.ear;
    if ne.z > 0.01 {
        let dn = camel_note(p, ne.xy, s);
        col = over(col, rig.tip_col.rgb, cov(dn) * ne.z);
        col = over(col, dark, cov(abs(dn) - 0.6) * ne.z * 0.6 * select(1.0, 0.0, pix));
    }
    if rig.trunk[8].z > 0.01 {
        let dn = camel_note(p, rig.trunk[7].zw, s);
        col = over(col, rig.tip_col.rgb, cov(dn) * rig.trunk[8].z);
        col = over(col, dark, cov(abs(dn) - 0.6) * rig.trunk[8].z * 0.6 * select(1.0, 0.0, pix));
    }
    return col;
}
