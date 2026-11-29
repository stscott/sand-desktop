// Draws the grid as a soft, lit sand surface. Output is premultiplied alpha.

struct U {
    w: u32,
    h: u32,
    cell: f32,
    opacity: f32,
    win_opacity: f32,
    accent_strength: f32,
    hidden: u32,
    // Dissolve ghost cells with a band above this are still drawn.
    ghost_t: u32,
    brown: vec4<f32>,
    yellow: vec4<f32>,
    orange: vec4<f32>,
    accent: vec4<f32>,
    colony: vec4<i32>,
    // Cells left transparent (drawn by the colony pane instead); all 0 = none.
    cut: vec4<i32>,
    // Target origin and size in pixels: the full surface, or the colony pane's sub-rect.
    view: vec4<f32>,
    // Visitors: x unused (the style is the shader's `STYLE`), y = pixel/mono block size in
    // pixels (a whole number of cells), z = ascii character cell width or comic dot pitch in pixels.
    style: vec4<f32>,
    // Theme foreground and background: mono ink and paper, ascii text shade.
    ink: vec4<f32>,
    paper: vec4<f32>,
    // The theme's 16 terminal colours: the term style's palette.
    ansi: array<vec4<f32>, 16>,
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
@group(0) @binding(8) var<storage, read> ghost: array<u32>;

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

// Inside the ant colony, an empty cell with sand somewhere above it is a tunnel: draw a dark
// back wall (like an ant farm) instead of letting the desktop show through.
fn tunnel_wall(pos: vec2<f32>, cx: i32, cy: i32) -> vec4<f32> {
    let c = u.colony;
    if cx < c.x || cx >= c.z || cy < c.y || cy >= c.w {
        return vec4<f32>(0.0);
    }
    var covered = false;
    for (var k = 1; k <= 40; k++) {
        if cellv(cx, cy - k) != 0u {
            covered = true;
            break;
        }
    }
    if !covered {
        return vec4<f32>(0.0);
    }
    let px = vec2<u32>(pos);
    let sp = f32(hash(px.x * 1973u + px.y * 9277u) & 255u) / 255.0;
    let col = u.brown.rgb * (0.22 + 0.06 * sp);
    let a = u.opacity * 0.95;
    return vec4<f32>(col * a, a);
}

// What shows under the sand: a dissolving window's not-yet-crumbled pixel (opaque, as the
// window was), else the colony's tunnel wall, else nothing.
fn under(pos: vec2<f32>, cx: i32, cy: i32) -> vec4<f32> {
    if cx >= 0 && cy >= 0 && cx < i32(u.w) && cy < i32(u.h) {
        let g = ghost[u32(cy) * u.w + u32(cx)];
        if (g >> 24u) > u.ghost_t {
            return vec4<f32>(f32((g >> 16u) & 255u), f32((g >> 8u) & 255u), f32(g & 255u), 255.0) / 255.0;
        }
    }
    return tunnel_wall(pos, cx, cy);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    if u.hidden != 0u {
        return vec4<f32>(0.0);
    }
    let gpos = pos.xy + u.view.xy;
    let cp = gpos / u.cell;
    let cx = i32(floor(cp.x));
    let cy = i32(floor(cp.y));
    let k = u.cut;
    if cx >= k.x && cx < k.z && cy >= k.y && cy < k.w {
        return vec4<f32>(0.0);
    }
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
        return under(gpos, cx, cy);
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
    let px = vec2<u32>(gpos);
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
    let sand = vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
    if a < 0.999 {
        return sand + under(gpos, cx, cy) * (1.0 - a);
    }
    return sand;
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
    // Leg joints (knee or hock) for legs 0..3: knees[0].xy, knees[0].zw, knees[1].xy, knees[1].zw.
    // All zero: the legs are drawn straight.
    knees: array<vec4<f32>, 2>,
    // Constellation style: stars (xy, magnitude, joined star + 1) and the twinkle clock (x, s).
    stars: array<vec4<f32>, 24>,
    twinkle: vec4<f32>,
    // Dali and psychedelic styles (src/creatures/stylegeo.rs). Dali: [0] ground line under the
    // visitor (x, y, slope) and leg zone height; [1] leg stretch, thinning per side, unused,
    // visit time; [2].x visitor height. Psychedelic: [1].w.
    geo: array<vec4<f32>, 3>,
};

struct Particle {
    x: f32,
    y: f32,
    v: u32,
    size: f32,
};

@group(0) @binding(5) var<uniform> rig: Rig;
@group(0) @binding(6) var<storage, read> parts: array<Particle>;

fn to_ndc(p: vec2<f32>) -> vec4<f32> {
    let q = p - u.view.xy;
    return vec4<f32>(q.x / u.view.z * 2.0 - 1.0, 1.0 - q.y / u.view.w * 2.0, 0.0, 1.0);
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
    let b = quad_box();
    let p = mix(b.xy, b.zw, corners[i]);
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

// A leg's joint: the creature's knee, or the hip-foot midpoint if it set none.
fn leg_knee(i: u32) -> vec2<f32> {
    let k = rig.knees[i / 2u];
    let v = select(k.zw, k.xy, i % 2u == 0u);
    if v.x == 0.0 && v.y == 0.0 {
        return mix(rig.legs[i].xy, rig.legs[i].zw, 0.5);
    }
    return v;
}

// Leg `i` as two tapered segments, hip to joint to foot, smoothly joined at the joint.
fn sd_leg(p: vec2<f32>, i: u32, r_hip: f32, r_foot: f32) -> f32 {
    let k = leg_knee(i);
    let rk = mix(r_hip, r_foot, 0.55);
    return smin(sd_cone(p, rig.legs[i].xy, k, r_hip, rk), sd_cone(p, k, rig.legs[i].zw, rk, r_foot), 0.3 * rk);
}

// Clay style only: `cov` remembers its last (distance, coverage) pair so `over` can tell
// which part's signed distance a layer was drawn with, and `over` keeps the topmost covering
// layer in `clay_top` (x distance in px, or 1e9 if none; y coverage of what lies under it;
// z 1 for a wet part (an eye); w distance of the covering layer just under it, or 1e9).
// Other styles compile these out.
var<private> clay_cov: vec2<f32>;
var<private> clay_top: vec4<f32>;

fn cov(d: f32) -> f32 {
    let a = clamp(0.5 - d, 0.0, 1.0);
    if STYLE == STYLE_CLAY {
        clay_cov = vec2<f32>(d, a);
    }
    return a;
}

// Clay style: a covering layer of signed distance `d` over `under` coverage, if `on`.
fn clay_layer(on: bool, d: f32, under: f32, wet: f32) {
    clay_top = select(clay_top, vec4<f32>(d, under, wet, select(1e9, clay_top.x, under >= 0.5)), on);
}

fn over(dst: vec4<f32>, c: vec3<f32>, a: f32) -> vec4<f32> {
    if STYLE == STYLE_CLAY {
        // A layer drawn without `cov` (a painted mark) keeps the part under it.
        clay_layer(a >= 0.5 && a == clay_cov.y, clay_cov.x, dst.a, 0.0);
    }
    return vec4<f32>(c * a + dst.rgb * (1.0 - a), a + dst.a * (1.0 - a));
}

// Heart, y up, spanning about y 0..1 and x -0.5..0.5 (Inigo Quilez).
fn sd_heart(q: vec2<f32>) -> f32 {
    let p = vec2<f32>(abs(q.x), q.y);
    if p.y + p.x > 1.0 {
        return length(p - vec2<f32>(0.25, 0.75)) - 0.35355;
    }
    let a = p - vec2<f32>(0.0, 1.0);
    let b = p - vec2<f32>(0.5) * max(p.x + p.y, 0.0);
    return sqrt(min(dot(a, a), dot(b, b))) * sign(p.x - p.y);
}

// Each creature's `fn fs_<name>(p: vec2<f32>) -> vec4<f32>` (src/creatures/<name>.wgsl) is
// appended after this file, followed by the generated `creature_at(p)` that switches on rig.on
// (the creature's id in the registry), and `fs_creature`, which calls the path for `STYLE`
// (0 smooth, 1 pixel, 2 ascii, 3 mono, ...; prepended to this file with a `STYLE_<NAME>`
// constant for each and `PIXEL_STYLE`): every `creature_at` call
// inlines all the creatures, so each style's shader holds only its own.

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn unpremul(s: vec4<f32>) -> vec3<f32> {
    return s.rgb / max(s.a, 1e-4);
}

// Flat shading bands: brightness snapped to steps of 1/5, hue kept, so gradients and rim lights
// become a few clean tones per colour. Near-blacks (outlines, pupils) stay as they are.
fn posterize(c: vec3<f32>) -> vec3<f32> {
    let n = 5.0;
    let l = luma(c);
    if l < 0.5 / n {
        return c;
    }
    let q = max(floor(l * n + 0.5), 1.0) / n;
    return clamp(c * q / l, vec3<f32>(0.0), vec3<f32>(1.0));
}

// For creature shaders: whether visitors draw in pixel style (or ascii, mono, term and cutout,
// which build on the same simplified drawing), and its block size in pixels. Creatures use them
// to simplify for the coarse grid: features sized and snapped to whole blocks, fine textures
// replaced by flat tone, no drawn rims of their own. Cutout's grid is 1 px: the simplified
// drawing at full resolution.
fn pixel_style() -> bool {
    return PIXEL_STYLE;
}

// For creature shaders: whether visitors draw as paper cutouts (`px_eye` then draws a cutout eye).
fn cutout_style() -> bool {
    return STYLE == STYLE_CUTOUT;
}

// For creature shaders: whether visitors draw as a printed comic (`px_eye` then draws a comic eye).
fn comic_style() -> bool {
    return STYLE == STYLE_COMIC;
}

// A comic-style eye for the eye `px_eye` would draw at `c` with radius `r`: clean white in a
// bold ink ring, a big black pupil toward `look` with a white highlight up-left, `lid` covering
// it from the top in `lid_col` above an ink line (shut: a thick ink line). Alpha 0 outside.
fn comic_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, lid: f32, lid_col: vec3<f32>) -> vec4<f32> {
    let rr = max(r, 2.5) * 1.15;
    let q = p - c;
    let d = length(q * vec2<f32>(1.0, 0.92)) - rr;
    let ink = vec4<f32>(0.02, 0.02, 0.03, 1.0);
    let lw = max(1.6, 0.16 * rr);
    if d > 0.0 {
        return vec4<f32>(0.0);
    }
    if d > -lw {
        return ink;
    }
    if lid > 0.85 {
        return select(vec4<f32>(lid_col, 1.0), ink, abs(q.y - 0.15 * rr) < lw);
    }
    let ly = (2.0 * lid - 1.0) * rr;
    if q.y < ly - lw {
        return vec4<f32>(lid_col, 1.0);
    }
    if q.y < ly && lid > 0.05 {
        return ink;
    }
    let pc = clamp(look, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.35 * rr;
    let pr = 0.5 * rr;
    if length(q - pc - vec2<f32>(-0.3, -0.3) * pr) < max(0.32 * pr, 1.0) {
        return vec4<f32>(1.0, 1.0, 1.0, 1.0);
    }
    if length(q - pc) < pr {
        return ink;
    }
    return vec4<f32>(0.98, 0.98, 0.96, 1.0);
}

// A cutout-style eye for the eye `px_eye` would draw at `c` with radius `r`: a big upright
// white oval with a small black dot pupil toward `look`, `lid` covering it from the top in
// `lid_col` (shut: a lid-coloured slit). Hard edges, alpha 0 outside.
fn cutout_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, lid: f32, lid_col: vec3<f32>) -> vec4<f32> {
    let rr = max(r, 2.0) * vec2<f32>(1.25, 1.5);
    let q = (p - c) / rr;
    if dot(q, q) > 1.0 {
        return vec4<f32>(0.0);
    }
    if lid > 0.85 {
        return select(vec4<f32>(0.0), vec4<f32>(lid_col, 1.0), abs(q.y - 0.1) < max(0.18, 1.2 / rr.y));
    }
    if q.y < 2.0 * lid - 1.0 {
        return vec4<f32>(lid_col, 1.0);
    }
    let pc = clamp(look, vec2<f32>(-1.0), vec2<f32>(1.0)) * vec2<f32>(0.45, 0.4);
    let pr = max(0.3, 1.3 / rr.x);
    if length((q - pc) * rr / rr.x) < pr {
        return vec4<f32>(0.02, 0.02, 0.02, 1.0);
    }
    return vec4<f32>(0.97, 0.96, 0.92, 1.0);
}

fn px_block() -> f32 {
    return max(u.style.y, 1.0);
}

// The centre of the pixel-style block holding `p`.
fn px_snap(p: vec2<f32>) -> vec2<f32> {
    let b = px_block();
    return (floor(p / b) + 0.5) * b;
}

// For creature shaders: whether eyes go through `px_eye` (every pixel-based style, and clay,
// where it draws a glossy clay ball instead, and marble, a carved statue eye).
fn styled_eyes() -> bool {
    return PIXEL_STYLE || STYLE == STYLE_CLAY || STYLE == STYLE_MARBLE || STYLE == STYLE_DECO || STYLE == STYLE_MONET || STYLE == STYLE_VANGOGH || STYLE == STYLE_PSYCHEDELIC;
}

// For creature shaders: whether visitors are drawn as claymation (eyes as `px_eye` clay balls).
fn clay_style() -> bool {
    return STYLE == STYLE_CLAY;
}

// For creature shaders: the weight of a decorative ripple added to a part's distance `d`
// (scalloped feathers, fur spikes, a tuft), 1. In clay it fades out over `w` px inside the
// edge, so the ripple only shapes the outline and the lump inside stays smooth.
fn ripple_w(d: f32, w: f32) -> f32 {
    if STYLE == STYLE_CLAY {
        return smoothstep(-w, 0.0, d);
    }
    return 1.0;
}

// A pixel-style cartoon eye on the block grid, centred near `c` (px) with radius `r` (px): a
// square of whole blocks (at least 2x2, corners cut from 4x4 up) in `white`, a pupil half as
// wide (at least 1 block) toward `look` with a 1-block glint once it is 2 blocks, and `lid`
// 0..1 covering it from the top in `lid_col` (shut: a lid-coloured line along the bottom).
// A dark `white` with a light `pupil` is a beady eye: the pupil is a single glint block.
// Alpha 0 outside.
fn px_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, white: vec3<f32>, pupil: vec3<f32>, lid: f32, lid_col: vec3<f32>) -> vec4<f32> {
    if cutout_style() {
        return cutout_eye(p, c, r, look, lid, lid_col);
    }
    if comic_style() {
        return comic_eye(p, c, r, look, lid, lid_col);
    }
    if STYLE == STYLE_CLAY {
        return clay_eye(p, c, r, look, white, pupil, lid, lid_col);
    }
    if STYLE == STYLE_DECO {
        let e = deco_eye(p, c, r, look, white, pupil, lid);
        eye_hit = eye_hit || e.a > 0.0;
        return e;
    }
    if STYLE == STYLE_MONET || STYLE == STYLE_VANGOGH {
        let e = paint_eye(p, c, r, look, white, pupil, lid, lid_col, STYLE == STYLE_VANGOGH);
        eye_hit = eye_hit || e.a > 0.0;
        return e;
    }
    if STYLE == STYLE_PSYCHEDELIC {
        let e = psy_eye(p, c, r, look, lid, lid_col);
        eye_hit = eye_hit || e.a > 0.0;
        return e;
    }
    if STYLE == STYLE_MARBLE {
        return marble_eye(p, c, r, look, white, pupil, lid);
    }
    let b = px_block();
    let n = max(2.0, round(2.0 * r / b));
    let k = floor(p / b) - round(c / b - 0.5 * n);
    if any(k < vec2<f32>(0.0)) || any(k >= vec2<f32>(n)) {
        return vec4<f32>(0.0);
    }
    let e = min(k, vec2<f32>(n - 1.0) - k);
    if n >= 4.0 && all(e == vec2<f32>(0.0)) {
        return vec4<f32>(0.0);
    }
    if lid > 0.85 {
        return select(vec4<f32>(0.0), vec4<f32>(lid_col, 1.0), k.y == n - 1.0);
    }
    if k.y < floor(lid * n + 0.5) {
        return vec4<f32>(lid_col, 1.0);
    }
    // Mosaic: white tiles round a single dark tile pupil.
    let mosaic = STYLE == STYLE_MOSAIC && luma(pupil) < luma(white);
    let m = select(max(1.0, floor(0.5 * n)), 1.0, luma(pupil) > luma(white) || mosaic);
    let mid = floor(0.5 * (n - m));
    // From 4x4 up the pupil stays one block in from the edge (the corners are cut).
    let inset = select(0.0, 1.0, n >= 4.0 && m < n - 2.0);
    let lo = vec2<f32>(
        select(select(mid, n - m - inset, look.x > 0.35), inset, look.x < -0.35),
        select(select(mid, n - m - inset, look.y > 0.35), inset, look.y < -0.35),
    );
    let pk = k - lo;
    if all(pk >= vec2<f32>(0.0)) && all(pk < vec2<f32>(m)) {
        let glint = m >= 2.0 && all(pk == vec2<f32>(0.0));
        return vec4<f32>(select(pupil, white, glint), 1.0);
    }
    return vec4<f32>(select(white, MOSAIC_STONES[0], mosaic), 1.0);
}

// Pixel style: the creature sampled once per block (u.style.y px, aligned to the sand grid so
// its pixels line up with grains). Coverage is the block centre's, thresholded; covered blocks
// next to an uncovered one are the one-block outline in the creature's dark colour, except a
// one-block-thin part (a handle, an antenna, a tassel), which keeps its own colour. Four
// sub-samples per block keep small features: inside, a sub-sample that contrasts strongly with
// the centre (a pupil, a tooth) wins; outside, one covered away from the body (a whisker, a
// thin leg) fills the block with its colour.
// Set by `pixel_creature`: the block and its four neighbours are all covered (mono uses it),
// and the block is the dark outline (term uses it).
var<private> px_inside: bool;
var<private> px_outline: bool;
// Set by `pixel_creature`: which of the 8 neighbour blocks are covered (bit k: smp[1 + k], so
// left, right, up, down, then the diagonals (-,-) (+,-) (-,+) (+,+)).
var<private> px_nb: u32;
// Set by `pixel_creature`: the mean brightness of the covered side neighbours (0 if none).
var<private> px_nl: f32;

fn pixel_creature(p: vec2<f32>) -> vec4<f32> {
    let b = max(u.style.y, 1.0);
    let cell = floor(p / b);
    let c = (cell + 0.5) * b;
    let h = 0.27 * b;
    // Every sample from one call site in a loop the driver can't unroll (u.style.w is 0): each
    // `creature_at` call inlines all the creatures. 0: the centre; 1-4: the neighbour centres
    // left, right, up, down; 5-8: sub-samples (-,-) (+,-) (-,+) (+,+); 9-12: the diagonal
    // neighbours in the same order.
    let offs = array<vec2<f32>, 13>(
        vec2<f32>(0.0), vec2<f32>(-b, 0.0), vec2<f32>(b, 0.0), vec2<f32>(0.0, -b), vec2<f32>(0.0, b),
        vec2<f32>(-h, -h), vec2<f32>(h, -h), vec2<f32>(-h, h), vec2<f32>(h, h),
        vec2<f32>(-b, -b), vec2<f32>(b, -b), vec2<f32>(-b, b), vec2<f32>(b, b),
    );
    var smp: array<vec4<f32>, 13>;
    for (var k = 0u; k < 13u + u32(u.style.w); k++) {
        smp[k] = creature_at(c + offs[k]);
    }
    let s = smp[0];
    let nl = smp[1].a >= 0.5;
    let nr = smp[2].a >= 0.5;
    let nu = smp[3].a >= 0.5;
    let nd = smp[4].a >= 0.5;
    let covered = s.a >= 0.5;
    px_inside = covered && nl && nr && nu && nd;
    px_nb = 0u;
    var nsum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        px_nb |= select(0u, 1u << k, smp[1u + k].a >= 0.5) | select(0u, 16u << k, smp[9u + k].a >= 0.5);
        nsum += select(0.0, luma(unpremul(smp[1u + k])), smp[1u + k].a >= 0.5);
    }
    px_nl = nsum / max(f32(countOneBits(px_nb & 15u)), 1.0);
    let lc = luma(unpremul(s));
    var best = unpremul(s);
    var contrast = 0.38;
    var thin = false;
    for (var k = 0u; k < 4u; k++) {
        let right = (k & 1u) == 1u;
        let down = k >= 2u;
        let t = smp[5u + k];
        if t.a < 0.5 {
            continue;
        }
        if covered {
            let tc = unpremul(t);
            let dl = abs(luma(tc) - lc);
            if dl > contrast {
                contrast = dl;
                best = tc;
            }
        } else if !thin && !(select(nl, nr, right) || select(nu, nd, down)) {
            thin = true;
            best = unpremul(t);
        }
    }
    if !covered {
        return select(vec4<f32>(0.0), vec4<f32>(posterize(best), 1.0), thin);
    }
    if !(nl && nr && nu && nd) {
        // Thin: no fully covered 2x2 square holds this block (a one-block line, straight or
        // stepping diagonally), so it keeps its colour instead of turning into outline.
        let thick = (nl && nu && smp[9].a >= 0.5)
            || (nr && nu && smp[10].a >= 0.5)
            || (nl && nd && smp[11].a >= 0.5)
            || (nr && nd && smp[12].a >= 0.5);
        if !thick {
            return vec4<f32>(posterize(unpremul(s)), 1.0);
        }
        // The dark colour, at most as bright as a deep shadow so every outline reads.
        px_outline = true;
        let d = select(unpremul(s) * 0.3, rig.dark_col.rgb, luma(rig.dark_col.rgb) < 0.4);
        return vec4<f32>(d * min(1.0, 0.1 / max(luma(d), 1e-3)), 1.0);
    }
    return vec4<f32>(posterize(best), 1.0);
}

// Ascii style font: 5x6 bitmaps, row r in bits 5r..5r+4 with the leftmost column highest.
// 0 ' ', 1-9 the density ramp . : - = + * # % @, 10 /, 11 \, 12 |, 13 _, 14 o, 15 a heart.
var<private> FONT: array<u32, 16> = array<u32, 16>(
    0x00000000u, 0x18c00000u, 0x18c03180u, 0x00007c00u, 0x000f83e0u, 0x084f9080u, 0x01577dd5u,
    0x15f52beau, 0x01359359u, 0x1f0bde2eu, 0x20821041u, 0x02221110u, 0x08421084u, 0x3e000000u,
    0x1d18c5c0u, 0x00477feau,
);

// Whether glyph `g` lights position `q` (px) of a character cell 6gp wide and 12gp tall: the
// glyph fills columns 0..4 and rows 1.5gp..10.5gp, each font row 1.5gp tall.
fn glyph_on(g: u32, q: vec2<f32>, gp: f32) -> bool {
    let gx = i32(floor(q.x / gp));
    let gy = i32(floor((q.y - 1.5 * gp) / (1.5 * gp)));
    if gx < 0 || gx > 4 || gy < 0 || gy > 5 {
        return false;
    }
    return ((FONT[g] >> u32(gy * 5 + 4 - gx)) & 1u) == 1u;
}

// Dark creature colours lifted toward the theme foreground so every glyph reads.
fn text_colour(c: vec3<f32>) -> vec3<f32> {
    return mix(c, u.ink.rgb, clamp((0.35 - luma(c)) / 0.35, 0.0, 1.0) * 0.8);
}

// Ascii style: character cells u.style.z px wide and twice as tall, sampled at a 2x4 grid
// plus the centre. Covered cells get a dimmed background and one glyph in the creature's
// colour: from the density ramp by brightness inside, a line glyph along the coverage edge
// (`_ - | / \`), `o` for a dark feature (an eye) and `*` for a bright one (teeth, tusks).
fn ascii_creature(p: vec2<f32>) -> vec4<f32> {
    let cw = max(u.style.z, 6.0);
    let cs = vec2<f32>(cw, 2.0 * cw);
    let o = floor(p / cs) * cs;
    var cols: array<vec3<f32>, 9>;
    var hit: array<bool, 9>;
    var n = 0u;
    var sum = vec3<f32>(0.0);
    // Towards the covered samples, in cell units with x stretched to match y.
    var g = vec2<f32>(0.0);
    var xs = 0u;
    var ys = 0u;
    // The trip count comes from the uniform (u.style.w is 0) so drivers keep the loop rolled:
    // one inlined copy of every creature, not nine.
    let kn = 9u + u32(u.style.w);
    for (var k = 0u; k < kn; k++) {
        var f = vec2<f32>(0.5);
        if k < 8u {
            f = vec2<f32>((f32(k & 1u) + 0.5) / 2.0, (f32(k >> 1u) + 0.5) / 4.0);
        }
        let s = creature_at(o + f * cs);
        hit[k] = s.a >= 0.5;
        if !hit[k] {
            continue;
        }
        cols[k] = unpremul(s);
        n += 1u;
        sum += cols[k];
        if k < 8u {
            g += (f - 0.5) * vec2<f32>(1.5, 1.0);
            xs |= 1u << (k & 1u);
            ys |= 1u << (k >> 1u);
        }
    }
    if n == 0u {
        return vec4<f32>(0.0);
    }
    var col = sum / f32(n);
    let l = luma(col);
    // A feature: one or two samples far from the rest (stripes and patches touch more).
    var dl = 0.0;
    var feat = col;
    var odd = 0u;
    for (var k = 0u; k < 9u; k++) {
        let d = luma(cols[k]) - l;
        if hit[k] && abs(d) > 0.25 {
            odd += 1u;
        }
        if hit[k] && abs(d) > abs(dl) {
            dl = d;
            feat = cols[k];
        }
    }
    var gl: u32;
    if n >= 5u && odd <= 2u && abs(dl) > 0.35 {
        gl = select(14u, 6u, dl > 0.0);
        col = select(col, feat, dl > 0.0);
    } else if n < 8u {
        let len = length(g);
        if len < 0.2 {
            gl = select(select(5u, 3u, countOneBits(ys) <= 2u), 12u, xs != 3u);
        } else {
            let d = g / len;
            if abs(d.y) > 2.4 * abs(d.x) {
                gl = select(3u, 13u, d.y > 0.0);
            } else if abs(d.x) > 2.4 * abs(d.y) {
                gl = 12u;
            } else {
                gl = select(11u, 10u, d.x * d.y > 0.0);
            }
        }
    } else {
        gl = 1u + u32(clamp((l - 0.05) / 0.75, 0.0, 1.0) * 8.99);
    }
    if glyph_on(gl, p - o, cw / 6.0) {
        return vec4<f32>(text_colour(col), 1.0);
    }
    return vec4<f32>(u.paper.rgb * 0.6, 0.6);
}

var<private> BAYER: array<f32, 16> = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

// Mono style (`s`: `pixel_creature` just run for this pixel): the pixel-art blocks in two theme colours. The outline and thin features are
// solid ink; inside, brightness is ordered-dithered (Bayer 4x4) between ink and paper, and
// near-black features (pupils) stay paper.
fn mono_creature(p: vec2<f32>, s: vec4<f32>) -> vec4<f32> {
    if s.a < 0.5 {
        return vec4<f32>(0.0);
    }
    let b = max(u.style.y, 1.0);
    let cell = floor(p / b);
    if !px_inside {
        return vec4<f32>(u.ink.rgb, 1.0);
    }
    let l = luma(s.rgb);
    let ci = vec2<u32>(vec2<i32>(cell) & vec2<i32>(3));
    let t = (BAYER[ci.y * 4u + ci.x] + 0.5) / 16.0;
    let lit = l >= 0.1 && clamp((l - 0.15) / 0.8, 0.0, 1.0) > t;
    return vec4<f32>(select(u.paper.rgb, u.ink.rgb, lit), 1.0);
}

// OKLab of an sRGB colour (perceptual: equal steps look equally different).
fn oklab(c: vec3<f32>) -> vec3<f32> {
    let l = select(pow((c + 0.055) / 1.055, vec3<f32>(2.4)), c / 12.92, c <= vec3<f32>(0.04045));
    let lms = vec3<f32>(
        dot(l, vec3<f32>(0.4122214708, 0.5363325363, 0.0514459929)),
        dot(l, vec3<f32>(0.2119034982, 0.6806995451, 0.1073969566)),
        dot(l, vec3<f32>(0.0883024619, 0.2817188376, 0.6299787005)),
    );
    let g = pow(max(lms, vec3<f32>(0.0)), vec3<f32>(1.0 / 3.0));
    return vec3<f32>(
        dot(g, vec3<f32>(0.2104542553, 0.7936177850, -0.0040720468)),
        dot(g, vec3<f32>(1.9779984951, -2.4285922050, 0.4505937099)),
        dot(g, vec3<f32>(0.0259040371, 0.7827717662, -0.8086757660)),
    );
}

// The theme terminal colour closest to `c` in OKLab. The creature's lightness (0..1) is first
// stretched over the palette's own lightness range and weighted double, so light and dark parts
// keep their order and shading bands land on different entries. The darkest entry is the
// outline's: only near-black features (pupils, mouths) may use it inside; near-white ones
// (eye whites, teeth) take the lightest.
fn term_snap(c: vec3<f32>) -> vec3<f32> {
    var lo = 0u;
    var hi = 0u;
    var lab: array<vec3<f32>, 16>;
    for (var i = 0u; i < 16u; i++) {
        lab[i] = oklab(u.ansi[i].rgb);
        if lab[i].x < lab[lo].x {
            lo = i;
        }
        if lab[i].x > lab[hi].x {
            hi = i;
        }
    }
    let l = luma(c);
    if l < 0.08 {
        return u.ansi[lo].rgb;
    }
    if l > 0.88 {
        return u.ansi[hi].rgb;
    }
    var q = oklab(c);
    q.x = mix(q.x, mix(lab[lo].x, lab[hi].x, clamp(q.x, 0.0, 1.0)), 0.3);
    var best = hi;
    var bd = 1e9;
    for (var i = 0u; i < 16u; i++) {
        let d = lab[i] - q;
        let e = 2.0 * d.x * d.x + 3.0 * (d.y * d.y + d.z * d.z);
        if e < bd && (l < 0.2 || distance(lab[i], lab[lo]) > 1e-3) {
            bd = e;
            best = i;
        }
    }
    return u.ansi[best].rgb;
}

// Term style (`s`: `pixel_creature` just run for this pixel): the pixel-art blocks in the
// theme's 16 terminal colours; the outline in the darkest of them.
fn term_creature(s: vec4<f32>) -> vec4<f32> {
    if s.a < 0.5 {
        return vec4<f32>(0.0);
    }
    if px_outline {
        return vec4<f32>(term_snap(vec3<f32>(0.0)), 1.0);
    }
    return vec4<f32>(term_snap(s.rgb), 1.0);
}

// Smooth value noise, 0..1, one lattice cell per unit.
fn vnoise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    var v: array<f32, 4>;
    for (var k = 0; k < 4; k++) {
        let q = bitcast<vec2<u32>>(i + vec2<i32>(k & 1, k >> 1));
        v[k] = f32(hash(q.x * 0x9e3779b1u ^ hash(q.y)) & 0xffffu) / 65535.0;
    }
    return mix(mix(v[0], v[1], s.x), mix(v[2], v[3], s.x), s.y);
}

// Cutout paper colour: slightly desaturated and posterized to four tones, so a part reads as one
// flat piece of coloured paper (two where its own drawing has a lighter patch). Near-blacks
// (pupils, mouths) stay black.
fn paper_tone(c: vec3<f32>) -> vec3<f32> {
    let l = luma(c);
    if l < 0.07 {
        return vec3<f32>(0.03);
    }
    let q = clamp((floor(l * 4.0) + 0.6) / 4.0, 0.12, 0.92);
    return clamp(mix(vec3<f32>(l), c, 0.78) * q / l, vec3<f32>(0.0), vec3<f32>(1.0));
}

// Cutout style: the creature's simplified drawing at full resolution as stacked construction
// paper. Every sample is taken through a small low-frequency wobble fixed to the creature (its
// body anchor), so edges look scissor-cut but don't boil. Flat paper tones with a faint fibre
// grain, a hairline darker edge, a thin darker lip where a different colour lies up-left (the
// piece above casting onto the one below), and a small soft drop shadow down-right.
fn cutout_creature(p: vec2<f32>) -> vec4<f32> {
    let a = select(rig.body.xy, rig.bbox.xy, all(rig.body.xy == vec2<f32>(0.0)));
    let lp = p - a;
    let w = (vec2<f32>(vnoise(lp / 7.0), vnoise(lp / 7.0 + 31.7)) - 0.5) * 2.0;
    // 0: here; 1, 2: the drop shadow's near and far reach; 3: the lip sample up-left. One call
    // site in a loop the driver can't unroll (u.style.w is 0).
    let offs = array<vec2<f32>, 4>(vec2<f32>(0.0), vec2<f32>(-3.0, -4.0), vec2<f32>(-5.0, -7.0), vec2<f32>(-2.0, -2.0));
    var smp: array<vec4<f32>, 4>;
    for (var k = 0u; k < 4u + u32(u.style.w); k++) {
        smp[k] = creature_at(p + w + offs[k]);
    }
    let m = smp[0].a;
    let edge = m < 0.92 || fwidth(m) > 0.3;
    if m < 0.5 {
        let sh = 0.16 * (step(0.5, smp[1].a) + step(0.5, smp[2].a));
        return vec4<f32>(0.0, 0.0, 0.0, sh);
    }
    var col = paper_tone(unpremul(smp[0]));
    if smp[3].a >= 0.5 && distance(paper_tone(unpremul(smp[3])), col) > 0.1 {
        col *= 0.8;
    }
    if edge {
        col *= 0.75;
    }
    // Fibres: long streaks at a slant plus a fine speckle, both fixed to the creature.
    let r = vec2<f32>(lp.x * 0.8 + lp.y * 0.6, lp.y * 0.8 - lp.x * 0.6);
    let fibre = vnoise(r * vec2<f32>(0.08, 0.7)) - 0.5;
    let speck = vnoise(lp * 0.9) - 0.5;
    col *= 1.0 + 0.07 * fibre + 0.05 * speck;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// Comic colour: flat and saturated, scaled to full brightness (comic_creature sets the tone).
fn comic_flat(c: vec3<f32>) -> vec3<f32> {
    let l = max(luma(c), 1e-3);
    let s = clamp(mix(vec3<f32>(l), c, 1.35), vec3<f32>(0.0), vec3<f32>(1.0));
    return s / max(luma(s), 1e-3);
}

// Comic style: the creature's simplified drawing at full resolution as a printed comic panel.
// A bold ink outline just inside the silhouette, thicker on the lower right (the shadow side)
// than the upper left; thinner ink lines where colour regions meet; flat saturated fills shaded
// with Ben-Day dots on a 45-degree screen fixed to the screen (dot size grows with darkness;
// the deepest shadows are solid black, the brightest parts flat white), and the colour plate
// printed about 1 px off register from the ink.
fn comic_creature(p: vec2<f32>) -> vec4<f32> {
    // 0: here (the ink plate); 1-3: lower-right reach of the thick outline; 4, 5: upper-left
    // reach of the thin one (and the part-line samples); 6: the misregistered colour plate. One
    // call site in a loop the driver can't unroll (u.style.w is 0).
    let offs = array<vec2<f32>, 7>(
        vec2<f32>(0.0), vec2<f32>(5.0, 0.0), vec2<f32>(0.0, 5.0), vec2<f32>(3.5, 3.5),
        vec2<f32>(-2.0, 0.0), vec2<f32>(0.0, -2.0), vec2<f32>(-1.0, -1.0),
    );
    var smp: array<vec4<f32>, 7>;
    for (var k = 0u; k < 7u + u32(u.style.w); k++) {
        smp[k] = creature_at(p + offs[k]);
    }
    let ink = vec4<f32>(0.02, 0.02, 0.03, 1.0);
    let here = smp[0].a >= 0.5;
    let plate = smp[6].a >= 0.5;
    if !here && !plate {
        return vec4<f32>(0.0);
    }
    var edge = false;
    for (var k = 1u; k < 6u; k++) {
        edge = edge || smp[k].a < 0.5;
    }
    if here && edge {
        return ink;
    }
    let c0 = unpremul(smp[0]);
    if here {
        let dl = max(distance(c0, unpremul(smp[4])), distance(c0, unpremul(smp[5])));
        if dl > 0.16 && luma(c0) > 0.07 {
            return ink;
        }
    }
    // The colour plate, a pixel off register: it may peek out past the ink on the upper left.
    let c = select(c0, unpremul(smp[6]), plate);
    let l = luma(c);
    if l < 0.1 {
        return ink;
    }
    if l > 0.86 {
        return vec4<f32>(1.0, 1.0, 0.98, 1.0);
    }
    // Four tones: flat, small dark dots, bigger dark dots, ink dots on a darker fill.
    let tone = floor(l * 4.0);
    let base = clamp(comic_flat(c) * 0.82, vec3<f32>(0.0), vec3<f32>(1.0));
    if tone >= 3.0 {
        return vec4<f32>(base, 1.0);
    }
    let pitch = max(u.style.z, 4.0);
    let q = vec2<f32>(p.x + p.y, p.y - p.x) * 0.70710678 / pitch;
    let g = fract(q) - 0.5;
    let rad = select(0.3, 0.42, tone < 2.0);
    let dot_col = select(base * 0.45, ink.rgb, tone < 1.0);
    let fill = select(base, base * 0.75, tone < 1.0);
    return vec4<f32>(select(fill, dot_col, length(g) < rad), 1.0);
}

// ---- crt style --------------------------------------------------------------------------
// The pixel-art blocks on an old handheld screen: four shades of the theme accent ramped from
// the darker theme colour (Game Boy-like), an LCD cell grid and scanlines at the block scale,
// and a soft glow spilling from lit blocks onto their surroundings.

// Shade `k` (0 darkest .. 3 lightest) of the crt ramp.
fn crt_shade(k: u32) -> vec3<f32> {
    let dark = select(u.ink.rgb, u.paper.rgb, luma(u.paper.rgb) < luma(u.ink.rgb));
    let light = select(u.paper.rgb, u.ink.rgb, luma(u.paper.rgb) < luma(u.ink.rgb));
    let a = u.accent.rgb;
    switch k {
        case 0u: { return mix(dark, a, 0.12) * 0.7; }
        case 1u: { return mix(dark, a, 0.5); }
        case 2u: { return a; }
        default: { return mix(a, light, 0.45); }
    }
}

// The ramp shade for a pixel-art colour: near-black outlines darkest, the rest by brightness.
fn crt_level(c: vec3<f32>) -> u32 {
    let l = luma(c);
    if l < 0.12 {
        return 0u;
    }
    return 1u + u32(clamp((l - 0.12) / 0.62, 0.0, 0.999) * 3.0);
}

// `s`: `pixel_creature` just run for this pixel (it also left `px_nb`).
fn crt_creature(p: vec2<f32>, s: vec4<f32>) -> vec4<f32> {
    let b = max(u.style.y, 1.0);
    let f = fract(p / b);
    let scan = select(1.0, 0.82, (u32(floor(p.y)) & 1u) == 1u);
    if s.a < 0.5 {
        // Glow from the covered neighbour blocks, fading over about a block.
        let dirs = array<vec2<f32>, 8>(
            vec2<f32>(-1.0, 0.0), vec2<f32>(1.0, 0.0), vec2<f32>(0.0, -1.0), vec2<f32>(0.0, 1.0),
            vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, 1.0),
        );
        var g = 0.0;
        for (var k = 0u; k < 8u; k++) {
            if (px_nb & (1u << k)) != 0u {
                // Distance (blocks) from this pixel to the neighbour block's square.
                let q = max(abs(f - 0.5 - dirs[k]) - 0.5, vec2<f32>(0.0));
                g = max(g, exp(-3.0 * length(q)));
            }
        }
        let a = 0.45 * g * scan * u.opacity;
        return vec4<f32>(crt_shade(2u) * a, a);
    }
    let k = crt_level(s.rgb);
    var col = crt_shade(k);
    // Lit blocks bloom at their centre; the LCD cell gap and scanlines darken.
    let r = length(f - 0.5) * 2.0;
    col *= 1.0 + 0.22 * f32(k) / 3.0 * (1.0 - r);
    let gap = b >= 3.0 && (f.x * b >= b - 1.0 || f.y * b >= b - 1.0);
    col *= select(1.0, 0.72, gap) * scan;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
}

// The ring sample `k` (0: the pixel; 1-8: radius r1; 9-16: radius r2, turned half a step).
fn ring_off(k: u32, r1: f32, r2: f32) -> vec2<f32> {
    if k == 0u {
        return vec2<f32>(0.0);
    }
    let a = f32(k & 7u) * 0.7853982 + select(0.0, 0.3926991, k > 8u);
    return vec2<f32>(cos(a), sin(a)) * select(r1, r2, k > 8u);
}

// ---- blueprint style --------------------------------------------------------------------
// Thin glowing lines in the theme accent over a faint see-through tint. The smooth drawing (the final
// composited creature, so a part behind a nearer one only shows where it shows in colour) is
// sampled at the pixel and on two rings of 8 (1.1 and 3.2 px, same directions); a line wherever
// the inner ring crosses the silhouette (coverage at half its local peak, so a fading emote
// fades out) or a boundary between colour regions (the outer ring: the soft glow).
// - A colour step only counts where the outer sample beyond it is inside too, so the dark rim
//   the art paints inside its silhouette doesn't double the silhouette line.
// - The threshold is relative to brightness (dark-on-dark details still draw).
// - A soft boundary (a blurred muzzle patch) draws along its middle: where the pixel's colour
//   is half way between two strongly different outer samples on either side.
// Fine texture (fur noise, rust) stays under the thresholds and reads as fill.

// The ring sample `k` (0: the pixel; 1-8: radius 1.1 px; 9-16: radius 3.2 px, same directions).
fn bp_off(k: u32) -> vec2<f32> {
    if k == 0u {
        return vec2<f32>(0.0);
    }
    let a = f32((k - 1u) & 7u) * 0.7853982;
    return vec2<f32>(cos(a), sin(a)) * select(1.1, 3.2, k > 8u);
}

// Colour contrast, relative to how bright the pair is.
fn bp_contrast(a: vec3<f32>, b: vec3<f32>) -> f32 {
    return length(a - b) / (0.3 + max(luma(a), luma(b)));
}

// Coverage of a line `w` px wide at distance `d` px, antialiased over a pixel.
fn bp_core(d: f32, w: f32) -> f32 {
    return 1.0 - smoothstep(0.5 * w - 0.5, 0.5 * w + 0.5, d);
}

fn blueprint_creature(p: vec2<f32>) -> vec4<f32> {
    var col: array<vec3<f32>, 17>;
    var al: array<f32, 17>;
    var amax = 0.0;
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0).
    for (var k = 0u; k < 17u + u32(u.style.w); k++) {
        let s = creature_at(p + bp_off(k));
        col[k] = unpremul(s);
        al[k] = s.a;
        amax = max(amax, s.a);
    }
    if amax < 0.02 {
        return vec4<f32>(0.0);
    }
    let th = 0.5 * amax;
    let in0 = al[0] >= th;
    var line = 0.0;
    var glow = 0.0;
    var soft = 0.0;
    // Texture (fur, grain, rust) rather than boundaries: a boundary or two change the colour
    // at a few places round the inner ring, texture at most of them.
    var changes = 0.0;
    for (var j = 0u; j < 8u; j++) {
        changes += smoothstep(0.06, 0.14, length(col[1u + j] - col[1u + ((j + 1u) & 7u)]));
    }
    let clean = 1.0 - smoothstep(6.0, 7.8, changes);
    for (var j = 0u; j < 8u; j++) {
        let i1 = al[1u + j] >= th;
        let i2 = al[9u + j] >= th;
        var e1 = select(0.0, 1.0, i1 != in0);
        var e2 = select(0.0, 1.0, i2 != in0);
        if in0 && i1 && i2 {
            let jump = length(col[1u + j] - col[0]);
            e1 = smoothstep(0.12, 0.26, jump) * clean;
        }
        if in0 && i2 {
            let jump = length(col[9u + j] - col[0]);
            e2 = max(e2, 0.5 * smoothstep(0.12, 0.26, jump) * clean);
        }
        line += e1;
        glow += e2;
        // A soft boundary across the axis j / j + 4 (each axis once).
        let o = (j + 4u) & 7u;
        if j < 4u && in0 && i1 && i2 && al[1u + o] >= th && al[9u + o] >= th {
            let a = col[9u + o];
            let ab = col[9u + j] - a;
            let v = dot(col[0] - a, ab) / max(dot(ab, ab), 1e-5);
            let vl = dot(col[1u + o] - a, ab) / max(dot(ab, ab), 1e-5);
            let vr = dot(col[1u + j] - a, ab) / max(dot(ab, ab), 1e-5);
            let mono = select(0.0, 1.0, vl <= v + 0.05 && v <= vr + 0.05);
            soft = max(soft, smoothstep(0.3, 0.5, sqrt(dot(ab, ab))) * (1.0 - smoothstep(0.15, 0.25, abs(v - 0.5))) * mono);
        }
    }
    let core = max(clamp(line / 2.0, 0.0, 1.0), 0.85 * soft);
    let halo = max(clamp(glow / 3.0, 0.0, 1.0), 0.5 * soft);
    let fade = smoothstep(0.02, 0.5, amax) * u.opacity;
    let la = max(core, 0.32 * halo) * fade;
    let lc = mix(u.accent.rgb, vec3<f32>(1.0), 0.45 * core * core);
    // A faint accent tint inside; sand and windows show through.
    let fa = 0.08 * clamp(al[0] / amax, 0.0, 1.0) * fade;
    let fc = u.accent.rgb;
    return vec4<f32>(lc * la + fc * fa * (1.0 - la), la + fa * (1.0 - la));
}

// ---- woodcut style ----------------------------------------------------------------------
// A two-ink print on paper (the lighter theme colour): a bold key-ink outline (the darker
// theme colour) and lines along strong colour boundaries, a flat accent block under the mid
// and dark tones, and carved parallel hatching whose line width grows with darkness. The hatch
// runs along the form: across the coverage and brightness gradient (so lines wrap round
// bodies), turning to a fixed 45 degree hatch where the gradient is flat. Darkest areas are
// solid key ink, the lightest bare paper.
fn woodcut_creature(p: vec2<f32>) -> vec4<f32> {
    var c0 = vec3<f32>(0.0);
    var in0 = false;
    var edge = 0.0;
    // Outside: whether the silhouette is within the inner ring (the paper halo).
    var near = false;
    // Coverage-and-brightness gradient over the outer ring, and the mean brightness there.
    var g = vec2<f32>(0.0);
    var lsum = 0.0;
    var n = 0.0;
    for (var k = 0u; k < 17u + u32(u.style.w); k++) {
        let o = ring_off(k, 1.6, 9.0);
        let s = creature_at(p + o);
        let inside = s.a >= 0.5;
        let c = unpremul(s);
        if k == 0u {
            c0 = c;
            in0 = inside;
            continue;
        }
        if !in0 {
            near = near || (k <= 8u && inside);
            if k == 8u {
                break;
            }
            continue;
        }
        if k <= 8u {
            if !inside {
                edge = 1.0;
            } else if abs(luma(c) - luma(c0)) > 0.3 {
                edge = max(edge, 0.5);
            }
        } else {
            let h = select(0.0, 0.6 + 0.4 * luma(c), inside);
            g += o * h;
            if inside {
                lsum += luma(c);
                n += 1.0;
            }
        }
    }
    let lighter = luma(u.ink.rgb) > luma(u.paper.rgb);
    let key = select(u.ink.rgb, u.paper.rgb, lighter) * 0.6;
    let paper = mix(select(u.paper.rgb, u.ink.rgb, lighter), vec3<f32>(0.96, 0.93, 0.85), 0.35);
    let a = u.opacity;
    if !in0 {
        // A thin paper halo outside the key outline, so it reads on a dark desktop too.
        return select(vec4<f32>(0.0), vec4<f32>(paper * a, a), near);
    }
    // Outline: a whole-ring silhouette edge, or a strong brightness boundary (eyes, mouths).
    if edge >= 1.0 || (edge > 0.0 && luma(c0) < 0.45) {
        return vec4<f32>(key * a, a);
    }
    // Darkness, from this pixel and a little of its neighbourhood so tones read as areas; a
    // dark-bodied visitor (a beetle) is lifted so its body is a mid tone, not solid ink.
    let lift = clamp(0.4 / max(luma(rig.body_col.rgb), 0.01), 1.0, 3.5);
    let l = mix(luma(c0), lsum / max(n, 1.0), 0.3) * lift;
    let d = clamp((0.85 - l) / 0.65, 0.0, 1.0);
    // Hatch orientation as a doubled angle so the gradient's sign does not matter.
    let gl = length(g);
    let gd = select(vec2<f32>(0.0), g / gl, gl > 1e-4);
    let o2 = vec2<f32>(gd.x * gd.x - gd.y * gd.y, 2.0 * gd.x * gd.y);
    let w = smoothstep(3.0, 14.0, gl);
    let m2 = mix(vec2<f32>(0.0, 1.0), o2, w);
    let ang = 0.5 * atan2(m2.y, m2.x);
    let nrm = vec2<f32>(cos(ang), sin(ang));
    let spacing = 4.0;
    let t = abs(fract(dot(p, nrm) / spacing) - 0.5) * 2.0;
    var col = select(paper, u.accent.rgb, d > 0.4);
    if d > 0.88 || t < (d - 0.12) * 0.9 {
        col = key;
    }
    return vec4<f32>(col * a, a);
}

// ---- clay style -------------------------------------------------------------------------
// Claymation: each part is a rounded lump of plasticine. Creatures draw their parts with
// `over(.., cov(d))`, so clay knows the signed distance of the topmost part at a point
// (`clay_top`) and inflates every part on its own: height rises from the part's edge to a
// rounded top with a circular profile whose radius, the part's half-thickness, is found by
// stepping inward to its far side (a limb becomes a rolled string or cylinder, a head a ball).
// Those normals are lit by a warm key light from the upper left with wrap-around diffuse, a
// cool fill and rim, a broad sheen and a wet glint on eyes and noses; parts in front cast a
// short soft shadow on the parts behind, creases where parts are pressed on are occluded,
// fingerprints and tool marks dent the surface, and feet leave a soft contact shadow. Eyes
// are clay balls (`clay_eye`, through `px_eye`).

fn clay_hash2(i: vec2<f32>) -> f32 {
    let v = vec2<u32>(vec2<i32>(i) + vec2<i32>(4096));
    return f32(hash(v.x * 73856093u ^ v.y * 19349663u) & 0xffffu) / 65535.0;
}

// Smooth value noise, 0..1.
fn clay_noise(x: vec2<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(clay_hash2(i), clay_hash2(i + vec2<f32>(1.0, 0.0)), w.x);
    let b = mix(clay_hash2(i + vec2<f32>(0.0, 1.0)), clay_hash2(i + vec2<f32>(1.0, 1.0)), w.x);
    return mix(a, b, w.y);
}

// A clay-ball eye of radius `r` at `c` (see `px_eye` for the arguments): a ball in `white`
// with a dark pupil disc pressed on toward `look` (a beady eye: no pupil), and the lid, a
// separate lump, covering it from the top (shut: a lid-coloured ball with a crease). It
// returns the unlit colour and leaves the ball's shape in `clay_top`; `clay_creature` lights it.
fn clay_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, white: vec3<f32>, pupil: vec3<f32>, lid: f32, lid_col: vec3<f32>) -> vec4<f32> {
    let rr = max(r, 1.5);
    let q = (p - c) / rr;
    let d2 = dot(q, q);
    if d2 > 1.0 {
        return vec4<f32>(0.0);
    }
    let beady = luma(pupil) > luma(white);
    // A dark iris ball (a pug's) is lifted so it stands out from a dark mask round it.
    let w = white * max(1.0, 0.3 / max(luma(white), 0.02));
    var col = select(w, white * 0.8 + 0.05, beady);
    var d = (sqrt(d2) - 1.0) * rr;
    var wet = 1.0;
    let lk = select(look / max(length(look), 1e-3), vec2<f32>(0.0), length(look) < 1e-3);
    let dp = length(q - 0.36 * lk) - 0.46;
    if !beady && dp < 0.0 {
        // The pupil disc follows the ball, with a thin pressed-in edge.
        col = pupil * (0.8 + 0.2 * smoothstep(-0.12, -0.04, -abs(dp + 0.05)));
    }
    let cl = clamp(lid, 0.0, 1.0);
    if cl > 0.85 {
        col = lid_col;
        wet = 0.0;
        if abs(q.y - 0.15) < 0.1 {
            col = lid_col * 0.5;
        }
    } else {
        let dl = max((q.y + 1.0 - 2.0 * cl) * rr, d);
        if dl < 0.0 {
            col = lid_col;
            d = dl;
            wet = 0.0;
        }
    }
    clay_layer(true, d, 1.0, wet);
    return vec4<f32>(col, 1.0);
}

// One sample of the smooth drawing for clay, with its topmost part left in `clay_top`.
fn clay_sample(p: vec2<f32>) -> vec4<f32> {
    clay_top = vec4<f32>(1e9, 0.0, 0.0, 1e9);
    clay_cov = vec2<f32>(1e9, -1.0);
    return creature_at(p);
}

// Fingerprints, tool marks and soft dents fixed to the body (`lp`, creature-local px), as a
// tilt of the surface normal.
fn clay_marks(lp: vec2<f32>) -> vec2<f32> {
    // A thumbprint in some 16 px cells: fine concentric ridges fading out.
    let cell = floor(lp / 16.0);
    let hc = vec2<f32>(clay_hash2(cell), clay_hash2(cell + vec2<f32>(31.0, 7.0)));
    let v = lp - (cell + 0.3 + 0.4 * hc) * 16.0;
    let dist = length(v * vec2<f32>(1.0, 1.25));
    let fade = (1.0 - smoothstep(2.5, 5.5, dist)) * step(0.45, clay_hash2(cell + vec2<f32>(3.0, 19.0)));
    var tilt = v / max(dist, 1e-3) * sin(dist * 2.6) * 0.11 * fade;
    // A short straight tool groove in some 24 px cells.
    let tc = floor(lp / 24.0);
    let ang = clay_hash2(tc + vec2<f32>(5.0, 11.0)) * 3.1416;
    let dir = vec2<f32>(cos(ang), sin(ang));
    let tv = lp - (tc + 0.5) * 24.0;
    let across = dot(tv, vec2<f32>(-dir.y, dir.x));
    let along = dot(tv, dir);
    let groove = (1.0 - smoothstep(4.0, 7.0, abs(along))) * step(0.55, clay_hash2(tc + vec2<f32>(13.0, 2.0)));
    tilt += vec2<f32>(-dir.y, dir.x) * clamp(across / 1.1, -1.0, 1.0) * (1.0 - smoothstep(0.6, 1.3, abs(across))) * 0.35 * groove;
    // Broad soft dents: the slope of a coarse noise.
    let e = 0.75;
    let dn = vec2<f32>(
        clay_noise((lp + vec2<f32>(e, 0.0)) / 15.0) - clay_noise((lp - vec2<f32>(e, 0.0)) / 15.0),
        clay_noise((lp + vec2<f32>(0.0, e)) / 15.0) - clay_noise((lp - vec2<f32>(0.0, e)) / 15.0),
    ) / (2.0 * e) * 15.0;
    return tilt + 0.16 * dn;
}

// The inward step `i` (0..5) used to find a part's far side, in px.
fn clay_step(i: u32) -> f32 {
    let f = f32(i + 1u);
    return 3.0 * f + 0.6 * f * f;
}

// The occlusion sample `i` (0..5): two toward the key light (its cast shadow), four around.
fn clay_occ_off(i: u32, ld: vec2<f32>) -> vec2<f32> {
    if i < 2u {
        return ld * (2.5 + 2.5 * f32(i));
    }
    let a = f32(i - 2u) * 1.5708 + 0.7854;
    return vec2<f32>(cos(a), sin(a)) * 3.0;
}

fn clay_creature(p: vec2<f32>) -> vec4<f32> {
    // Creature-fixed noise coordinates (follows its body as it walks).
    let lp = p - rig.body.xy;
    // A slightly irregular, hand-rolled outline.
    let wob = vec2<f32>(clay_noise(lp / 12.0), clay_noise(lp / 12.0 + vec2<f32>(17.3, 5.1))) - 0.5;
    let q = p + 1.6 * wob;
    // Toward the key light, on screen (upper left).
    let ld = vec2<f32>(-0.6, -0.8);
    var s0 = vec4<f32>(0.0);
    var top = vec4<f32>(0.0);
    var di = 0.0;
    // The top part's distance one px to the right, left, below and above.
    var dn = vec4<f32>(0.0);
    var g = vec2<f32>(0.0);
    var r = 1e9;
    // The last two inward samples (distance along the ray, depth) while depth still rises.
    var ra = vec2<f32>(0.0);
    var rb = vec2<f32>(0.0);
    // How fast depth rises inward from the edge.
    var rs = 1.0;
    var cin = vec4<f32>(0.0);
    var shad = 0.0;
    var occ = 0.0;
    var ground = 0.0;
    // Samples: 0 the point; 1-4 its neighbours; 5-10 inward steps; 11-16 occlusion. One
    // `creature_at` call site in a loop the driver can't unroll (u.style.w is 0).
    var k = 0u;
    loop {
        if k >= 17u + u32(u.style.w) {
            break;
        }
        var o = vec2<f32>(0.0);
        if k >= 1u && k <= 4u {
            let sg = select(1.0, -1.0, ((k - 1u) & 1u) == 1u);
            o = select(vec2<f32>(0.0, sg), vec2<f32>(sg, 0.0), k <= 2u);
        } else if k >= 5u && k <= 10u {
            o = -g * clay_step(k - 5u);
        } else if k >= 11u {
            o = clay_occ_off(k - 11u, ld);
        }
        if k == 1u && s0.a < 0.02 {
            // Background: a soft contact shadow just under the feet.
            o = vec2<f32>(1.5, -3.5);
        }
        let s = clay_sample(q + o);
        let t = clay_top;
        let part = s.a >= 0.5 && t.x < 1e8;
        if k == 0u {
            s0 = s;
            top = t;
            if s.a >= 0.02 && t.x > 1e8 {
                // Covered, but by no part with a known distance: a flat lump.
                top.x = -3.0;
            }
            di = max(-top.x, 0.0);
            ra = vec2<f32>(0.0, di);
            rb = ra;
            if s.a < 0.02 && p.y < rig.bbox.w - 9.0 {
                break;
            }
            k++;
            continue;
        }
        if s0.a < 0.02 {
            ground = s.a * (1.0 - smoothstep(rig.bbox.w - 9.0, rig.bbox.w - 1.0, p.y));
            break;
        }
        if k <= 4u {
            // Off the part (background): just outside it.
            dn[k - 1u] = select(max(top.x + 1.0, 0.5), t.x, part);
            if k == 4u {
                // The slope of the top part's distance, one-sided where a neighbour falls
                // on another part (a jump steeper than the distance allows).
                var gx = 0.5 * (dn.x - dn.y);
                if abs(dn.x - dn.y) > 2.4 {
                    gx = select(top.x - dn.y, dn.x - top.x, abs(dn.x - top.x) < abs(dn.y - top.x));
                }
                var gy = 0.5 * (dn.z - dn.w);
                if abs(dn.z - dn.w) > 2.4 {
                    gy = select(top.x - dn.w, dn.z - top.x, abs(dn.z - top.x) < abs(dn.w - top.x));
                }
                let gv = vec2<f32>(gx, gy);
                let gl = length(gv);
                if gl < 0.2 {
                    // On the ridge of the part: its top.
                    r = max(di, 0.75);
                    k = 11u;
                    continue;
                }
                g = gv / gl;
            }
            k++;
            continue;
        }
        if k <= 10u {
            // Stepping inward: depth rises until the part's middle and falls past it (or off
            // it); the half-thickness is the peak of a tent fitted to the samples round it.
            // This part's depth there: of the top two layers, the one continuing from the
            // last sample (it may lie under a part in front); none: the part has ended.
            let x = clay_step(k - 5u);
            let lim = 1.15 * (x - rb.x) + 1.0;
            let want = rb.y + rs * (x - rb.x);
            let d0 = select(0.0, -t.x, part);
            let d1 = select(0.0, -t.w, part && t.w < 1e8);
            let ok0 = d0 > 0.0 && abs(d0 - rb.y) <= lim;
            let ok1 = d1 > 0.0 && abs(d1 - rb.y) <= lim;
            var ds = select(0.0, d0, ok0);
            if ok1 && (!ok0 || abs(d1 - want) < abs(d0 - want)) {
                ds = d1;
            }
            if k == 5u && part && ds > rb.y && abs(t.x + ds) < 1e-3 {
                // The colour a little inside this part, past any drawn outline.
                cin = s;
            }
            if ds > rb.y {
                if k == 5u {
                    // How fast depth rises from the edge: the tent's slope.
                    rs = clamp((ds - di) / x, 0.3, 1.2);
                }
                ra = rb;
                rb = vec2<f32>(x, ds);
                k++;
            } else {
                // The peak lies after the last rising sample or just before it; the larger
                // of the two fits is right either way and keeps it continuous.
                let after = 0.5 * (rb.y + ds + rs * (x - rb.x));
                let before = select(rb.y, 0.5 * (ra.y + rb.y + rs * (rb.x - ra.x)), rb.x > ra.x);
                r = clamp(max(after, before), rb.y, rb.y + rs * (x - rb.x));
                k = 11u;
            }
            continue;
        }
        // Occlusion: where this part still lies under the sample but another part is on top
        // there, that part is in front of it.
        if k == 11u && r > 1e8 {
            r = rb.y;
        }
        r = max(max(r, di), 0.75);
        // The top there is another part when its depth can't follow from this part's, and
        // this part lies under it when the layer below does.
        let lim = 1.15 * length(o) + 0.6;
        let mine = t.w < -0.5 && abs(t.w - top.x) <= lim;
        // Marks too thin to stand out (a painted glyph, a stripe) cast no shadow.
        let other = s.a >= 0.5 && t.x < -1.5 && abs(t.x - top.x) > lim;
        if mine && other {
            if k < 13u {
                shad += 0.5 + 0.1 * f32(k - 11u);
            } else {
                occ += 0.25;
            }
        }
        k++;
    }
    if s0.a < 0.02 {
        let a = 0.3 * ground * u.opacity;
        return vec4<f32>(vec3<f32>(0.03, 0.02, 0.02) * a, a);
    }
    if r > 1e8 {
        r = max(max(rb.y, di), 0.75);
    }
    // Near the edge of a part thick enough to have an inside, its colour from a little inward.
    let c = unpremul(mix(select(s0, cin, cin.a >= 0.5 && r >= di + 2.5), s0, smoothstep(2.0, 3.5, di)));
    // The part's height profile: a circle of the part's half-thickness.
    let dd = min(di, r);
    let hgt = sqrt(max(r * r - (r - dd) * (r - dd), 0.0));
    let on_part = top.y > 0.5;
    // Small marks pressed onto a part (a stripe, a screen glyph, a nail) stay low.
    let amp = select(1.0, mix(0.15, 1.0, smoothstep(2.0, 5.0, r)), on_part && top.z < 0.5);
    let slope = min((r - dd) / max(hgt, 0.25 * r), 3.0) * amp * smoothstep(0.0, 1.0 + 0.3 * r, r - dd);
    // Prints and tool marks only on parts big enough to hold them (glyphs stay legible).
    let n = normalize(vec3<f32>(g * slope + clay_marks(lp) * smoothstep(1.5, 4.0, r), 1.0));
    let l = normalize(vec3<f32>(-0.5, -0.66, 0.56));
    let ndl = dot(n, l);
    let lit = 1.0 - 0.6 * clamp(shad, 0.0, 1.0);
    let wrap = clamp((ndl + 0.3) / 1.3, 0.0, 1.0);
    // Plasticine: a little more saturated than the drawing.
    let base = clamp(mix(vec3<f32>(luma(c)), c, 1.08), vec3<f32>(0.0), vec3<f32>(1.0));
    let crease = select(0.0, 0.3 * (1.0 - smoothstep(0.0, 2.5, di)) * smoothstep(2.0, 4.0, r), on_part);
    let ao = 1.0 - 0.3 * clamp(occ, 0.0, 1.0) - crease;
    let key = vec3<f32>(1.0, 0.93, 0.82) * wrap * wrap * lit;
    let fill = vec3<f32>(0.34, 0.37, 0.46) * (0.55 + 0.45 * n.z);
    var col = base * (key * 0.95 + fill) * ao;
    let h = normalize(l + vec3<f32>(0.0, 0.0, 1.0));
    let nh = max(dot(n, h), 0.0);
    col += vec3<f32>(1.0, 0.95, 0.86) * 0.12 * pow(nh, 9.0) * lit;
    // Wet glint: eyes, and small dark lumps (noses).
    let wet = top.z > 0.5 || (on_part && r < 6.0 && luma(c) < 0.18);
    col += vec3<f32>(1.0) * select(0.0, 0.75, wet) * pow(nh, 70.0) * lit;
    // Cool rim on the silhouette's shadow side.
    let rim = pow(1.0 - n.z, 2.0) * clamp(-dot(g, ld), 0.0, 1.0) * select(1.0, 0.3, on_part);
    col += vec3<f32>(0.16, 0.22, 0.32) * rim;
    let a = clamp(s0.a, 0.0, 1.0) * u.opacity;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}

// ---- sand style -------------------------------------------------------------------------
// A sand sculpture: the pixel-art blocks recoloured with the dune sand itself (the same grain
// colours and per-pixel speckle as the sand, one grain per cell on the sand grid). The
// visitor's brightness, relative to its body colour, picks a band of light on that sand
// (packed bright, lit, mid, shadow, deep crevice), so features read as carved dents or packed
// sand, never in the visitor's own hues; the outline is darker damp sand.
fn sand_creature(p: vec2<f32>, s: vec4<f32>) -> vec4<f32> {
    if s.a < 0.5 {
        return vec4<f32>(0.0);
    }
    let cx = i32(floor(p.x / u.cell));
    let cy = i32(floor(p.y / u.cell));
    let v = 0x40000000u | (hash(u32(cx) * 31u + u32(cy) * 7919u) & 0xffffffu);
    // The grain texture, softened toward the mean sand colour so the light bands carry the form.
    var col = mix(u.orange.rgb, grain_colour(v), 0.5);
    let px = vec2<u32>(p);
    let sp = f32(hash(px.x * 1973u + px.y * 9277u + (v & 0xffffu)) & 255u) / 255.0;
    col *= 0.92 + 0.16 * sp;
    let l = luma(s.rgb);
    let rel = l / max(luma(rig.body_col.rgb), 0.2);
    // Bands 0 deep crevice, 1 shadow, 2 mid, 3 lit, 4 packed bright sand.
    var band: i32;
    if l < 0.07 || rel < 0.45 {
        band = 0;
    } else if rel < 0.75 {
        band = 1;
    } else if rel < 0.95 {
        band = 2;
    } else if rel < 1.3 {
        band = 3;
    } else {
        band = 4;
    }
    // A block clearly darker or lighter than its neighbours (an eye, a mouth, a stripe) moves a
    // further band so features stay readable once the hues are gone.
    if px_nl > 0.0 {
        let dn = l - px_nl;
        band += select(0, select(1, -1, dn < 0.0), abs(dn) > 0.12);
        band += select(0, select(1, -1, dn < 0.0), abs(dn) > 0.3);
    }
    let shades = array<f32, 5>(0.32, 0.56, 0.78, 1.0, 1.24);
    var k = shades[clamp(band, 0, 4)];
    if !px_inside && l < 0.12 {
        k = 0.5; // damp edge
    } else if (px_nb & 4u) == 0u && band >= 2 {
        k *= 1.12; // an upper edge catches the light
    }
    col *= k;
    let a = u.opacity;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}

// ---- constellation style ----------------------------------------------------------------
// A star-atlas plate: stars at the visitor's joints (rig.stars, filled per creature in
// src/creatures/stars.rs) with a soft glow, diffraction spikes on the brightest and a slow
// twinkle; thin lines joining them that stop short of each star; behind them a much fainter
// blueprint-style outline of the animal (eyes and mouth included) and a fainter tint.

// A star's colour: the accent family, a little warmer or cooler per star (fixed by index).
fn star_colour(i: u32) -> vec3<f32> {
    let h = f32(hash(i * 2654435761u + 17u) & 255u) / 255.0;
    let warm = vec3<f32>(1.0, 0.86, 0.68);
    let cool = vec3<f32>(0.72, 0.84, 1.0);
    let tint = mix(cool, warm, h);
    return mix(u.accent.rgb, vec3<f32>(1.0), 0.35) * mix(vec3<f32>(1.0), tint, 0.45);
}

fn constellation_creature(p: vec2<f32>) -> vec4<f32> {
    // The atlas illustration: blueprint's edge rings, much fainter.
    var c0 = vec3<f32>(0.0);
    var in0 = false;
    var line = 0.0;
    var glow = 0.0;
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0).
    for (var k = 0u; k < 17u + u32(u.style.w); k++) {
        let s = creature_at(p + ring_off(k, 1.1, 3.2));
        let inside = s.a >= 0.5;
        let c = unpremul(s);
        if k == 0u {
            c0 = c;
            in0 = inside;
            continue;
        }
        var e = select(0.0, 1.0, inside != in0);
        if inside && in0 {
            e = max(e, 0.85 * smoothstep(0.12, 0.26, length(c - c0)));
        }
        if k <= 8u {
            line += e;
        } else {
            glow += e;
        }
    }
    let core = clamp(line / 2.0, 0.0, 1.0);
    let halo = clamp(glow / 3.0, 0.0, 1.0);
    // Lines and stars; faces (a radius around some stars) get a clearer outline.
    let t = rig.twinkle.x;
    var face = 0.0;
    var lines = 0.0;
    var light = vec3<f32>(0.0);
    var cover = 0.0;
    for (var i = 0u; i < 24u + u32(u.style.w); i++) {
        let st = rig.stars[i];
        let m = st.z;
        if m <= 0.0 {
            break;
        }
        let r = 1.2 + 2.4 * m;
        let j = u32(st.w) % 100u;
        let fr = floor(st.w / 100.0);
        if fr > 0.0 {
            face = max(face, 1.0 - smoothstep(0.75 * fr, fr, length(p - st.xy)));
        }
        if j > 0u && j <= 24u {
            let o = rig.stars[j - 1u];
            let ab = o.xy - st.xy;
            let l = length(ab);
            let ga = r + 3.5;
            let gb = 1.2 + 2.4 * o.z + 3.5;
            if l > ga + gb {
                let dir = ab / l;
                let h = clamp(dot(p - st.xy, dir), ga, l - gb);
                let d = length(p - st.xy - dir * h);
                lines = max(lines, 1.0 - smoothstep(0.35, 1.25, d));
            }
        }
        let fi = f32(i);
        let tw = 0.82 + 0.18 * sin(t * (0.9 + 0.13 * fi) + fi * 2.39) * sin(t * 0.37 + fi * 1.7);
        let q = p - st.xy;
        let d = length(q);
        let disc = 1.0 - smoothstep(r - 0.6, r + 0.6, d);
        let halo_s = exp(-d / (2.0 + 3.5 * m)) * 0.6 * m;
        var spike = 0.0;
        if m > 0.7 {
            let a = abs(q);
            let len = 6.0 + 12.0 * m;
            spike = (exp(-a.y / 0.45) * max(1.0 - a.x / len, 0.0) + exp(-a.x / 0.45) * max(1.0 - a.y / len, 0.0)) * 0.45 * (m - 0.55);
        }
        let k = (disc + halo_s + spike) * tw;
        let sc = star_colour(i);
        light += mix(sc, vec3<f32>(1.0), 0.6 * disc) * k;
        cover = max(cover, min(k, 1.0));
    }
    let fig = max(max(mix(0.17, 0.6, face) * core, mix(0.045, 0.12, face) * halo), select(0.0, 0.08, in0));
    var col = vec4<f32>(u.accent.rgb * fig, fig);
    col = over(col, mix(u.accent.rgb, vec3<f32>(1.0), 0.15), 0.5 * lines);
    let a = max(col.a, cover);
    let rgb = col.rgb * (1.0 - cover) + min(light, vec3<f32>(1.0));
    let o = u.opacity;
    return vec4<f32>(min(rgb, vec3<f32>(a)) * o, a * o);
}

// ---- deco style -------------------------------------------------------------------------
// Art Deco poster: the smooth drawing sampled on a ring 2.2 px round the pixel for a bold, even
// gold outline (a black keyline just outside) and black lines between colour regions. Each
// region's colour is mapped by lightness and hue family to black, bronze, gold, cream or teal,
// and shading gives way to ornament fixed to the body: dense stepped gold lines in black,
// chevrons in bronze, concentric arcs round the head in teal, sunburst rays from the head in
// gold (with a flat linear sheen), plain cream in the lights. Eyes are geometric almonds in a
// gold ring (`deco_eye`, through `px_eye`).

// Set by `px_eye` when it draws an eye pixel in deco, monet or vangogh: those styles keep eye
// pixels as drawn instead of restyling them.
var<private> eye_hit: bool;

const DECO_GOLD: vec3<f32> = vec3<f32>(0.86, 0.67, 0.28);
const DECO_BLACK: vec3<f32> = vec3<f32>(0.04, 0.04, 0.05);
const DECO_CREAM: vec3<f32> = vec3<f32>(0.95, 0.9, 0.77);
const DECO_TEAL: vec3<f32> = vec3<f32>(0.04, 0.33, 0.32);
const DECO_BRONZE: vec3<f32> = vec3<f32>(0.5, 0.33, 0.13);

// Flat gold with a soft linear sheen across the body.
fn deco_gold(lp: vec2<f32>) -> vec3<f32> {
    let band = 0.5 + 0.5 * sin(dot(lp, vec2<f32>(0.7071, -0.7071)) / 13.0);
    return DECO_GOLD * (0.9 + 0.2 * band * band);
}

// A deco eye: a cream almond (two arcs meeting in points) in a gold ring, a round black pupil
// toward `look`, the lid black from the top (shut: a gold line). Alpha 0 outside.
fn deco_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, white: vec3<f32>, pupil: vec3<f32>, lid: f32) -> vec4<f32> {
    let rr = max(r, 2.5) * 1.2;
    let q = p - c;
    // Almond: intersection of two circles above and below the centre.
    let k = rr * 1.25;
    let off = k - rr * 0.62;
    let d = max(length(q - vec2<f32>(0.0, off)), length(q + vec2<f32>(0.0, off))) - k;
    let ring = max(1.3, 0.2 * rr);
    if d > ring {
        return vec4<f32>(0.0);
    }
    if d > 0.0 {
        return vec4<f32>(DECO_GOLD, 1.0);
    }
    if lid > 0.85 {
        return select(vec4<f32>(DECO_BLACK, 1.0), vec4<f32>(DECO_GOLD, 1.0), abs(q.y) < ring * 0.6);
    }
    if q.y < (2.0 * lid - 1.0) * rr * 0.62 {
        return vec4<f32>(DECO_BLACK, 1.0);
    }
    let beady = luma(pupil) > luma(white);
    let pc = clamp(look, vec2<f32>(-1.0), vec2<f32>(1.0)) * vec2<f32>(0.45, 0.2) * rr;
    let pr = select(0.42, 0.3, beady) * rr;
    if length(q - pc) < pr {
        return vec4<f32>(select(DECO_BLACK, DECO_GOLD, beady), 1.0);
    }
    return vec4<f32>(select(DECO_CREAM, DECO_BLACK, beady), 1.0);
}

fn deco_creature(p: vec2<f32>) -> vec4<f32> {
    var c0 = vec3<f32>(0.0);
    var in0 = false;
    var e0 = false;
    var edge = false;
    var near = false;
    var bound = false;
    // Mean colour of the covered samples: regions take their tone from it, so fine texture
    // (a sand ball's speckle) does not break into noise.
    var msum = vec3<f32>(0.0);
    var mn = 0.0;
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0).
    for (var k = 0u; k < 9u + u32(u.style.w); k++) {
        eye_hit = false;
        let s = creature_at(p + ring_off(k, 2.2, 0.0));
        let inside = s.a >= 0.5;
        let c = unpremul(s);
        if k == 0u {
            c0 = c;
            in0 = inside;
            e0 = eye_hit;
            msum = select(vec3<f32>(0.0), c, inside);
            mn = select(0.0, 1.0, inside);
            continue;
        }
        if !in0 {
            near = near || inside;
        } else if !inside {
            edge = true;
        } else if !e0 && !eye_hit && length(c - c0) > 0.34 && luma(c0) >= luma(c) {
            bound = true;
        }
        if inside {
            msum += c;
            mn += 1.0;
        }
    }
    let a = u.opacity;
    let lp = p - rig.body.xy;
    if !in0 {
        return select(vec4<f32>(0.0), vec4<f32>(DECO_BLACK * a, a), near);
    }
    if e0 {
        return vec4<f32>(c0 * a, a);
    }
    if edge {
        return vec4<f32>(deco_gold(lp) * a, a);
    }
    if bound {
        return vec4<f32>(DECO_BLACK * a, a);
    }
    let cm = mix(c0, msum / max(mn, 1.0), 0.7);
    let lift = clamp(0.42 / max(luma(rig.body_col.rgb), 0.01), 1.0, 3.0);
    let l = luma(cm) * lift;
    let sat = max(max(cm.r, cm.g), cm.b) - min(min(cm.r, cm.g), cm.b);
    let cool = cm.b >= cm.r || sat < 0.1;
    let hc = select(rig.body.xy, rig.head.xy, any(rig.head.xy != vec2<f32>(0.0)));
    let hq = p - hc;
    var col: vec3<f32>;
    if luma(c0) < 0.04 {
        // True blacks (pupils, mouths) stay plain.
        col = DECO_BLACK;
    } else if l < 0.2 {
        // Dark: dense stepped gold lines.
        let y = lp.y + 2.0 * floor(lp.x / 10.0);
        col = select(DECO_BLACK, DECO_GOLD * 0.85, fract(y / 3.5) < 0.3);
    } else if l > 0.78 {
        col = DECO_CREAM;
    } else if cool {
        // Cool hues and greys: teal with concentric gold arcs round the head.
        col = select(DECO_TEAL, DECO_GOLD * 0.8, fract(length(hq) / 7.0) < 0.15);
    } else if l < 0.4 {
        // Warm mid-dark: bronze with black chevrons.
        let x = abs(fract(lp.x / 10.0) - 0.5) * 10.0;
        col = select(DECO_BRONZE, DECO_BLACK, fract((lp.y + x) / 5.0) < 0.28);
    } else {
        // Warm mid: gold with sunburst rays from the head.
        let ray = fract(atan2(hq.y, hq.x) * 28.0 / 6.2831853) < 0.5;
        col = deco_gold(lp) * select(0.86, 1.0, ray);
    }
    return vec4<f32>(col * a, a);
}

// ---- monet style ------------------------------------------------------------------------
// Impressionist painting: no outlines, the figure built from short brush dabs. A grid of
// strokes (5 px cells, one stroke each, jittered position, angle and length) fixed to the body;
// each stroke runs along the form's contour near the edge (from the coverage gradient) and a
// prevailing diagonal elsewhere, and takes the colour under its centre with broken-colour
// jitter (violet-blue shadows, warm yellow and pink lights, never black). Strokes straddle the
// silhouette, so the edge melts. A faint canvas weave; eyes and dark features as deliberate dabs.

// Four fixed randoms 0..1 for cell `i` and seed `s`.
fn paint_hash(i: vec2<f32>, s: u32) -> vec4<f32> {
    let v = vec2<u32>(vec2<i32>(i) + vec2<i32>(65536));
    let h = hash(v.x * 73856093u ^ v.y * 19349663u ^ s);
    return vec4<f32>(f32(h & 255u), f32((h >> 8u) & 255u), f32((h >> 16u) & 255u), f32(h >> 24u)) / 255.0;
}

// Smooth value noise 0..1.
fn paint_noise(x: vec2<f32>) -> f32 {
    let i = floor(x);
    let f = fract(x);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(paint_hash(i, 7u).x, paint_hash(i + vec2<f32>(1.0, 0.0), 7u).x, w.x);
    let b = mix(paint_hash(i + vec2<f32>(0.0, 1.0), 7u).x, paint_hash(i + vec2<f32>(1.0, 1.0), 7u).x, w.x);
    return mix(a, b, w.y);
}

// Canvas weave: a faint over-under thread pattern.
fn paint_canvas(p: vec2<f32>) -> f32 {
    let t = vec2<f32>(sin(p.x * 2.1), sin(p.y * 2.1));
    return 0.96 + 0.04 * select(t.x, t.y, fract(floor(p.x / 3.0) * 0.5 + floor(p.y / 3.0) * 0.5) < 0.25);
}

// Distance from `d` (relative to a stroke's centre) to a stroke `len` long and `wid` wide along
// `dir`; also the position across it (-1..1).
fn paint_stroke(d: vec2<f32>, dir: vec2<f32>, len: f32, wid: f32) -> vec2<f32> {
    let along = dot(d, dir);
    let across = dot(d, vec2<f32>(-dir.y, dir.x));
    let du = max(abs(along) - 0.5 * (len - wid), 0.0);
    return vec2<f32>(length(vec2<f32>(du, across)) - 0.5 * wid, across / (0.5 * wid));
}

// A painted eye (monet; `bold` for vangogh): a light dab for the white (brighter for vangogh),
// a dark blue-violet pupil dab toward `look` with a light glint, the lid in
// `lid_col` from the top (shut: a dark stroke). Beady eyes are one dark dab with a glint (a pale
// rim round it for vangogh).
fn paint_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, white: vec3<f32>, pupil: vec3<f32>, lid: f32, lid_col: vec3<f32>, bold: bool) -> vec4<f32> {
    let rr = max(r, 2.5) * 1.15;
    let q = (p - c) / (rr * vec2<f32>(1.25, 0.95));
    let d = length(q);
    let dark = select(vec3<f32>(0.16, 0.12, 0.3), vec3<f32>(0.1, 0.2, 0.48), bold);
    if d > 1.0 {
        return vec4<f32>(0.0);
    }
    if lid > 0.85 {
        return select(vec4<f32>(lid_col, 1.0), vec4<f32>(dark, 1.0), abs(q.y - 0.1) < 0.3);
    }
    if q.y < 2.0 * lid - 1.0 {
        return vec4<f32>(lid_col, 1.0);
    }
    let beady = luma(pupil) > luma(white);
    let pc = clamp(look, vec2<f32>(-1.0), vec2<f32>(1.0)) * 0.35;
    if length(q - pc - vec2<f32>(-0.22, -0.25)) < 0.2 {
        return vec4<f32>(0.98, 0.96, 0.86, 1.0);
    }
    if beady && bold && d > 0.7 {
        return vec4<f32>(white * 0.5 + 0.5, 1.0);
    }
    if beady || length(q - pc) < 0.55 {
        return vec4<f32>(dark, 1.0);
    }
    let w = select(vec3<f32>(0.96, 0.93, 0.85), vec3<f32>(1.0, 0.97, 0.8), bold);
    return vec4<f32>(w, 1.0);
}

// A dark-bodied visitor (a beetle) is lifted so it reads as painted colour, not murk.
fn paint_lift() -> f32 {
    return clamp(0.32 / max(luma(rig.body_col.rgb), 0.01), 1.0, 2.5);
}

// Broken colour for a monet stroke: shadows lean violet-blue, lights warm yellow or pink,
// jittered per stroke; never black.
fn monet_colour(c: vec3<f32>, h: vec4<f32>) -> vec3<f32> {
    let l = luma(c);
    var col = c;
    if l < 0.45 {
        let violet = mix(vec3<f32>(0.42, 0.34, 0.68), vec3<f32>(0.3, 0.38, 0.7), h.z);
        col = mix(c, violet * max(l, 0.2) / luma(violet), 0.35 + 0.3 * h.w);
    } else {
        let warm = mix(vec3<f32>(1.0, 0.9, 0.55), vec3<f32>(1.0, 0.76, 0.78), h.z);
        col = mix(c, warm * min(l * 1.15, 1.0), 0.15 + 0.3 * h.w);
    }
    col += (vec3<f32>(h.y, h.w, h.x) - 0.5) * 0.16;
    return max(col, vec3<f32>(0.16, 0.13, 0.26));
}

fn monet_creature(p: vec2<f32>) -> vec4<f32> {
    let cs = 5.0;
    let lp = p - rig.body.xy;
    let cell = floor(lp / cs);
    let axes = array<vec2<f32>, 4>(vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0));
    var g = vec2<f32>(0.0);
    var own = vec4<f32>(0.0);
    var own_eye = false;
    var best = -1.0;
    var bc = vec3<f32>(0.0);
    var bv = 0.0;
    var dir = normalize(vec2<f32>(1.0, -0.6));
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0): four
    // gradient samples, the pixel itself, then the nine strokes round it.
    for (var k = 0u; k < 14u + u32(u.style.w); k++) {
        var q = p;
        var h = vec4<f32>(0.0);
        var ci = vec2<f32>(0.0);
        if k < 4u {
            q = p + axes[k] * 5.0;
        } else if k > 4u {
            let j = i32(k) - 5;
            ci = cell + vec2<f32>(f32(j % 3 - 1), f32(j / 3 - 1));
            h = paint_hash(ci, 0x51u);
            q = rig.body.xy + (ci + 0.5 + (h.xy - 0.5) * 0.9) * cs;
        }
        eye_hit = false;
        let s = creature_at(q);
        if k < 4u {
            g += axes[k] * s.a;
            if k == 3u {
                let gl = length(g);
                if gl > 0.15 {
                    var t = vec2<f32>(-g.y, g.x) / gl;
                    t = select(t, -t, dot(t, dir) < 0.0);
                    dir = normalize(mix(dir, t, smoothstep(0.15, 0.7, gl)));
                }
            }
            continue;
        }
        if k == 4u {
            own = s;
            own_eye = eye_hit;
            continue;
        }
        if s.a < 0.4 {
            continue;
        }
        let ang = (h.z - 0.5) * 0.7;
        let sd = rot(dir, ang);
        let st = paint_stroke(p - q, sd, 6.0 + 4.0 * h.w, 3.0 + h.x);
        if st.x < 0.0 && h.y > best {
            best = h.y;
            bc = monet_colour(unpremul(s) * paint_lift(), h);
            bv = st.y + h.z * 6.0;
        }
    }
    let a = u.opacity;
    if own_eye && own.a > 0.5 {
        let c = unpremul(own);
        return vec4<f32>(c * a, a);
    }
    var col = bc;
    var cover = 0.0;
    if best >= 0.0 {
        cover = 1.0;
        // Bristle marks along the stroke.
        col *= 0.95 + 0.06 * sin(bv * 3.0);
    } else if own.a > 0.5 {
        // Underpainting between strokes: the colour here, softened.
        col = monet_colour(unpremul(own) * paint_lift(), vec4<f32>(0.5)) * 0.92;
        cover = 0.9;
    }
    // Dark features (pupils, nostrils, mouths) as deliberate deep-violet dabs.
    if own.a > 0.5 && luma(unpremul(own)) < 0.1 && luma(col) > 0.25 {
        col = vec3<f32>(0.17, 0.12, 0.3);
        cover = 1.0;
    }
    col *= paint_canvas(p);
    let ca = cover * a;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * ca, ca);
}

// ---- vangogh style ----------------------------------------------------------------------
// Post-Impressionist oil paint laid with a loaded brush: flat, broad strokes (7 px cells; short
// stabs to long drags, squared ragged ends, tapering as the brush lifts, slightly bent) along
// a large, sweeping flow field fixed to the body (curl of value noise) turned to the contour
// near edges, so bodies turn like currents. Three passes: a dark complementary underpainting
// showing through gaps, main strokes, a few bright impasto accents; an upper stroke casts a
// soft shadow on what it overlaps. Each stroke takes the colour under its centre pushed to
// complementary extremes (lights to chrome yellow and orange, shadows to ultramarine or
// viridian; greys to blue-grey), varied in value and temperature, with bristle streaks
// dragging two or three hues together and small speculars on the ridges. The silhouette and
// main internal boundaries get a few dark blue brush lines of varying thickness; eyes are
// light, clear dabs (`paint_eye`).

const VG_PRUSSIAN: vec3<f32> = vec3<f32>(0.05, 0.11, 0.3);

// The current at body point `lp`: curl of noise at two large scales plus a steady drift.
fn vg_flow(lp: vec2<f32>) -> vec2<f32> {
    let e = 1.0;
    var v = vec2<f32>(0.0);
    for (var o = 0; o < 2; o++) {
        let sc = select(70.0, 30.0, o == 1);
        let x = lp / sc;
        let dx = paint_noise(x + vec2<f32>(e / sc, 0.0)) - paint_noise(x - vec2<f32>(e / sc, 0.0));
        let dy = paint_noise(x + vec2<f32>(0.0, e / sc)) - paint_noise(x - vec2<f32>(0.0, e / sc));
        v += vec2<f32>(dy, -dx) * select(1.0, 0.3, o == 1) * sc;
    }
    v += vec2<f32>(0.25, 0.0);
    let l = length(v);
    return select(vec2<f32>(1.0, 0.0), v / l, l > 1e-4);
}

// One brush stroke at `d` from its centre along `dir`: x the signed distance (px, < 0 inside),
// y the position across (-1..1), z how far along (0 at the loaded start), w the bristle's hash.
fn vg_brush(d: vec2<f32>, dir: vec2<f32>, h: vec4<f32>, len: f32, wid: f32) -> vec4<f32> {
    let al = dot(d, dir);
    let ac = dot(d, vec2<f32>(-dir.y, dir.x)) - (h.z - 0.5) * 0.016 * al * al;
    let t = clamp(al / len + 0.5, 0.0, 1.0);
    let w = 0.5 * wid * (1.0 - 0.45 * t * t);
    let v = ac / w;
    let nb = 5.0 + floor(h.w * 4.0);
    let bi = floor((clamp(v, -0.999, 0.999) + 1.0) * 0.5 * nb);
    let bh = fract(sin(bi * 12.9898 + h.x * 78.233) * 43758.5453);
    let de = abs(al) - (0.5 * len + (bh - 0.5) * 3.0);
    return vec4<f32>(max(de, abs(ac) - w), v, t, bh);
}

fn vg_colour(c: vec3<f32>, h: vec4<f32>, lit: f32) -> vec3<f32> {
    let l = max(luma(c), lit);
    let sat = max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b);
    var col = mix(vec3<f32>(l), c, 1.5);
    if sat < 0.12 {
        // Greys turn blue-grey.
        col = mix(col, vec3<f32>(0.4, 0.5, 0.75) * (l * 1.3 + 0.08), 0.75);
    }
    if l > 0.5 {
        let chrome = mix(vec3<f32>(1.0, 0.85, 0.15), vec3<f32>(1.0, 0.6, 0.12), h.z);
        col = mix(col, chrome, clamp((l - 0.45) * 1.6, 0.0, 1.0) * (0.35 + 0.5 * h.w));
    } else if l < 0.4 {
        let deep = select(vec3<f32>(0.12, 0.2, 0.7), vec3<f32>(0.05, 0.45, 0.38), h.z > 0.65);
        col = mix(col, deep * max(l * 1.8, 0.4), 0.35 + 0.3 * h.w);
    }
    // Value and temperature vary between neighbouring strokes.
    col *= 0.86 + 0.26 * h.w;
    col += vec3<f32>(0.06, 0.02, -0.06) * (h.z * 2.0 - 1.0);
    return clamp(col, vec3<f32>(0.04), vec3<f32>(1.0));
}

fn vangogh_creature(p: vec2<f32>) -> vec4<f32> {
    let cs = 7.0;
    let lp = p - rig.body.xy;
    let cell = floor(lp / cs);
    var g = vec2<f32>(0.0);
    var own = vec4<f32>(0.0);
    var own_eye = false;
    var line = false;
    var best = -1.0;
    var shadow = -1.0;
    var bc = vec3<f32>(0.0);
    var tdir = vec2<f32>(0.0);
    var tw = 0.0;
    var flow = vec2<f32>(1.0, 0.0);
    var lit = 0.0;
    // Contour width swells and lifts along the edge like a few separate brush lines.
    let rl = 0.5 + 3.7 * smoothstep(0.35, 0.65, paint_noise(lp / 24.0));
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0): the pixel,
    // 8 ring samples (4 near for the contour, 4 far for the gradient), then 21 strokes (the 5x5
    // cells round the pixel without the corners).
    for (var k = 0u; k < 30u + u32(u.style.w); k++) {
        var q = p;
        var h = vec4<f32>(0.0);
        if k >= 1u && k <= 8u {
            let a = f32(k & 3u) * 1.5707963;
            q = p + vec2<f32>(cos(a), sin(a)) * select(rl, 7.0, k > 4u);
        } else if k > 8u {
            var j = i32(k) - 8;
            j += select(0, 1, j >= 4);
            j += select(0, 1, j >= 20);
            let ci = cell + vec2<f32>(f32(j % 5 - 2), f32(j / 5 - 2));
            h = paint_hash(ci, 0x76u);
            q = rig.body.xy + (ci + 0.5 + (h.xy - 0.5) * 0.9) * cs;
        }
        eye_hit = false;
        let s = creature_at(q);
        if k == 0u {
            own = s;
            own_eye = eye_hit;
            continue;
        }
        if k <= 4u {
            let inside = s.a >= 0.5;
            if inside != (own.a >= 0.5) {
                line = true;
            } else if inside && !own_eye && !eye_hit && abs(luma(unpremul(s)) - luma(unpremul(own))) > 0.2 && luma(unpremul(own)) > luma(unpremul(s)) {
                line = true;
            }
            continue;
        }
        if k <= 8u {
            let a = f32(k & 3u) * 1.5707963;
            g += vec2<f32>(cos(a), sin(a)) * s.a;
            if k == 8u {
                let gl = length(g);
                tw = smoothstep(0.1, 0.6, gl);
                tdir = select(vec2<f32>(0.0), vec2<f32>(-g.y, g.x) / gl, gl > 1e-3);
                // Near an edge facing the top-left light, strokes are pushed into the lights.
                lit = select(0.0, 0.75 * tw * max(dot(-g / gl, vec2<f32>(-0.6, -0.8)), 0.0), gl > 1e-3);
            }
            continue;
        }
        if s.a < 0.5 {
            continue;
        }
        if k == 9u {
            // The flow at this pixel (strokes bend along it, so neighbouring strokes run in
            // parallel bands): the current, turned to the contour near the edge.
            flow = vg_flow(lp);
            let t = select(tdir, -tdir, dot(tdir, flow) < 0.0);
            flow = normalize(mix(flow, t, 0.8 * tw) + vec2<f32>(1e-4, 0.0));
        }
        // Layer: underpainting, main strokes, impasto accents.
        let layer = select(select(1.0, 0.0, h.y < 0.15), 2.0, h.y > 0.94);
        let pri = layer + h.x * 0.99;
        let sd = rot(flow, (h.z - 0.5) * 0.3);
        var len = select(13.0 + 15.0 * h.w * h.w, 6.0 + 5.0 * h.w, fract(h.z * 9.7) < 0.2);
        var wid = 4.0 + 4.0 * fract(h.x * 7.13);
        if layer > 1.5 {
            len *= 0.6;
        }
        let d = p - q;
        if pri > shadow && vg_brush(d - vec2<f32>(1.0, 1.4), sd, h, len, wid).x < 0.0 {
            shadow = pri;
        }
        let st = vg_brush(d, sd, h, len, wid);
        if st.x < 0.0 && pri > best {
            best = pri;
            // A stroke stops at a colour region's edge: past it, the region's own colour.
            var src = unpremul(s);
            let oc = unpremul(own);
            if own.a >= 0.5 && length(src - oc) > 0.22 {
                src = oc;
            }
            var c = vg_colour(src * paint_lift(), h, lit);
            var c2 = c * vec3<f32>(1.08, 1.0, 0.86) + vec3<f32>(0.0, 0.02, 0.0);
            if layer < 0.5 {
                // Underpainting in a darker complementary tone.
                c = mix(c * 0.7, vec3<f32>(0.9) - c, 0.25) * 0.85;
                c2 = c * vec3<f32>(0.85, 0.95, 1.15);
            } else if layer > 1.5 {
                c = mix(c, vec3<f32>(1.0, 0.95, 0.75), 0.4);
                c2 = mix(c, vec3<f32>(1.0, 0.75, 0.25), 0.4);
            }
            // Broken colour along the bristles, grooves, a faint streak, speculars on ridges.
            var kc = select(c, c2, st.w > 0.6);
            kc = select(kc, mix(c, vec3<f32>(1.0, 0.95, 0.78), 0.3), st.w > 0.9);
            let nb = 5.0 + floor(h.w * 4.0);
            let bf = fract((st.y + 1.0) * 0.5 * nb);
            let ridge = smoothstep(0.0, 0.3, bf) * smoothstep(1.0, 0.7, bf);
            kc *= 0.84 + 0.14 * ridge + (st.w - 0.5) * 0.1 + 0.03 * sin(dot(d, sd) * 0.8 + st.w * 6.0);
            bc = select(kc, kc + 0.1, ridge > 0.9 && st.w > 0.7 && st.z < 0.6);
        }
    }
    let a = u.opacity;
    if own_eye && own.a > 0.5 {
        let c = unpremul(own);
        return vec4<f32>(c * a, a);
    }
    if line {
        let lc = mix(VG_PRUSSIAN, vec3<f32>(0.1, 0.18, 0.5), paint_noise(lp / 6.0));
        return vec4<f32>(lc * a, a);
    }
    if own.a < 0.5 {
        return vec4<f32>(0.0);
    }
    var col = bc;
    if best < 0.0 {
        col = vg_colour(unpremul(own) * paint_lift(), vec4<f32>(0.5), lit) * 0.55;
    } else if shadow > best {
        col *= 0.85;
    }
    if luma(unpremul(own)) < 0.1 {
        col = mix(VG_PRUSSIAN, vec3<f32>(0.14, 0.22, 0.6), clamp(luma(col) * 1.5, 0.0, 1.0));
    }
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}

// ---- dali style -------------------------------------------------------------------------
// Surrealist dreamscape: legs drawn long and thin (the bottom of the visitor stretched and
// eroded, everything above raised; the elephant has stilt legs of its own),
// a long hard shadow thrown across the sand by a low sun from the left, and smooth academic
// shading: warm ochre light, cool blue shade, crisp edges and no outline (edge colour taken
// from just inside).

// The quad drawn for the visitor: dali adds room for its long shadow to the right,
// psychedelic for its outlines and echoes.
fn quad_box() -> vec4<f32> {
    var b = rig.bbox;
    if STYLE == STYLE_DALI {
        let h = dali_height();
        b += vec4<f32>(-2.0, 0.0, DALI_SHADOW_LEN * h + 8.0, DALI_SHADOW_DEPTH * h + 8.0);
    }
    if STYLE == STYLE_PSYCHEDELIC {
        b += vec4<f32>(-PSY_PAD, -PSY_PAD, PSY_PAD, PSY_PAD);
    }
    return b;
}

fn dali_height() -> f32 {
    return select(rig.bbox.w - rig.bbox.y, rig.geo[2].x, rig.geo[2].x > 0.0);
}

// The ground line under the visitor at x.
fn dali_base(x: f32) -> f32 {
    return rig.geo[0].y + rig.geo[0].z * (x - rig.geo[0].x);
}

// A point as drawn back on the rig: the leg zone (geo[0].w above the ground) is shown
// stretched by geo[1].x, everything above it raised.
fn dali_unwarp(p: vec2<f32>) -> vec2<f32> {
    let lz = rig.geo[0].w;
    let m = rig.geo[1].x;
    if lz <= 0.0 || m <= 1.0 {
        return p;
    }
    let yb = dali_base(p.x);
    let h = yb - p.y;
    var hs = h;
    if h > 0.0 {
        hs = select(h - (m - 1.0) * lz, h / m, h < m * lz);
    }
    return vec2<f32>(p.x, yb - hs);
}

// Sample `j` (0-11) of two rings of six: radius 5 px, then 16 px turned half a step.
fn dali_ring(j: u32) -> vec2<f32> {
    let a = f32(j % 6u) * 1.0471976 + select(0.0, 0.5235988, j >= 6u);
    return vec2<f32>(cos(a), sin(a)) * select(5.0, 16.0, j >= 6u);
}

// Shadow geometry: sand `d` px under its surface shows the visitor's outline at height
// d / DALI_SHADOW_DEPTH, thrown DALI_SHADOW_LEN times that height to the right.
const DALI_SHADOW_DEPTH: f32 = 0.16;
const DALI_SHADOW_LEN: f32 = 2.2;
// Leg pixels: how far either side to look for a lighter colour around a line (px).
const DALI_LINE_SIDE: f32 = 4.0;
// Leg run search: coarse steps per side and their length (px), two halvings each, plus the
// pixel itself.
const DALI_RUN_STEPS: u32 = 20u;
// Coarse steps of empty space past an edge that count as open air, not a gap.
const DALI_RUN_OPEN: u32 = 8u;
const DALI_RUN_STEP: f32 = 1.5;
const DALI_RUN_N: u32 = 1u + 2u * (DALI_RUN_STEPS + 2u);

// Distance from x to coarse step `j` of the leg run search on `side` (0 left, 1 right). The
// steps sit on a fixed grid, so neighbouring pixels test the same points and agree on the run.
fn dali_run_d(x: f32, j: u32, side: u32) -> f32 {
    let g = x / DALI_RUN_STEP;
    return select(x - (ceil(g) - 1.0 - f32(j)) * DALI_RUN_STEP, (floor(g) + 1.0 + f32(j)) * DALI_RUN_STEP - x, side == 1u);
}

fn dali_creature(p: vec2<f32>) -> vec4<f32> {
    let h = dali_height();
    var q0 = dali_unwarp(p);
    let yb = dali_base(p.x);
    let hq = yb - q0.y;
    // Legs narrow toward the middle of each run across the row (share `keep` of its width
    // kept), fading out toward the top of the leg zone so the body meets them without a seam.
    let lzh = rig.geo[0].w;
    let keep = mix(1.0, rig.geo[1].y, smoothstep(lzh, 0.6 * lzh, hq));
    let in_legs = hq > 0.0 && hq < lzh && keep < 0.99;
    let b = rig.bbox;
    let inside = p.x > b.x - 2.0 && p.x < b.z + 2.0 && p.y > b.y - 2.0 && p.y < b.w + 2.0;
    var src = vec2<f32>(-1e5);
    let cx = i32(floor(p.x / u.cell));
    let cy = i32(floor(p.y / u.cell));
    if p.x > b.x && cellv(cx, cy) != 0u {
        let lim = i32(DALI_SHADOW_DEPTH * h / u.cell) + 2;
        for (var j = 1; j < 128; j++) {
            if j > lim {
                break;
            }
            if cellv(cx, cy - j) == 0u {
                let sh = (p.y - f32(cy - j + 1) * u.cell) / DALI_SHADOW_DEPTH;
                let sx = p.x - DALI_SHADOW_LEN * sh;
                src = dali_unwarp(vec2<f32>(sx, dali_base(sx) - sh));
                break;
            }
        }
    }
    if !inside && src.x < -1e4 {
        return vec4<f32>(0.0);
    }
    let ow = clamp(0.012 * h + 2.0, 2.0, 6.0);
    var c0 = vec4<f32>(0.0);
    var amin = 1.0;
    var g1 = vec2<f32>(0.0);
    var g2 = vec2<f32>(0.0);
    var rim = 0.0;
    var inner = vec4<f32>(0.0);
    var line_ok = false;
    var ldark = 0u;
    var shadow = 0.0;
    // Inner ring: brightness and colour of each sample (thin dark line art is softened).
    var lum6 = array<f32, 6>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    var col6 = array<vec3<f32>, 6>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    // Leg run across the row: left and right edge distances, each found by a coarse march
    // (DALI_RUN_STEPS of DALI_RUN_STEP px; a gap under three steps, such as between a near
    // and a far leg, doesn't end it) and then halved twice.
    var run_lo = vec2<f32>(0.0);
    var run_hi = vec2<f32>(0.0);
    var run_found = vec2<bool>(false, false);
    var run_gap = vec2<u32>(0u);
    var run_closed = vec2<bool>(false, false);
    var run_on = inside && in_legs;
    // Either side of a leg pixel: where a near leg overlaps a far one, its outline runs down
    // inside the shape, darker than both sides.
    var side_l = vec4<f32>(0.0);
    var side_r = vec4<f32>(0.0);
    // i < DALI_RUN_N: the leg run (0: the pixel, then left, then right). Then k = i -
    // DALI_RUN_N: 0: the pixel; 1-2: either side (legs); 3-14: two rings (form and edges);
    // 15: just inside the edge (its colour, no outline); 16: the shadow's source; 17-24: a
    // close ring (is a dark pixel a thin line?).
    for (var i = 0u; i < DALI_RUN_N + 25u + u32(u.style.w); i++) {
        var q = q0;
        let k = i - min(i, DALI_RUN_N);
        if i < DALI_RUN_N {
            if !run_on {
                continue;
            }
            if i > 0u {
                let side = select(0u, 1u, i > DALI_RUN_N / 2u);
                let j = i - 1u - side * (DALI_RUN_N / 2u);
                if j < DALI_RUN_STEPS {
                    if run_found[side] && (run_closed[side] || run_gap[side] >= DALI_RUN_OPEN) {
                        continue;
                    }
                } else if !run_found[side] {
                    continue;
                }
                let d = select(dali_run_d(q0.x, j, side), 0.5 * (run_lo[side] + run_hi[side]), j >= DALI_RUN_STEPS);
                q = q0 + vec2<f32>(select(-d, d, side == 1u), 0.0);
            }
        } else if k == 0u {
            if i == DALI_RUN_N && inside && in_legs && !run_on {
                // The original soft edge outside a narrowed leg goes with it.
                amin = clamp(1.0 - (1.0 - keep) * 0.05 * h, 0.0, 1.0);
            }
            if i == DALI_RUN_N && run_on {
                // Erode by a share of the run's half-width (capped), so a narrow leg keeps its
                // share instead of vanishing, and take the colours of the original edge band
                // inward so the narrowed leg keeps its rounded shading.
                let cap = DALI_RUN_STEP * f32(DALI_RUN_STEPS);
                let dl = select(cap, 0.5 * (run_lo.x + run_hi.x), run_found.x || run_gap.x > 0u);
                let dr = select(cap, 0.5 * (run_lo.y + run_hi.y), run_found.y || run_gap.y > 0u);
                let e = (1.0 - keep) * min(0.5 * (dl + dr), 0.05 * h);
                // An edge facing a narrow gap (a near leg against a far one) erodes less, by
                // how wide the gap is, so legs part smoothly where the gap opens.
                let gap = vec2<f32>(run_gap) * DALI_RUN_STEP;
                let open = vec2<bool>(!run_closed.x || run_gap.x >= DALI_RUN_OPEN, !run_closed.y || run_gap.y >= DALI_RUN_OPEN);
                let el = e * select(smoothstep(4.0, 12.0, gap.x), 1.0, open.x);
                let er = e * select(smoothstep(4.0, 12.0, gap.y), 1.0, open.y);
                let left = dl - el < dr - er;
                let t = select(dr, dl, left);
                let et = select(er, el, left);
                amin = clamp(t - et + 0.5, 0.0, 1.0);
                let tn = max(t - et * max(0.0, 1.0 - (t - et) / max(et, 8.0)), 0.7);
                q0.x += select(t - tn, tn - t, left);
                q = q0;
            }
            if !inside || amin <= 0.0 {
                continue;
            }
        } else if k <= 2u {
            if !in_legs || c0.a < 0.5 {
                continue;
            }
            q = q0 + vec2<f32>(select(-DALI_LINE_SIDE, DALI_LINE_SIDE, k == 2u), 0.0);
        } else if k <= 14u {
            if c0.a < 0.02 {
                continue;
            }
            q = q0 + dali_ring(k - 3u);
        } else if k == 15u {
            if c0.a < 0.02 || rim < 0.05 || dot(g1, g1) < 1e-6 {
                continue;
            }
            q = q0 + normalize(g1) * ow;
        } else if k == 16u {
            if src.x < -1e4 || amin * c0.a > 0.99 {
                continue;
            }
            q = src;
        } else {
            if k == 17u {
                // Close around a dark interior pixel with lighter form around it: is it a
                // thin line?
                let l0 = luma(unpremul(c0));
                var nl = 0u;
                for (var j = 0u; j < 6u; j++) {
                    nl += u32(lum6[j] > l0 + 0.12 && lum6[j] < 8.0);
                }
                line_ok = c0.a > 0.5 && rim < 0.1 && nl >= 2u;
            }
            if !line_ok {
                continue;
            }
            let a = f32(k - 17u) * 0.7853982;
            q = q0 + vec2<f32>(cos(a), sin(a)) * 2.5;
        }
        let s = creature_at(q);
        if i < DALI_RUN_N {
            if i == 0u {
                run_on = s.a > 0.5;
            } else {
                let side = select(0u, 1u, i > DALI_RUN_N / 2u);
                let j = i - 1u - side * (DALI_RUN_N / 2u);
                if j < DALI_RUN_STEPS {
                    let d = dali_run_d(q0.x, j, side);
                    if run_found[side] {
                        // Past the edge: how wide is the gap beyond it?
                        if s.a >= 0.5 {
                            run_closed[side] = true;
                        } else {
                            run_gap[side] += 1u;
                        }
                    } else if s.a >= 0.5 {
                        run_gap[side] = 0u;
                        run_lo[side] = d;
                    } else {
                        if run_gap[side] == 0u {
                            run_hi[side] = d;
                        }
                        run_gap[side] += 1u;
                        run_found[side] = run_gap[side] >= 3u;
                    }
                } else if s.a < 0.5 {
                    run_hi[side] = 0.5 * (run_lo[side] + run_hi[side]);
                } else {
                    run_lo[side] = 0.5 * (run_lo[side] + run_hi[side]);
                }
            }
        } else if k == 0u {
            c0 = s;
        } else if k == 1u {
            side_l = s;
        } else if k == 2u {
            side_r = s;
        } else if k <= 14u {
            let o = dali_ring(k - 3u);
            let a = clamp(s.a, 0.0, 1.0);
            if k < 9u {
                lum6[k - 3u] = select(9.0, luma(unpremul(s)), a > 0.5);
                col6[k - 3u] = unpremul(s);
                g1 += o / dot(o, o) * a;
                rim += (1.0 - a) / 6.0;
            } else {
                g2 += o / dot(o, o) * a;
            }
        } else if k == 15u {
            inner = s;
        } else if k == 16u {
            shadow = select(0.0, 0.6, s.a > 0.5);
        } else if s.a > 0.5 && luma(unpremul(s)) < luma(unpremul(c0)) + 0.06 {
            ldark |= 1u << (k - 17u);
        }
    }
    let a0 = clamp(c0.a * min(amin, 1.0), 0.0, 1.0);
    var out = vec4<f32>(0.0);
    // A hard low sun from the left: lit from the left edge across the form, cool shade on the
    // right, a warm ochre key and a cool blue shadow.
    let l = normalize(vec3<f32>(-0.9, -0.3, 0.32));
    let ochre = vec3<f32>(0.86, 0.6, 0.3);
    let blue = vec3<f32>(0.16, 0.22, 0.42);
    let xr = clamp((p.x - b.x) / max(b.z - b.x, 1.0), 0.0, 1.0);
    if a0 > 0.003 {
        // No outline: the edge band takes the colour from just inside it.
        var c = unpremul(c0);
        if inner.a > 0.5 && rim > 0.05 {
            c = mix(c, unpremul(inner), smoothstep(0.05, 0.3, rim));
        }
        // In the legs: a pixel darker than both sides is an outline running down inside the
        // shape (a near leg over a far one); it takes their colour.
        if side_l.a > 0.5 && side_r.a > 0.5 {
            let cl = unpremul(side_l);
            let cr = unpremul(side_r);
            let lc = luma(c);
            let k = smoothstep(0.05, 0.15, min(luma(cl), luma(cr)) - lc);
            c = mix(c, 0.5 * (cl + cr), 0.9 * k);
        }
        // Thin dark line art inside the form (darker than the samples on either side, but
        // continuing along a line through it, unlike an eye) fades into the surrounding colour.
        if rim < 0.1 {
            let l0 = luma(c);
            var lsum = vec3<f32>(0.0);
            var nl = 0.0;
            for (var j = 0u; j < 6u; j++) {
                if lum6[j] > l0 + 0.12 && lum6[j] < 8.0 {
                    lsum += col6[j];
                    nl += 1.0;
                }
            }
            // Dark on both sides along one or two directions only: a line (a dot or a pupil
            // is dark all round or not at all).
            let pairs = countOneBits(ldark & (ldark >> 4u) & 15u);
            if line_ok && pairs >= 1u && pairs <= 2u && nl >= 2.0 {
                c = mix(c, lsum / nl, 0.8);
            }
        }
        let n = normalize(vec3<f32>(-(g1 * 1.5 + g2 * 6.0), 1.0));
        let ndl = dot(n, l) + 0.3 * (0.45 - xr);
        let lit = smoothstep(0.0, 1.0, clamp(0.55 + 1.1 * (ndl - 0.3), 0.0, 1.0));
        let lum = luma(c);
        let warm = mix(c, ochre * (1.4 * lum + 0.12), 0.35) * (1.0 + 0.2 * lit);
        let cool = mix(c * 0.62, blue * (0.55 + lum), 0.35);
        var col = mix(cool, warm, lit);
        // Polish: a soft sheen where the form turns toward the sun.
        col += vec3<f32>(1.0, 0.9, 0.7) * 0.15 * smoothstep(0.6, 0.9, ndl);
        out = vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a0, a0);
    }
    if shadow > 0.0 && out.a < 0.99 {
        out += vec4<f32>(vec3<f32>(0.09, 0.11, 0.24) * shadow, shadow) * (1.0 - out.a);
    }
    return out * u.opacity;
}

// ---- psychedelic style ------------------------------------------------------------------
// A 1960s concert poster / liquid light show. Each visitor wears its own small poster palette
// (three saturated band colours and a complementary accent, `psy_pal_col`): wide concentric
// bands round the body, flowing slowly outward while the visitor is on screen. Fur, feathers
// and panels stay fill instead of breaking the bands up. Markings (stripes, a blanket) and strong internal edges
// (part boundaries) are inked on top in a deep shade of the accent. Spiral eyes in the accent
// (`psy_eye`, through `px_eye`). Outside: a solid dark keyline and a bright halo in the
// accent, so the visitor stays clear of busy sand. Near-black and near-white parts (pupils,
// mouths, highlights) keep their own colour.

// Room round the visitor for the keyline and halo.
const PSY_PAD: f32 = 10.0;
// Band flow, in bands per second.
const PSY_FLOW: f32 = 0.2;

// The visitor's palette: 0-2 band colours, 3 the accent (complementary to the bands).
fn psy_pal_col(i: i32) -> vec3<f32> {
    var id = i32(rig.geo[2].y + 0.5) - 1;
    if id < 0 {
        // Not a known visitor: one picked by its body colour's hue.
        let c = rig.body_col.rgb;
        let h = atan2(1.7320508 * (c.g - c.b), 2.0 * c.r - c.g - c.b) / 6.2831853;
        id = i32(fract(h) * 8.99);
    }
    var pals = array<vec3<f32>, 36>(
        // cat: orange, magenta, yellow; turquoise
        vec3<f32>(1.0, 0.45, 0.05), vec3<f32>(1.0, 0.1, 0.55), vec3<f32>(1.0, 0.82, 0.1), vec3<f32>(0.0, 0.88, 0.82),
        // elephant: blue, violet, cyan; hot orange
        vec3<f32>(0.12, 0.3, 1.0), vec3<f32>(0.58, 0.14, 0.95), vec3<f32>(0.1, 0.78, 1.0), vec3<f32>(1.0, 0.42, 0.05),
        // pug: yellow, lime, orange; violet
        vec3<f32>(1.0, 0.86, 0.1), vec3<f32>(0.62, 0.95, 0.1), vec3<f32>(1.0, 0.5, 0.0), vec3<f32>(0.55, 0.15, 1.0),
        // ostrich: hot pink, violet, red; lime
        vec3<f32>(1.0, 0.15, 0.62), vec3<f32>(0.6, 0.12, 0.92), vec3<f32>(1.0, 0.18, 0.15), vec3<f32>(0.55, 1.0, 0.1),
        // beetle: emerald, teal, gold; magenta
        vec3<f32>(0.05, 0.82, 0.35), vec3<f32>(0.0, 0.62, 0.78), vec3<f32>(1.0, 0.8, 0.05), vec3<f32>(1.0, 0.1, 0.72),
        // anteater: crimson, purple, orange; green
        vec3<f32>(0.92, 0.06, 0.28), vec3<f32>(0.48, 0.12, 0.85), vec3<f32>(1.0, 0.48, 0.05), vec3<f32>(0.1, 0.95, 0.45),
        // camel: yellow, orange, red; blue
        vec3<f32>(1.0, 0.8, 0.05), vec3<f32>(1.0, 0.42, 0.0), vec3<f32>(0.95, 0.14, 0.1), vec3<f32>(0.15, 0.4, 1.0),
        // sandworm: cyan, violet, magenta; yellow
        vec3<f32>(0.0, 0.8, 0.95), vec3<f32>(0.52, 0.16, 1.0), vec3<f32>(1.0, 0.1, 0.75), vec3<f32>(1.0, 0.9, 0.1),
        // rake: lime, cyan, blue; orange
        vec3<f32>(0.58, 0.95, 0.1), vec3<f32>(0.0, 0.76, 0.9), vec3<f32>(0.15, 0.32, 1.0), vec3<f32>(1.0, 0.46, 0.05),
    );
    return pals[clamp(id, 0, 8) * 4 + clamp(i, 0, 3)];
}

// The colour of particles (puffed or shot grains): one of the visitor's palette.
fn psy_colour(i: i32) -> vec3<f32> {
    return psy_pal_col(((i % 4) + 4) % 4);
}

// The band colour at phase `x` (one band per unit, the three band colours in turn), with a
// soft seam.
fn psy_band(x: f32) -> vec3<f32> {
    let i = i32(floor(x));
    let a = psy_pal_col(((i % 3) + 3) % 3);
    let b = psy_pal_col((((i + 1) % 3) + 3) % 3);
    return mix(a, b, smoothstep(0.85, 1.0, fract(x)));
}

// A spiral eye of radius `r` at `c` (drawn a little larger): a white eye with a black rim,
// one turn of spiral in the accent round a large black pupil toward `look` with a glint, the
// lid closing from the top.
fn psy_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, lid: f32, lid_col: vec3<f32>) -> vec4<f32> {
    let rr = max(r * 1.2, 3.0);
    let q = (p - c) / rr;
    let d = length(q);
    if d > 1.0 {
        return vec4<f32>(0.0);
    }
    if q.y < -1.0 + 2.0 * clamp(lid, 0.0, 1.0) {
        return vec4<f32>(lid_col, 1.0);
    }
    if d > 1.0 - 1.2 / rr {
        return vec4<f32>(0.02, 0.02, 0.03, 1.0);
    }
    let lk = select(look / max(length(look), 1e-3), vec2<f32>(0.0), length(look) < 1e-3) * 0.22;
    let e = q - lk;
    let rad = length(e);
    var col = vec3<f32>(0.98);
    // One turn of spiral (only where the eye is big enough to show it).
    let sp = fract(rad * 1.6 - atan2(e.y, e.x) / 6.2831853);
    if rr >= 5.0 && rad > 0.36 && sp < 0.42 {
        col = psy_pal_col(3);
    }
    if rad < 0.36 {
        col = vec3<f32>(0.02);
        if length(e + vec2<f32>(0.12, 0.12)) < 0.11 {
            col = vec3<f32>(0.98);
        }
    }
    return vec4<f32>(col, 1.0);
}

// Ring `ri` (0: outer, 1: inner) of the distance estimate outside the silhouette: radius and width.
fn psy_ring(ri: u32) -> vec2<f32> {
    return select(vec2<f32>(3.0, 3.0), vec2<f32>(7.5, 4.5), ri == 0u);
}

const PSY_N: u32 = 12u;

fn psy_creature(p: vec2<f32>) -> vec4<f32> {
    let t = rig.geo[1].w;
    let bb = rig.bbox;
    let size = min(bb.z - bb.x, bb.w - bb.y);
    // A slow, low-frequency wobble of the whole form.
    let q = p + 1.5 * vec2<f32>(sin(p.y / 31.0 + 0.8 * t), sin(p.x / 37.0 + 0.7 * t));
    var c0 = vec4<f32>(0.0);
    var lum0 = 0.0;
    var e0 = false;
    var d_out = 0.0;
    var cov = 0.0;
    var cov_o = 0.0;
    // Luma of the covered samples of the inner ring (sum, count).
    var esum = 0.0;
    var en = 0.0;
    // Of those: how many are clearly brighter or darker than the pixel, dark (a marking) or near white.
    var nb = 0.0;
    var nd = 0.0;
    var nw = 0.0;
    var nk = 0.0;
    let dark_at = 0.65 * max(luma(rig.body_col.rgb), 0.15);
    // 0: the pixel; then two rings, outer first (a pixel whose outer ring misses the visitor
    // entirely is outside the halo: stop there). One `creature_at` call site in a loop the
    // driver can't unroll (u.style.w is 0).
    for (var k = 0u; k < 2u * PSY_N + 1u + u32(u.style.w); k++) {
        var o = vec2<f32>(0.0);
        let ri = (k - 1u) / PSY_N;
        let rw = psy_ring(ri);
        if k > 0u {
            let a = (f32((k - 1u) % PSY_N) + 0.5 * f32(ri)) * 6.2831853 / f32(PSY_N);
            o = vec2<f32>(cos(a), sin(a)) * rw.x;
        }
        eye_hit = false;
        let s = creature_at(q + o);
        if k == 0u {
            c0 = s;
            lum0 = luma(unpremul(s));
            e0 = eye_hit;
            continue;
        }
        let a = clamp(s.a, 0.0, 1.0);
        cov += a / f32(PSY_N);
        if ri == 1u && a > 0.5 && !eye_hit {
            let l = luma(unpremul(s));
            esum += l;
            en += 1.0;
            nb += select(0.0, 1.0, l - lum0 > 0.13);
            nk += select(0.0, 1.0, lum0 - l > 0.13);
            nd += select(0.0, 1.0, l < dark_at);
            nw += select(0.0, 1.0, l > 0.8);
        }
        if (k - 1u) % PSY_N == PSY_N - 1u {
            // A ring done: the distance outside grows by its width times how much of it is
            // clear of the visitor.
            d_out += rw.y * (1.0 - smoothstep(0.0, 0.34, cov));
            if k == PSY_N {
                if c0.a < 0.02 && cov < 0.001 {
                    return vec4<f32>(0.0);
                }
                cov_o = cov;
            }
            cov = 0.0;
        }
    }
    let a0 = clamp(c0.a, 0.0, 1.0);
    let accent = psy_pal_col(3);
    let ink = accent * 0.16 + vec3<f32>(0.02);
    var out = vec4<f32>(0.0);
    if a0 > 0.003 {
        let c = unpremul(c0);
        var col = c;
        let sat = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
        // Pupils, mouths and dark lines keep their own colour; so do highlights, but only
        // whole ones (not single pale grains of a sand ball).
        let keep = e0 || (sat < 0.15 && (lum0 < 0.12 || (lum0 > 0.9 && nw >= 0.6 * en)));
        if !keep {
            // Concentric bands round the body (about five across it), flowing outward.
            let band = clamp(0.1 * size, 7.0, 24.0);
            let mid = 0.5 * (bb.xy + bb.zw);
            let inb = all(rig.body.xy > bb.xy) && all(rig.body.xy < bb.zw);
            let centre = select(mid, mix(mid, rig.body.xy, 0.6), inb);
            let bp = p - centre;
            let ph = length(bp) / band - PSY_FLOW * t + 0.12 * sin(bp.x / 47.0 - bp.y / 41.0);
            col = psy_band(ph);
            // Markings (stripes, a blanket's edge, dark patches: dark here and nearly all
            // round) and the dark side of strong edges (part boundaries, seams: about half
            // the ring brighter, none darker) inked on top. Scattered dark or bright specks (texture) are
            // neither, so they stay fill.
            if en > 3.0 {
                let mark = select(0.0, 1.0, lum0 < dark_at && nd >= 0.75 * en);
                let line = select(0.0, 1.0, nb >= 0.3 * en && nb <= 0.75 * en && nk < 1.5);
                col = mix(col, ink, max(mark, line));
            }
        }
        out = vec4<f32>(col * a0, a0);
    }
    if a0 < 0.999 {
        // A solid dark keyline, then a bright halo in the accent (faint round thin bits such
        // as whiskers, so they don't fuzz).
        let key = smoothstep(-0.5, 0.5, 2.5 - d_out);
        let halo = smoothstep(-0.5, 0.5, d_out - 2.5) * smoothstep(-0.5, 0.5, 6.5 - d_out) * smoothstep(0.06, 0.22, cov_o);
        let oc = select(vec4<f32>(accent, 1.0) * halo, vec4<f32>(0.03, 0.02, 0.05, 1.0) * key, key > 0.0);
        out += oc * (1.0 - out.a);
    }
    return out * u.opacity;
}

// ---- mosaic style -----------------------------------------------------------------------
// An ancient floor mosaic (opus vermiculatum): the simplified drawing laid in small stone
// tesserae one style block across (u.style.y: 1.5 `visitor_pixel` blocks, on the same grid as
// the mosaic sand) with dark mortar between them. Near the silhouette and strong colour
// boundaries two rows of tiles follow the contour (found by marching along the coverage and
// colour gradient; the outer silhouette row in darker stone, the darker side of a boundary a
// little darker); the rest sit on the regular grid. Each tile takes the colour at its centre,
// snapped to a few natural stones, with a little tone of its own, a faint speckle and a
// bevelled edge. Eyes come from `px_eye` on the tile grid (a white tile with a dark tile pupil).

var<private> MOSAIC_STONES: array<vec3<f32>, 8> = array<vec3<f32>, 8>(
    vec3<f32>(0.95, 0.93, 0.87), // white
    vec3<f32>(0.86, 0.79, 0.63), // cream
    vec3<f32>(0.80, 0.59, 0.30), // ochre
    vec3<f32>(0.67, 0.33, 0.22), // terracotta red
    vec3<f32>(0.42, 0.42, 0.18), // olive
    vec3<f32>(0.49, 0.53, 0.57), // slate blue-grey
    vec3<f32>(0.37, 0.26, 0.17), // umber
    vec3<f32>(0.11, 0.10, 0.09), // black
);

const MOSAIC_MORTAR: vec3<f32> = vec3<f32>(0.25, 0.23, 0.21);

// The natural stone closest to `c` in OKLab, hue weighted over lightness so a part keeps its
// stone family (grey to slate, orange to ochre), lighter parts still on lighter stones.
fn mosaic_stone(c: vec3<f32>) -> vec3<f32> {
    let q = oklab(c);
    // A grey (any lightness) stays among the neutral stones: white, slate, black; only a
    // greenish colour takes olive (a shaded tan goes to umber).
    let grey = length(q.yz) < 0.03;
    let green = q.y < 0.005;
    var best = 0u;
    var bd = 1e9;
    for (var i = 0u; i < 8u; i++) {
        if (grey && i != 0u && i != 5u && i != 7u) || (i == 4u && !green) {
            continue;
        }
        let d = oklab(MOSAIC_STONES[i]) - q;
        let e = d.x * d.x + 4.0 * (d.y * d.y + d.z * d.z);
        if e < bd {
            bd = e;
            best = i;
        }
    }
    return MOSAIC_STONES[best];
}

// A fixed random number 0..1 for tile `h`, draw `k`.
fn mosaic_rnd(h: u32, k: u32) -> f32 {
    return f32(hash(h ^ (k * 0x9e3779b9u)) & 0xffffu) / 65535.0;
}

// The id of grid tile `c` (tile coordinates), shared by visitors and sand.
fn mosaic_grid_id(c: vec2<i32>) -> u32 {
    let v = vec2<u32>(c + vec2<i32>(65536));
    return hash(v.x * 73856093u ^ v.y * 19349663u);
}

// Tile `h`'s shape at `uv` (0..1 across its cell, y down): x = signed distance to its edge in
// tile widths (negative inside), y = bevel light (-1..1 near the edge, lit from the top left,
// 0 inside). Each tile is a little smaller than its cell (the mortar), jittered in size and
// place, slightly turned and rounded at the corners.
fn mosaic_tile(uv: vec2<f32>, h: u32) -> vec2<f32> {
    let a = (mosaic_rnd(h, 1u) - 0.5) * 0.22;
    let off = (vec2<f32>(mosaic_rnd(h, 2u), mosaic_rnd(h, 3u)) - 0.5) * 0.06;
    let hs = vec2<f32>(0.43) - vec2<f32>(mosaic_rnd(h, 4u), mosaic_rnd(h, 5u)) * 0.06;
    let r = 0.05 + 0.12 * mosaic_rnd(h, 6u);
    let q = rot(uv - 0.5 - off, a);
    let e = abs(q) - hs + r;
    let d = length(max(e, vec2<f32>(0.0))) + min(max(e.x, e.y), 0.0) - r;
    let n = select(vec2<f32>(sign(q.x), 0.0), vec2<f32>(0.0, sign(q.y)), e.y > e.x);
    let bevel = clamp(1.0 + d / 0.13, 0.0, 1.0) * dot(rot(n, -a), vec2<f32>(-0.6, -0.8));
    return vec2<f32>(d, bevel);
}

// Stone `st` as tile `h` at pixel `p` (tile `t` px wide, shape `tl` from `mosaic_tile`): its
// own tone, a faint speckle, the bevel, and mortar (a little of the stone's colour) outside it.
fn mosaic_finish(st: vec3<f32>, tl: vec2<f32>, h: u32, p: vec2<f32>, t: f32) -> vec3<f32> {
    let px = vec2<u32>(p);
    let sp = f32(hash(px.x * 1973u + px.y * 9277u + h) & 255u) / 255.0;
    let col = st * (0.9 + 0.16 * mosaic_rnd(h, 7u)) * (0.95 + 0.08 * sp) * (1.0 + 0.24 * tl.y);
    return mix(mix(MOSAIC_MORTAR, st * 0.45, 0.5), col, clamp(0.5 - tl.x * t, 0.0, 1.0));
}

fn mosaic_creature(p: vec2<f32>) -> vec4<f32> {
    let t = px_block();
    let stp = t / 3.0;
    var c0 = vec3<f32>(0.0);
    var in0 = false;
    // Coverage-and-brightness gradient (points into the shape), and its direction.
    var g = vec2<f32>(0.0);
    var n = vec2<f32>(0.0);
    // The first silhouette crossing marching out (x, down the gradient) and in (y), in px; the
    // first clear colour boundary (not into a near-black outline line) and the brightness
    // across it.
    var hs = vec2<f32>(1e9);
    var hc = vec2<f32>(1e9);
    var across = vec2<f32>(0.0);
    // Refining the nearer one: bracket lo..hi px along `dir * n`.
    var lo = 0.0;
    var hi = 1e9;
    var dir = 0.0;
    var bsil = false;
    var bl = 0.0;
    // The contour tile: distance to the boundary, row, id, position in the tile, centre sample.
    var contour = false;
    var row = 0.0;
    var tid = 0u;
    var tuv = vec2<f32>(0.0);
    var tile_s = vec4<f32>(0.0);
    let gcell = floor(p / t);
    var grid_s = vec4<f32>(0.0);
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0). 0: the
    // pixel; 1-16: two rings (gradient); 17-28: march out and in, a third of a tile a step;
    // 29-31: bisect the nearer boundary; 32: the contour tile's centre; 33: the grid tile's.
    for (var k = 0u; k < 34u + u32(u.style.w); k++) {
        var q = p;
        if k >= 1u && k <= 16u {
            q = p + ring_off(k, 0.8 * t, 2.2 * t);
        } else if k >= 17u && k <= 28u {
            if k == 17u {
                let gl = length(g);
                if gl > 0.02 {
                    n = g / gl;
                }
            }
            let side = (k - 17u) / 6u;
            if all(n == vec2<f32>(0.0)) || hs[side] < 1e8 {
                continue;
            }
            q = p + n * select(-1.0, 1.0, side == 1u) * f32((k - 17u) % 6u + 1u) * stp;
        } else if k >= 29u && k <= 31u {
            if k == 29u {
                let hh = min(hs, hc);
                if min(hh.x, hh.y) < 1e8 {
                    let out = hh.x <= hh.y;
                    dir = select(1.0, -1.0, out);
                    hi = select(hh.y, hh.x, out);
                    lo = hi - stp;
                    bsil = hi == select(hs.y, hs.x, out);
                    bl = select(across.y, across.x, out);
                }
            }
            if hi > 1e8 {
                continue;
            }
            q = p + n * dir * 0.5 * (lo + hi);
        } else if k == 32u {
            let d = 0.5 * (lo + hi);
            contour = hi < 1e8 && d < 2.0 * t;
            if !contour {
                continue;
            }
            // Rows parallel to the boundary; along it, tiles on a line for each of 16 directions
            // (a seam where the direction changes bin, as where real tile runs meet).
            let e = n * dir;
            let bin = round(atan2(e.y, e.x) / 0.3926991);
            let eb = vec2<f32>(cos(bin * 0.3926991), sin(bin * 0.3926991));
            let tb = vec2<f32>(-eb.y, eb.x);
            row = floor(d / t);
            let s = dot(p + e * d, tb) / t + 0.5 * row;
            let si = floor(s);
            tuv = vec2<f32>(fract(s), fract(d / t));
            tid = hash(u32(i32(bin) + 64) * 7919u ^ u32(i32(si) + 1048576) * 104729u ^ u32(row) * 31u);
            q = p + e * (d - (row + 0.5) * t) + tb * ((si + 0.5 - s) * t);
        } else if k == 33u {
            q = (gcell + 0.5) * t;
        }
        let s = creature_at(q);
        let inside = s.a >= 0.5;
        let c = unpremul(s);
        if k == 0u {
            c0 = c;
            in0 = inside;
            if !inside {
                break;
            }
        } else if k <= 16u {
            let o = q - p;
            g += o / dot(o, o) * select(0.0, 0.6 + 0.4 * luma(c), inside);
        } else if k <= 28u {
            let side = (k - 17u) / 6u;
            if !inside {
                hs[side] = length(q - p);
            } else if hc[side] > 1e8 && distance(c, c0) > 0.3 && min(luma(c), luma(c0)) > 0.18 {
                hc[side] = length(q - p);
                across[side] = luma(c);
            }
        } else if k <= 31u {
            if !inside || (!bsil && distance(c, c0) > 0.3 && min(luma(c), luma(c0)) > 0.18) {
                hi = 0.5 * (lo + hi);
            } else {
                lo = 0.5 * (lo + hi);
            }
        } else if k == 32u {
            tile_s = s;
        } else {
            grid_s = s;
        }
    }
    if !in0 {
        return vec4<f32>(0.0);
    }
    let gc = select(c0, unpremul(grid_s), grid_s.a >= 0.5);
    let tc = select(c0, unpremul(tile_s), tile_s.a >= 0.5);
    // A small feature (an eye) on the grid keeps its grid tiles inside the contour rows too.
    let grid = !contour || (grid_s.a >= 0.5 && abs(luma(gc) - luma(tc)) > 0.35);
    var st: vec3<f32>;
    var h = tid;
    var uv = tuv;
    if grid {
        h = mosaic_grid_id(vec2<i32>(gcell));
        uv = fract(p / t);
        st = mosaic_stone(gc);
    } else {
        var base = tc;
        if row == 0.0 && bsil {
            base = tc * 0.45;
        } else if row == 0.0 && bl > luma(tc) {
            base = tc * 0.7;
        }
        st = mosaic_stone(base);
    }
    let col = mosaic_finish(st, mosaic_tile(uv, h), h, p, t);
    let a = u.opacity;
    return vec4<f32>(col * a, a);
}

// ---- marble style -----------------------------------------------------------------------
// A carved, polished marble statue: the smooth drawing sampled on two rings for a form normal
// (coverage and brightness gradient) and part boundaries. The colour becomes white-cream
// marble with soft grey and faint warm veins fixed to the body (they move with it, never swim
// over it), the drawing's own light and dark (relative to its body colour, softened over the
// ring) become smooth sculptural shading, lit from the top left with a polished highlight.
// Part boundaries are carved darker creases; the silhouette darkens a little like a rounded
// edge. Eyes are blank carved balls with a shallow drilled pupil (`marble_eye`, via `px_eye`).

fn marble_fbm(p: vec2<f32>) -> f32 {
    return 0.5 * vnoise(p) + 0.3 * vnoise(p * 2.03 + vec2<f32>(7.1, 3.7)) + 0.2 * vnoise(p * 4.1 + vec2<f32>(1.3, 9.2));
}

// Marble veining at `q` (a fixed coordinate, about one unit between veins): x = grey veins
// with a soft halo, y = fainter warm veins, each 0..1.
fn marble_veins(q: vec2<f32>) -> vec2<f32> {
    let w = q + 1.4 * vec2<f32>(marble_fbm(q * 0.6), marble_fbm(q * 0.6 + vec2<f32>(5.2, 1.3)));
    let a = abs(fract(0.5 * (w.x * 1.1 + w.y * 0.5 + 2.6 * marble_fbm(w * 1.3))) - 0.5) * 2.0;
    let b = abs(fract(0.5 * (w.y * 1.6 - w.x * 0.4 + 2.0 * marble_fbm(w * 2.1 + vec2<f32>(3.0)))) - 0.5) * 2.0;
    let thick = 0.04 + 0.07 * marble_fbm(w * 0.5 + vec2<f32>(11.0));
    let grey = (1.0 - smoothstep(0.0, thick, a)) + 0.3 * (1.0 - smoothstep(0.0, 0.35, a));
    let warm = 1.0 - smoothstep(0.0, 0.05, b);
    return vec2<f32>(min(grey, 1.0), warm * (0.4 + 0.6 * marble_fbm(w * 0.8 + vec2<f32>(4.0))));
}

// White-cream marble with veins `v` from `marble_veins`.
fn marble_stone(v: vec2<f32>) -> vec3<f32> {
    let col = mix(vec3<f32>(0.94, 0.92, 0.87), vec3<f32>(0.55, 0.56, 0.60), 0.42 * v.x);
    return mix(col, vec3<f32>(0.80, 0.68, 0.52), 0.3 * v.y);
}

// A carved statue eye of radius `r` at `c` (see `px_eye`): a blank ball with a shallow drilled
// pupil toward `look` (none for a beady eye), the lid over it from the top (shut: a crease).
// Drawn in tones of the body colour so `marble_creature` reads them as light and shadow.
fn marble_eye(p: vec2<f32>, c: vec2<f32>, r: f32, look: vec2<f32>, white: vec3<f32>, pupil: vec3<f32>, lid: f32) -> vec4<f32> {
    let rr = max(r, 1.5);
    let q = (p - c) / rr;
    let d2 = dot(q, q);
    if d2 > 1.0 {
        return vec4<f32>(0.0);
    }
    let nz = sqrt(1.0 - d2);
    var k = 0.78 + 0.32 * dot(vec3<f32>(q, nz), normalize(vec3<f32>(-0.5, -0.7, 0.6)));
    let lk = clamp(look, vec2<f32>(-1.0), vec2<f32>(1.0));
    let pq = q - 0.32 * lk;
    if luma(pupil) < luma(white) && length(pq) < 0.36 {
        // The drill: shadowed on the lit side, a little light on the far rim.
        k = 0.62 + 0.25 * smoothstep(0.0, 0.36, dot(pq, normalize(vec2<f32>(0.5, 0.7))) + 0.18);
    }
    let cl = clamp(lid, 0.0, 1.0);
    if cl > 0.85 {
        k = select(0.92, 0.55, abs(q.y - 0.15) < 0.14);
    } else if q.y < -1.0 + 2.0 * cl {
        k = 0.95;
    }
    return vec4<f32>(rig.body_col.rgb * k, 1.0);
}

fn marble_creature(p: vec2<f32>) -> vec4<f32> {
    var s0 = vec4<f32>(0.0);
    var c0 = vec3<f32>(0.0);
    var g = vec2<f32>(0.0);
    var crease = 0.0;
    var rim = 0.0;
    var lsum = 0.0;
    var nl = 0.0;
    // One `creature_at` call site in a loop the driver can't unroll (u.style.w is 0).
    for (var k = 0u; k < 17u + u32(u.style.w); k++) {
        let o = ring_off(k, 1.6, 5.0);
        let s = creature_at(p + o);
        let c = unpremul(s);
        if k == 0u {
            s0 = s;
            c0 = c;
            if s.a < 0.02 {
                break;
            }
            continue;
        }
        let inside = clamp(s.a, 0.0, 1.0);
        g += o / dot(o, o) * inside * (0.7 + 0.3 * luma(c));
        if inside > 0.5 {
            lsum += luma(c);
            nl += 1.0;
            if k <= 8u {
                crease += smoothstep(0.1, 0.3, distance(c, c0));
            }
        }
        if k > 8u {
            rim += 1.0 - inside;
        }
    }
    if s0.a < 0.02 {
        return vec4<f32>(0.0);
    }
    let l0 = luma(c0);
    let lb = max(luma(rig.body_col.rgb), 0.12);
    let lm = mix(l0, lsum / max(nl, 1.0), 0.5);
    let tone = clamp(0.72 + 0.28 * lm / lb, 0.4, 1.12);
    let n = normalize(vec3<f32>(-g * 1.5, 1.0));
    let l = normalize(vec3<f32>(-0.5, -0.75, 0.6));
    let diff = max((dot(n, l) + 0.3) / 1.3, 0.0);
    var col = marble_stone(marble_veins((p - rig.body.xy) / 26.0));
    col *= (0.4 + 0.7 * diff) * tone;
    col *= 1.0 - 0.4 * clamp(crease / 3.0, 0.0, 1.0);
    col *= 1.0 - 0.3 * clamp(rim / 8.0, 0.0, 1.0);
    let hv = normalize(l + vec3<f32>(0.0, 0.0, 1.0));
    let nh = max(dot(n, hv), 0.0);
    col += vec3<f32>(0.45) * pow(nh, 60.0) + vec3<f32>(0.06) * pow(nh, 8.0);
    let a = clamp(s0.a, 0.0, 1.0) * u.opacity;
    return vec4<f32>(clamp(col, vec3<f32>(0.0), vec3<f32>(1.0)) * a, a);
}

struct ParticleOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) col: vec3<f32>,
    // 1 = an emote heart (grain value below 0x100: its alpha), else a grain.
    @location(2) @interpolate(flat) heart: u32,
    @location(3) alpha: f32,
    // Half-size of the quad in pixels.
    @location(4) half: f32,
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
    // Pixel, mono and term style: centred on a block, spanning whole blocks. Ascii: one character cell.
    let m = STYLE;
    let b = max(u.style.y, 1.0);
    let px = m == 1u || m == 3u || m == STYLE_TERM || m == STYLE_CRT;
    let p0 = vec2<f32>(pt.x, pt.y);
    var centre = select(p0, (floor(p0 / b) + 0.5) * b, px);
    let half = select(pt.size, (max(round(pt.size / b - 0.5), 0.0) + 0.5) * b, px);
    var halfv = vec2<f32>(half);
    let cw = max(u.style.z, 6.0);
    if m == 2u {
        let cs = vec2<f32>(cw, 2.0 * cw);
        centre = (floor(p0 / cs) + 0.5) * cs;
        halfv = 0.5 * cs;
    }
    // Mosaic: a grain is one loose tessera, a tile wide.
    if m == STYLE_MOSAIC && pt.v >= 0x100u {
        halfv = vec2<f32>(0.5 * b);
    }
    // Cutout: room down-right for the paper bit's shadow (uv still -1..1 over the bit).
    // Constellation: room for a sparkle's spikes.
    let grow = select(select(1.0, 1.5, m == STYLE_CUTOUT), 2.5, m == STYLE_CONSTELLATION);
    o.pos = to_ndc(centre + c * halfv * grow);
    o.uv = c * grow;
    o.half = halfv.x;
    if pt.v < 0x100u {
        o.heart = 1u;
        o.col = select(u.accent.rgb, u.ink.rgb, m == 3u);
        o.alpha = f32(pt.v) / 255.0;
    } else {
        // Ascii: 2 = a big grain, drawn `*` (small ones are `.`).
        o.heart = select(0u, 2u, m == 2u && pt.size >= 0.25 * cw);
        o.col = select(grain_colour(pt.v), u.ink.rgb, m == 3u);
        o.alpha = 1.0;
    }
    if m == STYLE_TERM {
        o.col = term_snap(o.col);
    }
    if m == STYLE_CUTOUT {
        o.col = paper_tone(o.col);
    }
    if m == STYLE_COMIC && o.heart == 0u {
        o.col = comic_flat(o.col) * 0.8;
    }
    if m == STYLE_BLUEPRINT {
        o.col = u.accent.rgb;
    }
    if m == STYLE_WOODCUT {
        let lighter = luma(u.ink.rgb) > luma(u.paper.rgb);
        o.col = select(u.accent.rgb, select(u.ink.rgb, u.paper.rgb, lighter) * 0.6, pt.v >= 0x100u);
    }
    if m == STYLE_CONSTELLATION {
        o.col = select(mix(o.col, vec3<f32>(1.0), 0.5), mix(u.accent.rgb, vec3<f32>(1.0), 0.3), pt.v < 0x100u);
    }
    if m == STYLE_DECO && o.heart == 0u {
        o.col = DECO_GOLD;
        o.heart = select(0u, 3u, (n & 1u) == 1u);
    }
    if m == STYLE_VANGOGH && o.heart == 0u {
        o.col = vg_colour(o.col, paint_hash(vec2<f32>(f32(n), 3.0), 9u), 0.0);
    }
    if m == STYLE_CRT {
        o.col = crt_shade(select(max(crt_level(o.col), 1u), 3u, pt.v < 0x100u));
    }
    if m == STYLE_PSYCHEDELIC && pt.v >= 0x100u {
        o.col = psy_colour(i32(hash(n * 747796405u + 1u) % 6u));
    }
    if m == STYLE_MOSAIC && o.heart == 0u {
        o.col = mosaic_stone(o.col);
    }
    if m == STYLE_MARBLE && o.heart == 0u {
        // Marble chips and dust: veined white stone, a little lighter or darker each.
        o.col = marble_stone(marble_veins(p0 / 9.0)) * (0.82 + 0.2 * f32(hash(pt.v) & 255u) / 255.0);
    }
    return o;
}

@fragment
fn fs_particle(in: ParticleOut) -> @location(0) vec4<f32> {
    // uv spans -1..1 over the quad; a heart fills it (y up). Derivatives before branching.
    let d = sd_heart(vec2<f32>(in.uv.x * 0.62, 0.55 - in.uv.y * 0.62)) / 0.62;
    let aa = max(fwidth(d), 1e-3);
    let m = STYLE;
    if m == 2u {
        // Ascii: a heart or grain glyph filling the character cell.
        let cs = vec2<f32>(2.0 * in.half, 4.0 * in.half);
        let gl = select(select(1u, 6u, in.heart == 2u), 15u, in.heart == 1u);
        let a = select(0.0, select(u.opacity, in.alpha, in.heart == 1u), glyph_on(gl, (in.uv * 0.5 + 0.5) * cs, cs.x / 6.0));
        return vec4<f32>(in.col * a, a);
    }
    if m == STYLE_CUTOUT {
        // Cutout: a flat paper bit with a hard edge over a small shadow down-right.
        let sh = vec2<f32>(0.3, -0.35);
        let a = select(u.opacity, in.alpha, in.heart == 1u);
        if paper_bit(in.uv, in.heart == 1u) {
            return vec4<f32>(in.col * a, a);
        }
        let s = select(0.0, 0.3 * a, paper_bit(in.uv - sh, in.heart == 1u));
        return vec4<f32>(0.0, 0.0, 0.0, s);
    }
    if m == STYLE_COMIC {
        // Comic: a heart or a dust puff (three overlapping circles), flat colour in an ink outline.
        let q = in.uv;
        var sd = d;
        if in.heart != 1u {
            sd = min(min(length(q - vec2<f32>(-0.38, -0.12)) - 0.5, length(q - vec2<f32>(0.38, -0.12)) - 0.5), length(q - vec2<f32>(0.0, 0.3)) - 0.6);
        }
        let a = select(0.0, select(u.opacity, in.alpha, in.heart == 1u), sd < 0.0);
        let c = select(in.col, vec3<f32>(0.02, 0.02, 0.03), sd > -max(0.25, 1.5 / max(in.half, 1.0)));
        return vec4<f32>(c * a, a);
    }
    if m == STYLE_CONSTELLATION {
        // Constellation: a heart as a thin outlined glyph with a star on its lobe; a grain as a
        // tiny star sparkle (a core and four faint spikes).
        if in.heart == 1u {
            let ring = 1.0 - smoothstep(0.5 * aa, 1.5 * aa, abs(d + 0.06));
            let sq = in.uv - vec2<f32>(-0.42, 0.42);
            let star = exp(-length(sq) * 9.0) + (exp(-abs(sq.y) * 30.0) * max(1.0 - abs(sq.x) * 2.5, 0.0) + exp(-abs(sq.x) * 30.0) * max(1.0 - abs(sq.y) * 2.5, 0.0)) * 0.5;
            let a = clamp(0.7 * ring + star, 0.0, 1.0) * in.alpha;
            return vec4<f32>(mix(in.col, vec3<f32>(1.0), 0.5 * clamp(star, 0.0, 1.0)) * a, a);
        }
        let q = abs(in.uv);
        let core = 1.0 - smoothstep(0.25, 0.6, length(in.uv));
        let spike = (exp(-q.y * in.half * 1.6) * max(1.0 - q.x / 2.4, 0.0) + exp(-q.x * in.half * 1.6) * max(1.0 - q.y / 2.4, 0.0)) * 0.5;
        let a = clamp(core + spike, 0.0, 1.0) * u.opacity;
        return vec4<f32>(mix(in.col, vec3<f32>(1.0), core * 0.5) * a, a);
    }
    if m == STYLE_BLUEPRINT {
        // Blueprint: a heart as a glowing outline over a faint tint, a grain as a small dot.
        if in.heart == 1u {
            let dp = abs(d) * in.half;
            let core = bp_core(dp, 1.6);
            let a = max(max(core, 0.3 * exp(-max(dp - 0.8, 0.0) / 2.2)), select(0.0, 0.1, d < 0.0)) * in.alpha;
            return vec4<f32>(mix(in.col, vec3<f32>(1.0), 0.45 * core * core) * a, a);
        }
        let rd = clamp(0.5 * in.half, 0.6, 1.3);
        let a = (1.0 - smoothstep(rd - 0.5, rd + 0.5, length(in.uv) * in.half)) * u.opacity;
        return vec4<f32>(in.col * a, a);
    }
    if m == STYLE_MOSAIC && in.heart != 1u {
        // Mosaic: a loose tessera, bevelled, its shape from its colour.
        let tl = mosaic_tile(in.uv * vec2<f32>(0.5, -0.5) + 0.5, hash(u32(dot(in.col, vec3<f32>(255.0, 65280.0, 1.0)))));
        let a = clamp(0.5 - tl.x * 2.0 * in.half, 0.0, 1.0) * u.opacity;
        return vec4<f32>(in.col * (1.0 + 0.24 * tl.y) * a, a);
    }
    if m == STYLE_MARBLE && in.heart != 1u {
        // Marble: a chip with five flat facets lit from the top left (uv y up).
        let ang = atan2(in.uv.y, in.uv.x) + 0.4;
        let facet = floor(ang / 1.2566371);
        let fa = (facet + 0.5) * 1.2566371 - 0.4;
        let r = 0.8 + 0.15 * cos(facet * 2.3);
        let a = select(0.0, u.opacity, length(in.uv) < r);
        let lit = 0.85 + 0.25 * dot(vec2<f32>(cos(fa), sin(fa)), vec2<f32>(-0.6, 0.8));
        return vec4<f32>(in.col * lit * a, a);
    }
    if m == 1u || m == 3u || m == STYLE_TERM || m == STYLE_CRT {
        // Pixel, mono, term and crt style: one flat sample per block, hard edges.
        let b = max(u.style.y, 1.0);
        let q = (floor(in.uv * in.half / b) + 0.5) * b / in.half;
        if in.heart == 1u {
            let dq = sd_heart(vec2<f32>(q.x * 0.62, 0.55 - q.y * 0.62));
            let a = select(0.0, in.alpha, dq < 0.0 || in.half <= b);
            return vec4<f32>(in.col * a, a);
        }
        let a = select(0.0, u.opacity, length(q) < 1.0);
        return vec4<f32>(in.col * a, a);
    }
    if m == STYLE_DECO && in.heart != 1u {
        // Deco: a gold diamond, or a gold chevron (heart 3).
        let q = in.uv;
        let on = select(abs(q.x) + abs(q.y) < 0.95, abs(q.x) < 0.95 && abs(q.y + 0.9 * abs(q.x) - 0.3) < 0.34, in.heart == 3u);
        let a = select(0.0, u.opacity, on);
        return vec4<f32>(in.col * a, a);
    }
    if (m == STYLE_MONET || m == STYLE_VANGOGH) && in.heart != 1u {
        // Monet: one soft paint dab; vangogh: a short thick stroke with a ridge highlight.
        let q = rot(in.uv, 0.6);
        if m == STYLE_MONET {
            let a = (1.0 - smoothstep(0.75, 1.0, length(q / vec2<f32>(1.0, 0.5)))) * u.opacity;
            return vec4<f32>(in.col * a, a);
        }
        let st = paint_stroke(q, vec2<f32>(1.0, 0.0), 1.9, 0.9);
        let c = select(select(in.col, in.col * 0.62, st.y < -0.5), in.col * 1.25 + 0.1, st.y > 0.5);
        let a = select(0.0, u.opacity, st.x < 0.0);
        return vec4<f32>(min(c, vec3<f32>(1.0)) * a, a);
    }
    if in.heart == 1u {
        let a = clamp(0.5 - d / aa, 0.0, 1.0) * in.alpha;
        let c = mix(in.col, vec3<f32>(1.0), 0.3 * (1.0 - smoothstep(-0.4, 0.0, d)));
        return vec4<f32>(c * a, a);
    }
    if m == STYLE_PSYCHEDELIC {
        // Psychedelic: a rainbow spark, a bright core with four rays.
        let q = abs(in.uv);
        let core = 1.0 - smoothstep(0.2, 0.45, length(in.uv));
        let rays = (1.0 - smoothstep(0.0, 0.16, min(q.x, q.y))) * (1.0 - smoothstep(0.45, 1.0, max(q.x, q.y)));
        let a = max(core, rays) * u.opacity;
        return vec4<f32>(mix(in.col, vec3<f32>(1.0), 0.5 * core) * a, a);
    }
    let a = (1.0 - smoothstep(0.55, 1.0, length(in.uv))) * u.opacity;
    return vec4<f32>(in.col * a, a);
}

// Cutout particle shapes (uv -1..1, y up): a heart, or a grain as a snipped eight-sided bit.
fn paper_bit(q: vec2<f32>, heart: bool) -> bool {
    if heart {
        return sd_heart(vec2<f32>(q.x * 0.62, 0.55 - q.y * 0.62)) < 0.0;
    }
    let a = abs(q);
    return max(max(a.x, a.y), 0.75 * (a.x + a.y)) < 0.9;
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
    // Ants inside the cut are drawn by the colony pane, not here.
    let ac = vec2<i32>(floor(vec2<f32>(a.x, a.y) / u.cell));
    let k = u.cut;
    let culled = ac.x >= k.x && ac.x < k.z && ac.y >= k.y && ac.y < k.w;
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
    o.pos = select(to_ndc(world), vec4<f32>(-2.0, -2.0, 0.0, 1.0), culled);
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
            dl = min(dl, min(seg_d(p, hip, knee), seg_d(p, knee, foot)) - 0.045 - 0.3 * px);
        }
    }
    // Antennae, bent forward and up.
    let ab = vec2<f32>(0.52, -0.18);
    let ae = vec2<f32>(0.66, -0.4 + 0.04 * sin(ph * 2.0));
    let at = vec2<f32>(0.84, -0.3);
    dl = min(dl, min(seg_d(p, ab, ae), seg_d(p, ae, at)) - 0.03 - 0.3 * px);
    let body = mix(vec3<f32>(0.06, 0.045, 0.04), u.brown.rgb * 0.35, 0.35);
    var col = vec4<f32>(0.0);
    // A faint light outline so dark ants read on dark backgrounds and in tunnels.
    let rim = clamp(0.5 - (min(d, dl) - 1.4 * px) / px, 0.0, 1.0);
    col = over(col, vec3<f32>(0.93, 0.87, 0.74), rim * 0.85);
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
