// Draws the grid as a soft, lit sand surface. Output is premultiplied alpha.

struct U {
    w: u32,
    h: u32,
    cell: f32,
    opacity: f32,
    win_opacity: f32,
    accent_strength: f32,
    hidden: u32,
    _p0: u32,
    brown: vec4<f32>,
    yellow: vec4<f32>,
    orange: vec4<f32>,
    accent: vec4<f32>,
};

struct Win {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
};

struct Wins {
    n: u32,
    _p0: u32,
    _p1: u32,
    _p2: u32,
    r: array<Win, 64>,
};

@group(0) @binding(0) var<storage, read> grid: array<u32>;
@group(0) @binding(1) var<uniform> u: U;
@group(0) @binding(2) var shade: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;
@group(0) @binding(4) var<storage, read> wins: Wins;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(i & 2u) * 2.0 - 1.0;
    return vec4<f32>(x, y, 0.0, 1.0);
}

fn hash(x: u32) -> u32 {
    var v = x;
    v ^= v >> 16u;
    v *= 0x7feb352du;
    v ^= v >> 15u;
    v *= 0x846ca68bu;
    v ^= v >> 16u;
    return v;
}

fn cellv(x: i32, y: i32) -> u32 {
    if x < 0 || y < 0 || x >= i32(u.w) || y >= i32(u.h) {
        return 0u;
    }
    return grid[u32(y) * u.w + u32(x)];
}

fn grain_colour(v: u32) -> vec3<f32> {
    let seed = v & 0xffffffu;
    if (v & 0x40000000u) == 0u {
        // Own colour (dissolved window pixel).
        return vec3<f32>(f32((seed >> 16u) & 255u), f32((seed >> 8u) & 255u), f32(seed & 255u)) / 255.0;
    }
    let h = hash(seed);
    let t = f32(h & 255u) / 255.0;
    var col: vec3<f32>;
    if t < 0.5 {
        col = mix(u.brown.rgb, u.orange.rgb, t * 2.0);
    } else {
        col = mix(u.orange.rgb, u.yellow.rgb, (t - 0.5) * 2.0);
    }
    col *= 0.88 + 0.22 * f32((h >> 8u) & 255u) / 255.0;
    let acc = f32((h >> 16u) & 255u) / 255.0;
    return mix(col, u.accent.rgb, u.accent_strength * acc * acc);
}

fn over_window(x: i32, y: i32) -> bool {
    for (var i = 0u; i < wins.n; i++) {
        let r = wins.r[i];
        if x >= r.x0 && x < r.x1 && y >= r.y0 && y < r.y1 {
            return true;
        }
    }
    return false;
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if u.hidden != 0u {
        return vec4<f32>(0.0);
    }
    let cp = pos.xy / u.cell;
    let cx = i32(floor(cp.x));
    let cy = i32(floor(cp.y));
    let f = fract(cp);
    let dims = vec2<f32>(f32(u.w), f32(u.h));
    let uv = cp / dims;
    let s = textureSampleLevel(shade, samp, uv, 0.0);

    var v = cellv(cx, cy);
    // Smooth body from the blurred occupancy, plus a round dot for every grain so single
    // falling grains stay visible.
    let body = smoothstep(0.30, 0.50, s.r);
    let bead = select(0.0, 1.0 - smoothstep(0.40, 0.62, length(f - vec2<f32>(0.5))), v != 0u);
    let alpha = max(body, bead);
    if alpha <= 0.003 {
        return vec4<f32>(0.0);
    }
    if v == 0u {
        // Fringe pixel of the smoothed surface: borrow a neighbour's grain colour.
        let o = vec2<i32>(select(-1, 1, f.x > 0.5), select(-1, 1, f.y > 0.5));
        v = max(max(cellv(cx, cy + o.y), cellv(cx + o.x, cy)), cellv(cx + o.x, cy + o.y));
        if v == 0u {
            v = 0x40000000u | 0x20000000u | (hash(u32(cx) * 31u + u32(cy)) & 0xffffffu);
        }
    }
    var col = grain_colour(v);
    if v >= 0x80000000u {
        col *= 0.8; // packed groove wall, like damp sand
    }

    // Sub-cell speckle so cells never read as flat squares.
    let px = vec2<u32>(pos.xy);
    let sp = f32(hash(px.x * 1973u + px.y * 9277u + (v & 0xffffu)) & 255u) / 255.0;
    col *= 0.92 + 0.16 * sp;

    // Lighting from the top-left on the blurred surface normal.
    let t = 1.0 / dims;
    let gx = textureSampleLevel(shade, samp, uv + vec2<f32>(t.x, 0.0), 0.0).r
        - textureSampleLevel(shade, samp, uv - vec2<f32>(t.x, 0.0), 0.0).r;
    let gy = textureSampleLevel(shade, samp, uv + vec2<f32>(0.0, t.y), 0.0).r
        - textureSampleLevel(shade, samp, uv - vec2<f32>(0.0, t.y), 0.0).r;
    let n = normalize(vec3<f32>(-gx, -gy, 0.45));
    let l = normalize(vec3<f32>(-0.5, -0.8, 0.6));
    col *= 0.62 + 0.55 * max(dot(n, l), 0.0);
    // Brighter rim on exposed, upward-facing surface grains; darker deeper down.
    let rim = smoothstep(0.85, 0.45, s.r) * smoothstep(0.0, 0.25, gy);
    col = mix(col, vec3<f32>(1.0), 0.18 * rim);
    col *= 1.0 - 0.32 * s.g;

    let op = select(u.opacity, u.win_opacity, over_window(cx, cy));
    let a = alpha * op;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}

// ---------------------------------------------------------------------------------------
// Creatures: the rig is drawn as smooth signed-distance shapes inside its bounding box, and
// particles (grains being sucked, shot or puffed) as soft dots. Both blend over the sand.

struct Rig {
    on: u32,
    _p0: u32,
    _p1: u32,
    _p2: u32,
    bbox: vec4<f32>,
    body: vec4<f32>,
    head: vec4<f32>,
    cheek: vec4<f32>,
    ear: vec4<f32>,
    misc: vec4<f32>,
    eye: vec4<f32>,
    tusk: vec4<f32>,
    legs: array<vec4<f32>, 4>,
    leg_r: vec4<f32>,
    tail: vec4<f32>,
    trunk: array<vec4<f32>, 12>,
    mouth: vec4<f32>,
    body_col: vec4<f32>,
    dark_col: vec4<f32>,
    ear_col: vec4<f32>,
    tip_col: vec4<f32>,
};

struct Particle {
    x: f32,
    y: f32,
    v: u32,
    size: f32,
};

@group(0) @binding(5) var<uniform> rig: Rig;
@group(0) @binding(6) var<storage, read> parts: array<Particle>;

fn screen_px() -> vec2<f32> {
    return vec2<f32>(f32(u.w), f32(u.h)) * u.cell;
}

fn to_ndc(p: vec2<f32>) -> vec4<f32> {
    let s = screen_px();
    return vec4<f32>(p.x / s.x * 2.0 - 1.0, 1.0 - p.y / s.y * 2.0, 0.0, 1.0);
}

struct CreatureOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) px: vec2<f32>,
};

@vertex
fn vs_creature(@builtin(vertex_index) i: u32) -> CreatureOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0), vec2<f32>(1.0, 1.0), vec2<f32>(0.0, 1.0),
    );
    var o: CreatureOut;
    let p = mix(rig.bbox.xy, rig.bbox.zw, corners[i]);
    o.px = p;
    o.pos = select(vec4<f32>(-2.0, -2.0, 0.0, 1.0), to_ndc(p), rig.on != 0u);
    return o;
}

fn sd_circle(p: vec2<f32>, c: vec2<f32>, r: f32) -> f32 {
    return length(p - c) - r;
}

fn sd_ellipse(p: vec2<f32>, c: vec2<f32>, r: vec2<f32>) -> f32 {
    let q = (p - c) / r;
    let k = length(q);
    return (k - 1.0) * min(r.x, r.y) * (0.5 + 0.5 * min(k, 1.5) / max(k, 1e-3));
}

fn rot(v: vec2<f32>, a: f32) -> vec2<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec2<f32>(c * v.x - s * v.y, s * v.x + c * v.y);
}

// Tapered capsule (round cone) from a (radius r1) to b (radius r2).
fn sd_cone(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, r1: f32, r2: f32) -> f32 {
    let ba = b - a;
    let l2 = dot(ba, ba);
    if l2 < 1e-4 {
        return length(p - a) - max(r1, r2);
    }
    let rr = r1 - r2;
    let a2 = l2 - rr * rr;
    let il2 = 1.0 / l2;
    let pa = p - a;
    let y = dot(pa, ba);
    let z = y - l2;
    let xv = pa * l2 - ba * y;
    let x2 = dot(xv, xv);
    let y2 = y * y * l2;
    let z2 = z * z * l2;
    let k = sign(rr) * rr * rr * x2;
    if sign(z) * a2 * z2 > k {
        return sqrt(x2 + z2) * il2 - r2;
    }
    if sign(y) * a2 * y2 < k {
        return sqrt(x2 + y2) * il2 - r1;
    }
    return (sqrt(x2 * a2 * il2) + y * rr) * il2 - r1;
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = clamp(0.5 + 0.5 * (b - a) / k, 0.0, 1.0);
    return mix(b, a, h) - k * h * (1.0 - h);
}

fn cov(d: f32) -> f32 {
    return clamp(0.5 - d, 0.0, 1.0);
}

fn over(dst: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    return vec4<f32>(c * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

@fragment
fn fs_creature(in: CreatureOut) -> @location(0) vec4<f32> {
    let p = in.px;
    let s = rig.head.z / 80.0;
    let facing = select(-1.0, 1.0, rig.misc.y >= 0.0);
    let body = rig.body_col.rgb;
    let dark = rig.dark_col.rgb;
    let outline = rig.misc.w;
    var col = vec4<f32>(0.0);

    // Far legs, a shade darker (in shadow behind the body).
    let lr = rig.leg_r;
    let dfar = min(
        sd_cone(p, rig.legs[0].xy, rig.legs[0].zw, lr.x, lr.y),
        sd_cone(p, rig.legs[1].xy, rig.legs[1].zw, lr.x, lr.y),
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
    var d = sd_ellipse(p, rig.body.xy, rig.body.zw);
    d = smin(d, sd_circle(p, rig.head.xy, rig.head.z), rig.head.w);
    d = smin(d, sd_circle(p, rig.cheek.xy, rig.cheek.z), 10.0 * s);
    let dl2 = sd_cone(p, rig.legs[2].xy, rig.legs[2].zw, lr.x, lr.y);
    let dl3 = sd_cone(p, rig.legs[3].xy, rig.legs[3].zw, lr.x, lr.y);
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
        let hl = sd_ellipse(p, rig.body.xy + vec2<f32>(-0.15 * rig.body.z * facing, -0.62 * rig.body.w), vec2<f32>(0.55 * rig.body.z, 0.2 * rig.body.w));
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
            let dn = max(sd_circle(p, nc, 0.26 * lr.y), sd_cone(p, rig.legs[i].xy, rig.legs[i].zw, lr.x, lr.y));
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

struct ParticleOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec3<f32>,
};

@vertex
fn vs_particle(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> ParticleOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let pt = parts[n];
    let c = corners[i];
    var o: ParticleOut;
    o.pos = to_ndc(vec2<f32>(pt.x, pt.y) + c * pt.size);
    o.uv = c;
    o.col = grain_colour(pt.v);
    return o;
}

@fragment
fn fs_particle(in: ParticleOut) -> @location(0) vec4<f32> {
    let a = (1.0 - smoothstep(0.55, 1.0, length(in.uv))) * u.opacity;
    return vec4<f32>(in.col * a, a);
}

// ---------------------------------------------------------------------------------------
// Ants: tiny side-view ants drawn as signed-distance shapes in a rotated sprite quad.

struct Ant {
    x: f32,
    y: f32,
    angle: f32,
    phase: f32,
    carry: u32,
    size: f32,
    _p0: f32,
    _p1: f32,
};

@group(0) @binding(7) var<storage, read> ants: array<Ant>;

struct AntOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) idx: u32,
};

@vertex
fn vs_ant(@builtin(vertex_index) i: u32, @builtin(instance_index) n: u32) -> AntOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let a = ants[n];
    let c = corners[i] * 1.25;
    // Keep the ant upright when it walks left: mirror instead of rotating upside down.
    var ang = a.angle;
    var flip = 1.0;
    if cos(ang) < -0.01 {
        ang = ang - 3.14159265;
        flip = -1.0;
    }
    let world = vec2<f32>(a.x, a.y) + rot(vec2<f32>(c.x * flip, c.y), ang) * a.size;
    var o: AntOut;
    o.pos = to_ndc(world);
    o.local = c;
    o.idx = n;
    return o;
}

fn seg_d(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let ab = b - a;
    let t = clamp(dot(p - a, ab) / max(dot(ab, ab), 1e-5), 0.0, 1.0);
    return length(p - a - ab * t);
}

@fragment
fn fs_ant(in: AntOut) -> @location(0) vec4<f32> {
    let a = ants[in.idx];
    let p = in.local; // ant faces +x, y down; units of `size`
    let px = 1.0 / a.size; // one pixel in local units
    let ph = a.phase * 6.2831853;
    // Body: abdomen, petiole, thorax, head.
    var d = sd_ellipse(p, vec2<f32>(-0.52, -0.02), vec2<f32>(0.36, 0.25));
    d = min(d, sd_ellipse(p, vec2<f32>(-0.13, 0.0), vec2<f32>(0.11, 0.07)));
    d = min(d, sd_ellipse(p, vec2<f32>(0.08, -0.04), vec2<f32>(0.19, 0.13)));
    d = min(d, sd_ellipse(p, vec2<f32>(0.42, -0.08), vec2<f32>(0.16, 0.14)));
    // Six legs (three visible pairs, near and far), alternating tripod gait.
    var dl = 1e9;
    for (var k = 0; k < 3; k++) {
        let hip = vec2<f32>(-0.02 + f32(k) * 0.1, 0.04);
        for (var s = 0; s < 2; s++) {
            let g = select(0.0, 3.14159, ((k + s) % 2) == 1);
            let swing = sin(ph + g) * 0.16;
            let lift = max(0.0, cos(ph + g)) * 0.08;
            let knee = hip + vec2<f32>((f32(k) - 1.0) * 0.22 + swing * 0.5, 0.2 - lift * 0.5);
            let foot = vec2<f32>(hip.x + (f32(k) - 1.0) * 0.36 + swing, 0.42 - lift);
            dl = min(dl, min(seg_d(p, hip, knee), seg_d(p, knee, foot)) - 0.025 - 0.4 * px);
        }
    }
    // Antennae, bent forward and up.
    let ab = vec2<f32>(0.52, -0.18);
    let ae = vec2<f32>(0.66, -0.4 + 0.04 * sin(ph * 2.0));
    let at = vec2<f32>(0.84, -0.3);
    dl = min(dl, min(seg_d(p, ab, ae), seg_d(p, ae, at)) - 0.015 - 0.35 * px);
    let body = mix(vec3<f32>(0.06, 0.045, 0.04), u.brown.rgb * 0.35, 0.35);
    var col = vec4<f32>(0.0);
    // A faint light outline so dark ants read on dark backgrounds and in tunnels.
    let rim = clamp(0.5 - (min(d, dl) - 1.1 * px) / px, 0.0, 1.0);
    col = over(col, vec3<f32>(0.62, 0.58, 0.52), rim * 0.55);
    let cl = clamp(0.5 - dl / px, 0.0, 1.0);
    col = over(col, body * 0.85, cl);
    let cb = clamp(0.5 - d / px, 0.0, 1.0);
    // A glint on the back.
    let gl = 1.0 - smoothstep(0.0, 0.12, length(p - vec2<f32>(-0.55, -0.15)));
    col = over(col, body + vec3<f32>(0.25) * gl, cb);
    // A grain in the mandibles when hauling.
    if a.carry != 0u {
        let dg = length(p - vec2<f32>(0.66, 0.02)) - 0.17;
        col = over(col, grain_colour(a.carry), clamp(0.5 - dg / px, 0.0, 1.0));
    }
    return col * u.opacity;
}
