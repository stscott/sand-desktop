// The ostrich's drawing (appended to render.wgsl; called by the generated fs_creature dispatch).
// Rig fields: body ellipse, misc = (body tilt, facing, blink, outline), ear = white wing plume
// ellipse, tail = (base xy, plume angle, fluff scale), head = (xy, r, fright), cheek = beak
// (base xy, tip xy), eye = (xy, r, _), tusk = (look dx, dy, tail quiver, head facing -1..1),
// trunk[i].xyz = neck joints (xy, radius); trunk[0..2].w = sweat drop (x, y, alpha),
// trunk[3].w = beak open, trunk[4].w = leg blur; legs[0] = far (hip, knee), legs[1] = far
// (foot, toe), legs[2], legs[3] near; leg_r = (thigh r, shin r, foot r, blur radius);
// mouth = burial clip (x, sand line y, width, on). Colours: body black plumage, dark outline,
// ear = pink-grey skin, tip = white plumes. The sand pile on its head is particles.

fn ost_buried(p: vec2<f32>) -> bool {
    let m = rig.mouth;
    if m.w < 0.5 {
        return false;
    }
    let dx = (p.x - m.x) / m.z;
    return p.y > m.y + 10.0 * (rig.body.z / 90.0) * min(dx * dx, 1.5);
}

// A fluffy ellipse: the outline scalloped into feather tufts.
fn ost_fluff(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>, n: f32, amp: f32, ph: f32) -> f32 {
    let d = sd_ellipse(p, c, r);
    let a = atan2((p.y - c.y) / r.y, (p.x - c.x) / r.x);
    return d - amp * (0.55 + 0.45 * abs(sin(a * n * 0.5 + ph))) * ripple_w(d, 2.0 * amp + 4.0);
}

fn ost_leg(p: vec2<f32>, a: vec4<f32>, b: vec4<f32>) -> f32 {
    let lr = rig.leg_r;
    var d = sd_cone(p, a.xy, a.zw, lr.x, lr.y * 1.25);
    d = smin(d, sd_cone(p, a.zw, b.xy, lr.y * 1.3, lr.y), 3.0);
    d = min(d, sd_circle(p, a.zw, lr.y * 1.45));
    d = smin(d, sd_cone(p, b.xy, b.zw, lr.z, lr.z * 0.55), 4.0);
    return d;
}

fn fs_ostrich(p: vec2<f32>) -> vec4<f32> {
    let s = rig.body.z / 90.0;
    let f = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let black = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let skin = rig.ear_col.rgb;
    let white = rig.tip_col.rgb;
    let ol = rig.misc.w;
    // Pixel style: fine wrinkles, feather tufts and wing lines are left out (they speckle).
    let pix = pixel_style();
    var col = vec4<f32>(0.0);
    let blur = rig.trunk[4].w;

    // Leg blur while it bolts: a fan of ghost legs sweeping under the body, and speed lines.
    if blur > 0.01 {
        let hip = rig.legs[2].xy;
        let ll = rig.leg_r.w * 2.0;
        let ph = rig.trunk[5].w;
        for (var k = 0; k < 7; k++) {
            let a = (f32(k) - 3.0) * 0.32 + 0.12 * sin(ph * 6.2832 + f32(k) * 1.7);
            let dir = rot(vec2<f32>(0.0, 1.0), a);
            let foot = hip + dir * ll * (0.95 - 0.04 * abs(f32(k) - 3.0));
            let dg = sd_cone(p, hip, foot, rig.leg_r.y * 1.4, rig.leg_r.y);
            col = over(col, skin * 0.85, cov(dg) * blur * 0.22);
        }
        for (var k = 0; k < 4; k++) {
            let y = rig.body.y + (f32(k) - 1.0) * 26.0 * s + 4.0 * s * f32(k % 2);
            let x0 = rig.body.x - f * (rig.body.z + 40.0 * s + 22.0 * s * f32(k % 3));
            let x1 = x0 - f * (110.0 + 40.0 * f32(k % 2)) * s;
            let dsl = sd_cone(p, vec2<f32>(x0, y), vec2<f32>(x1, y), 2.6 * s, 0.6 * s);
            col = over(col, white * 0.8, cov(dsl) * blur * 0.6);
        }
    }

    // Far leg, in shadow.
    let lfa = 1.0 - 0.6 * blur;
    let dfl = ost_leg(p, rig.legs[0], rig.legs[1]);
    if dfl < 2.0 {
        col = over(col, mix(skin * 0.7, dark, smoothstep(-ol, -0.3, dfl)), cov(dfl) * lfa);
    }

    // Tail plumes: a fan of white feathers off the rump, trembling.
    let tq = rig.tusk.z;
    for (var i = 0; i < 5; i++) {
        let fi = f32(i) - 2.0;
        let a = rig.tail.z + f * fi * 0.28 * rig.tail.w + f * sin(f32(i) * 2.3 + rig.misc.x * 40.0) * 0.0;
        let dir = rot(vec2<f32>(-f, 0.0), a);
        let ln = (52.0 + 10.0 * (2.0 - abs(fi))) * s * rig.tail.w;
        let c = rig.tail.xy + dir * ln * 0.55;
        let q = rot(p - c, -atan2(dir.y, dir.x));
        let wv = sin(q.x / (5.0 * s) + f32(i)) * 2.5 * s * (0.4 + tq);
        let dt = ost_fluff(vec2<f32>(q.x, q.y + wv), vec2<f32>(0.0), vec2<f32>(ln * 0.6, 15.0 * s * rig.tail.w), 10.0, 4.0 * s, f32(i));
        if dt < 2.0 {
            var c2 = white * (0.92 + 0.08 * fi / 2.0);
            c2 *= 1.0 - 0.18 * (1.0 - smoothstep(0.0, 2.0 * s, abs(q.y)));
            c2 = mix(c2, white * 0.55, smoothstep(-ol, -0.3, dt));
            col = over(col, c2, cov(dt));
        }
    }

    // Neck (and head) behind the beak; clipped where it is in the sand.
    let buried = ost_buried(p);
    var dn = 1e5;
    for (var i = 0; i < 11; i++) {
        let a = rig.trunk[i];
        let b = rig.trunk[i + 1];
        dn = min(dn, sd_cone(p, a.xy, b.xy, a.z, b.z));
    }
    let dh = sd_circle(p, rig.head.xy, rig.head.z);
    let dnh = smin(dn, dh, 10.0 * s);
    if dnh < 2.0 && !buried {
        var c = skin;
        // A darker stripe down the back of the neck, fine wrinkles.
        c *= 0.95 + 0.05 * select(sin(p.y / (3.0 * s)), 1.0, pix);
        c *= 1.0 - 0.12 * smoothstep(-12.0 * s, 0.0, dnh);
        c = mix(c, dark * 0.9 + skin * 0.2, smoothstep(-ol, -0.3, dnh));
        col = over(col, c, cov(dnh));
    }

    // Body: black plumage, fluffy outline, a sheen.
    let db = ost_fluff(p, rig.body.xy, rig.body.zw, 18.0, 6.0 * s, rig.misc.x * 6.0);
    if db < 2.0 {
        var c = black;
        let top = rig.body.y - rig.body.w;
        let k = clamp((p.y - top) / (rig.body.w * 2.2), 0.0, 1.0);
        c *= 1.5 - 0.7 * k;
        let hl = sd_ellipse(p, rig.body.xy + vec2<f32>(0.15 * rig.body.z * f, -0.55 * rig.body.w), vec2<f32>(0.5 * rig.body.z, 0.16 * rig.body.w));
        c = mix(c, c + vec3<f32>(0.16), (1.0 - smoothstep(-10.0 * s, 10.0 * s, hl)) * 0.7);
        // Feather tufts: short arcs.
        let fq = (p - rig.body.xy) / (14.0 * s);
        let tuft = abs(fract(fq.x + 0.5 * floor(fq.y)) - 0.5) + abs(fract(fq.y) - 0.5);
        c *= 0.88 + 0.24 * select(smoothstep(0.2, 0.7, tuft), 0.6, pix);
        c = mix(c, dark, smoothstep(-ol, -0.3, db));
        col = over(col, c, cov(db));
    }

    // Wing: a black folded wing on the side ending in white plumes drooping back.
    let wq = rot(p - rig.ear.xy, -rig.misc.x - 0.15 * f);
    let dw = ost_fluff(wq, vec2<f32>(0.0), rig.ear.zw, 12.0, 5.0 * s, 1.0);
    let dw2 = ost_fluff(wq, vec2<f32>(-f * rig.ear.z * 0.75, rig.ear.w * 0.35), rig.ear.zw * vec2<f32>(0.55, 0.6), 8.0, 6.0 * s, 2.0);
    let dwing = min(dw, dw2);
    if dwing < 2.0 {
        let back = smoothstep(0.05, 0.6, -wq.x * f / rig.ear.z);
        var c = mix(black * 1.9 + vec3<f32>(0.03), white, back);
        c *= 1.0 - 0.15 * clamp(wq.y / rig.ear.w, 0.0, 1.0);
        let lines = abs(fract((wq.x * f + wq.y * 0.6) / (11.0 * s)) - 0.5);
        c *= 1.0 - 0.2 * (1.0 - smoothstep(0.05, 0.2, lines)) * select(1.0, 0.0, pix);
        c = mix(c, mix(dark, white * 0.55, back), smoothstep(-ol, -0.3, dwing));
        col = over(col, c, cov(dwing));
    }

    // Near leg: bare pink-grey thigh, long shin, a knobbly joint, big toes.
    let dl = ost_leg(p, rig.legs[2], rig.legs[3]);
    if dl < 2.0 {
        var c = skin;
        c *= 1.0 - 0.14 * smoothstep(-8.0 * s, 0.0, dl);
        c = mix(c, dark * 0.8 + skin * 0.2, smoothstep(-ol, -0.3, dl));
        col = over(col, c, cov(dl) * lfa);
    }

    // Head on top: skin, beak, big lashy eye.
    if !buried {
        if dh < 2.0 {
            var c = skin * 1.04;
            c *= 1.0 - 0.15 * smoothstep(-8.0 * s, 0.0, dh);
            c = mix(c, dark * 0.9 + skin * 0.2, smoothstep(-ol, -0.3, dh));
            col = over(col, c, cov(dh));
        }
        // Little head fuzz.
        let hd = select(-1.0, 1.0, rig.tusk.w >= 0.0);
        for (var i = 0; i < 3; i++) {
            let fi = f32(i);
            let a = rig.head.xy + vec2<f32>((-6.0 + fi * 6.0) * s * hd, -rig.head.z + 2.0 * s);
            let b = a + vec2<f32>((-6.0 + fi * 4.0) * s * hd, -10.0 * s);
            let dz = sd_cone(p, a, b, 1.6 * s, 0.8 * s);
            col = over(col, dark * 1.5 + skin * 0.2, cov(dz));
        }
        // Beak: a flat wedge; opens (upper and lower halves) for eep and the sneeze.
        let bb = rig.cheek.xy;
        let bt = rig.cheek.zw;
        let open = rig.trunk[3].w;
        let ax = bt - bb;
        let nrm = normalize(vec2<f32>(-ax.y, ax.x) * hd + vec2<f32>(1e-4));
        let gap = open * 9.0 * s;
        let du = sd_cone(p, bb - nrm * 4.0 * s, bt - nrm * gap, 9.0 * s, 2.5 * s);
        let dlw = sd_cone(p, bb + nrm * 4.0 * s, bt + nrm * gap * 0.6, 7.0 * s, 2.0 * s);
        if open > 0.02 {
            let dm = sd_cone(p, bb, (bt + bb) * 0.5 + (bt - bb) * 0.3, 6.0 * s * open, 2.0 * s);
            col = over(col, vec3<f32>(0.4, 0.12, 0.14), cov(dm));
        }
        let dbk = min(du, dlw);
        if dbk < 2.0 {
            var c = mix(skin, vec3<f32>(0.95, 0.78, 0.55), 0.55);
            c = mix(c, dark, smoothstep(-ol, -0.3, dbk));
            col = over(col, c, cov(dbk));
        }
        // Mouth line and nostril.
        let lm = abs(dot(p - bb, nrm)) - 0.9 * s;
        let along = dot(p - bb, normalize(ax));
        if open < 0.02 && along > 0.0 && along < length(ax) * 0.92 {
            col = over(col, dark, cov(max(lm, dbk + 1.0)));
        }
        col = over(col, dark, cov(sd_circle(p, bb + ax * 0.45 - nrm * 4.0 * s, 1.6 * s)));

        // Eye: huge, with lashes; pupils shrink in fright.
        let e = rig.eye;
        let er = e.z * (1.0 + 0.25 * rig.head.w);
        let blink = rig.misc.z;
        let ry = max(er * (1.0 - 0.95 * blink), 0.6);
        let dey = sd_ellipse(p, e.xy, vec2<f32>(er * 0.92, ry));
        if styled_eyes() {
            // Pixel style: a block-grid eye, the pupil following its gaze.
            let look = rig.tusk.xy / max(0.25 * er, 1e-3);
            let ep = px_eye(p, e.xy, er, look, vec3<f32>(0.98, 0.97, 0.95), vec3<f32>(0.03), blink, skin * 0.8);
            col = select(col, ep, ep.a > 0.0);
        } else if dey < 2.0 {
            col = over(col, vec3<f32>(0.98, 0.97, 0.95), cov(dey));
            let pr = er * (0.55 - 0.3 * rig.head.w);
            let pc = e.xy + rig.tusk.xy * (1.0 + rig.head.w * 0.5);
            col = over(col, vec3<f32>(0.25, 0.16, 0.1), cov(max(sd_circle(p, pc, pr * 1.25), dey)));
            col = over(col, vec3<f32>(0.03), cov(max(sd_circle(p, pc, pr * 0.8), dey)));
            col = over(col, vec3<f32>(1.0), cov(max(sd_circle(p, pc + vec2<f32>(-0.3, -0.4) * pr, pr * 0.32), dey)) * (1.0 - blink));
            col = over(col, dark, cov(abs(dey) - 1.2 * s));
        }
        // Lashes on the upper lid, sweeping up and back.
        let lid = e.xy + vec2<f32>(0.0, -ry);
        for (var i = 0; i < 3; i++) {
            let fi = f32(i);
            let a0 = e.xy + rot(vec2<f32>(0.0, -ry), (fi - 0.6) * 0.55 * -hd);
            let dir = rot(vec2<f32>(0.0, -1.0), (0.2 + fi * 0.45) * -hd);
            let dlash = sd_cone(p, a0, a0 + dir * 9.0 * s, 1.5 * s, 0.6 * s);
            col = over(col, dark, cov(dlash));
        }
        let _l = lid;
    }

    // Sweat drop.
    let swa = rig.trunk[2].w;
    if swa > 0.01 {
        let sp = vec2<f32>(rig.trunk[0].w, rig.trunk[1].w);
        let dd = smin(sd_circle(p, sp, 4.5 * s), sd_cone(p, sp, sp + vec2<f32>(0.0, -9.0 * s), 3.0 * s, 0.3 * s), 2.0 * s);
        col = over(col, vec3<f32>(0.55, 0.8, 1.0), cov(dd) * swa);
        col = over(col, vec3<f32>(1.0), cov(sd_circle(p, sp + vec2<f32>(-1.4, -1.2) * s, 1.3 * s)) * swa);
    }
    return col;
}
