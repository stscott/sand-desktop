// The cat's drawing (appended to render.wgsl; called by the generated fs_creature dispatch).
// Rig fields: body = (haunch xy, chest xy), leg_r = (haunch r, chest r, leg r, paw r), head =
// (xy, r, tilt), cheek = muzzle (xy, r, sniff twitch), ear = (near flick, far flick, length,
// _), misc = (eyes-to-viewer 0..1, head facing on screen (±1 3/4 profile, 0 face-on), blink,
// outline), eye = near eye
// (xy, r, pupil dilation), tail = far eye (xy, r, _), tusk = (pupil dx, dy, smug lid, widen),
// legs = hip.xy foot.xy (far hind, far front, near hind, near front), mouth = hind hocks (far
// xy, near xy), trunk = tail joints (xy, radius, puff). Colours: body coat, dark outline and
// stripes, ear = pink nose and inner ear, tip = iris. Turn state in the spare trunk w's: [1] body
// facing (foreshortened), [2] far ear and [3] near ear direction (screen x), [4], [5] whisker
// clumps' screen x (±, length), [6] how much face shows (0 facing away), [7] how much of the
// chest bib shows, [8] tail in front of the body (> 0.5: facing away).

fn cat_tri(p: vec2<f32>, p0: vec2<f32>, p1: vec2<f32>, p2: vec2<f32>) -> f32 {
    let e0 = p1 - p0;
    let e1 = p2 - p1;
    let e2 = p0 - p2;
    let v0 = p - p0;
    let v1 = p - p1;
    let v2 = p - p2;
    let pq0 = v0 - e0 * clamp(dot(v0, e0) / dot(e0, e0), 0.0, 1.0);
    let pq1 = v1 - e1 * clamp(dot(v1, e1) / dot(e1, e1), 0.0, 1.0);
    let pq2 = v2 - e2 * clamp(dot(v2, e2) / dot(e2, e2), 0.0, 1.0);
    let sg = sign(e0.x * e2.y - e0.y * e2.x);
    let d = min(min(vec2<f32>(dot(pq0, pq0), sg * (v0.x * e0.y - v0.y * e0.x)), vec2<f32>(dot(pq1, pq1), sg * (v1.x * e1.y - v1.y * e1.x))), vec2<f32>(dot(pq2, pq2), sg * (v2.x * e2.y - v2.y * e2.x)));
    return -sqrt(d.x) * sign(d.y);
}

// Distance to an ear (rounded triangle) and its inner part; returns (outer, inner).
fn cat_ear(p: vec2<f32>, base: vec2<f32>, dir: vec2<f32>, l: f32) -> vec2<f32> {
    let n = vec2<f32>(-dir.y, dir.x);
    let tip = base + dir * l;
    let a = base + n * l * 0.5;
    let b = base - n * l * 0.5;
    let outer = cat_tri(p, a, tip, b) - 2.0;
    let ia = base + n * l * 0.28 + dir * l * 0.12;
    let ib = base - n * l * 0.28 + dir * l * 0.12;
    let inner = cat_tri(p, ia, base + dir * l * 0.78, ib);
    return vec2<f32>(outer, inner);
}

// One eye: almond white-less cat eye with iris, slit/round pupil, upper lid (blink or smug).
fn cat_eye(col: vec4<f32>, p: vec2<f32>, c: vec2<f32>, r: f32, f: f32, coat: vec3<f32>, dark: vec3<f32>) -> vec4<f32> {
    if r < 0.5 {
        return col;
    }
    let w = rig.tusk.w;
    let lid = max(rig.misc.z, rig.tusk.z);
    if styled_eyes() {
        // Pixel style: a block-grid iris with a whole-block pupil following its gaze.
        let e = px_eye(p, c, r, rig.tusk.xy / max(0.25 * r, 1e-3), rig.tip_col.rgb, vec3<f32>(0.03), lid, coat * 0.92);
        return select(col, e, e.a > 0.0);
    }
    let rx = r;
    let ry = r * (0.88 + 0.12 * w);
    let d = sd_ellipse(p, c, vec2<f32>(rx, ry));
    if d > 2.5 {
        return col;
    }
    var o = col;
    o = over(o, dark, cov(d - 1.4));
    let iris = rig.tip_col.rgb;
    let k = clamp(length((p - c) / vec2<f32>(rx, ry)), 0.0, 1.0);
    o = over(o, mix(iris * 1.15, iris * 0.7, k * k), cov(d));
    // Pupil: a slit that dilates to a round disc.
    let pc = c + rig.tusk.xy;
    let pw = r * (0.16 + 0.62 * rig.eye.w);
    let ph = ry * (0.82 + 0.1 * rig.eye.w);
    let dp = max(sd_ellipse(p, pc, vec2<f32>(pw, ph)), d);
    o = over(o, vec3<f32>(0.03, 0.03, 0.03), cov(dp));
    // Glint.
    let g = sd_circle(p, c + vec2<f32>(-0.3 * r * f, -0.38 * ry), r * (0.2 + 0.08 * w));
    o = over(o, vec3<f32>(0.98), cov(max(g, d)) * 0.95);
    // Upper lid: a flat line coming down (smug half-lid), or a blink.
    if lid > 0.01 {
        let ly = c.y - ry + 2.0 * ry * lid;
        let dl = max(d - 1.4, p.y - ly);
        o = over(o, coat * 0.92, cov(dl));
        let edge = max(abs(p.y - ly) - 1.3, d - 1.4);
        o = over(o, dark, cov(edge));
    }
    return o;
}

// A cartoon poop of `n` (1..3) nuggets drawn over `col`; q in units relative to its bottom
// centre (y down), px = pixels per unit. Shared: the beetle draws the core of its ball with it.
fn poop_nugget(col: vec4<f32>, q: vec2<f32>, c: vec2<f32>, r: vec2<f32>, px: f32, a: f32) -> vec4<f32> {
    let d = sd_ellipse(q, c, r);
    if d * px > 2.0 {
        return col;
    }
    var cc = vec3<f32>(0.47, 0.29, 0.14);
    // Rounder on top, a soft shine up-left, a dark outline.
    cc *= 0.78 + 0.32 * clamp((c.y - q.y) / r.y * 0.5 + 0.5, 0.0, 1.0);
    let hl = sd_ellipse(q, c + vec2<f32>(-0.35 * r.x, -0.42 * r.y), vec2<f32>(0.3 * r.x, 0.2 * r.y));
    cc = mix(cc, vec3<f32>(0.86, 0.7, 0.52), (1.0 - smoothstep(-0.3, 0.5, hl)) * 0.7);
    cc = mix(cc, vec3<f32>(0.2, 0.11, 0.05), smoothstep(-1.4 / px - 0.6, -0.2 / px, d));
    return over(col, cc, cov(d * px) * a);
}

fn poop_draw(col0: vec4<f32>, q: vec2<f32>, n: u32, px: f32, a: f32) -> vec4<f32> {
    var col = col0;
    if n >= 2u {
        col = poop_nugget(col, q, vec2<f32>(-8.5, -3.9), vec2<f32>(6.0, 3.9), px, a);
    }
    col = poop_nugget(col, q, vec2<f32>(0.0, -5.2), vec2<f32>(8.5, 5.2), px, a);
    if n >= 3u {
        col = poop_nugget(col, q, vec2<f32>(1.5, -11.6), vec2<f32>(5.8, 4.2), px, a);
        col = poop_nugget(col, q, vec2<f32>(3.6, -15.6), vec2<f32>(2.4, 2.0), px, a);
    }
    return col;
}

// The cat's poop: rig._p0 nuggets (0 = none), _p1 stink alpha, _p2 sand surface y over it
// (bit-cast f32s); position ear.w, tail.w. Only what is above the sand shows.
fn cat_poop(p: vec2<f32>, s: f32) -> vec4<f32> {
    var col = vec4<f32>(0.0);
    if rig._p0 == 0u {
        return col;
    }
    let ps = s * 1.9;
    let q = (p - vec2<f32>(rig.ear.w, rig.tail.w)) / ps;
    if abs(q.x) > 30.0 || q.y < -50.0 || q.y > 4.0 {
        return col;
    }
    let above = clamp(bitcast<f32>(rig._p2) - p.y + 0.5, 0.0, 1.0);
    col = poop_draw(col, q, rig._p0, ps, above);
    // Stink lines: two faint wavy wisps rising.
    let st = bitcast<f32>(rig._p1);
    if st > 0.01 {
        for (var k = -1; k <= 1; k += 2) {
            let xc = f32(k) * 5.0 + 2.2 * sin(q.y * 0.45 + f32(k));
            let d = abs(q.x - xc) - 0.8;
            let m = smoothstep(-44.0, -36.0, q.y) * (1.0 - smoothstep(-26.0, -20.0, q.y));
            col = over(col, vec3<f32>(0.62, 0.74, 0.42), cov(d * ps) * m * st * 0.7);
        }
    }
    return col;
}
fn fs_cat(p: vec2<f32>) -> vec4<f32> {
    let lr = rig.leg_r;
    let s = lr.x / 34.0;
    let fs = rig.misc.y;
    let f = select(-1.0, 1.0, fs >= 0.0);
    let coat = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let stripe = mix(coat * 0.62, dark, 0.25);
    let cream = min(mix(coat, vec3<f32>(1.0, 0.97, 0.9), 0.75), vec3<f32>(1.0));
    let ol = rig.misc.w;
    var col = cat_poop(p, s);
    let ha = rig.body.xy;
    let ch = rig.body.zw;
    let hc = rig.head.xy;
    let hr = rig.head.z;

    // Tail: a tapered chain, ringed with stripes; fluffy edge when puffed.
    var dt = 1e9;
    var tt = 0.0;
    for (var i = 0; i < 11; i++) {
        let a = rig.trunk[i];
        let b = rig.trunk[i + 1];
        let dd = sd_cone(p, a.xy, b.xy, a.z, b.z);
        if dd < dt {
            dt = dd;
            let ab = b.xy - a.xy;
            tt = (f32(i) + clamp(dot(p - a.xy, ab) / max(dot(ab, ab), 1e-3), 0.0, 1.0)) / 11.0;
        }
    }
    // The fluffy edge: dali keeps the puffed tail's outline smooth (no outline to read the
    // tufts by, they look stair-stepped).
    let puff = select(rig.trunk[0].w, 0.0, STYLE == STYLE_DALI);
    dt += puff * 2.5 * s * sin(atan2(p.y - hc.y, p.x - hc.x) * 60.0 + length(p - ha) * 0.8) * ripple_w(dt, 8.0 * s);
    var tc = coat * 1.02;
    let tail_front = rig.trunk[8].w > 0.5;
    if dt < 2.0 {
        let ring = smoothstep(0.55, 0.75, sin(tt * 34.0));
        tc = mix(tc, stripe, ring * 0.85);
        tc = mix(tc, stripe, smoothstep(0.88, 0.97, tt));
        tc = mix(tc, dark, smoothstep(-ol, -0.3, dt));
        if !tail_front {
            col = over(col, tc, cov(dt));
        }
    }

    // Far legs and far hind hock, in shadow.
    let dfh = smin(sd_cone(p, rig.legs[0].xy, rig.mouth.xy, lr.z * 1.4, lr.z), sd_cone(p, rig.mouth.xy, rig.legs[0].zw, lr.z, lr.w), 4.0 * s);
    let dfar = min(dfh, sd_leg(p, 1u, lr.z, lr.w));
    if dfar < 2.0 {
        col = over(col, mix(coat * 0.68, dark, smoothstep(-ol, -0.3, dfar)), cov(dfar));
    }

    // Far ear, behind the head.
    let tilt = rig.head.w;
    let face = rig.trunk[6].w;
    let fdir = normalize(vec2<f32>(rig.trunk[2].w, -0.9));
    let ndir = normalize(vec2<f32>(rig.trunk[3].w, -0.92));
    let fdir2 = rot(rot(fdir, tilt), -rig.ear.y * f);
    let ndir2 = rot(rot(ndir, tilt), -rig.ear.x * f);
    let fe = cat_ear(p, hc + rot(fdir, tilt) * hr * 0.72, fdir2, rig.ear.z * 0.92);
    if fe.x < 2.0 {
        var c = coat * 0.8;
        c = mix(c, rig.ear_col.rgb * 0.75, (1.0 - smoothstep(-1.0, 1.0, fe.y)) * face);
        c = mix(c, dark, smoothstep(-ol, -0.3, fe.x));
        col = over(col, c, cov(fe.x));
    }

    // Body (haunch, chest), near legs, head: smoothly joined.
    let hn = sd_cone(p, rig.legs[2].xy, rig.mouth.zw, lr.z * 1.7, lr.z);
    let hl = smin(hn, sd_cone(p, rig.mouth.zw, rig.legs[2].zw, lr.z, lr.w), 4.0 * s);
    let fl = sd_leg(p, 3u, lr.z, lr.w);
    var d = sd_cone(p, ha, ch, lr.x, lr.y);
    d = smin(d, hl, 6.0 * s);
    d = smin(d, fl, 6.0 * s);
    let dh = sd_ellipse(p, hc, vec2<f32>(hr * 1.06, hr * 0.94));
    let dmz = sd_ellipse(p, rig.cheek.xy, vec2<f32>(rig.cheek.z * 1.2, rig.cheek.z * 0.95));
    let dhead = smin(dh, dmz, 6.0 * s);
    d = smin(d, dhead, 9.0 * s);
    if d < 2.0 {
        var c = coat;
        // Lit from above.
        let top = min(ha.y, ch.y) - lr.x;
        c *= 1.12 - 0.25 * clamp((p.y - top) / (lr.x * 2.6), 0.0, 1.0);
        // Tabby stripes: wedges hanging from the spine, tapering toward the belly (not on the
        // head).
        let bl = length(ch - ha);
        let ax = (ch - ha) / max(bl, 1e-3);
        let along = dot(p - ha, ax);
        let u = clamp(along / bl, 0.0, 1.0);
        let spine = mix(ha.y - lr.x, ch.y - lr.y, u);
        let depth = clamp((p.y - spine) / (1.7 * mix(lr.x, lr.y, u)), 0.0, 1.0);
        let wav = sin(along / (7.5 * s) + 0.6 * sin(depth * 3.0));
        let on_body = smoothstep(-2.0 * s, 4.0 * s, dh);
        let band = smoothstep(0.1 + 0.85 * depth, 0.25 + 0.85 * depth, wav) * step(-0.25 * bl, along);
        c = mix(c, stripe, band * on_body * 0.85);
        // A darker saddle along the spine.
        c = mix(c, stripe, (1.0 - smoothstep(0.05, 0.2, depth)) * on_body * 0.5);
        // Leg stripes: rings along each near leg from its hip, so they move with the leg.
        let legs = smoothstep(2.0 * s, -2.0 * s, min(hl, fl)) * step(0.0, p.y - max(rig.legs[2].y, rig.legs[3].y) - 8.0 * s) * smoothstep(-2.0 * s, 3.0 * s, sd_cone(p, ha, ch, lr.x, lr.y));
        let front = fl < hl;
        let hip = select(rig.legs[2].xy, rig.legs[3].xy, front);
        let paw = select(rig.legs[2].zw, rig.legs[3].zw, front);
        let leg_along = dot(p - hip, normalize(paw - hip + vec2<f32>(0.0, 1e-3)));
        c = mix(c, stripe, legs * smoothstep(0.6, 0.85, sin(leg_along / (6.0 * s))) * 0.6);
        // Cream bib and belly.
        let bib = sd_ellipse(p, ch + vec2<f32>(lr.y * 0.55 * rig.trunk[1].w, lr.y * 0.45), vec2<f32>(lr.y * 0.7, lr.y * 0.75));
        c = mix(c, cream, (1.0 - smoothstep(-4.0 * s, 6.0 * s, bib)) * on_body * rig.trunk[7].w);
        // Head: forehead M stripes, cream muzzle and chin.
        let hq = rot(p - hc, -tilt);
        if dh < 4.0 * s {
            for (var i = -1; i <= 1; i++) {
                let x0 = (f32(i) * 7.0 + 8.0 * fs) * s;
                let ds = sd_cone(hq, vec2<f32>(x0, -hr * 0.92), vec2<f32>(x0 * 0.8, -hr * 0.45), 2.6 * s, 1.2 * s);
                c = mix(c, stripe, (1.0 - smoothstep(-0.5, 1.0, ds)) * 0.9);
            }
        }
        c = mix(c, cream, (1.0 - smoothstep(-4.0 * s, 3.0 * s, dmz + 2.0 * s)) * face);
        // Edge shading and outline.
        c *= 1.0 - 0.1 * smoothstep(-14.0 * s, 0.0, d);
        c = mix(c, dark, smoothstep(-ol, -0.3, d));
        // A faint line where the head sits in front of the body.
        let neck = max(abs(dhead) - 0.8, -d - 30.0 * s);
        c = mix(c, dark, (1.0 - smoothstep(0.0, 1.2, neck)) * smoothstep(-2.0 * s, 4.0 * s, sd_cone(p, ha, ch, lr.x, lr.y)) * 0.35);
        col = over(col, c, cov(d));
    }

    if tail_front && dt < 2.0 {
        col = over(col, tc, cov(dt));
    }

    // Near ear.
    let ne = cat_ear(p, hc + rot(ndir, tilt) * hr * 0.72, ndir2, rig.ear.z);
    if ne.x < 2.0 {
        var c = coat * 1.05;
        c = mix(c, rig.ear_col.rgb, (1.0 - smoothstep(-1.0, 1.0, ne.y)) * face);
        c = mix(c, dark, smoothstep(-ol, -0.3, ne.x));
        col = over(col, c, cov(ne.x));
    }

    // Eyes: far then near.
    col = cat_eye(col, p, rig.tail.xy, rig.tail.z, fs, coat, dark);
    col = cat_eye(col, p, rig.eye.xy, rig.eye.z, fs, coat, dark);

    // Nose (pink, twitching), mouth and whiskers.
    let mz = rig.cheek.xy;
    let mr = rig.cheek.z;
    let nc = mz + rot(vec2<f32>(0.55 * mr * fs + 1.2 * s * rig.cheek.w * fs, -0.55 * mr), tilt);
    let dn = cat_tri(p, nc + vec2<f32>(-4.5 * s, -2.5 * s), nc + vec2<f32>(4.5 * s, -2.5 * s), nc + vec2<f32>(0.0, 3.0 * s)) - 1.2 * s;
    col = over(col, rig.ear_col.rgb * 0.85, cov(dn) * face);
    col = over(col, dark, cov(abs(dn) - 0.6) * 0.8 * face);
    let m0 = nc + vec2<f32>(0.0, 3.0 * s);
    let dmo = sd_cone(p, m0, m0 + vec2<f32>(0.0, 4.0 * s), 0.9 * s, 0.9 * s);
    let ac = m0 + vec2<f32>(0.0, 4.0 * s);
    let arcs = min(abs(length(p - ac - vec2<f32>(3.2 * s, -2.0 * s)) - 3.2 * s), abs(length(p - ac - vec2<f32>(-3.2 * s, -2.0 * s)) - 3.2 * s)) - 0.8 * s;
    let dm = min(dmo, max(arcs, ac.y - 1.0 * s - p.y));
    col = over(col, dark, cov(dm) * face);
    // Whiskers: three a clump from the muzzle, twitching while sniffing; each clump shortens as
    // it turns toward or away from you.
    for (var k = 0; k < 2; k++) {
        let m = select(rig.trunk[5].w, rig.trunk[4].w, k == 0);
        let sm = select(-1.0, 1.0, m >= 0.0);
        for (var i = 0; i < 3; i++) {
            let a = (f32(i) - 1.0) * 0.22 + 0.06 + 0.05 * rig.cheek.w;
            let o = mz + vec2<f32>(0.45 * mr * m, 0.1 * mr);
            let dr = vec2<f32>(cos(a) * sm, sin(a));
            let e = o + dr * 46.0 * s * abs(m) + vec2<f32>(0.0, 4.0 * s * abs(m));
            let dw = sd_cone(p, o, e, 0.9 * s, 0.4 * s);
            col = over(col, vec3<f32>(0.96, 0.95, 0.92), cov(dw) * 0.9 * face);
        }
    }
    return col;
}
