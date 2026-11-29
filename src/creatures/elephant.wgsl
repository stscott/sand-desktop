// The elephant's drawing (appended to render.wgsl; called by the generated fs_creature
// dispatch). Rig fields as named: body, head, cheek, ear, misc = (ear angle, facing, blink,
// outline), eye, tusk, legs, leg_r, tail, trunk joints, mouth, colours.
// An elephant leg. Hind: hip, knee, foot. Front: hip (high in the shoulder), elbow, wrist
// (rig.trunk[0..1].w for leg 1, [2..3].w for leg 3), foot. Thick columns that barely taper;
// the foot pad is a little wider than the wrist.
fn el_leg(p: vec2<f32>, i: u32, r_hip: f32, r_foot: f32) -> f32 {
    if i % 2u == 0u {
        // Hind: a broad thigh, the flank skin running down to the knee.
        return sd_leg(p, i, r_hip * 1.35, r_foot);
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
    let s = rig.head.z / 80.0;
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

    // Tail with a tuft.
    let dtail = min(
        sd_cone(p, rig.tail.xy, rig.tail.zw, 6.5 * s, 3.5 * s),
        sd_ellipse(p, rig.tail.zw + normalize(rig.tail.zw - rig.tail.xy) * 8.0 * s, vec2<f32>(7.0 * s, 11.0 * s)),
    );
    if dtail < 2.0 {
        col = over(col, mix(dark, dark * 0.7, smoothstep(-outline, 0.0, dtail)), cov(dtail));
    }

    // Main silhouette: body, head, cheek, near legs and trunk, smoothly joined.
    // The body in its own (slope-tilted) frame.
    let pb = rig.body.xy + rot(p - rig.body.xy, -bitcast<f32>(rig._p0));
    var d = sd_ellipse(pb, rig.body.xy, rig.body.zw);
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
        // Leg creases where the near legs meet the body, and shading low on the legs.
        let dleg = min(dl2, dl3);
        if dleg < 0.0 {
            c *= 1.0 - 0.10 * smoothstep(-2.0 * s, 0.0, dleg);
        }
        // Rosy cheek.
        let dch = sd_circle(p, rig.cheek.xy + vec2<f32>(-4.0 * s * facing, -2.0 * s), rig.cheek.z * 0.55);
        c = mix(c, mix(c, rig.ear_col.rgb * 1.15, 0.6), (1.0 - smoothstep(-8.0 * s, 6.0 * s, dch)) * (0.35 + 0.35 * rig.cheek.w));
        // Ambient occlusion toward the silhouette edge, then a dark outline.
        c *= 1.0 - 0.14 * smoothstep(-22.0 * s, 0.0, d);
        c = mix(c, dark * 0.75, smoothstep(-outline, -0.3, d));
        col = over(col, c, cov(d));
    }

    // Toenails on the near feet.
    for (var i = 2; i < 4; i++) {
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
        c = mix(c, dark * 0.75, smoothstep(-outline, -0.3, de));
        col = over(col, c, cov(de));
    }

    // Eye with a highlight; it blinks.
    let er = rig.eye.z;
    let deye = sd_ellipse(p, rig.eye.xy, vec2<f32>(er, max(er * (1.0 - 0.92 * rig.misc.z), 0.6)));
    if deye < 2.0 {
        col = over(col, vec3<f32>(0.08, 0.06, 0.07), cov(deye));
        let dhl = sd_circle(p, rig.eye.xy + vec2<f32>(-0.3 * er * facing, -0.38 * er), er * 0.36);
        col = over(col, vec3<f32>(0.95), cov(dhl) * (1.0 - rig.misc.z));
    }
    return col;
}
