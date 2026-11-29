// The pug's drawing (appended to render.wgsl; called by the generated fs_creature dispatch).
// Rig fields: body, head, cheek = muzzle (w: nose twitch), ear, misc = (ear angle, facing,
// blink, outline), eye, tusk = (look dx, dy, happy, tongue), legs, tail = (base xy, wag
// angle, curl radius), mouth, trunk[11] = tongue tip (xy, width); colours: body fawn, dark
// mask, ear = tongue pink. Hearts are shared emote particles, not drawn here.
fn fs_pug(p: vec2<f32>) -> vec4<f32> {
    let s = rig.body.z / 80.0;
    let f = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let fawn = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let ol = rig.misc.w;
    var col = vec4<f32>(0.0);
    let lr = rig.leg_r;

    // Far legs, in shadow.
    let dfar = min(
        sd_leg(p, 0u, lr.x, lr.y),
        sd_leg(p, 1u, lr.x, lr.y),
    );
    if dfar < 2.0 {
        col = over(col, mix(fawn * 0.74, dark, smoothstep(-ol, -0.3, dfar)), cov(dfar));
    }

    // Curly tail: a fat ring on the rump with a darker swirl line.
    let tr = rig.tail.w;
    let tc = rig.tail.xy + rot(vec2<f32>(0.0, -tr), rig.tail.z);
    let dtl = abs(length(p - tc) - tr * 0.7) - tr * 0.38;
    if dtl < 2.0 {
        var c = fawn * 1.04;
        c *= 1.0 - 0.25 * (1.0 - smoothstep(0.0, 1.6 * s, abs(length(p - tc) - tr * 0.45)));
        c = mix(c, dark * 0.9, smoothstep(-ol, -0.3, dtl));
        col = over(col, c, cov(dtl));
    }

    // Body, head, muzzle and near legs, smoothly joined.
    let mz = rig.cheek;
    // Body pitched nose-down while eating (trunk[0].x), head features through the head pitch
    // (trunk[0].y): shapes are evaluated in their unrotated frames.
    let pb = rig.body.xy + rot(p - rig.body.xy, -rig.trunk[0].x);
    let hq = rig.head.xy + rot(p - rig.head.xy, -rig.trunk[0].y);
    let eu = rig.head.xy + rot(rig.eye.xy - rig.head.xy, -rig.trunk[0].y);
    let mu = rig.head.xy + rot(mz.xy - rig.head.xy, -rig.trunk[0].y);
    var d = sd_ellipse(pb, rig.body.xy, rig.body.zw);
    d = smin(d, sd_circle(p, rig.head.xy, rig.head.z), rig.head.w);
    d = smin(d, sd_circle(p, mz.xy, mz.z), 6.0 * s);
    let dl = min(
        sd_leg(p, 2u, lr.x, lr.y),
        sd_leg(p, 3u, lr.x, lr.y),
    );
    d = smin(d, dl, 8.0 * s);
    if d < 2.0 {
        var c = fawn;
        // Lit from above; a creamier belly.
        let top = rig.body.y - rig.body.w;
        let k = clamp((p.y - top) / (rig.body.w * 2.4), 0.0, 1.0);
        c *= 1.1 - 0.22 * k;
        let belly = 1.0 - smoothstep(-10.0 * s, 16.0 * s, sd_ellipse(pb, rig.body.xy + vec2<f32>(0.0, 0.62 * rig.body.w), vec2<f32>(0.6 * rig.body.z, 0.3 * rig.body.w)));
        c = mix(c, min(fawn * 1.18 + vec3<f32>(0.06), vec3<f32>(1.0)), belly * 0.5);
        // Sheen along the back.
        let hl = sd_ellipse(pb, rig.body.xy + vec2<f32>(-0.1 * rig.body.z * f, -0.6 * rig.body.w), vec2<f32>(0.55 * rig.body.z, 0.18 * rig.body.w));
        c = mix(c, c * 1.15, (1.0 - smoothstep(-12.0 * s, 10.0 * s, hl)) * 0.6);
        // Forehead wrinkles: two arcs over the eye, and one over the nose bridge (pixel style:
        // hard arcs one block wide).
        let pix = pixel_style();
        let ac = eu + vec2<f32>(-2.0 * s * f, 28.0 * s);
        let in_brow = step(hq.y, eu.y - 14.0 * s) * step(abs(hq.x - eu.x - 2.0 * s * f), 24.0 * s);
        for (var i = 0; i < 2; i++) {
            let wr = (40.0 + 8.0 * f32(i)) * s;
            let a = abs(length(hq - ac) - wr);
            c *= 1.0 - 0.45 * in_brow * select(1.0 - smoothstep(0.4 * s, 1.6 * s, a), step(a, 0.5 * px_block()), pix);
        }
        let bc = mu + vec2<f32>(-4.0 * s * f, 6.0 * s);
        let in_bridge = step(hq.y, mu.y - 0.55 * mz.z);
        let ab = abs(length(hq - bc) - (mz.z + 6.0 * s));
        c *= 1.0 - 0.4 * in_bridge * select(1.0 - smoothstep(0.4 * s, 1.6 * s, ab), step(ab, 0.5 * px_block()), pix);
        // Black mask: muzzle, and a patch around the eye.
        let dm = sd_circle(hq, mu + vec2<f32>(3.0 * s * f, 2.0 * s), mz.z * 1.02);
        c = mix(c, dark, 1.0 - smoothstep(-3.0 * s, 2.0 * s, dm));
        let dpe = sd_ellipse(hq, eu + vec2<f32>(1.0 * s * f, 1.0 * s), vec2<f32>(rig.eye.z * 1.75, rig.eye.z * 1.55));
        c = mix(c, dark, (1.0 - smoothstep(-3.0 * s, 3.0 * s, dpe)) * 0.9);
        // Edge shading and outline.
        c *= 1.0 - 0.12 * smoothstep(-16.0 * s, 0.0, d);
        c = mix(c, dark * 0.8, smoothstep(-ol, -0.3, d));
        col = over(col, c, cov(d));
    }

    // Nose, twitching, with a glint.
    let nc = mz.xy + rot(vec2<f32>(f * (mz.z * 0.9 + 1.5 * s * mz.w), -mz.z * 0.38), rig.trunk[0].y);
    let dn = sd_ellipse(p, nc, vec2<f32>(7.0 * s, 5.5 * s));
    if dn < 2.0 {
        col = over(col, vec3<f32>(0.04, 0.03, 0.03), cov(dn));
        col = over(col, vec3<f32>(0.55), cov(sd_circle(p, nc + vec2<f32>(-1.5 * s * f, -2.0 * s), 1.6 * s)) * 0.8);
    }

    // Mouth (open while eating or panting).
    if rig.mouth.w > 0.02 {
        let dmo = sd_ellipse(p, rig.mouth.xy, vec2<f32>(rig.mouth.z * 1.2, rig.mouth.z * 0.8 * rig.mouth.w + 0.5));
        col = over(col, vec3<f32>(0.3, 0.08, 0.1), cov(dmo));
    }
    // Tongue: licking down to the sand, or lolling out.
    let tg = rig.trunk[11];
    if rig.tusk.w > 0.02 {
        let dtg = sd_cone(p, rig.mouth.xy, tg.xy, tg.z * 0.8, tg.z);
        if dtg < 2.0 {
            var c = rig.ear_col.rgb;
            let ab = tg.xy - rig.mouth.xy;
            let t = clamp(dot(p - rig.mouth.xy, ab) / max(dot(ab, ab), 1e-3), 0.0, 1.0);
            let mid = abs(dot(p - rig.mouth.xy - ab * t, normalize(vec2<f32>(-ab.y, ab.x) + vec2<f32>(1e-4))));
            c *= 1.0 - 0.25 * (1.0 - smoothstep(0.3 * s, 1.4 * s, mid)) * step(0.2, t);
            c = mix(c, c * 0.6, smoothstep(-1.2, -0.2, dtg));
            col = over(col, c, cov(dtg));
        }
    }

    // Ear: a black folded button ear.
    let q = rot(p - rig.ear.xy, -rig.misc.x);
    let de = sd_ellipse(q, vec2<f32>(0.0), rig.ear.zw);
    if de < 2.0 {
        var c = dark * (1.3 - 0.4 * clamp(q.y / rig.ear.w * 0.5 + 0.5, 0.0, 1.0));
        c = mix(c, dark * 0.6, smoothstep(-ol, -0.3, de));
        col = over(col, c, cov(de));
    }

    // Eye: big and shiny, looking at the pointer; ^ when happy; it blinks.
    let er = rig.eye.z;
    if rig.tusk.z > 0.5 {
        let ac = rig.eye.xy + vec2<f32>(0.0, er * 0.6);
        let da = abs(length(p - ac) - er * 0.9) - 1.5 * s;
        let upper = step(p.y, rig.eye.y + er * 0.15);
        col = over(col, vec3<f32>(0.04, 0.03, 0.03), cov(da) * upper);
    } else {
        let ry = max(er * (1.0 - 0.92 * rig.misc.z), 0.7);
        let dey = sd_ellipse(p, rig.eye.xy, vec2<f32>(er, ry));
        if styled_eyes() && !pixel_style() {
            let e = px_eye(p, rig.eye.xy, er, rig.tusk.xy, vec3<f32>(0.22, 0.13, 0.08), vec3<f32>(0.03, 0.02, 0.02), rig.misc.z, rig.body_col.rgb * 0.8);
            col = select(col, e, e.a > 0.0);
        } else if dey < 2.0 {
            col = over(col, vec3<f32>(0.22, 0.13, 0.08), cov(dey));
            let pc = rig.eye.xy + rig.tusk.xy;
            col = over(col, vec3<f32>(0.03, 0.02, 0.02), cov(max(sd_circle(p, pc, er * 0.66), dey)));
            let open = 1.0 - rig.misc.z;
            col = over(col, vec3<f32>(0.97), cov(sd_circle(p, rig.eye.xy + vec2<f32>(-0.32 * er * f, -0.36 * er), er * 0.34)) * open);
            col = over(col, vec3<f32>(0.9), cov(sd_circle(p, rig.eye.xy + vec2<f32>(0.34 * er * f, 0.34 * er), er * 0.13)) * open);
        }
    }
    return col;
}
