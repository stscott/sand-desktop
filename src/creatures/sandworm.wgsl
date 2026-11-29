// "Rumble" (appended to render.wgsl; called by the generated fs_creature dispatch).
// Rig fields: body = dredger (origin x, y, pitch, scale), misc = (facing, tread phase,
// beacon flash, _), eye = (scoop lowered 0..1, conveyor phase, hopper fill, riding the worm's
// mouth), cheek = ("!" alpha, HONK alpha, dredger visible, time), tusk = worm (mouth open,
// visible, radius px, shudder), mouth = (gulp position along the spine px, joint spacing px,
// emote x, y), ear = lost wheel (x, y, turn, alpha), legs = 16 sand surface heights at
// leg_r.x + k * leg_r.y (the worm is hidden below them), trunk = 24 spine joints (two xy per
// slot, head first). misc.w = the side the arch dives to (the belly faces it). Colours:
// body = dredger paint, dark = worm hide, ear = throat glow, tip = sand tint.

fn sandworm_seg(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ba = b - a;
    let h = clamp(dot(p - a, ba) / max(dot(ba, ba), 1e-4), 0.0, 1.0);
    return length(p - a - ba * h);
}

fn sandworm_box(p: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>) -> f32 {
    let c = 0.5 * (lo + hi);
    let h = 0.5 * (hi - lo);
    let d = abs(p - c) - h;
    return length(max(d, vec2<f32>(0.0))) + min(max(d.x, d.y), 0.0);
}

// Convex or not, exact polygon distance for 4 points (Inigo Quilez's sdPolygon).
fn sandworm_quad(p: vec2<f32>, v0: vec2<f32>, v1: vec2<f32>, v2: vec2<f32>, v3: vec2<f32>) -> f32 {
    var v = array<vec2<f32>, 4>(v0, v1, v2, v3);
    var d = dot(p - v[0], p - v[0]);
    var s = 1.0;
    var j = 3;
    for (var i = 0; i < 4; i++) {
        let e = v[j] - v[i];
        let w = p - v[i];
        let b = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
        d = min(d, dot(b, b));
        let c1 = p.y >= v[i].y;
        let c2 = p.y < v[j].y;
        let c3 = e.x * w.y > e.y * w.x;
        if (c1 && c2 && c3) || (!c1 && !c2 && !c3) {
            s = -s;
        }
        j = i;
    }
    return s * sqrt(d);
}

fn sandworm_tri(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, c: vec2<f32>) -> f32 {
    return sandworm_quad(p, a, b, c, c);
}

fn sandworm_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let h = vec2<u32>(vec2<i32>(i) + vec2<i32>(40000));
    let a = f32(hash(h.x * 73856093u ^ h.y * 19349663u) & 1023u) / 1023.0;
    let b = f32(hash((h.x + 1u) * 73856093u ^ h.y * 19349663u) & 1023u) / 1023.0;
    let c = f32(hash(h.x * 73856093u ^ (h.y + 1u) * 19349663u) & 1023u) / 1023.0;
    let d = f32(hash((h.x + 1u) * 73856093u ^ (h.y + 1u) * 19349663u) & 1023u) / 1023.0;
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn sandworm_ground(x: f32) -> f32 {
    let u = clamp((x - rig.leg_r.x) / max(rig.leg_r.y, 1e-3), 0.0, 15.0);
    let i = u32(floor(u));
    let j = min(i + 1u, 15u);
    let a = rig.legs[i / 4u][i % 4u];
    let b = rig.legs[j / 4u][j % 4u];
    return mix(a, b, u - floor(u));
}

fn sandworm_joint(i: u32) -> vec2<f32> {
    let v = rig.trunk[i / 2u];
    return select(v.zw, v.xy, (i % 2u) == 0u);
}

fn sandworm_radius(i: u32) -> f32 {
    let r0 = rig.tusk.z;
    let fi = f32(i);
    // A slightly narrower neck behind the maw, full by the third ring, tapering to the tail.
    var r = r0 * (0.88 + 0.12 * smoothstep(0.0, 2.5, fi)) * (1.0 - 0.36 * smoothstep(5.0, 23.0, fi));
    // The gulp: a bulge travelling down the body.
    let g = (fi * rig.mouth.y - rig.mouth.x) / (2.4 * rig.mouth.y);
    r += r0 * 0.14 * exp(-g * g);
    return r;
}

// Spine segment i (the last runs on down into the sand) with its end radii.
fn sandworm_piece(i: u32) -> array<vec4<f32>, 2> {
    let a = sandworm_joint(i);
    var b = sandworm_joint(i + 1u);
    var rb = sandworm_radius(i + 1u);
    if i == 22u {
        b = b + normalize(b - a + vec2<f32>(1e-4)) * 900.0;
        rb *= 0.8;
    }
    return array<vec4<f32>, 2>(vec4<f32>(a, sandworm_radius(i), 0.0), vec4<f32>(b, rb, 0.0));
}

// Distance to the body (smooth-joined tapered segments).
fn sandworm_body_d(p: vec2<f32>) -> f32 {
    var d = 1e9;
    for (var i = 0u; i < 23u; i++) {
        let sg = sandworm_piece(i);
        d = smin(d, sd_cone(p, sg[0].xy, sg[1].xy, sg[0].z, sg[1].z), 0.25 * rig.tusk.z);
    }
    return d;
}

// ---- The dredger, in its local frame (px at scale 1, right-facing, origin bottom centre).

fn sandworm_paint(l: vec2<f32>, base: vec3<f32>) -> vec3<f32> {
    if pixel_style() {
        // Pixel style: a few flat rust patches and the grime band, no fine mottling or streaks.
        let rust = step(0.62, sandworm_noise(l / 47.0 + vec2<f32>(7.0, 3.0)));
        let c = mix(base, vec3<f32>(0.47, 0.22, 0.1), rust * 0.7);
        return c * (1.0 - 0.28 * smoothstep(-200.0, -70.0, l.y));
    }
    let n1 = sandworm_noise(l / 13.0);
    let n2 = sandworm_noise(l / 47.0 + vec2<f32>(7.0, 3.0));
    let rust = smoothstep(0.55, 0.8, n2 * 0.7 + n1 * 0.3);
    var c = mix(base, vec3<f32>(0.47, 0.22, 0.1), rust * 0.85);
    // Streaks running down, grime toward the treads, dust.
    let st = sandworm_noise(vec2<f32>(l.x / 5.0, l.y / 90.0));
    c *= 0.88 + 0.18 * st;
    c *= 1.0 - 0.28 * smoothstep(-200.0, -70.0, l.y);
    c = mix(c, rig.tip_col.rgb * 0.9, 0.15 * smoothstep(0.6, 0.9, n1));
    return c;
}

fn sandworm_layer(col: vec4<f32>, d: f32, c: vec3<f32>, px: f32) -> vec4<f32> {
    if d * px > 2.0 {
        return col;
    }
    // Pixel style: the inner dark edge a hard line about a block wide.
    let e = select(smoothstep(-1.6 / px, -0.3 / px, d), step(-0.75 * px_block() / px, d), pixel_style());
    let cc = mix(c, vec3<f32>(0.06, 0.05, 0.05), e);
    return over(col, cc, cov(d * px));
}

fn sandworm_dredger(p: vec2<f32>) -> vec4<f32> {
    var col = vec4<f32>(0.0);
    let s = rig.body.w;
    let f = select(-1.0, 1.0, rig.misc.x >= 0.0);
    let q = rot((p - rig.body.xy) / s, -f * rig.body.z);
    let l = vec2<f32>(q.x * f, q.y);
    if abs(l.x) > 330.0 || l.y < -380.0 || l.y > 20.0 {
        return col;
    }
    let px = s;
    // Pixel style: textures off, panel lines one block wide (`hl` = half a block, local).
    let pix = pixel_style();
    let hl = 0.5 * px_block() / s;
    let paint = rig.body_col.rgb;
    let metal = vec3<f32>(0.27, 0.25, 0.24);
    let t = rig.cheek.w;

    // Exhaust stacks, behind the cab.
    for (var k = 0; k < 2; k++) {
        let x = -235.0 + 30.0 * f32(k);
        let d = min(sandworm_seg(l, vec2<f32>(x, -262.0), vec2<f32>(x, -342.0)) - 7.0, sandworm_box(l, vec2<f32>(x - 10.0, -350.0), vec2<f32>(x + 10.0, -340.0)));
        col = sandworm_layer(col, d, metal * (0.8 + 0.3 * select(sandworm_noise(l / 6.0), 0.5, pix)), px);
    }
    // Hopper: wider at the top, rusty.
    let dh = sandworm_quad(l, vec2<f32>(-120.0, -204.0), vec2<f32>(90.0, -204.0), vec2<f32>(112.0, -300.0), vec2<f32>(-142.0, -300.0));
    if dh * px < 2.0 {
        var c = sandworm_paint(l, paint * 0.82);
        c *= 1.0 - 0.35 * (1.0 - smoothstep(0.0, 1.5, abs(l.x + 15.0))) * step(l.y, -210.0);
        let lip = step(l.y, -290.0);
        c = mix(c, metal * 1.1, lip);
        // Ribs.
        c *= 1.0 - 0.3 * (1.0 - smoothstep(0.5, 2.0, abs(fract((l.x + 140.0) / 42.0) - 0.5) * 42.0)) * (1.0 - lip);
        col = sandworm_layer(col, dh, c, px);
    }
    // Ore glowing over the hopper's open top as it fills.
    let glow = rig.eye.z;
    if glow > 0.01 {
        let dg = sandworm_box(l, vec2<f32>(-138.0, -312.0), vec2<f32>(108.0, -300.0));
        col = over(col, rig.ear_col.rgb * 1.2, (1.0 - smoothstep(-2.0, 10.0, dg)) * glow * 0.7);
    }
    // Hull: slanted front.
    let du = sandworm_quad(l, vec2<f32>(-268.0, -66.0), vec2<f32>(182.0, -66.0), vec2<f32>(140.0, -206.0), vec2<f32>(-268.0, -206.0));
    if du * px < 2.0 {
        var c = sandworm_paint(l, paint);
        // Panel lines, seams and rivets (pixel style: hard lines, no rivets).
        for (var k = 0; k < 2; k++) {
            let y = -114.0 - 46.0 * f32(k);
            c *= 1.0 - 0.45 * select(1.0 - smoothstep(0.4, 1.4, abs(l.y - y)), step(abs(l.y - y), hl), pix);
            if !pix {
                let rv = length(vec2<f32>((fract(l.x / 24.0) - 0.5) * 24.0, l.y - y + 6.0));
                c = mix(c, c * 1.35, 1.0 - smoothstep(1.4, 2.4, rv));
            }
        }
        for (var k = 0; k < 3; k++) {
            let x = -150.0 + 110.0 * f32(k);
            c *= 1.0 - 0.4 * select(1.0 - smoothstep(0.4, 1.4, abs(l.x - x)), step(abs(l.x - x), hl), pix) * step(l.y, -82.0);
        }
        // Hazard stripes along the bottom.
        if l.y > -82.0 {
            let stripe = step(0.5, fract((l.x - l.y) / 26.0));
            c = mix(vec3<f32>(0.9, 0.7, 0.12), vec3<f32>(0.08, 0.07, 0.06), stripe) * (0.75 + 0.3 * select(sandworm_noise(l / 9.0), 0.6, pix));
        }
        // Top edge catches the light.
        c = mix(c, c * 1.25, 1.0 - smoothstep(0.0, 6.0, l.y + 206.0));
        col = sandworm_layer(col, du, c, px);
    }
    // Cab with windows.
    let dc = sandworm_box(l, vec2<f32>(-262.0, -272.0), vec2<f32>(-148.0, -204.0));
    if dc * px < 2.0 {
        var c = sandworm_paint(l, paint * 0.95);
        let dw = sandworm_box(l, vec2<f32>(-254.0, -260.0), vec2<f32>(-158.0, -228.0));
        if dw < 0.0 {
            var gl = vec3<f32>(0.07, 0.11, 0.14);
            let refl = fract((l.x + l.y * 0.8) / 70.0);
            gl += vec3<f32>(0.25, 0.3, 0.32) * (1.0 - smoothstep(0.0, 0.12, abs(refl - 0.3)));
            gl *= 1.0 - 0.6 * (1.0 - smoothstep(1.0, 3.0, min(abs(l.x + 222.0), abs(l.x + 190.0))));
            c = gl;
        }
        c = mix(c, vec3<f32>(0.05), 1.0 - smoothstep(0.0, 1.5, abs(dw)));
        col = sandworm_layer(col, dc, c, px);
    }
    // Vent at the back (the plume comes out here) with slats.
    let dv = sandworm_box(l, vec2<f32>(-294.0, -180.0), vec2<f32>(-262.0, -120.0));
    if dv * px < 2.0 {
        var c = metal * 0.8;
        c *= 0.6 + 0.4 * step(0.35, fract(l.y / 10.0));
        col = sandworm_layer(col, dv, c, px);
    }
    // Beacon: amber, flashing with a halo.
    let fl = rig.misc.z;
    let db = min(sandworm_box(l, vec2<f32>(-214.0, -283.0), vec2<f32>(-196.0, -272.0)), length(l - vec2<f32>(-205.0, -290.0)) - 9.0);
    col = sandworm_layer(col, db, mix(vec3<f32>(0.5, 0.25, 0.05), vec3<f32>(1.0, 0.75, 0.25), fl) * select(1.0, 0.5, l.y > -282.0), px);
    if fl > 0.01 {
        let r = length(l - vec2<f32>(-205.0, -290.0));
        col = over(col, vec3<f32>(1.0, 0.6, 0.15), fl * 0.6 * (1.0 - smoothstep(6.0, 70.0, r)));
    }
    // Conveyor: frame, moving belt, strut.
    let a = vec2<f32>(250.0, -45.0);
    let b = vec2<f32>(72.0, -316.0);
    let dst = sandworm_seg(l, vec2<f32>(112.0, -206.0), mix(a, b, 0.45)) - 5.0;
    col = sandworm_layer(col, dst, metal, px);
    let dfr = sandworm_seg(l, a, b) - 15.0;
    if dfr * px < 2.0 {
        let ab = normalize(b - a);
        let along = dot(l - a, ab);
        let across = dot(l - a, vec2<f32>(-ab.y, ab.x));
        var c = metal * 0.7;
        if abs(across) < 9.0 {
            c = vec3<f32>(0.12, 0.11, 0.1);
            c = mix(c, vec3<f32>(0.4, 0.36, 0.3), step(fract(along / 18.0 - rig.eye.y), 0.25));
        }
        col = sandworm_layer(col, dfr, c, px);
    }
    // Intake scoop, hinged; lowered into the sand while dredging.
    let ls = rot(l - vec2<f32>(195.0, -80.0), -0.22 * rig.eye.x);
    var dsc = sandworm_quad(ls, vec2<f32>(-8.0, -26.0), vec2<f32>(40.0, -26.0), vec2<f32>(104.0, 72.0), vec2<f32>(-8.0, 72.0));
    for (var k = 0; k < 5; k++) {
        let x = 22.0 + 19.0 * f32(k);
        dsc = min(dsc, sandworm_tri(ls, vec2<f32>(x - 7.0, 70.0), vec2<f32>(x + 7.0, 70.0), vec2<f32>(x + 4.0, 84.0)));
    }
    if dsc * px < 2.0 {
        var c = sandworm_paint(l, paint * 0.9);
        let inner = sandworm_quad(ls, vec2<f32>(4.0, -14.0), vec2<f32>(34.0, -14.0), vec2<f32>(86.0, 62.0), vec2<f32>(4.0, 62.0));
        c = mix(c, vec3<f32>(0.1, 0.08, 0.07), (1.0 - smoothstep(-1.0, 1.0, inner)) * 0.85);
        if ls.y > 66.0 {
            c = vec3<f32>(0.55, 0.53, 0.5) * (0.8 + 0.3 * select(sandworm_noise(ls / 4.0), 0.5, pix));
        }
        col = sandworm_layer(col, dsc, c, px);
    }
    // Treads and road wheels (front-most).
    let dt = sandworm_seg(l, vec2<f32>(-207.0, -36.0), vec2<f32>(167.0, -36.0)) - 36.0;
    if dt * px < 2.0 {
        var c = vec3<f32>(0.14, 0.13, 0.12);
        if dt > -11.0 {
            // Cleats running round the loop.
            let yy = l.y + 36.0;
            var per = select(-l.x + 1000.0, l.x, yy > 0.0);
            if l.x > 167.0 || l.x < -207.0 {
                let cx = select(-207.0, 167.0, l.x > 0.0);
                let ang = atan2(yy, l.x - cx);
                per = 500.0 + ang * 36.0;
            }
            let cl = step(fract((per - rig.misc.y) / 20.0), 0.45);
            c = mix(c, vec3<f32>(0.33, 0.31, 0.29), cl);
            c = mix(c, rig.tip_col.rgb * 0.8, 0.35 * step(-10.0, l.y));
        } else {
            c = vec3<f32>(0.08, 0.07, 0.07);
        }
        col = sandworm_layer(col, dt, c, px);
        for (var k = 0; k < 5; k++) {
            let wc = vec2<f32>(-207.0 + 92.0 * f32(k), -36.0);
            let dw = length(l - wc) - 23.0;
            if dw * px < 2.0 {
                let rr = length(l - wc);
                var c2 = metal * (0.85 + 0.25 * smoothstep(23.0, 10.0, rr));
                c2 *= 1.0 - 0.5 * (1.0 - smoothstep(7.0, 9.0, rr)) * step(4.0, rr);
                let ang = atan2(l.y - wc.y, l.x - wc.x) + rig.misc.y / 23.0;
                c2 *= 1.0 - 0.35 * step(0.85, fract(ang * 6.0 / 6.2832)) * step(rr, 18.0) * step(10.0, rr);
                col = sandworm_layer(col, dw, c2, px);
            }
        }
    }
    return col;
}

// ---- Text emotes (comic block letters, y down; glyph box 0..0.62 x 0..1).

fn sandworm_honk(p: vec2<f32>) -> f32 {
    var d = 1e9;
    // H
    d = min(d, sandworm_seg(p, vec2<f32>(0.0, 0.0), vec2<f32>(0.0, 1.0)));
    d = min(d, sandworm_seg(p, vec2<f32>(0.6, 0.0), vec2<f32>(0.6, 1.0)));
    d = min(d, sandworm_seg(p, vec2<f32>(0.0, 0.5), vec2<f32>(0.6, 0.5)));
    // O
    let o = p - vec2<f32>(0.85, 0.0);
    d = min(d, abs(length((o - vec2<f32>(0.3, 0.5)) / vec2<f32>(0.3, 0.5)) - 1.0) * 0.3);
    // N
    let n = p - vec2<f32>(1.7, 0.0);
    d = min(d, sandworm_seg(n, vec2<f32>(0.0, 1.0), vec2<f32>(0.0, 0.0)));
    d = min(d, sandworm_seg(n, vec2<f32>(0.0, 0.0), vec2<f32>(0.6, 1.0)));
    d = min(d, sandworm_seg(n, vec2<f32>(0.6, 1.0), vec2<f32>(0.6, 0.0)));
    // K
    let k = p - vec2<f32>(2.55, 0.0);
    d = min(d, sandworm_seg(k, vec2<f32>(0.0, 0.0), vec2<f32>(0.0, 1.0)));
    d = min(d, sandworm_seg(k, vec2<f32>(0.6, 0.0), vec2<f32>(0.0, 0.58)));
    d = min(d, sandworm_seg(k, vec2<f32>(0.18, 0.45), vec2<f32>(0.62, 1.0)));
    return d;
}

fn sandworm_text(col: vec4<f32>, d: f32, w: f32, a: f32, fill: vec3<f32>) -> vec4<f32> {
    // Comic style: bold lettering, a heavier ink outline and a red fill over its yellow burst.
    let ol = select(3.5, 6.0, comic_style());
    var c = over(col, vec3<f32>(0.03, 0.02, 0.02), cov(d - w - ol) * a);
    c = over(c, select(fill, vec3<f32>(0.92, 0.12, 0.08), comic_style()), cov(d - w) * a);
    return c;
}

// Comic style: a spiky yellow burst in an ink outline behind a text emote centred at `c`
// (radii `r` px). Other styles: unchanged.
fn sandworm_burst(col: vec4<f32>, p: vec2<f32>, c: vec2<f32>, r: vec2<f32>, a: f32) -> vec4<f32> {
    if !comic_style() {
        return col;
    }
    let q = (p - c) / r;
    let k = fract(atan2(q.y, q.x) * 14.0 / 6.2831853 + 0.25);
    let d = (length(q) - (0.74 + 0.26 * abs(2.0 * k - 1.0))) * min(r.x, r.y);
    var o = over(col, vec3<f32>(0.03, 0.02, 0.02), cov(d) * a);
    o = over(o, vec3<f32>(1.0, 0.86, 0.15), cov(d + 4.0) * a);
    return o;
}

// Pointed leaf (vesica) along y, half length b, half width w (< b), centred on the origin.
fn sandworm_vesica(p0: vec2<f32>, b: f32, w: f32) -> f32 {
    let p = abs(p0);
    let r = 0.5 * (w + b * b / w);
    let d = r - w;
    if (p.y - b) * d > p.x * b {
        return length(p - vec2<f32>(0.0, b));
    }
    return length(p - vec2<f32>(-d, 0.0)) - r;
}

// One mouth petal, a curved leaf hinged at `hinge` (head frame w = along the mouth axis,
// across) pointing along `dir`. Armoured plates outside; `inner` (0..1) turns it to show the
// fleshy inside with a row of hooked teeth along each edge. ax/nx map w to the screen for light.
fn sandworm_petal(col: vec4<f32>, w: vec2<f32>, p: vec2<f32>, hinge: vec2<f32>, dir: vec2<f32>, len: f32, wid: f32, inner: f32, shade: f32, ax: vec2<f32>, nx: vec2<f32>, above: f32) -> vec4<f32> {
    let r0 = rig.tusk.z;
    let s = rig.body.w;
    let b = 0.5 * max(len, 0.08 * r0);
    let hw = min(wid, 0.9 * b);
    let c = hinge + dir * (b - 0.08 * r0);
    let side = vec2<f32>(-dir.y, dir.x);
    let q = vec2<f32>(dot(w - c, side), dot(w - c, dir));
    let d = sandworm_vesica(q, b, hw);
    if d > 2.0 || above <= 0.0 {
        return col;
    }
    let hide = rig.dark_col.rgb;
    let sand = rig.tip_col.rgb;
    let yn = clamp(q.y / (2.0 * b) + 0.5, 0.0, 1.0);
    let wy = hw * sqrt(max(1.0 - q.y * q.y / (b * b), 0.02));
    let xn = clamp(q.x / wy, -1.0, 1.0);
    // The leaf is curved across: a normal in screen space.
    let sdir = side.x * ax + side.y * nx;
    let ddir = dir.x * ax + dir.y * nx;
    let n2 = sdir * xn * 0.8 + ddir * 0.25 * (yn - 0.5);
    let n = vec3<f32>(n2, sqrt(max(1.0 - dot(n2, n2), 0.0)));
    let lam = max(dot(n, normalize(vec3<f32>(-0.45, -0.65, 0.6))), 0.0);
    let nz = select(sandworm_noise(p / (5.0 * s)), 0.5, pixel_style());

    // Outside: overlapping arched plates, a keel, sand on the tip.
    var co = hide * (0.88 + 0.2 * nz);
    let ph = fract(yn * 4.5 - 0.35 * xn * xn);
    co *= 0.72 + 0.36 * smoothstep(0.0, 0.5, ph) - 0.3 * smoothstep(0.8, 1.0, ph);
    co *= 1.0 + 0.28 * (1.0 - smoothstep(0.0, 0.14, abs(xn)));
    co = mix(co, sand * 0.85, 0.35 * smoothstep(0.65, 1.0, yn) * (0.5 + 0.5 * nz));
    co *= 0.32 + 0.9 * lam;

    // Inside: wet flesh, darker toward the hinge, a central groove, hooked teeth on the edges.
    let flesh = mix(vec3<f32>(0.62, 0.25, 0.23), rig.ear_col.rgb * 0.75, 0.25);
    var ci = flesh * (0.5 + 0.5 * (1.0 - xn * xn)) * (0.55 + 0.55 * yn);
    ci *= 1.0 - 0.4 * (1.0 - smoothstep(0.0, 0.1, abs(xn)));
    ci += vec3<f32>(0.22, 0.16, 0.14) * (1.0 - smoothstep(0.0, 0.07, abs(xn + 0.4))) * smoothstep(0.25, 0.6, yn) * lam;
    if inner > 0.01 {
        let nt = 7.0;
        let k = clamp(round(yn * nt - 0.5), 1.0, nt - 1.0);
        let ty = ((k + 0.5) / nt - 0.5) * 2.0 * b;
        let wk = hw * sqrt(max(1.0 - ty * ty / (b * b), 0.0));
        let tl = min(0.5 * wk, 0.16 * r0);
        let tb = 0.4 * b / nt;
        let es = select(-1.0, 1.0, q.x > 0.0);
        let ba = vec2<f32>(es * wk * 0.97, ty - tb);
        let bb = vec2<f32>(es * wk * 0.97, ty + tb);
        let tp = vec2<f32>(es * (wk * 0.97 - tl), ty + 1.3 * tb);
        let dt = sandworm_tri(q, ba, bb, tp) - 0.8 * s;
        ci *= 0.65 + 0.35 * smoothstep(0.0, 6.0 * s, dt);
        let ta = clamp(abs(q.x - es * wk * 0.97) / tl, 0.0, 1.0);
        var tc = mix(vec3<f32>(0.95, 0.92, 0.82), sand, 0.12) * (0.5 + 0.55 * ta);
        tc *= select(0.8, 1.05, q.y < mix(ty, tp.y, ta));
        tc = mix(tc, hide * 0.25, smoothstep(-1.4, -0.2, dt));
        ci = mix(ci, tc, cov(dt));
    }
    var cc = mix(co, ci, inner) * shade;
    cc = mix(cc, hide * 0.15, smoothstep(-max(1.5, 2.2 * s), -0.3, d));
    return over(col, cc, cov(d) * above);
}

// A beady eye on the face, `lid` 0 (shut) .. 1, in the head frame (x toward the mouth).
fn sandworm_eye(col: vec4<f32>, w: vec2<f32>, c: vec2<f32>, r: f32, lid: f32, above: f32) -> vec4<f32> {
    let q = w - c;
    let ds = sd_ellipse(vec2<f32>(q.y, q.x), vec2<f32>(0.0), vec2<f32>(1.6 * r, 1.3 * r));
    if ds > 2.0 || above <= 0.0 {
        return col;
    }
    let hide = rig.dark_col.rgb;
    // A sunken socket with a raised brow toward the mouth.
    var c0 = over(col, hide * 0.35, (1.0 - smoothstep(-0.6 * r, 0.0, ds)) * 0.55 * above);
    c0 = over(c0, hide * 1.25, (1.0 - smoothstep(0.0, 0.25 * r, abs(ds + 0.15 * r))) * smoothstep(0.0, 0.6 * r, q.x) * 0.6 * above);
    let lh = max(lid, 0.06);
    let d = sd_ellipse(vec2<f32>(q.y, q.x), vec2<f32>(0.0), vec2<f32>(r, 0.85 * r * lh));
    if d < 2.0 {
        let rn = length(vec2<f32>(q.y / r, q.x / (0.85 * r)));
        var ec = mix(rig.ear_col.rgb * 1.25, vec3<f32>(1.0, 0.92, 0.55), 0.3 * (1.0 - rn));
        ec *= 0.65 + 0.35 * (1.0 - rn * rn);
        // Slit pupil, a glint, the upper lid's shadow.
        ec = mix(ec, vec3<f32>(0.04, 0.02, 0.02), 1.0 - smoothstep(0.12 * r, 0.2 * r, abs(q.y) + 0.1 * r * q.x * q.x / (r * r)));
        ec *= 1.0 - 0.45 * smoothstep(0.1 * r, 0.85 * r * lh, q.x);
        ec = mix(ec, vec3<f32>(1.0), 1.0 - smoothstep(0.08 * r, 0.16 * r, length(q - vec2<f32>(0.25 * r * lh, -0.35 * r))));
        ec = mix(ec, hide * 0.12, smoothstep(-1.5, -0.3, d));
        c0 = over(c0, ec, cov(d) * above);
    }
    return c0;
}

// ---- The worm.
fn fs_sandworm(p0: vec2<f32>) -> vec4<f32> {
    var col = vec4<f32>(0.0);
    let s = rig.body.w;
    let worm = rig.tusk.y > 0.5;
    let r0 = rig.tusk.z;
    let t = rig.cheek.w;
    let sand = rig.tip_col.rgb;
    let hide = rig.dark_col.rgb;
    let p = p0 + vec2<f32>(rig.tusk.w * 7.0 * sin(t * 61.0), 0.0) * step(0.5, rig.tusk.y);
    let gy = sandworm_ground(p.x);
    let above = clamp(gy - p.y + 0.5, 0.0, 1.0);
    let j0 = sandworm_joint(0u);
    let j1 = sandworm_joint(1u);
    let ax = normalize(j0 - j1 + vec2<f32>(0.0, -1e-4));
    let nx = vec2<f32>(-ax.y, ax.x);
    let hu = dot(p - j0, ax);
    let hv = dot(p - j0, nx);
    let open = rig.tusk.x;
    let o = clamp(open, 0.0, 1.1);
    let key = normalize(vec3<f32>(-0.45, -0.65, 0.6));
    let ol = max(1.5, 2.4 * s);
    let pix = pixel_style();
    let belly_side = select(1.0, -1.0, rig.misc.w >= 0.0);

    if worm && above > 0.0 {
        // Body: smooth-joined tapered segments, cut at the mouth rim. Where along the spine
        // and how far across it are blended over the nearby segments, so the rings follow the
        // bends without seams.
        let sp = rig.mouth.y;
        var dsm = 1e9;
        var wsum = 0.0;
        var sgs = 0.0;
        var vs = 0.0;
        var rsum = 0.0;
        var ns = vec2<f32>(0.0);
        for (var i = 0u; i < 23u; i++) {
            let pc = sandworm_piece(i);
            let a = pc[0].xy;
            let ba = pc[1].xy - a;
            let l = max(length(ba), 1e-3);
            let tg = ba / l;
            let h = clamp(dot(p - a, tg) / l, 0.0, 1.0);
            let q = p - a - ba * h;
            let r = mix(pc[0].z, pc[1].z, h);
            let d = sd_cone(p, a, pc[1].xy, pc[0].z, pc[1].z);
            dsm = smin(dsm, d, 0.25 * r0);
            let wt = exp(clamp(-d / (0.12 * r0), -40.0, 40.0));
            wsum += wt;
            sgs += wt * (f32(i) * sp + h * l);
            vs += wt * (tg.x * q.y - tg.y * q.x);
            rsum += wt * r;
            ns += wt * vec2<f32>(-tg.y, tg.x);
        }
        if length(p - j0) < 2.2 * r0 {
            // Cut at the mouth rim, the corners rounded off under the petals.
            dsm = -smin(-dsm, -hu, 0.3 * r0);
        }
        if dsm < 2.0 {
            let sg = sgs / wsum;
            let rl = rsum / wsum;
            let c = clamp(vs / wsum / rl, -1.0, 1.0);
            let side = normalize(ns + vec2<f32>(1e-6));
            let n = vec3<f32>(side * c, sqrt(max(1.0 - c * c, 0.0)));
            let lam = max(dot(n, key), 0.0);
            // Ring plates, bowed round the tube, shingled toward the tail: a lit ridge on each,
            // shadowed where it tucks under the next, a dark groove between.
            let u = sg / (0.3 * r0) + 0.14 * (1.0 - n.z);
            let ring = floor(u);
            let ph = fract(u);
            var cc = hide * (0.72 + 0.38 * smoothstep(0.0, 0.55, ph) - 0.42 * smoothstep(0.72, 1.0, ph));
            // Pixel style: the groove a hard line one block wide.
            let gm = min(ph, 1.0 - ph);
            let groove = select(1.0 - smoothstep(0.0, 0.05, gm), step(gm, 0.5 * px_block() / (0.3 * r0)), pix);
            cc *= 1.0 - 0.55 * groove;
            let ridge = exp(-pow((ph - 0.32) / 0.13, 2.0));
            // Each ring split into plates round the tube, staggered ring to ring.
            let colp = fract(asin(c) / 1.5708 * 2.5 + 0.5 * fract(ring * 0.5) * 2.0);
            let seam = (1.0 - smoothstep(0.0, 0.04, min(colp, 1.0 - colp))) * (1.0 - smoothstep(0.6, 0.95, abs(c)));
            cc *= 1.0 - 0.18 * seam * select(1.0, 0.0, pix);
            // Collar behind the maw.
            cc = mix(cc, hide * 1.1, (1.0 - smoothstep(0.0, 0.25 * r0, sg)) * 0.5);
            // The belly: paler, finer and softer rings.
            let bel = smoothstep(0.25, 0.8, c * belly_side);
            let bu = fract(sg / (0.15 * r0));
            let bcol = mix(hide, sand, 0.45) * 1.12 * (0.92 + 0.1 * smoothstep(0.0, 0.5, bu) - 0.08 * smoothstep(0.8, 1.0, bu));
            cc = mix(cc, bcol, bel);
            // Skin: fine pores and broad mottling; sand settled in the grooves on top (pixel
            // style: flat skin, sand only in the grooves).
            let nz = select(sandworm_noise(p / (5.0 * s)), 0.5, pix);
            let nz2 = select(sandworm_noise(p / (70.0 * s) + vec2<f32>(3.0, 9.0)), 0.3, pix);
            cc *= 0.9 + 0.16 * nz;
            cc = mix(cc, cc * vec3<f32>(1.08, 0.96, 0.86), nz2 * 0.4);
            cc = mix(cc, sand * 0.8, clamp(-n.y, 0.0, 1.0) * (0.55 * groove + 0.22 * smoothstep(0.62, 0.85, nz2)) * (1.0 - bel));
            // Light: key from the upper left, a sheen on the plate ridges, sand bounce below.
            cc *= 0.3 + 0.9 * lam;
            cc += hide * 0.4 * ridge * pow(lam, 4.0) * (1.0 - bel);
            cc += sand * 0.28 * pow(abs(c), 3.0) * clamp(n.y * 2.0 + 0.3, 0.0, 1.0);
            // Darker and dustier where it meets the dune.
            let hg = gy - p.y;
            cc *= 0.62 + 0.38 * smoothstep(0.0, 0.3 * r0, hg);
            cc = mix(cc, sand * 0.7, (1.0 - smoothstep(0.0, 0.45 * r0, hg)) * 0.45 * (0.6 + 0.4 * nz));
            // Edge shading and outline, as the other visitors.
            cc *= 1.0 - 0.12 * smoothstep(-14.0 * s, 0.0, dsm);
            cc = mix(cc, hide * 0.16, smoothstep(-ol, -0.3, dsm));
            col = over(col, cc, cov(dsm) * above);
        }
    }

    let w = vec2<f32>(hu, hv);
    let near_head = worm && length(p - j0) < 3.4 * r0;

    if near_head {
        // Eyes on the face behind the rim: narrowed while closed, wide when it strikes,
        // squeezed shut by a poke.
        let lid = (0.35 + 0.65 * min(o, 1.0)) * (1.0 - 0.9 * rig.tusk.w);
        for (var k = 0; k < 2; k++) {
            let sd = select(-1.0, 1.0, k == 1);
            col = sandworm_eye(col, w, vec2<f32>(-0.34 * r0, sd * 0.4 * r0), 0.09 * r0, lid, above);
        }
        // Back petals (behind the throat, in shadow).
        if o > 0.05 {
            for (var k = 0; k < 2; k++) {
                let sd = select(-1.0, 1.0, k == 1);
                let dir = rot(normalize(vec2<f32>(1.0, -sd * 0.3)), sd * 1.1 * o);
                col = sandworm_petal(col, w, p, vec2<f32>(0.04 * r0, sd * 0.42 * r0), dir, r0 * (0.6 + 0.45 * o), 0.34 * r0, 1.0, 0.6, ax, nx, above);
            }
        }
    }

    // The throat seen at a slant: a fleshy lip, rings of teeth receding into the dark with a
    // glow deep down.
    if worm && o > 0.02 && length(p - j0) < 2.6 * r0 {
        let oc = min(o, 1.0);
        let ru = r0 * (0.1 + 0.32 * oc);
        let rv = r0 * 0.84;
        let de = sd_ellipse(vec2<f32>(hv, hu), vec2<f32>(0.0), vec2<f32>(rv, ru));
        if de < 2.0 {
            let tw = vec2<f32>(hv / rv, hu / ru);
            let rn = length(tw);
            let th = atan2(tw.y, tw.x);
            let flesh = mix(vec3<f32>(0.62, 0.25, 0.23), rig.ear_col.rgb * 0.75, 0.25);
            var cc = mix(vec3<f32>(0.06, 0.02, 0.02), flesh * 0.8, smoothstep(0.1, 0.95, rn));
            cc += rig.ear_col.rgb * (1.0 - smoothstep(0.0, 0.32, rn)) * oc;
            for (var k = 0; k < 4; k++) {
                let fk = f32(k);
                let rr = 0.9 - 0.17 * fk;
                let nt = 26.0 - 4.0 * fk;
                let tl = 0.17 - 0.025 * fk;
                let fr = fract(th * nt / 6.2832 + 0.5 * fk);
                let tri = abs(fr * 2.0 - 1.0);
                let tip = rr - tl * (1.0 - tri);
                let m = smoothstep(tip - 0.015, tip + 0.015, rn) * (1.0 - smoothstep(rr - 0.012, rr + 0.012, rn));
                var tc = mix(vec3<f32>(0.95, 0.92, 0.82), sand, 0.12) * (1.0 - 0.2 * fk);
                tc *= 0.5 + 0.55 * clamp((rr - rn) / tl, 0.0, 1.0);
                tc *= select(0.78, 1.05, fr < 0.5);
                tc = mix(tc, cc * 0.5, 1.0 - smoothstep(0.0, 0.03, rn - tip));
                // A shadow ring under each row.
                cc *= 1.0 - 0.35 * (1.0 - smoothstep(0.0, 0.06, abs(rn - rr - 0.03)));
                cc = mix(cc, tc, m * oc);
            }
            // The lip, lit on its far side.
            let lip = smoothstep(0.86, 0.93, rn);
            cc = mix(cc, flesh * (0.75 + 0.45 * clamp(tw.y, 0.0, 1.0)), lip);
            cc = mix(cc, hide * 0.15, smoothstep(-ol, -0.3, de));
            col = over(col, cc, cov(de) * above);
        }
    }

    // Sand heaped round the body where it comes up through the surface (probed just above it,
    // so the parts still buried don't raise any).
    if worm && p.y > gy - 0.32 * r0 && p.y < gy + 3.0 {
        let dg = sandworm_body_d(vec2<f32>(p.x, gy - 0.1 * r0));
        let n1 = sandworm_noise(vec2<f32>(p.x / (45.0 * s), 3.5)) * 0.75 + 0.25 * sandworm_noise(vec2<f32>(p.x / (9.0 * s), 7.5));
        let ht = r0 * (0.05 + 0.15 * n1) * (1.0 - smoothstep(-0.1 * r0, 0.45 * r0, dg));
        let top = gy - ht;
        if ht > 1.0 && p.y > top - 2.0 {
            let cs = max(u.cell, 1.5);
            let cc0 = vec2<i32>(floor(p / cs));
            let h = hash(u32(cc0.x + 8192) * 7919u + u32(cc0.y + 8192) + u32(t * 8.0) * 31u * u32(p.y < top + 4.0));
            var cc = mix(u.brown.rgb, u.yellow.rgb, f32(h & 255u) / 255.0);
            cc = mix(cc, u.orange.rgb, 0.3);
            cc *= 0.72 + 0.45 * smoothstep(gy, top, p.y);
            col = over(col, cc, cov(top - p.y) * clamp(gy + 3.0 - p.y, 0.0, 1.0));
        }
    }

    // The bulge over the coming worm: a mound of sand heaving along the surface.
    if rig.tail.y > 0.5 {
        let dx = (p.x - rig.tail.x) / rig.tail.z;
        let hb = rig.tail.y * exp(-dx * dx * 1.6) * (1.0 + 0.12 * sin(dx * 9.0 - t * 14.0));
        let top = gy - hb;
        if p.y > top - 2.0 && p.y < gy + 4.0 && hb > 1.0 {
            let cs = max(u.cell, 1.5);
            let cc0 = vec2<i32>(floor(p / cs));
            let h = hash(u32(cc0.x + 8192) * 7919u + u32(cc0.y + 8192) + u32(t * 20.0) * 31u * u32(p.y < top + 6.0));
            var cc = mix(u.brown.rgb, u.yellow.rgb, f32(h & 255u) / 255.0);
            cc = mix(cc, u.orange.rgb, 0.35);
            cc *= 0.8 + 0.35 * smoothstep(top + 30.0 * s, top, p.y);
            col = over(col, cc, cov(top - p.y) * clamp(gy + 4.0 - p.y, 0.0, 1.0));
        }
    }

    // The dredger (inside the mouth only above the rim).
    if rig.cheek.z > 0.5 {
        var hc = sandworm_dredger(p0);
        if rig.eye.w > 0.5 && worm {
            hc *= clamp(hu / 3.0 + 1.0, 0.0, 1.0);
        }
        col = hc + col * (1.0 - hc.a);
    }

    // Side petals and the front one: closed, a pointed armoured dome; opening, the sides peel
    // back and the front one folds down toward us, showing their teeth.
    if near_head {
        let inner = smoothstep(0.25, 0.7, o);
        for (var k = 0; k < 2; k++) {
            let sd = select(-1.0, 1.0, k == 1);
            let dir = rot(normalize(vec2<f32>(1.0, -sd * 0.55)), sd * 1.75 * o);
            let hinge = vec2<f32>(-0.06 * r0, sd * mix(0.72, 0.86, min(o, 1.0)) * r0);
            col = sandworm_petal(col, w, p, hinge, dir, r0 * mix(1.45, 1.2, min(o, 1.0)), mix(0.34, 0.42, min(o, 1.0)) * r0, inner, 1.0, ax, nx, above);
        }
        let fc = cos(3.14159 * min(o, 1.0));
        let fdir = vec2<f32>(select(-1.0, 1.0, fc >= 0.0), 0.0);
        col = sandworm_petal(col, w, p, vec2<f32>(-0.02 * r0, 0.0), fdir, r0 * 1.2 * abs(fc), 0.42 * r0, step(0.5, o), 1.0, ax, nx, above);
    }

    // The lost tread wheel.
    if rig.ear.w > 0.01 {
        let wc = rig.ear.xy;
        let r = 34.0 * s;
        let dw = length(p0 - wc) - r;
        if dw < 2.0 {
            let rr = length(p0 - wc);
            var cc = vec3<f32>(0.13, 0.12, 0.11);
            if rr < 0.62 * r {
                cc = vec3<f32>(0.36, 0.34, 0.32);
                let ang = atan2(p0.y - wc.y, p0.x - wc.x) - rig.ear.z;
                cc *= 1.0 - 0.45 * step(0.8, fract(ang * 5.0 / 6.2832)) * step(0.2 * r, rr);
            }
            cc = mix(cc, vec3<f32>(0.03), smoothstep(-1.6, -0.3, dw));
            col = over(col, cc, cov(dw) * rig.ear.w);
        }
    }

    // "!" and HONK above the dredger.
    let em = rig.mouth.zw;
    if rig.cheek.x > 0.01 {
        let h = 95.0 * s;
        let q = (p0 - em) / h;
        let d = min(sandworm_seg(q, vec2<f32>(0.0, -0.5), vec2<f32>(0.0, 0.18)) - 0.06, length(q - vec2<f32>(0.0, 0.42)) - 0.09) * h;
        col = sandworm_burst(col, p0, em, vec2<f32>(0.6, 0.85) * h, rig.cheek.x);
        col = sandworm_text(col, d, 0.0, rig.cheek.x, vec3<f32>(1.0, 0.25, 0.12));
    }
    if rig.cheek.y > 0.01 {
        let h = 64.0 * s;
        let jit = vec2<f32>(sin(t * 53.0), cos(t * 47.0)) * 3.0 * s;
        let q = (p0 - em - jit) / h + vec2<f32>(1.6, 0.9);
        let d = sandworm_honk(q) * h;
        col = sandworm_burst(col, p0, em + jit - vec2<f32>(0.0, 0.4) * h, vec2<f32>(2.1, 0.95) * h, rig.cheek.y);
        col = sandworm_text(col, d, 0.09 * h, rig.cheek.y, vec3<f32>(1.0, 0.9, 0.3));
    }
    return col;
}
