// The groundskeeper bot's drawing (appended to render.wgsl; called by the generated
// fs_creature dispatch). Rig fields (trunk[i] = xy, z, w): 0 tread centre (half-width, body
// facing), 1 body centre (tilt, tread phase), 2 head centre (face mode, face param), 3 antenna
// tip (light 0..1), 4 antenna base (xy) and bend (zw), 5 shoulder (xy) and elbow (zw), 6 hand
// (eye blink), 7 exhaust pipe (emote mode, emote phase), 8 rake handle top (r), 9 rake head
// (half-width, tine length). Colours: body paint, dark ink, ear screen glow, tip rake wood.
// Faces: 0 neutral, 1 determined, 2 scanning, 3 "...", 4 annoyed, 5 happy ^^, 6 deadpan -_-,
// 7 "?". Emotes: 1 hum note, 2 sad falling beep, 3 heart, 4 sparkle.

fn rb_box(p: vec2<f32>, c: vec2<f32>, h: vec2<f32>, r: f32, ang: f32) -> f32 {
    let q = abs(rot(p - c, -ang)) - h + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn rb_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-4), 0.0, 1.0);
    return length(p - a - ab * t) - r;
}

// A music note (a tilted head, a stem and a flag), size u, at c.
fn rb_note(p: vec2<f32>, c: vec2<f32>, u: f32) -> f32 {
    let hq = rot(p - c, 0.45);
    var d = sd_ellipse(hq, vec2<f32>(0.0), vec2<f32>(4.2 * u, 3.0 * u));
    let st = c + vec2<f32>(3.6 * u, 0.0);
    d = min(d, rb_seg(p, st, st + vec2<f32>(0.0, -15.0 * u), 0.9 * u));
    d = min(d, rb_seg(p, st + vec2<f32>(0.0, -15.0 * u), st + vec2<f32>(5.0 * u, -9.0 * u), 1.0 * u));
    return d;
}

// The screen face, in screen-local coordinates (x mirrored to the facing, y down).
fn rb_face(q: vec2<f32>, mode: i32, param: f32, s: f32) -> f32 {
    var d = 1e5;
    let le = vec2<f32>(-9.0 * s, -3.0 * s);
    let re = vec2<f32>(9.0 * s, -3.0 * s);
    switch mode {
        case 1: {
            // Determined: dots under slanted brows, a firm line.
            let sq = max(1.0 - param, 0.15);
            d = min(sd_ellipse(q, le, vec2<f32>(2.8 * s, 2.8 * s * sq)), sd_ellipse(q, re, vec2<f32>(2.8 * s, 2.8 * s * sq)));
            d = min(d, rb_seg(q, le + vec2<f32>(-4.5 * s, -6.5 * s), le + vec2<f32>(3.5 * s, -4.0 * s), 1.0 * s));
            d = min(d, rb_seg(q, re + vec2<f32>(-3.5 * s, -4.0 * s), re + vec2<f32>(4.5 * s, -6.5 * s), 1.0 * s));
            d = min(d, rb_seg(q, vec2<f32>(-6.0 * s, 8.0 * s), vec2<f32>(6.0 * s, 8.0 * s), 1.1 * s));
        }
        case 2: {
            // Scanning: a bright line sweeping down and up, faint eyes.
            let y = mix(-12.0, 12.0, 1.0 - abs(1.0 - 2.0 * fract(param * 1.5))) * s;
            d = rb_seg(q, vec2<f32>(-19.0 * s, y), vec2<f32>(19.0 * s, y), 0.9 * s);
        }
        case 3: {
            for (var k = 0; k < 3; k++) {
                if param > f32(k) {
                    d = min(d, sd_circle(q, vec2<f32>((f32(k) - 1.0) * 8.0 * s, 2.0 * s), 2.4 * s));
                }
            }
        }
        case 4: {
            // Annoyed: flat lids, a frown.
            d = min(rb_seg(q, le + vec2<f32>(-3.5 * s, 0.0), le + vec2<f32>(3.5 * s, 0.0), 1.2 * s),
                    rb_seg(q, re + vec2<f32>(-3.5 * s, 0.0), re + vec2<f32>(3.5 * s, 0.0), 1.2 * s));
            let arc = abs(length(q - vec2<f32>(0.0, 15.0 * s)) - 6.5 * s) - 1.0 * s;
            d = min(d, max(arc, q.y - 10.0 * s));
        }
        case 5: {
            // Happy: ^^ and a smile.
            for (var e = -1; e < 2; e += 2) {
                let c = vec2<f32>(f32(e) * 9.0 * s, -1.0 * s);
                let arc = abs(length(q - c) - 4.0 * s) - 1.1 * s;
                d = min(d, max(arc, q.y - c.y));
            }
            let sm = abs(length(q - vec2<f32>(0.0, 2.0 * s)) - 7.0 * s) - 1.1 * s;
            d = min(d, max(sm, 6.0 * s - q.y));
        }
        case 6: {
            // Deadpan -_- .
            d = min(rb_seg(q, le + vec2<f32>(-4.0 * s, 0.0), le + vec2<f32>(4.0 * s, 0.0), 1.2 * s),
                    rb_seg(q, re + vec2<f32>(-4.0 * s, 0.0), re + vec2<f32>(4.0 * s, 0.0), 1.2 * s));
            d = min(d, rb_seg(q, vec2<f32>(-3.5 * s, 9.0 * s), vec2<f32>(3.5 * s, 9.0 * s), 1.1 * s));
        }
        case 7: {
            // "?"
            let c = vec2<f32>(0.0, -5.0 * s);
            let arc = abs(length(q - c) - 5.5 * s) - 1.4 * s;
            d = max(arc, -max(q.x + 1.0 * s, -(q.y - c.y)));
            d = min(d, rb_seg(q, vec2<f32>(0.0, 0.5 * s), vec2<f32>(0.0, 4.5 * s), 1.4 * s));
            d = min(d, sd_circle(q, vec2<f32>(0.0, 9.5 * s), 1.6 * s));
        }
        default: {
            let sq = max(1.0 - param, 0.15);
            d = min(sd_ellipse(q, le, vec2<f32>(2.8 * s, 2.8 * s * sq)), sd_ellipse(q, re, vec2<f32>(2.8 * s, 2.8 * s * sq)));
            d = min(d, rb_seg(q, vec2<f32>(-4.0 * s, 8.0 * s), vec2<f32>(4.0 * s, 8.0 * s), 1.0 * s));
        }
    }
    return d;
}

// Pixel style: the same faces as deliberate block glyphs. k = block offset from the screen
// centre (x mirrored to the facing, y down), u = blocks per unit of s.
fn rb_face_px(k: vec2<f32>, mode: i32, param: f32, u: f32) -> bool {
    let ex = max(round(9.0 * u), 2.0);
    let ey = round(-3.0 * u);
    let my = max(round(8.0 * u), ey + 3.0);
    let ax = abs(k.x);
    let dot_eyes = ax == ex && k.y == ey;
    let dash_eyes = abs(ax - ex) <= 1.0 && k.y == ey;
    let shut = param > 0.6;
    switch mode {
        case 1: {
            // Determined: dots under brows slanting down to the middle, a wide firm mouth.
            let brow = (k.y == ey - 1.0 && ax == ex - 1.0) || (k.y == ey - 2.0 && abs(ax - ex - 0.5) == 0.5);
            return select(dot_eyes, dash_eyes, shut) || brow || (k.y == my && ax <= 2.0);
        }
        case 2: {
            // Scanning: a bright line sweeping down and up.
            let y = round(mix(-12.0, 12.0, 1.0 - abs(1.0 - 2.0 * fract(param * 1.5))) * u);
            return k.y == y;
        }
        case 3: {
            let d = max(round(8.0 * u), 2.0);
            let i = k.x / d + 1.0;
            return k.y == round(2.0 * u) && fract(k.x / d) == 0.0 && abs(k.x) <= d && param > i;
        }
        case 4: {
            // Annoyed: flat lids, a frown.
            return dash_eyes || (k.y == my && ax <= 1.0) || (k.y == my + 1.0 && ax == 2.0);
        }
        case 5: {
            // Happy: ^^ and a smile.
            let caret = (ax == ex && k.y == ey - 1.0) || (abs(ax - ex) == 1.0 && k.y == ey);
            return caret || (k.y == my && ax <= 1.0) || (k.y == my - 1.0 && ax == 2.0);
        }
        case 6: {
            // Deadpan -_- .
            return dash_eyes || (k.y == my && ax <= 1.0);
        }
        case 7: {
            // "?"
            return (k.y == -2.0 && ax <= 1.0) || (k.y == -1.0 && k.x == 1.0) || (k.y == 0.0 && k.x == 0.0)
                || (k.y == 2.0 && k.x == 0.0);
        }
        default: {
            return select(dot_eyes, dash_eyes, shut) || (k.y == my && ax <= 1.0);
        }
    }
}

fn fs_rake(p: vec2<f32>) -> vec4<f32> {
    let s = rig.trunk[0].z / 36.0;
    let f = select(-1.0, 1.0, rig.trunk[0].w >= 0.0);
    let paint = rig.body_col.rgb;
    let ink = rig.dark_col.rgb;
    let glow = rig.ear_col.rgb;
    let wood = rig.tip_col.rgb;
    let metal = vec3<f32>(0.55, 0.57, 0.6);
    // Pixel style: no drawn rims (the pixel pass outlines the silhouette); `rim` scales the
    // small parts' own dark edges away too.
    let pix = pixel_style();
    let ol = select(2.0, 0.4, pix);
    let rim = select(1.0, 0.0, pix);
    var col = vec4<f32>(0.0);

    let base = rig.trunk[0];
    let body = rig.trunk[1];
    let tilt = body.z;
    let hd = rig.trunk[2];
    let atip = rig.trunk[3];
    let abase = rig.trunk[4];
    let arm = rig.trunk[5];
    let hand = rig.trunk[6];
    let ex = rig.trunk[7];
    let top = rig.trunk[8];
    let rh = rig.trunk[9];

    // Treads: a rubber loop round three wheels, the tread blocks moving with the roll.
    // The tread unit lies along the sand (slope in atip.w); everything above rides on it.
    let sl = atip.w;
    let dtr = rb_box(p, base.xy, vec2<f32>(base.z, 12.5 * s), 12.0 * s, sl);
    if dtr < 2.0 {
        var c = vec3<f32>(0.16, 0.16, 0.18);
        // Blocks on the outside of the loop.
        let along = rot(p - base.xy, -sl).x * f / (6.0 * s) + body.w * 1.5;
        let blk = step(0.5, fract(along)) * smoothstep(-4.0 * s, -1.0 * s, dtr);
        c = mix(c, vec3<f32>(0.3, 0.3, 0.33), blk);
        c = mix(c, ink, smoothstep(-ol, -0.3, dtr));
        col = over(col, c, cov(dtr));
        for (var k = -1; k < 2; k++) {
            let wc = base.xy + rot(vec2<f32>(f32(k) * 23.0 * s, 0.0), sl);
            let dw = sd_circle(p, wc, 7.5 * s);
            let spoke = rot(p - wc, body.w * 1.2 * f);
            var cw = metal * (0.85 + 0.15 * step(0.0, spoke.x * spoke.y));
            cw = mix(cw, ink, smoothstep(-1.4, -0.3, dw));
            col = over(col, cw, cov(dw));
            col = over(col, ink, cov(sd_circle(p, wc, 1.8 * s)));
        }
    }

    // Exhaust pipe at the back.
    let dex = rb_seg(p, ex.xy + rot(vec2<f32>(0.0, 8.0 * s), tilt), ex.xy, 3.2 * s);
    if dex < 2.0 {
        col = over(col, mix(metal * 0.8, ink, smoothstep(-1.4, -0.3, dex)), cov(dex));
    }

    // Body: a rounded box of worn paint, a rivet line, a panel seam, a scuff.
    let dbd = rb_box(p, body.xy, vec2<f32>(29.0, 42.0) * s, 9.0 * s, tilt);
    if dbd < 2.0 {
        let q = rot(p - body.xy, -tilt);
        var c = paint * (1.08 - 0.22 * clamp((q.y / (42.0 * s)) * 0.5 + 0.5, 0.0, 1.0));
        // Side light.
        c *= 1.0 + 0.08 * (q.x * f / (29.0 * s));
        // Panel seam and a small vent (pixel style: a one-block seam, two block-high slats).
        let sy = abs(q.y - 6.0 * s);
        c = mix(c, c * 0.72, select(1.0 - smoothstep(0.5 * s, 1.3 * s, sy), step(sy, 0.5 * px_block()), pix));
        let vh = select(1.0 * s, max(1.0 * s, 0.5 * px_block()), pix);
        for (var k = 0; k < 3; k++) {
            if pix && k == 1 {
                continue;
            }
            let dv = rb_box(q, vec2<f32>(-f * 10.0 * s, (16.0 + f32(k) * 5.0) * s), vec2<f32>(9.0 * s, vh), 1.0 * s, 0.0);
            c = mix(c, c * 0.6, cov(dv));
        }
        // Rivets along the top (not in pixel style: too small for a block).
        let rx = fract(q.x / (9.0 * s) + 0.5) - 0.5;
        let dr = length(vec2<f32>(rx * 9.0 * s, q.y + 34.0 * s)) - 1.5 * s;
        let rv = step(abs(q.x), 22.0 * s) * rim;
        c = mix(c, c * 1.25 + vec3<f32>(0.05), cov(dr) * rv);
        c = mix(c, c * 0.65, cov(dr + 0.8 * s) * rv * step(0.0, q.y + 34.0 * s));
        // A scuff: a few pale scratches low on the front.
        for (var k = 0; k < 3; k++) {
            let a = vec2<f32>(f * (8.0 + f32(k) * 3.0) * s, (22.0 + f32(k) * 2.5) * s);
            let dsc = rb_seg(q, a, a + vec2<f32>(f * 7.0 * s, -2.0 * s), 0.5 * s);
            c = mix(c, min(c * 1.35 + vec3<f32>(0.06), vec3<f32>(1.0)), cov(dsc) * 0.8 * rim);
        }
        c *= 1.0 - 0.12 * smoothstep(-6.0 * s, 0.0, dbd);
        c = mix(c, ink, smoothstep(-ol, -0.3, dbd));
        col = over(col, c, cov(dbd));
    }

    // Neck.
    let neck_a = body.xy + rot(vec2<f32>(2.0 * f * s, -42.0 * s), tilt);
    let neck_b = hd.xy + rot(vec2<f32>(-2.0 * f * s, 21.0 * s), tilt);
    let dnk = rb_seg(p, neck_a, neck_b, 4.0 * s);
    if dnk < 2.0 {
        col = over(col, mix(metal, ink, smoothstep(-1.4, -0.3, dnk)), cov(dnk));
    }

    // Antenna: a thin rod with a blinking ball.
    let dan = min(rb_seg(p, abase.xy, abase.zw, 1.3 * s), rb_seg(p, abase.zw, atip.xy, 1.3 * s));
    if dan < 2.0 {
        col = over(col, mix(metal * 0.9, ink, smoothstep(-0.9, -0.2, dan) * rim), cov(dan));
    }
    let dball = sd_circle(p, atip.xy, 3.4 * s);
    col = over(col, glow * 1.6, cov(dball - 3.0 * s) * 0.3 * atip.z);
    col = over(col, mix(glow * (0.5 + 0.7 * atip.z), ink, smoothstep(-1.2, -0.2, dball)), cov(dball));

    // Head: a rounded box with a dark glass screen and the glowing face.
    let dhd = rb_box(p, hd.xy, vec2<f32>(28.0, 21.0) * s, 8.0 * s, tilt);
    if dhd < 2.0 {
        let q = rot(p - hd.xy, -tilt);
        var c = paint * (1.12 - 0.18 * clamp((q.y / (21.0 * s)) * 0.5 + 0.5, 0.0, 1.0));
        c = mix(c, ink, smoothstep(-ol, -0.3, dhd));
        col = over(col, c, cov(dhd));
        // Little ear bolt.
        let deb = sd_circle(q, vec2<f32>(-f * 28.0 * s, 0.0), 4.0 * s);
        col = over(col, mix(metal, ink, smoothstep(-1.2, -0.3, deb)), cov(deb));
        // Screen.
        let dsc = rb_box(q, vec2<f32>(f * 2.0 * s, 0.0), vec2<f32>(22.0, 15.0) * s, 5.0 * s, 0.0);
        var cs = vec3<f32>(0.05, 0.07, 0.08) + glow * 0.06;
        // Scanlines (not in pixel style).
        cs *= 0.9 + 0.1 * select(step(0.5, fract(q.y / (2.0 * s))), 1.0, pix);
        cs = mix(cs, ink, smoothstep(-1.2, -0.2, dsc) * rim);
        col = over(col, cs, cov(dsc));
        if pix {
            // Pixel style: the face as block glyphs, upright on the grid round the screen's
            // centre block, no glow.
            let b = px_block();
            let sc = hd.xy + rot(vec2<f32>(f * 2.0 * s, 0.0), tilt);
            var k = floor(p / b) - floor(sc / b);
            k.x *= f;
            if dsc < 0.0 && rb_face_px(k, i32(hd.z + 0.5), hd.w, s / b) {
                col = vec4<f32>(min(glow * 1.25, vec3<f32>(1.0)), 1.0);
            }
        } else if dsc < 0.0 {
            let fq = vec2<f32>((q.x - f * 2.0 * s) * f, q.y);
            let df = rb_face(fq, i32(hd.z + 0.5), hd.w, s);
            col = over(col, glow * 0.8, cov(df - 2.5 * s) * 0.25);
            col = over(col, min(glow * 1.25, vec3<f32>(1.0)), cov(df));
        }
    }

    // The rake: a long wooden handle and a head of tines on the sand (pixel style: a handle
    // exactly one block thick, plain wood).
    let hr = select(top.z, 0.45 * px_block(), pix);
    let dh = sd_cone(p, top.xy, rh.xy, hr, hr * 0.9);
    if dh < 2.0 {
        col = over(col, mix(wood, ink, smoothstep(-1.2, -0.2, dh) * rim), cov(dh));
    }
    let hw = rh.z;
    var dr = sd_cone(p, rh.xy + vec2<f32>(-hw, -rh.w * 0.6), rh.xy + vec2<f32>(hw, -rh.w * 0.6), 3.4 * s, 3.4 * s);
    for (var k = 0; k < 8; k++) {
        let x = mix(-hw + 2.0 * s, hw - 2.0 * s, f32(k) / 7.0);
        let a = rh.xy + vec2<f32>(x, -rh.w * 0.6);
        dr = min(dr, sd_cone(p, a, a + vec2<f32>(0.0, rh.w), 1.6 * s, 1.0 * s));
    }
    if dr < 2.0 {
        col = over(col, mix(wood * 0.9, ink, smoothstep(-1.2, -0.2, dr) * rim), cov(dr));
    }

    // The arm: shoulder joint, upper arm, elbow, forearm and a two-finger claw on the handle.
    var darm = min(rb_seg(p, arm.xy, arm.zw, 4.2 * s), rb_seg(p, arm.zw, hand.xy, 3.8 * s));
    darm = min(darm, min(sd_circle(p, arm.xy, 6.0 * s), sd_circle(p, arm.zw, 5.0 * s)));
    let dcl = min(sd_circle(p, hand.xy + vec2<f32>(0.0, -3.5 * s), 3.0 * s), sd_circle(p, hand.xy + vec2<f32>(0.0, 3.5 * s), 3.0 * s));
    darm = min(darm, dcl);
    if darm < 2.0 {
        var c = metal * 1.05;
        c = mix(c, ink, smoothstep(-ol, -0.3, darm));
        col = over(col, c, cov(darm));
    }

    // Emotes over the head.
    let em = i32(ex.z + 0.5);
    let ph = ex.w;
    let ec = hd.xy + vec2<f32>(0.0, -46.0 * s);
    if em == 1 {
        // Hum: a little note drifting up and fading.
        let c = hd.xy + vec2<f32>(f * 30.0 * s, (-26.0 - 22.0 * ph) * s);
        let a = sin(ph * 3.14159);
        let dn = rb_note(p, c, s) - select(0.0, max(0.55 * px_block() - 0.9 * s, 0.0), pix);
        col = over(col, ink, cov(dn - 1.2 * s) * a * 0.8 * rim);
        col = over(col, glow, cov(dn) * a);
    } else if em == 2 {
        // A sad beep falling in two steps, dimming.
        for (var k = 0; k < 2; k++) {
            let t = clamp(ph * 2.0 - f32(k) * 0.6, 0.0, 1.0);
            let a = sin(t * 3.14159) * (1.0 - 0.4 * f32(k));
            let c = hd.xy + vec2<f32>(f * (24.0 + 12.0 * f32(k)) * s, (-40.0 + 14.0 * f32(k) + 10.0 * t) * s);
            let dn = rb_note(p, c, s * 0.9) - select(0.0, max(0.55 * px_block() - 0.8 * s, 0.0), pix);
            col = over(col, ink, cov(dn - 1.2 * s) * a * 0.8 * rim);
            col = over(col, glow * 0.6, cov(dn) * a);
        }
    } else if em == 3 {
        // A heart pops up.
        let k = clamp(ph / 0.25, 0.0, 1.0);
        let sz = 13.0 * s * (k * (1.0 + 0.3 * sin(k * 3.14159)));
        let a = 1.0 - smoothstep(0.75, 1.0, ph);
        let c = ec + vec2<f32>(0.0, -10.0 * s * ph);
        let q = vec2<f32>(p.x - c.x, c.y - p.y) / max(sz, 0.1) + vec2<f32>(0.0, 0.5);
        let dhrt = sd_heart(q) * max(sz, 0.1);
        let red = mix(vec3<f32>(1.0, 0.35, 0.45), glow, 0.25);
        col = over(col, ink, cov(dhrt - 1.5 * s) * a);
        col = over(col, red, cov(dhrt) * a);
    } else if em == 4 {
        // Sparkles twinkling round the head.
        for (var k = 0; k < 3; k++) {
            let t = fract(ph + f32(k) * 0.33);
            let a = sin(t * 3.14159);
            let c = hd.xy + vec2<f32>((f32(k) - 1.0) * 26.0 * s, (-34.0 - 8.0 * f32(k % 2)) * s);
            let q = abs(p - c) / max(a * 6.0 * s, 0.1);
            let dsp = (pow(q.x, 0.5) + pow(q.y, 0.5) - 1.0) * a * 4.0 * s;
            col = over(col, min(glow * 1.4, vec3<f32>(1.0)), cov(dsp) * a);
        }
    }
    return col;
}
