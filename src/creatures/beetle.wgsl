// The dung beetle's drawing (appended to render.wgsl; called by the generated fs_creature
// dispatch). Rig fields: body = (centre xy, pitch, scale), misc = (facing incl. turn squash,
// y squash, antenna droop, outline px), eye = (look dx, dy, lid, mode: 0 normal, 1 straining
// >, 2 dizzy, 3 wide), ear = (antenna wiggle, time), legs[0..4] + tail + mouth = (knee xy,
// foot xy) in local units for legs far front, far mid, far back, near front, near mid, near
// back; head = ball (centre xy, radius, rotation) in pixels, cheek = (colour count, ball y
// squash); trunk = 48 grain values (bit-cast) for the ball texture. Colours: body = shell
// black-green, dark = outline/underside, ear = green sheen, tip = violet edge sheen.
//
// The beetle is drawn in its local frame: right-facing, head at +x, y down, origin at the
// body centre, before scaling. HIPS must match HIPS in beetle.rs.

fn bt_hip(i: i32) -> vec2<f32> {
    var h = array<vec2<f32>, 6>(
        vec2<f32>(23.0, 7.0), vec2<f32>(9.0, 9.0), vec2<f32>(-7.0, 9.0),
        vec2<f32>(20.0, 10.0), vec2<f32>(6.0, 12.0), vec2<f32>(-10.0, 12.0),
    );
    return h[i];
}

fn bt_leg_kf(i: i32) -> vec4<f32> {
    switch i {
        case 0: { return rig.legs[0]; }
        case 1: { return rig.legs[1]; }
        case 2: { return rig.legs[2]; }
        case 3: { return rig.legs[3]; }
        case 4: { return rig.tail; }
        default: { return rig.mouth; }
    }
}

// A jointed leg: femur and tibia; front legs get the toothed digging tibia.
fn bt_leg(l: vec2<f32>, i: i32) -> f32 {
    let kf = bt_leg_kf(i);
    let hip = bt_hip(i);
    var d = sd_cone(l, hip, kf.xy, 4.4, 3.4);
    d = min(d, sd_cone(l, kf.xy, kf.zw, 3.3, 1.7));
    if i == 0 || i == 3 {
        // Teeth along the outer edge of the tibia.
        let ab = kf.zw - kf.xy;
        let n = normalize(vec2<f32>(ab.y, -ab.x) + vec2<f32>(1e-4));
        for (var k = 1; k <= 3; k++) {
            let t = f32(k) / 4.0;
            d = min(d, sd_circle(l, kf.xy + ab * t + n * 2.2, 1.3));
        }
    }
    return d;
}

fn bt_ball(p: vec2<f32>) -> vec4<f32> {
    let b = rig.head;
    if b.z <= 0.0 {
        return vec4<f32>(0.0);
    }
    let sq = rig.cheek.y;
    let c = b.xy + vec2<f32>(0.0, b.z * (1.0 - sq));
    let rr = vec2<f32>(b.z * (2.0 - sq), b.z * sq);
    let d = sd_ellipse(p, c, rr);
    if d > 1.5 {
        return vec4<f32>(0.0);
    }
    let q0 = (p - c) / rr;
    // Texture: its grains, cell-sized, turning with the ball.
    let q = rot(p - c, -b.w);
    let cs = max(u.cell, 1.5);
    let cc = vec2<i32>(floor(q / cs));
    let h = hash(u32(cc.x + 4096) * 7919u + u32(cc.y + 4096));
    let n = max(u32(rig.cheek.x), 1u);
    let i = h % n;
    var col = grain_colour(bitcast<u32>(rig.trunk[i / 4u][i % 4u]));
    if rig.cheek.x < 0.5 {
        col = mix(u.brown.rgb, u.yellow.rgb, 0.5);
    }
    col *= 0.9 + 0.2 * f32((h >> 12u) & 255u) / 255.0;
    // Rolled round a poop (cheek.z = its radius, w = nuggets): at first the nuggets show
    // through the sand (poop_draw from cat.wgsl), then only a brown patch peeks out as it turns.
    let core = rig.cheek.z;
    if core > 0.0 {
        let reveal = clamp(1.0 - (b.z - core) / (1.6 * core), 0.0, 1.0);
        let speck = f32((h >> 20u) & 255u) / 255.0;
        if reveal > 0.0 {
            let up = core / 13.0;
            let qp = q / up + vec2<f32>(-2.0, -9.0);
            let a = reveal * select(0.55, 1.0, speck > 0.15 + 0.6 * (1.0 - reveal));
            col = poop_draw(vec4<f32>(col, 1.0), qp, u32(rig.cheek.w), up, a).rgb;
        }
        let pd = length(q - vec2<f32>(0.5 * b.z, 0.0)) - 0.24 * b.z;
        let spot = (1.0 - smoothstep(-2.0, 1.0, pd)) * (1.0 - reveal) * step(0.3, speck);
        col = mix(col, vec3<f32>(0.4, 0.24, 0.11) * (0.85 + 0.3 * speck), spot);
    }
    // Round and matte: lit from the upper left, darker toward the rim.
    let z = sqrt(max(1.0 - dot(q0, q0), 0.0));
    let lam = clamp(dot(vec3<f32>(q0.x, q0.y, z), normalize(vec3<f32>(-0.45, -0.65, 0.6))), 0.0, 1.0);
    col *= 0.42 + 0.7 * lam;
    col = mix(col, col * 0.45, smoothstep(-1.6, -0.2, d));
    return over(vec4<f32>(0.0), col, cov(d));
}

fn fs_beetle(p: vec2<f32>) -> vec4<f32> {
    let s = rig.body.w;
    let fs = rig.misc.x;
    let sg = select(-1.0, 1.0, fs >= 0.0);
    let q = rot((p - rig.body.xy) / s, -sg * rig.body.z);
    let l = vec2<f32>(q.x / fs, q.y / rig.misc.y);
    let px = s * min(abs(fs), rig.misc.y);
    // Pixel style: no drawn rims (the pixel pass outlines the silhouette).
    let pix = pixel_style();
    let ol = select(rig.misc.w, 0.3, pix) / px;
    let shell = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let sheen = rig.ear_col.rgb;
    let edge = rig.tip_col.rgb;

    var col = bt_ball(p);

    // Far legs, in shadow.
    var dfar = bt_leg(l, 0);
    dfar = min(dfar, bt_leg(l, 1));
    dfar = min(dfar, bt_leg(l, 2));
    if dfar * px < 2.0 {
        col = over(col, mix(shell * 0.7, dark, smoothstep(-ol, -0.2 / px, dfar)), cov(dfar * px));
    }

    // Antennae: a stalk and a three-leafed club; they droop when it's tired.
    let base = vec2<f32>(37.0, 1.0);
    let aa = -0.75 + rig.misc.z * 1.5 + rig.ear.x;
    let tip = base + rot(vec2<f32>(12.0, 0.0), aa);
    // Pixel style: the stalk exactly a block thick, a lighter brown so it reads on the dark.
    let ar = select(vec2<f32>(1.1, 0.9), vec2<f32>(0.45 * px_block() / px), pix);
    var dan = sd_cone(l, base, tip, ar.x, ar.y);
    let ad = rot(vec2<f32>(1.0, 0.0), aa);
    let an = vec2<f32>(-ad.y, ad.x);
    for (var k = -1; k <= 1; k++) {
        let lc = tip + ad * 3.2 + an * f32(k) * 1.9;
        dan = min(dan, sd_ellipse(l, lc, vec2<f32>(3.4, 1.3)));
    }
    if dan * px < 2.0 {
        let ac = select(vec3<f32>(0.33, 0.2, 0.1), vec3<f32>(0.5, 0.33, 0.17), pix);
        col = over(col, mix(ac, dark, smoothstep(-ol, -0.2 / px, dan)), cov(dan * px));
    }

    // Body: domed wing cases, the thorax shield, the head and its toothed shovel.
    let ec = vec2<f32>(-8.0, -4.0);
    let er = vec2<f32>(29.0, 19.0);
    let de = max(sd_ellipse(l, ec, er), l.y - 9.0);
    let pc = vec2<f32>(17.0, -2.0);
    let dp = sd_ellipse(l, pc, vec2<f32>(13.5, 13.0));
    let hc = vec2<f32>(31.0, 4.0);
    let dh = sd_ellipse(l, hc, vec2<f32>(10.0, 8.5));
    let cq = rot(l - vec2<f32>(38.5, 7.0), -0.3);
    var dcl = sd_ellipse(cq, vec2<f32>(0.0), vec2<f32>(10.0, 4.6));
    for (var k = 0; k < 3; k++) {
        dcl = min(dcl, sd_circle(cq, vec2<f32>(6.5 + f32(k) * 0.6, -2.5 + f32(k) * 2.4), 1.4));
    }
    let dund = sd_ellipse(l, vec2<f32>(-2.0, 7.0), vec2<f32>(30.0, 6.0));
    var d = smin(de, dp, 1.5);
    d = smin(d, dh, 2.0);
    d = smin(d, dcl, 1.5);
    d = min(d, dund);
    if d * px < 2.0 {
        var c = shell;
        let nq = (l - ec) / er;
        let pq = (l - pc) / 13.0;
        let in_el = step(de, dp);
        let nn = mix(pq, nq, in_el);
        // Metallic sheen: green over the dome, violet at the rim.
        let rim = smoothstep(0.55, 1.0, length(nn));
        let top = clamp(-nn.y, 0.0, 1.0);
        c = mix(c, sheen, (0.55 * (1.0 - rim) * top + 0.18) * 0.7);
        c = mix(c, edge * 0.6, rim * 0.35 * clamp(nn.y + 0.5, 0.0, 1.0));
        // Grooves along the wing cases, following the dome.
        let v = nq.y / sqrt(max(1.0 - nq.x * nq.x, 0.08));
        let g = abs(fract(v * 2.6 + 0.5) - 0.5);
        c *= 1.0 - 0.3 * in_el * (1.0 - smoothstep(0.04, 0.12, g)) * step(length(nq), 0.92) * step(v, 0.3) * select(1.0, 0.0, pix);
        // Seam between thorax and wing cases.
        c *= 1.0 - 0.6 * (1.0 - smoothstep(0.3, 1.2, abs(dp))) * step(0.0, de + 0.5) * step(l.y, 8.0);
        // Underside, head and shovel duller.
        let under = 1.0 - smoothstep(-0.5, 0.5, dund - min(de, dp));
        c = mix(c, dark * 1.8, under * 0.85);
        let hd = 1.0 - smoothstep(-0.5, 0.5, min(dh, dcl) - min(de, dp) + 0.5);
        c = mix(c, shell * 0.85 + sheen * 0.12, hd);
        // The shovel's rim catches the light; a seam where the head meets the shield.
        c = mix(c, sheen * 0.9 + vec3<f32>(0.1), hd * (1.0 - smoothstep(0.0, 1.4, abs(dcl + 1.0))) * 0.6);
        c *= 1.0 - 0.55 * hd * (1.0 - smoothstep(0.2, 1.0, abs(dp)));
        // Highlights: a bright glint on the dome and the shield.
        let hl = sd_ellipse(l, ec + vec2<f32>(-4.0, -11.0), vec2<f32>(11.0, 3.2));
        c = mix(c, vec3<f32>(0.85, 0.97, 0.9), (1.0 - smoothstep(-1.5, 1.0, hl)) * 0.75 * in_el);
        let hl2 = sd_circle(l, pc + vec2<f32>(-2.0, -7.0), 2.6);
        c = mix(c, vec3<f32>(0.85, 0.97, 0.9), (1.0 - smoothstep(-1.0, 0.8, hl2)) * 0.7 * (1.0 - in_el));
        c = mix(c, dark, smoothstep(-ol, -0.2 / px, d));
        col = over(col, c, cov(d * px));
    }

    // Eye: a glossy cartoon eye on the head.
    let ey = vec2<f32>(31.5, -0.5);
    let mode = rig.eye.w;
    let er0 = select(3.6, 4.4, mode > 2.5);
    let dey = sd_circle(l, ey, er0);
    if pix || (styled_eyes() && !(mode > 0.5 && mode < 1.5)) {
        // Pixel style: a block-grid eye with a whole-block pupil and glint; straining is a dark
        // >, dizzy a pupil circling the corners.
        let es = rig.body.xy + s * rot(vec2<f32>(ey.x * fs, ey.y * rig.misc.y), sg * rig.body.z);
        let lid_col = shell * 0.8 + sheen * 0.1;
        if mode > 0.5 && mode < 1.5 {
            let b = px_block();
            let n = max(3.0, round(2.0 * er0 * px / b));
            let k = floor(p / b) - round(es / b - 0.5 * n);
            let kx = select(k.x, n - 1.0 - k.x, sg < 0.0);
            let cy = 0.5 * (n - 1.0);
            let on = k.y >= 0.0 && k.y < n && kx == floor(cy + 0.5 - abs(k.y - cy));
            col = select(col, vec4<f32>(0.02, 0.02, 0.02, 1.0), on);
        } else {
            var look = rot(vec2<f32>(rig.eye.x * sg + 0.5 * sg, rig.eye.y), sg * rig.body.z);
            if mode > 1.5 && mode < 2.5 {
                look = rot(vec2<f32>(1.0, 0.0), rig.ear.y * 9.0);
            }
            let e = px_eye(p, es, er0 * px, look, vec3<f32>(0.95, 0.96, 0.92), vec3<f32>(0.02), rig.eye.z, lid_col);
            col = select(col, e, e.a > 0.0);
        }
    } else if dey * px < 2.0 {
        if mode > 0.5 && mode < 1.5 {
            // Squeezed shut with effort: >
            let a = abs(l.y - ey.y);
            let dch = abs((l.x - ey.x) + a * 0.9 - 1.5) - 0.7;
            let m = step(a, 2.8);
            col = over(col, vec3<f32>(0.92), cov(dey * px) * 0.25);
            col = over(col, vec3<f32>(0.0), cov(dch * px) * m);
        } else {
            col = over(col, vec3<f32>(0.95, 0.96, 0.92), cov(dey * px));
            if mode > 1.5 && mode < 2.5 {
                // Dizzy: a spinning spiral.
                let v = l - ey;
                let ang = atan2(v.y, v.x) + rig.ear.y * 9.0;
                let rr = length(v);
                let sp = abs(fract((rr - ang / 6.2832 * 1.4) / 1.4) - 0.5) * 1.4 - 0.35;
                col = over(col, vec3<f32>(0.02), cov(sp * px) * step(rr, er0 - 0.4));
            } else {
                let pr = select(2.3, 1.4, mode > 2.5);
                let pcn = ey + rig.eye.xy * (er0 - pr - 0.4);
                col = over(col, vec3<f32>(0.02), cov(sd_circle(l, pcn, pr) * px));
                col = over(col, vec3<f32>(1.0), cov(sd_circle(l, pcn + vec2<f32>(-0.7, -0.8), 0.7) * px));
            }
            // Lid closing from the top.
            let lid = rig.eye.z;
            if lid > 0.02 {
                let cut = ey.y - er0 + 2.0 * er0 * lid;
                let m = step(l.y, cut) * cov(dey * px);
                col = over(col, shell * 0.8 + sheen * 0.1, m);
            }
            col = over(col, dark, cov((abs(dey) - 0.35) * px) * 0.8);
        }
    }

    // Near legs over the body.
    var dn = bt_leg(l, 3);
    dn = min(dn, bt_leg(l, 4));
    dn = min(dn, bt_leg(l, 5));
    if dn * px < 2.0 {
        var c = shell * 1.05 + sheen * 0.05;
        c = mix(c, dark, smoothstep(-ol, -0.2 / px, dn));
        col = over(col, c, cov(dn * px));
    }
    return col;
}
