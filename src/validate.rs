//! `sand-desktop validate`: checks every feature by looking at what it draws.
//!
//! Offscreen checks run the real shaders through the debug rig (fake desktop, synthetic
//! windows) and test the rendered frames with pixel rules. `--live` adds checks that need the
//! compositor (layers, glass over real windows, window capture and dissolve, fullscreen,
//! idle): a second instance runs on a free workspace and is judged from `grim` screenshots.
//! `--vision` also asks a local vision model (ollama) about frames where pixel rules can't
//! say whether something looks right, such as whether a visitor reads as its animal.
//!
//! Frames and `report.md` go to `--out` (default `./validate-out`). Exit status 1 if any
//! check fails.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::config::{Config, Palette, VisitorStyle};
use crate::creatures::{Env, REGISTRY, Zoo};
use crate::debug::{self, H, Rig, W};
use crate::grid::{Grid, OCC, PAL, Rng};

// ---------------------------------------------------------------------------------------
// Images

#[derive(Clone)]
pub struct Img {
    pub w: u32,
    pub h: u32,
    pub rgb: Vec<u8>,
}

type Rect = [i32; 4];

impl Img {
    fn px(&self, x: i32, y: i32) -> [u8; 3] {
        let i = ((y as u32 * self.w + x as u32) * 3) as usize;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    fn clip(&self, r: Rect) -> Rect {
        [r[0].max(0), r[1].max(0), r[2].min(self.w as i32), r[3].min(self.h as i32)]
    }

    /// Pixels in `r` (every other row and column) for which `f(x, y, rgb)` holds.
    fn count(&self, r: Rect, f: impl Fn(i32, i32, [u8; 3]) -> bool) -> (usize, usize) {
        let r = self.clip(r);
        let (mut hit, mut all) = (0, 0);
        let mut y = r[1];
        while y < r[3] {
            let mut x = r[0];
            while x < r[2] {
                all += 1;
                if f(x, y, self.px(x, y)) {
                    hit += 1;
                }
                x += 2;
            }
            y += 2;
        }
        (hit, all)
    }

    fn frac(&self, r: Rect, f: impl Fn(i32, i32, [u8; 3]) -> bool) -> f32 {
        let (hit, all) = self.count(r, f);
        hit as f32 / all.max(1) as f32
    }

    /// Fraction of pixels in `r` whose channels differ from `o`'s by more than `tol`.
    fn diff(&self, o: &Img, r: Rect, tol: u8) -> f32 {
        self.frac(r, |x, y, p| {
            let q = o.px(x, y);
            (0..3).any(|k| p[k].abs_diff(q[k]) > tol)
        })
    }

    /// Median row of the pixels in `r` matching `f`.
    fn median_y(&self, r: Rect, f: impl Fn([u8; 3]) -> bool) -> Option<i32> {
        let r = self.clip(r);
        let mut ys = Vec::new();
        for y in (r[1]..r[3]).step_by(2) {
            for x in (r[0]..r[2]).step_by(2) {
                if f(self.px(x, y)) {
                    ys.push(y);
                }
            }
        }
        ys.get(ys.len() / 2).copied()
    }

    fn crop(&self, r: Rect) -> Img {
        let r = self.clip(r);
        let (w, h) = ((r[2] - r[0]).max(1) as u32, (r[3] - r[1]).max(1) as u32);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in r[1]..r[1] + h as i32 {
            for x in r[0]..r[0] + w as i32 {
                rgb.extend_from_slice(&self.px(x.min(self.w as i32 - 1), y.min(self.h as i32 - 1)));
            }
        }
        Img { w, h, rgb }
    }

    /// Box-filtered copy at most `max_w` wide.
    fn shrink(&self, max_w: u32) -> Img {
        let f = self.w.div_ceil(max_w).max(1);
        let (w, h) = (self.w / f, self.h / f);
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut s = [0u32; 3];
                for dy in 0..f {
                    for dx in 0..f {
                        let p = self.px((x * f + dx) as i32, (y * f + dy) as i32);
                        for k in 0..3 {
                            s[k] += p[k] as u32;
                        }
                    }
                }
                rgb.extend(s.iter().map(|v| (v / (f * f)) as u8));
            }
        }
        Img { w, h, rgb }
    }

    fn save(&self, path: &Path) {
        debug::write_png(&path.to_string_lossy(), self.w, self.h, &self.rgb);
    }

    fn png_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, self.w, self.h);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&self.rgb).unwrap();
        }
        out
    }

    /// Binary PPM (P6, maxval 255), as `grim -t ppm` writes.
    fn from_ppm(b: &[u8]) -> Option<Img> {
        let mut fields = Vec::new();
        let mut i = 0;
        while fields.len() < 4 && i < b.len() {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if b.get(i) == Some(&b'#') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            let s = i;
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
            fields.push(std::str::from_utf8(&b[s..i]).ok()?.to_string());
        }
        if fields.first().map(String::as_str) != Some("P6") {
            return None;
        }
        let (w, h): (u32, u32) = (fields[1].parse().ok()?, fields[2].parse().ok()?);
        let data = b.get(i + 1..i + 1 + (w * h * 3) as usize)?;
        Some(Img { w, h, rgb: data.to_vec() })
    }
}

fn shrink_rect(r: Rect, m: i32) -> Rect {
    [r[0] + m, r[1] + m, r[2] - m, r[3] - m]
}

/// A sand grain in the default palette: warm, brown to yellow.
fn sand(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    r > 80 && r > b + 40 && g > b + 10
}

fn reddish(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    r > 70 && r > g + 45 && r > b + 45
}

fn bluish(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    b > 80 && b > r + 40 && b > g + 5
}

/// The debug rig's fake desktop at (x, y) where no window is.
fn fake_bg(y: i32) -> [u8; 3] {
    let t = y as f32 / H as f32;
    [(18.0 + 30.0 * t) as u8, (22.0 + 20.0 * t) as u8, (34.0 + 10.0 * t) as u8]
}

fn not_bg(_x: i32, y: i32, p: [u8; 3]) -> bool {
    let q = fake_bg(y);
    (0..3).any(|k| p[k].abs_diff(q[k]) > 25)
}

// ---------------------------------------------------------------------------------------
// Vision model

struct Vision {
    model: String,
    url: String,
}

impl Vision {
    /// Ask a yes/no question about an image. Returns (yes, the model's answer).
    fn ask(&self, img: &Img, question: &str) -> Result<(bool, String), String> {
        let small = img.shrink(1024);
        let body = serde_json::json!({
            "model": self.model,
            "prompt": format!("{question} Start your answer with yes or no, then give one short sentence of reason."),
            "images": [base64(&small.png_bytes())],
            "stream": false,
            "think": false,
            // The answer is one sentence; a cap stops a runaway reply hitting the curl timeout.
            "options": { "temperature": 0, "num_predict": 160 },
        });
        let mut child = Command::new("curl")
            .args(["-s", "--max-time", "180", "-X", "POST", &format!("{}/api/generate", self.url), "-d", "@-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("curl: {e}"))?;
        use std::io::Write;
        child.stdin.take().unwrap().write_all(body.to_string().as_bytes()).map_err(|e| e.to_string())?;
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("ollama reply: {e}"))?;
        let text = v["response"].as_str().ok_or_else(|| format!("ollama: {v}"))?.trim().to_string();
        let yes = text.to_ascii_lowercase().trim_start_matches(|c: char| !c.is_alphabetic()).starts_with("yes");
        Ok((yes, text.replace('\n', " ")))
    }
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                s.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

// ---------------------------------------------------------------------------------------
// Checks and the report

struct Check {
    name: String,
    ok: bool,
    /// Does not apply to the style under test: reported as n/a, neither pass nor fail.
    na: bool,
    detail: String,
    frames: Vec<PathBuf>,
}

struct Ctx {
    out: PathBuf,
    vision: Option<Vision>,
    checks: Vec<Check>,
}

impl Ctx {
    fn save(&self, img: &Img, name: &str) -> PathBuf {
        let p = self.out.join(format!("{name}.png"));
        img.save(&p);
        p
    }

    fn record(&mut self, name: &str, ok: bool, detail: String, frames: Vec<PathBuf>) {
        println!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        self.checks.push(Check { name: name.into(), ok, na: false, detail, frames });
    }

    /// A check that does not apply to the style under test, with the reason.
    fn not_applicable(&mut self, name: &str, detail: String, frames: Vec<PathBuf>) {
        println!("N/A  {name}: {detail}");
        self.checks.push(Check { name: name.into(), ok: true, na: true, detail, frames });
    }

    /// A vision check, recorded as its own row; skipped without --vision.
    fn look(&mut self, name: &str, img: &Img, question: &str) {
        let Some(v) = &self.vision else { return };
        let path = self.save(img, &format!("{name}-vision"));
        match v.ask(img, question) {
            Ok((yes, text)) => self.record(name, yes, format!("asked \"{question}\": {text}"), vec![path]),
            Err(e) => self.record(name, false, format!("vision model failed: {e}"), vec![path]),
        }
    }

    fn report(&self) -> std::io::Result<()> {
        let mut s = String::from("# sand-desktop validation\n\n| | check | detail |\n|---|---|---|\n");
        for c in &self.checks {
            s += &format!("| {} | {} | {} |\n", c.verdict(), c.name, c.detail.replace('|', "/"));
        }
        s += "\n## Frames\n\n";
        for c in &self.checks {
            for f in &c.frames {
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                s += &format!("**{}** ({})\n\n![{name}]({name})\n\n", c.name, c.verdict().trim_matches('*').to_lowercase());
            }
        }
        std::fs::write(self.out.join("report.md"), s)
    }
}

impl Check {
    fn verdict(&self) -> &'static str {
        if self.na { "n/a" } else if self.ok { "PASS" } else { "**FAIL**" }
    }
}

/// The visitor style every rig uses (`--style`).
static STYLE: std::sync::OnceLock<VisitorStyle> = std::sync::OnceLock::new();

/// Defaults (not the user's config file), so results don't depend on local tweaks; only the
/// `--style` and `--sand-style` under test.
fn test_cfg() -> Config {
    Config { visitor_style: *STYLE.get().unwrap_or(&VisitorStyle::Smooth), sand_style: sand_style(), ..Config::default() }
}

fn rig(seed: u64) -> (Rig, Rng) {
    let cfg = test_cfg();
    let c = cfg.cell_px as i32;
    let mut rng = Rng::new(seed);
    let grid = Grid::initial(W as i32 / c, H as i32 / c, cfg.density, cfg.wind, &mut rng);
    (Rig::new(cfg, &grid), rng)
}

fn frame(rig: &mut Rig) -> Img {
    Img { w: W, h: H, rgb: rig.frame() }
}

fn env(rig: &Rig) -> Env<'_> {
    Env { heights: &rig.heights, colored: &rig.colored, cell: rig.cfg.cell_px as f32, w_px: W as f32, h_px: H as f32 }
}

// ---------------------------------------------------------------------------------------
// Offscreen checks

fn check_dunes(cx: &mut Ctx) {
    let (mut rig, _) = rig(0x5eed_0001);
    rig.run(1500);
    let a = frame(&mut rig);
    let moved = rig.run(90);
    let b = frame(&mut rig);
    let still = b.diff(&a, [0, 0, W as i32, H as i32], 0);
    let floor = b.frac([0, H as i32 - 60, W as i32, H as i32], |_, y, p| sandy(y, p));
    let sky = b.frac([0, 0, W as i32, H as i32 / 2], |_, y, p| sandy(y, p));
    let (_, max, _, _) = debug::slopes(&mut rig);
    let f = cx.save(&b, "dunes");
    cx.record("dunes form on the floor", floor > 0.5 && sky < 0.002, format!("sand covers {:.0}% of the bottom strip, {:.2}% of the upper half", floor * 100.0, sky * 100.0), vec![f.clone()]);
    cx.record("dunes settle to the angle of repose", max <= 36.0, format!("steepest slope {max:.1} deg (repose 32)"), vec![]);
    cx.record("idle: a settled field stops changing", moved == 0 && still == 0.0, format!("{moved} moves and {:.4}% changed pixels over 90 more steps", still * 100.0), vec![f]);
}

fn check_glass(cx: &mut Ctx) {
    let (mut rig, mut rng) = rig(0x5eed_0002);
    let c = rig.cfg.cell_px as f32;
    rig.run(600);
    let win = [1200, 500, 2600, 1400];
    rig.set_windows(&[win]);
    let before = frame(&mut rig);
    rig.edit(|g| {
        g.pour(1900.0 / c, 350.0 / c, 60_000, &mut rng);
    });
    rig.gust();
    rig.run(30);
    let on = frame(&mut rig);
    rig.run(300);
    let off = frame(&mut rig);
    let inner = shrink_rect([win[0], win[1] + 60, win[2], win[3]], 8);
    let on_glass = on.frac(inner, |_, y, p| sandy(y, p));
    let left = off.frac(inner, |_, y, p| sandy(y, p));
    let sides = |img: &Img| {
        img.count([win[0] - 500, win[3], win[0], H as i32], |_, y, p| sandy(y, p)).0 + img.count([win[2], win[3], win[2] + 500, H as i32], |_, y, p| sandy(y, p)).0
    };
    let gained = sides(&off) as i64 - sides(&before) as i64;
    let frames = vec![cx.save(&on, "glass-pour"), cx.save(&off, "glass-after")];
    cx.record(
        "glass: sand lands on a window and slides off",
        on_glass > 0.03 && left < 0.01 && gained > 2000,
        format!("sand over the window {:.1}% after 0.5 s, {:.2}% after 5.5 s; +{gained} sand pixels beside it", on_glass * 100.0, left * 100.0),
        frames,
    );
}

fn check_dissolve(cx: &mut Ctx) {
    let (mut rig, mut rng) = rig(0x5eed_0003);
    let c = rig.cfg.cell_px as i32;
    rig.run(600);
    let win = [1200, 500, 2600, 1300];
    rig.set_windows(&[win]);
    rig.set_windows(&[]);
    let (x0, y0, cw, ch) = (win[0] / c, win[1] / c, (win[2] - win[0]) / c, (win[3] - win[1]) / c);
    let img = debug::test_image(cw, ch);
    let (bands, ghost) = Grid::crumble_bands(x0, y0, cw, ch, 20, rig.cfg.dissolve_density, |x, y| img[(y * cw + x) as usize], &mut rng);
    rig.sim.set_ghost(&rig.gpu, x0, y0, cw, &ghost);
    let expect = |x: i32, y: i32| {
        let v = img[((y / c - y0).clamp(0, ch - 1) * cw + (x / c - x0).clamp(0, cw - 1)) as usize];
        [(v >> 16) as u8, (v >> 8) as u8, v as u8]
    };
    let matches = |x: i32, y: i32, p: [u8; 3]| {
        let q = expect(x, y);
        (0..3).all(|k| p[k].abs_diff(q[k]) <= 8)
    };
    let mut mid = None;
    for (band, grains) in bands.into_iter().enumerate() {
        rig.edit(|g| {
            g.insert(&grains);
        });
        rig.sim.set_ghost_t(&rig.gpu, band as u32 + 1);
        rig.gust();
        rig.run(3);
        if band == 4 {
            mid = Some(frame(&mut rig));
        }
    }
    let mid = mid.expect("20 bands");
    let hgt = win[3] - win[1];
    let top = mid.frac([win[0], win[1], win[2], win[1] + hgt * 3 / 10], matches);
    let bottom = mid.frac([win[0], win[3] - hgt / 10, win[2], win[3]], matches);
    let f_mid = cx.save(&mid, "dissolve-crumbling");
    cx.record(
        "dissolve: the window image stays and crumbles from the bottom",
        top > 0.95 && bottom < 0.7,
        format!("after 5 of 20 bands {:.0}% of the top still shows the image, {:.0}% of the bottom", top * 100.0, bottom * 100.0),
        vec![f_mid],
    );
    cx.look("dissolve: looks like a picture breaking into sand (vision)", &mid.crop([win[0] - 200, win[1] - 100, win[2] + 200, win[3] + 400]), "Does this image show a colourful picture that is breaking apart into falling grains of sand?");
    rig.run(60);
    let fall = frame(&mut rig);
    let left = fall.frac(win, not_bg);
    let f_fall = cx.save(&fall, "dissolve-falling");
    cx.record("dissolve: the grains fall away, no clump hangs in the air", left < 0.1, format!("1 s after the last band, {:.1}% of the window area still has grains", left * 100.0), vec![f_fall]);
    rig.run(1500);
    let done = frame(&mut rig);
    let heap = [win[0] - 500, H as i32 - 500, win[2] + 500, H as i32];
    let (red, _) = done.count(heap, |_, _, p| reddish(p));
    let (blue, _) = done.count(heap, |_, _, p| bluish(p));
    let empty = done.frac(win, not_bg);
    let f_done = cx.save(&done, "dissolve-heap");
    if keeps_colours() {
        cx.record(
            "dissolve: the heap has the window's colours",
            red > 400 && blue > 400 && empty < 0.01,
            format!("{red} red and {blue} blue grain pixels in the heap, {:.2}% of the window area left", empty * 100.0),
            vec![f_done],
        );
    } else {
        // A limited-palette sand style draws every grain in its own few colours.
        let (heaped, _) = done.count(heap, |_, y, p| sandy(y, p));
        cx.record(
            "dissolve: the window lands as a heap (colours flattened by the sand style)",
            heaped > 20_000 && empty < 0.01,
            format!("{heaped} sand pixels in the heap area, {:.2}% of the window area left", empty * 100.0),
            vec![f_done],
        );
    }
}

fn check_gravity(cx: &mut Ctx) {
    let (mut rig, _) = rig(0x5eed_0004);
    let c = rig.cfg.cell_px as i32;
    rig.run(300);
    let y0 = 20;
    let grains: Vec<(i32, i32, u32)> = (200..1200).map(|x| (x, y0, OCC | 0x40E0E0)).collect();
    // Styles that recolour grains: find them by what changed from this frame.
    let base = (!keeps_colours()).then(|| frame(&mut rig));
    rig.edit(|g| {
        g.insert(&grains);
    });
    let cyan = |p: [u8; 3]| {
        let [r, g, b] = p.map(i32::from);
        g > 100 && b > 100 && r + 40 < g && (g - b).abs() < 45
    };
    let mut d = vec![0];
    let mut shot = None;
    for tenth in 1..=10 {
        rig.run(6);
        let f = frame(&mut rig);
        let y = match &base {
            None => f.median_y([400, 0, 2400, H as i32], cyan),
            Some(base) => median_y_changed(&f, base, [400, 0, 2400, H as i32]),
        }
        .unwrap_or(y0 * c);
        d.push(y - y0 * c);
        if tenth == 5 {
            shot = Some(cx.save(&f, "gravity-0.5s"));
        }
    }
    let inc: Vec<i32> = d.windows(2).map(|w| w[1] - w[0]).collect();
    let accel = inc[0] < 40 && inc[1] > inc[0] && inc[2] > inc[1] && inc[3] > inc[2];
    let top = *inc.last().unwrap() * 10;
    cx.record(
        "gravity: falling sand starts slowly and speeds up",
        accel && top > 1500,
        format!("fallen per 0.1 s (px): {inc:?}; speed after 1 s {top} px/s"),
        shot.into_iter().collect(),
    );
}

fn check_avalanche(cx: &mut Ctx) {
    let (mut rig, mut rng) = rig(0x5eed_0005);
    rig.edit(|g| {
        let x0 = g.w / 2 - 10;
        for y in g.h / 3..g.h {
            for x in x0..x0 + 20 {
                let i = (y * g.w + x) as usize;
                if g.data[i] == 0 {
                    g.data[i] = rng.grain();
                }
            }
        }
    });
    rig.wind_left = 0;
    rig.run(600);
    let moved = rig.run(60);
    let f = frame(&mut rig);
    let (_, max, _, _) = debug::slopes(&mut rig);
    let tower = f.frac([W as i32 / 2 - 40, 0, W as i32 / 2 + 40, H as i32 / 3], |_, y, p| sandy(y, p));
    let shot = cx.save(&f, "avalanche");
    cx.record(
        "avalanche: a tall column slumps into a heap",
        tower < 0.01 && max <= 37.0 && moved == 0,
        format!("{:.2}% of the old column's top third still sand, steepest slope {max:.1} deg, {moved} moves in the last second", tower * 100.0),
        vec![shot],
    );
}

/// The creature's own pixels: the frame with and without it drawn.
fn creature_pixels(rig: &mut Rig) -> (Img, f32, Rect) {
    let with = frame(rig);
    let b = rig.rigu.bbox;
    let r = [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32];
    let on = rig.rigu.on;
    rig.rigu.on = 0;
    let without = frame(rig);
    rig.rigu.on = on;
    (with.clone(), with.diff(&without, r, 12), r)
}

fn describe(name: &str) -> &'static str {
    match name {
        "elephant" => "an elephant",
        "pug" => "a pug dog",
        "cat" => "a cat",
        "ostrich" => "an ostrich",
        "beetle" => "a beetle",
        "anteater" => "an anteater",
        "camel" => "a camel",
        "sandworm" => "a tracked sand dredger or a giant sand worm",
        "rake" => "a small robot",
        _ => "an animal",
    }
}

fn check_visitor(cx: &mut Ctx, name: &str) {
    let (mut rig, mut rng) = rig(0x5eed_0100 + name.len() as u64);
    let c = rig.cfg.cell_px as f32;
    rig.run(600);
    rig.edit(|g| {
        g.pour(1900.0 / c, 1500.0 / c, 25_000, &mut rng);
        if name == "elephant" {
            // Window-coloured grains for it to eat first.
            let grains: Vec<(i32, i32, u32)> = (0..FEED as usize).map(|k| (500 + (k % 150) as i32, 300 + (k / 150) as i32, OCC | [0x3060e0u32, 0xe0c040, 0x40c070][(k / 50) % 3])).collect();
            g.insert(&grains);
        }
    });
    let need = crate::creatures::min_ants(name);
    rig.run(if need > 0 { 2500 } else { 500 });
    let pal = Palette::load();
    let mut zoo = Zoo::new(&rig.cfg);
    rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
    let mut colony = None;
    let mut view = Vec::new();
    if need > 0 {
        let (gw, gh) = (rig.sim.gw as i32, rig.sim.gh as i32);
        let ex = (gw / 4..gw * 3 / 4).max_by_key(|&x| rig.heights[x as usize]).unwrap_or(gw / 2);
        let depth = rig.heights[ex as usize] as i32;
        let mut col = crate::colony::Colony::found(ex, gh - depth, depth, gw, gh, rig.cfg.ants_max, &mut rng);
        let mut t = 0;
        while col.ants.len() < need.max(10) && t < 20_000 {
            rig.ant_tick(&mut col, &mut view, &mut rng, None);
            t += 1;
        }
        colony = Some(col);
    }
    let before = frame(&mut rig);
    let grains_before = if name == "elephant" { grains(&mut rig) } else { (0, 0) };
    let ok = if name == "elephant" {
        // The window-coloured grains (a `feed all` would take several visits).
        zoo.feed(FEED, &env(&rig), &mut rng)
    } else {
        zoo.visit(name, &env(&rig), &mut rng)
    };
    if !ok {
        cx.record(&format!("{name}: visits"), false, "the visit did not start".into(), vec![]);
        return;
    }
    let ant_every = (1.0 / (rig.dt * rig.cfg.ants_fps)).round().max(1.0) as u32;
    let limit = (120.0 / rig.dt) as u32;
    let (mut drawn, mut shot, mut look) = (0.0f32, None, None);
    let mut petted = None;
    let mut left_at = None;
    for f in 0..limit {
        rig.creature_frame(&mut zoo, &mut rng, &pal, rig.dt);
        if let Some(col) = colony.as_mut().filter(|_| f % ant_every == 0) {
            zoo.hunt_ants(col, c, &rig.heights, rig.sim.gh as i32);
            let flee = zoo.danger().map(|(x, y, r)| (x / c, y / c, r / c));
            rig.ant_tick(col, &mut view, &mut rng, flee);
        }
        let t = f as f32 * rig.dt;
        // Look at it once it is well on screen; the frame where most of its box is drawn.
        if zoo.active() && (3.0..12.0).contains(&t) && f % 30 == 0 {
            let (img, d, r) = creature_pixels(&mut rig);
            if d > drawn {
                drawn = d;
                shot = Some(img.clone());
                look = Some(img.crop([r[0] - 40, r[1] - 40, r[2] + 40, r[3] + 40]));
            }
        }
        // A click every 3 s until one counts: some moments (a startled rear) ignore pets, as live.
        if petted != Some(true) && t >= 5.0 && f % (3.0 / rig.dt) as u32 == 0
            && let Some(b) = zoo.hitbox()
        {
            let n = zoo.pet_count();
            zoo.pet(((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0), false);
            petted = Some(zoo.pet_count() > n);
        }
        if !zoo.active() {
            left_at = Some(t);
            break;
        }
    }
    rig.run(200);
    let after = frame(&mut rig);
    let changed = after.diff(&before, [0, 0, W as i32, H as i32], 12);
    let mut frames = Vec::new();
    if let Some(s) = &shot {
        frames.push(cx.save(s, &format!("visit-{name}")));
    }
    frames.push(cx.save(&after, &format!("visit-{name}-after")));
    let mut detail = format!(
        "drawn over {:.1}% of its box; left after {}; {:.2}% of the screen changed",
        drawn * 100.0,
        left_at.map_or("never (120 s)".into(), |t| format!("{t:.0} s")),
        changed * 100.0
    );
    if let Some(p) = petted {
        detail += if p { "; petting registered" } else { "; petting did NOT register" };
    }
    // The dali elephant is mostly thin legs and trunk: little of its tall box is drawn.
    let min_drawn = if name == "elephant" && rig.cfg.visitor_style == VisitorStyle::Dali { 0.06 } else { 0.15 };
    let mut pass = drawn > min_drawn && left_at.is_some() && changed > 0.0002 && petted != Some(false);
    if name == "elephant" {
        // It eats what it was fed, not more, and mostly the window-coloured grains, though
        // they are about a sixth of the sand. Counted on the grid: blue pixels alone would
        // track only the third of the heap that ends up under its body.
        let grains_after = grains(&mut rig);
        let eaten = grains_before.0 - grains_after.0;
        let coloured = grains_before.1 - grains_after.1;
        let share = coloured as f32 / eaten.max(1) as f32;
        detail += &format!(
            "; ate {eaten} grains (fed {FEED}), {:.0}% of them window-coloured (those are {:.1}% of all sand)",
            share * 100.0,
            grains_before.1 as f32 * 100.0 / grains_before.0.max(1) as f32
        );
        pass &= (eaten as f32 - FEED as f32).abs() <= 0.1 * FEED as f32 && share > 0.5;
    }
    cx.record(&format!("{name}: visits, acts on the sand, leaves"), pass, detail, frames);
    if let Some(l) = look {
        cx.look(&format!("{name}: looks like {} (vision)", describe(name)), &l, &format!("Is there a cartoon drawing of {} in this image?", describe(name)));
    }
}

/// What the elephant check feeds: as many grains as the window-coloured heap holds.
const FEED: u64 = 30_000;

/// Grains on the grid: (all, window-coloured).
fn grains(rig: &mut Rig) -> (i64, i64) {
    let cells = rig.sim.read_grid_blocking(&rig.gpu);
    let all = cells.iter().filter(|&&v| v & OCC != 0).count() as i64;
    let coloured = cells.iter().filter(|&&v| v & OCC != 0 && v & PAL == 0).count() as i64;
    (all, coloured)
}

fn check_ants(cx: &mut Ctx) {
    let (mut rig, mut rng) = rig(0x5eed_0006);
    rig.run(900);
    let pal = Palette::load();
    let mut z = Zoo::new(&rig.cfg);
    rig.creature_frame(&mut z, &mut rng, &pal, rig.dt);
    let (gw, gh) = (rig.sim.gw as i32, rig.sim.gh as i32);
    let ex = (gw / 4..gw * 3 / 4).max_by_key(|&x| rig.heights[x as usize]).unwrap_or(gw / 2);
    let depth = rig.heights[ex as usize] as i32;
    let mut colony = crate::colony::Colony::found(ex, gh - depth, depth, gw, gh, rig.cfg.ants_max, &mut rng);
    let mut view = Vec::new();
    for _ in 0..1800 {
        rig.ant_tick(&mut colony, &mut view, &mut rng, None);
    }
    let c = rig.cfg.cell_px as i32;
    let r = colony.rect();
    let px = [r[0] * c, r[1] * c, r[2] * c, r[3] * c];
    let with = frame(&mut rig);
    let sprites = std::mem::take(&mut rig.ant_sprites);
    let without = frame(&mut rig);
    rig.ant_sprites = sprites;
    let ants_drawn = with.diff(&without, px, 12);
    // The tunnel back wall: dark and warm, unlike the cool fake desktop.
    let (walls, _) = with.count(px, |_, _, p| {
        let [r, g, b] = p.map(i32::from);
        r + g + b < 150 && r > b + 6
    });
    let tunnels = colony.tunnel_cells().count();
    let shot = cx.save(&with.crop([px[0] - 100, px[1] - 100, px[2] + 100, px[3] + 40]), "ants");
    cx.record(
        "ants: a colony digs visible tunnels",
        tunnels >= 30 && walls > 100 && ants_drawn > 0.0,
        format!("{} ants, {tunnels} tunnel cells, {walls} tunnel-wall pixels, ants drawn over {:.2}% of the colony", colony.ants.len(), ants_drawn * 100.0),
        vec![shot],
    );
}

/// Which theme colours a sand style draws theme-coloured sand with, read from its shader
/// (`src/sand/<style>.wgsl`), so the theme check knows what has to follow the theme.
enum ThemeUse {
    /// The sand colours (brown, orange, yellow), alone or blended half and half with fixed colours.
    Sand,
    /// Fixed colours tinted by a small share of the sand colours: a smaller hue shift counts.
    Tint,
    /// Bright marks (glyphs, stars) in the grain colours over a dim ground: the marks are judged.
    Marks,
    /// The theme foreground on the background (ink on paper), not the sand colours.
    Ink,
    /// Shades of the theme accent, not the sand colours.
    Accent,
    /// Fixed colours only: no theme colour reaches theme-coloured sand. Reported as n/a.
    Unused(&'static str),
}

fn theme_use(s: crate::config::SandStyle) -> ThemeUse {
    use crate::config::SandStyle as S;
    match s {
        // Term snaps the sand colours to the nearest of the theme's terminal colours.
        S::Normal | S::Pixel | S::Term | S::Woodcut | S::Comic | S::Cutout | S::Clay | S::Monet | S::Dali | S::Mosaic => ThemeUse::Sand,
        // Marble warms its cream stone 12% toward the theme; vangogh mixes 35% of it into its
        // ochre strokes (half that in shadow strokes); underpainting, impasto accents and the
        // surface dashes are fixed colours.
        S::Marble | S::Vangogh => ThemeUse::Tint,
        S::Ascii | S::Constellation => ThemeUse::Marks,
        S::Mono => ThemeUse::Ink,
        S::Crt | S::Blueprint => ThemeUse::Accent,
        S::Deco => ThemeUse::Unused("deco draws fixed gold fans on a dark ground; only dissolved-window grains fill the fans with their own colour"),
        S::Psychedelic => ThemeUse::Unused("psychedelic draws fixed saturated bands; only dissolved-window grains turn their hue"),
    }
}

/// How blue a pixel's colour is, independent of brightness (b - r over r + g + b; very dark
/// pixels damped).
fn tint(p: [u8; 3]) -> f32 {
    let [r, g, b] = p.map(f32::from);
    (b - r) / (r + g + b).max(60.0)
}

/// The built-in theme (warm), or with the colours the style draws with turned blue. Built-in
/// either way, terminal colours included, so the result does not depend on SAND_THEME.
fn theme_palette(u: &ThemeUse, blue: bool) -> Palette {
    let mut p = Palette::builtin();
    if blue {
        match u {
            ThemeUse::Ink => {
                p.foreground = [0.35, 0.50, 0.95, 1.0];
                p.background = [0.05, 0.08, 0.35, 1.0];
            }
            ThemeUse::Accent => p.accent = [0.20, 0.35, 0.95, 1.0],
            ThemeUse::Sand | ThemeUse::Tint | ThemeUse::Marks | ThemeUse::Unused(_) => {
                p.brown = [0.15, 0.25, 0.70, 1.0];
                p.orange = [0.20, 0.35, 0.85, 1.0];
                p.yellow = [0.35, 0.50, 0.95, 1.0];
            }
        }
    }
    p
}

fn check_theme(cx: &mut Ctx) {
    const NAME: &str = "theme: palette grains follow the theme colours";
    let rule = theme_use(sand_style());
    let (mut rig, _) = rig(0x5eed_0007);
    rig.run(300);
    let mut render = |blue: bool| {
        rig.sim.set_render_params(&rig.gpu, &rig.cfg, &theme_palette(&rule, blue), rig.cfg.cell_px as f32, false);
        frame(&mut rig)
    };
    let warm = render(false);
    let f = render(true);
    let floor = [0, H as i32 - 60, W as i32, H as i32];
    let shot = cx.save(&f.crop([0, H as i32 - 400, W as i32, H as i32]), "theme");
    // A pixel whose colour moved clearly toward blue between the warm and the blue theme and
    // ended up blue (b > r), so a warm colour that only goes dark or grey does not count. Tint
    // styles keep part of their fixed warm colours, so for them the shift alone counts.
    let tinted = matches!(rule, ThemeUse::Tint);
    let min_shift = if tinted { 0.04 } else { 0.15 };
    let bluer = |x: i32, y: i32, p: [u8; 3]| tint(p) - tint(warm.px(x, y)) > min_shift && (tinted || tint(p) > 0.0);
    let what = match rule {
        ThemeUse::Ink => "theme foreground and background (it draws in those, not the sand colours)",
        ThemeUse::Accent => "theme accent (it draws in its shades, not the sand colours)",
        ThemeUse::Tint => "theme sand colours (it only tints fixed colours with them, so a slight shift counts)",
        _ => "theme sand colours",
    };
    match rule {
        ThemeUse::Unused(why) => {
            // Say so rather than pass, and keep the claim true: if the style starts using the
            // sand colours, it needs a rule here.
            let changed = f.diff(&warm, floor, 0);
            if changed == 0.0 {
                cx.not_applicable(NAME, format!("n/a: style does not use the sand palette: {why} (blue theme sand colours change nothing)"), vec![shot]);
            } else {
                cx.record(NAME, false, format!("listed as not using the sand palette ({why}), but {:.1}% of the bottom strip changed with it: give it a rule in theme_use", changed * 100.0), vec![shot]);
            }
        }
        ThemeUse::Marks => {
            // Glyphs and stars are bright; the dim ground and haze between them are not judged.
            // Only marks lit in both renders count: ascii picks dimmer glyphs for a darker
            // palette, and a glyph that went out is not one that turned blue.
            let lit = |p: [u8; 3]| p.into_iter().max().unwrap_or(0) > 100;
            let marks = f.count(floor, |x, y, p| lit(p) && lit(warm.px(x, y))).0;
            let moved = f.count(floor, |x, y, p| lit(p) && lit(warm.px(x, y)) && bluer(x, y, p)).0;
            let share = moved as f32 / marks.max(1) as f32;
            cx.record(NAME, marks >= 200 && share > 0.4, format!("{:.0}% of the {marks} bright marks (glyphs, stars) in the bottom strip turned bluer with blue {what}", share * 100.0), vec![shot]);
        }
        _ => {
            let blue = f.frac(floor, bluer);
            cx.record(NAME, blue > 0.4, format!("{:.0}% of the bottom strip turned bluer with blue {what}", blue * 100.0), vec![shot]);
        }
    }
}

fn check_persist(cx: &mut Ctx) {
    let (mut rig, _) = rig(0x5eed_0008);
    rig.run(300);
    let a = frame(&mut rig);
    let (gw, gh) = (rig.sim.gw, rig.sim.gh);
    let data = rig.sim.read_grid_blocking(&rig.gpu);
    let saved = crate::persist::save("VALIDATE", gw, gh, &data, None);
    let loaded = crate::persist::load("VALIDATE", gw, gh).map(|(d, _)| d);
    let (ok, detail) = match (saved, loaded) {
        (Err(e), _) => (false, format!("save failed: {e}")),
        (_, None) => (false, "load found nothing".into()),
        (Ok(()), Some(d)) => {
            let grid = Grid { w: gw as i32, h: gh as i32, data: d };
            let mut back = Rig::new(test_cfg(), &grid);
            let b = frame(&mut back);
            let diff = b.diff(&a, [0, 0, W as i32, H as i32], 0);
            (diff == 0.0, format!("restored sand differs in {:.4}% of pixels", diff * 100.0))
        }
    };
    cx.record("persistence: saved sand comes back identical", ok, detail, vec![]);
}

// ---------------------------------------------------------------------------------------
// Live checks (Hyprland)

struct Live {
    exe: PathBuf,
    home: PathBuf,
    real_home: String,
    /// Top-left of the sand surface in global coordinates (the bar's reserved strip).
    origin: (i32, i32),
    mon: (i32, i32),
    child: Option<std::process::Child>,
    old_ws: String,
}

fn sh(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn hypr_json(what: &str) -> serde_json::Value {
    serde_json::from_str(&sh("hyprctl", &["-j", what])).unwrap_or_default()
}

fn dispatch(lua: &str) {
    sh("hyprctl", &["dispatch", lua]);
}

impl Live {
    fn start(exe: PathBuf, out: &Path) -> Result<Live, String> {
        if std::os::unix::net::UnixStream::connect(crate::bus::ctl_path()).is_ok() {
            return Err("sand-desktop is running; stop it (sand-desktop off) for the live checks".into());
        }
        let mons = hypr_json("monitors");
        let m = mons.as_array().and_then(|a| a.iter().find(|m| m["focused"].as_bool() == Some(true))).ok_or("no focused monitor")?;
        let reserved = |i: usize| m["reserved"][i].as_i64().unwrap_or(0) as i32;
        let origin = (m["x"].as_i64().unwrap_or(0) as i32 + reserved(0), m["y"].as_i64().unwrap_or(0) as i32 + reserved(1));
        let mon = (m["width"].as_i64().unwrap_or(0) as i32, m["height"].as_i64().unwrap_or(0) as i32);
        if m["scale"].as_f64().unwrap_or(1.0) != 1.0 {
            return Err("the live checks assume a monitor scale of 1".into());
        }
        let used: Vec<i64> = hypr_json("workspaces").as_array().map(|a| a.iter().filter_map(|w| w["id"].as_i64()).collect()).unwrap_or_default();
        let free = (1..=20).find(|i| !used.contains(i)).ok_or("no free workspace")?;
        let old_ws = hypr_json("activeworkspace")["id"].as_i64().unwrap_or(1).to_string();
        let home = out.join("home");
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".config/sand-desktop")).map_err(|e| e.to_string())?;
        // Visitors and ants stay away so they don't wander into a measurement.
        std::fs::write(home.join(".config/sand-desktop/config.toml"), "ants = false\nelephant_auto = false\n").map_err(|e| e.to_string())?;
        let mut cfg = String::new();
        for s in REGISTRY {
            cfg += &format!("{}_visits_per_hour = 0\n", s.name);
        }
        let path = home.join(".config/sand-desktop/config.toml");
        let base = std::fs::read_to_string(&path).unwrap_or_default();
        std::fs::write(&path, base + &cfg).map_err(|e| e.to_string())?;
        dispatch(&format!("hl.dsp.focus({{ workspace = \"{free}\" }})"));
        std::thread::sleep(Duration::from_millis(500));
        let real_home = std::env::var("REAL_HOME").unwrap_or_default();
        Ok(Live { exe, home, real_home, origin, mon, child: None, old_ws })
    }

    fn run_sand(&mut self) -> Result<(), String> {
        let log = std::fs::File::create(self.home.join("sand.log")).map_err(|e| e.to_string())?;
        let child = Command::new(&self.exe).arg("run").env("HOME", &self.home).stderr(log).stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        self.child = Some(child);
        for _ in 0..50 {
            if std::os::unix::net::UnixStream::connect(crate::bus::ctl_path()).is_ok() {
                std::thread::sleep(Duration::from_millis(1500));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err("the sand did not start (see home/sand.log)".into())
    }

    fn ctl(&self, cmd: &str) -> String {
        use std::io::{Read, Write};
        let Ok(mut s) = std::os::unix::net::UnixStream::connect(crate::bus::ctl_path()) else { return "error: not running".into() };
        let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
        let _ = s.write_all(format!("{cmd}\n").as_bytes());
        let _ = s.shutdown(std::net::Shutdown::Write);
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        out
    }

    /// Pour in global screen coordinates.
    fn pour(&self, x: i32, y: i32, n: u32) {
        self.ctl(&format!("pour {} {} {n}", x - self.origin.0, y - self.origin.1));
    }

    fn grab(&self) -> Img {
        let out = Command::new("grim").args(["-t", "ppm", "-"]).output().map(|o| o.stdout).unwrap_or_default();
        Img::from_ppm(&out).unwrap_or(Img { w: 1, h: 1, rgb: vec![0; 3] })
    }

    /// Open a window (`argv`, title `title`) floating at x, y, w, h; returns its address.
    fn window(&self, title: &str, argv: &[&str], r: Rect) -> Option<String> {
        let mut cmd = Command::new(argv[0]);
        cmd.args(&argv[1..]).stdout(Stdio::null()).stderr(Stdio::null());
        if !self.real_home.is_empty() {
            cmd.env("HOME", &self.real_home);
        }
        cmd.spawn().ok()?;
        let addr = (0..40).find_map(|_| {
            std::thread::sleep(Duration::from_millis(100));
            hypr_json("clients").as_array()?.iter().find(|c| c["title"].as_str() == Some(title)).and_then(|c| c["address"].as_str().map(String::from))
        })?;
        for d in [
            format!("float({{ action = \"on\", window = \"address:{addr}\" }})"),
            format!("resize({{ x = {}, y = {}, relative = false, window = \"address:{addr}\" }})", r[2] - r[0], r[3] - r[1]),
            format!("move({{ x = {}, y = {}, relative = false, window = \"address:{addr}\" }})", r[0], r[1]),
        ] {
            dispatch(&format!("hl.dsp.window.{d}"));
        }
        std::thread::sleep(Duration::from_millis(700));
        Some(addr)
    }

    fn close(&self, addr: &str) {
        dispatch(&format!("hl.dsp.window.close({{ window = \"address:{addr}\" }})"));
        std::thread::sleep(Duration::from_millis(400));
    }

    fn window_open(&self, addr: &str) -> bool {
        hypr_json("clients").as_array().is_some_and(|a| a.iter().any(|c| c["address"].as_str() == Some(addr)))
    }

    /// Wait until the sand reports idle (or `max`).
    fn settle(&self, max: Duration) -> bool {
        let t = Instant::now();
        while t.elapsed() < max {
            if self.ctl("status").contains("state idle") {
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    }

    fn stop(&mut self) {
        self.ctl("quit");
        if let Some(mut c) = self.child.take() {
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(5) {
                if c.try_wait().ok().flatten().is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = c.kill();
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
        dispatch(&format!("hl.dsp.focus({{ workspace = \"{}\" }})", self.old_ws));
    }
}

/// The colour-bar test picture as a PNG file for the live dissolve.
fn bars_png(path: &Path, w: i32, h: i32) {
    let img = debug::test_image(w, h);
    let rgb: Vec<u8> = img.iter().flat_map(|v| [(v >> 16) as u8, (v >> 8) as u8, *v as u8]).collect();
    debug::write_png(&path.to_string_lossy(), w as u32, h as u32, &rgb);
}

fn live_checks(cx: &mut Ctx, exe: PathBuf) {
    let mut lv = match Live::start(exe, &cx.out) {
        Ok(l) => l,
        Err(e) => {
            cx.record("live: setup", false, e, vec![]);
            return;
        }
    };
    if let Err(e) = lv.run_sand() {
        cx.record("live: sand starts", false, e, vec![]);
        return;
    }
    let (mw, mh) = lv.mon;
    let bar = lv.origin.1;
    let screen = [0, bar + 4, mw, mh];
    // A static page (no redraws), so any change on screen is the sand's.
    let page = cx.out.join("page.txt");
    let lines: String = (1..=200).map(|i| format!("line {i}: the quick brown fox jumps over the lazy dog\n")).collect();
    let _ = std::fs::write(&page, lines);
    let page_s = page.to_string_lossy().into_owned();
    let text = ["foot", "-T", "validate-text", "less", "-N", page_s.as_str()];
    // Sand that wasn't there in `base` (the terminal's own warm text doesn't count).
    let new_sand = |now: &Img, base: &Img, r: Rect| now.frac(r, |x, y, p| sand(p) && !sand(base.px(x, y)));

    // Front layer: sand over a real window, glass, and depth.
    let win = [900, 800, 2900, mh - 40];
    let Some(addr) = lv.window("validate-text", &text, win) else {
        cx.record("live: open a window", false, "foot did not open".into(), vec![]);
        return;
    };
    lv.settle(Duration::from_secs(20));
    let base = lv.grab();
    lv.pour((win[0] + win[2]) / 2, win[1] + 150, 60_000);
    std::thread::sleep(Duration::from_millis(400));
    let on = lv.grab();
    let upper = [win[0] + 20, win[1] + 60, win[2] - 20, win[1] + 500];
    let over = new_sand(&on, &base, upper);
    let f_on = cx.save(&on, "live-front-pour");
    cx.record("live front: sand is drawn over a real window", over > 0.03, format!("{:.1}% of the window's upper part covered 0.4 s after a pour", over * 100.0), vec![f_on]);
    cx.look("live front: sand on top of the window (vision)", &on.crop([win[0] - 100, win[1] - 200, win[2] + 100, win[1] + 900]), "Is there orange sand drawn on top of the dark terminal window, covering part of its text?");
    lv.settle(Duration::from_secs(25));
    let off = lv.grab();
    let left = new_sand(&off, &base, upper);
    let f_off = cx.save(&off, "live-front-settled");
    cx.record("live front: glass sheds the sand", left < 0.01, format!("{:.2}% of the window's upper part still covered once settled", left * 100.0), vec![f_off.clone()]);
    std::thread::sleep(Duration::from_millis(1000));
    let still = lv.grab();
    let changed = still.diff(&off, screen, 6);
    let status = lv.ctl("status");
    cx.record("live idle: settled sand stops drawing", status.contains("state idle") && changed < 0.0005, format!("status says {}; {:.3}% of the screen changed in 1 s", if status.contains("state idle") { "idle" } else { "active" }, changed * 100.0), vec![]);

    // Behind layer: the same window must hide the sand.
    lv.ctl("layer behind");
    std::thread::sleep(Duration::from_millis(500));
    let behind0 = lv.grab();
    // Depth: in front, the dunes cover the window's bottom strip; behind, the window does.
    let floor = [win[0] + 20, win[3] - 60, win[2] - 20, win[3] - 4];
    let covered = off.diff(&behind0, floor, 30);
    cx.record("live front: dunes sit in front of a window that reaches into them", covered > 0.3, format!("{:.0}% of the window's bottom strip differs between front (dunes over it) and behind", covered * 100.0), vec![f_off]);
    lv.pour((win[0] + win[2]) / 2, win[1] - 250, 80_000);
    std::thread::sleep(Duration::from_millis(250));
    let falling = lv.grab();
    std::thread::sleep(Duration::from_millis(900));
    let hidden = lv.grab();
    let inner = shrink_rect([win[0], win[1] + 40, win[2], win[3]], 12);
    let shown_above = new_sand(&falling, &behind0, [win[0], bar + 20, win[2], win[1] - 5]);
    let through = hidden.diff(&behind0, inner, 24);
    let f_b = cx.save(&hidden, "live-behind");
    cx.record(
        "live behind: sand passes behind the window",
        shown_above > 0.005 && through < 0.01,
        format!("sand visible above the window {:.2}%; window pixels changed {:.3}% while it fell behind", shown_above * 100.0, through * 100.0),
        vec![cx.save(&falling, "live-behind-falling"), f_b],
    );
    lv.settle(Duration::from_secs(25));
    lv.ctl("layer front");
    std::thread::sleep(Duration::from_millis(500));
    let back = lv.grab();
    let lower = [win[0] + 20, win[3] - 500, win[2] - 20, win[3] - 70];
    let revealed = new_sand(&back, &off, lower);
    cx.record("live layer toggle: the heap built behind the window shows in front again", revealed > 0.05, format!("{:.0}% of the window's lower part newly covered by sand", revealed * 100.0), vec![cx.save(&back, "live-front-again")]);
    lv.close(&addr);
    lv.settle(Duration::from_secs(25));

    // Fullscreen hides the layer.
    if let Some(fs) = lv.window("validate-text", &text, [600, 600, 1800, 1400]) {
        dispatch(&format!("hl.dsp.window.fullscreen({{ mode = \"fullscreen\", action = \"set\", window = \"address:{fs}\" }})"));
        std::thread::sleep(Duration::from_millis(900));
        let fs_base = lv.grab();
        lv.pour(mw / 2, mh / 3, 60_000);
        std::thread::sleep(Duration::from_millis(600));
        let full = lv.grab();
        let seen = full.diff(&fs_base, [0, 0, mw, mh], 24);
        dispatch(&format!("hl.dsp.window.fullscreen({{ mode = \"fullscreen\", action = \"unset\", window = \"address:{fs}\" }})"));
        std::thread::sleep(Duration::from_millis(900));
        let after = lv.grab();
        let back = after.frac([0, mh - 60, mw, mh], |_, _, p| sand(p));
        cx.record("live fullscreen: the sand hides and comes back", seen < 0.001 && back > 0.3, format!("{:.3}% of the screen changed by a pour in fullscreen; dunes cover {:.0}% of the floor after", seen * 100.0, back * 100.0), vec![cx.save(&full, "live-fullscreen")]);
        lv.close(&fs);
        lv.settle(Duration::from_secs(25));
    }

    // Dissolve a real window showing the colour bars.
    let pic = cx.out.join("bars.png");
    bars_png(&pic, 600, 400);
    let pr = [1300, 300, 2500, 1100];
    let pic_s = pic.to_string_lossy().into_owned();
    let empty = lv.grab();
    if let Some(pa) = lv.window("validate-bars", &["mpv", "--really-quiet", "--keep-open=yes", "--panscan=1.0", "--osc=no", "--title=validate-bars", &pic_s], pr) {
        let shown = lv.grab();
        lv.ctl(&format!("dissolve {}", pa.trim_start_matches("0x")));
        let t0 = Instant::now();
        let mut frames = Vec::new();
        while t0.elapsed() < Duration::from_millis(2600) {
            frames.push((t0.elapsed(), lv.grab()));
        }
        let gone = !lv.window_open(&pa);
        let hgt = pr[3] - pr[1];
        let topr = [pr[0] + 20, pr[1] + hgt / 10, pr[2] - 20, pr[1] + hgt * 3 / 10];
        let botr = [pr[0] + 20, pr[3] - hgt / 10, pr[2] - 20, pr[3] - 4];
        // A frame where the top still shows the picture while the bottom has crumbled.
        let crumbling = frames.iter().find(|(_, f)| f.diff(&shown, topr, 30) < 0.05 && f.diff(&shown, botr, 30) > 0.3);
        let late = frames.iter().rev().find(|(t, _)| *t >= Duration::from_millis(2300)).or(frames.last());
        // Grains still where the window was: anything differing from the desktop before it opened.
        let hang = late.map_or(1.0, |(_, f)| f.diff(&empty, shrink_rect(pr, 20), 40));
        if let Some((t, f)) = crumbling {
            let fs = vec![cx.save(f, "live-dissolve-crumbling")];
            cx.look("live dissolve: looks like a picture breaking into sand (vision)", &f.crop([pr[0] - 200, pr[1] - 100, pr[2] + 200, pr[3] + 500]), "Does this image show a colourful picture that is breaking apart into falling grains of sand?");
            cx.record("live dissolve: the captured picture crumbles from the bottom", gone, format!("window closed: {gone}; at {:.2} s the top still shows the picture while the bottom has crumbled", t.as_secs_f32()), fs);
        } else {
            cx.record("live dissolve: the captured picture crumbles from the bottom", false, format!("window closed: {gone}; no frame showed an intact top over a crumbled bottom ({} frames)", frames.len()), vec![]);
        }
        if let Some((t, f)) = late {
            cx.record("live dissolve: nothing hangs in the air", hang < 0.1, format!("at {:.1} s, {:.1}% of the old window area still differs from the empty desktop", t.as_secs_f32(), hang * 100.0), vec![cx.save(f, "live-dissolve-late")]);
        }
        lv.settle(Duration::from_secs(25));
        let heap = lv.grab();
        let hr = [pr[0] - 600, mh - 600, pr[2] + 600, mh];
        let (red, _) = heap.count(hr, |x, y, p| reddish(p) && !reddish(empty.px(x, y)));
        let (blue, _) = heap.count(hr, |x, y, p| bluish(p) && !bluish(empty.px(x, y)));
        cx.record("live dissolve: the heap has the picture's colours", red > 300 && blue > 300, format!("{red} red and {blue} blue grain pixels in the heap that weren't there before"), vec![cx.save(&heap, "live-dissolve-heap")]);
    } else {
        cx.record("live dissolve: open a picture", false, "mpv did not open".into(), vec![]);
    }
}

// ---------------------------------------------------------------------------------------

pub fn main(args: &[String]) -> i32 {
    let mut out = PathBuf::from("validate-out");
    let (mut live, mut vision, mut only) = (false, false, None::<String>);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--live" => live = true,
            "--vision" => vision = true,
            "--out" => out = it.next().map(PathBuf::from).unwrap_or(out),
            "--only" => only = it.next().cloned(),
            "--style" => match it.next().and_then(|s| VisitorStyle::parse(s)) {
                Some(v) => {
                    let _ = STYLE.set(v);
                }
                None => {
                    eprintln!("validate: --style smooth|pixel|ascii|mono|term|cutout|comic|crt|blueprint|woodcut|clay|sand|constellation|deco|monet|vangogh|dali|psychedelic|mosaic|marble");
                    return 2;
                }
            },
            // --- sand style ---
            "--sand-style" => match it.next().and_then(|s| crate::config::SandStyle::parse(s)) {
                Some(v) => {
                    let _ = SAND.set(v);
                }
                None => {
                    eprintln!("validate: --sand-style {}", crate::config::SandStyle::names());
                    return 2;
                }
            },
            // --- end sand style ---
            _ => {
                eprintln!("usage: sand-desktop validate [--live] [--vision] [--only SUBSTRING] [--style smooth|pixel|ascii|mono|term|cutout|comic|crt|blueprint|woodcut|clay|sand|constellation|deco|monet|vangogh|dali|psychedelic|mosaic|marble] [--out DIR]");
                return 2;
            }
        }
    }
    let _ = std::fs::remove_dir_all(&out);
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("validate: {}: {e}", out.display());
        return 2;
    }
    let out = std::fs::canonicalize(&out).unwrap_or(out);
    // Defaults everywhere: no user config, theme or saved sand (persistence writes here too).
    let real_home = std::env::var("HOME").unwrap_or_default();
    let home = out.join("offscreen-home");
    let _ = std::fs::create_dir_all(&home);
    // SAFETY: single-threaded here, before any GPU or helper threads start.
    unsafe {
        std::env::set_var("REAL_HOME", &real_home);
        std::env::set_var("HOME", &home);
    }
    let vision = vision.then(|| Vision {
        model: std::env::var("SAND_VISION_MODEL").unwrap_or_else(|_| "gemma4-abl:12b".into()),
        url: std::env::var("SAND_VISION_URL").unwrap_or_else(|_| "http://localhost:11434".into()),
    });
    let mut cx = Ctx { out: out.clone(), vision, checks: Vec::new() };
    let want = |name: &str| only.as_deref().is_none_or(|o| name.contains(o));
    let t = Instant::now();
    type Run = fn(&mut Ctx);
    let offscreen: [(&str, Run); 9] = [
        ("dunes", check_dunes),
        ("glass", check_glass),
        ("dissolve", check_dissolve),
        ("gravity", check_gravity),
        ("avalanche", check_avalanche),
        ("ants", check_ants),
        ("theme", check_theme),
        ("persist", check_persist),
        ("sand-switch", check_sand_switch),
    ];
    for (name, f) in offscreen {
        if want(name) {
            f(&mut cx);
        }
    }
    for s in REGISTRY {
        if want(&format!("visit-{}", s.name)) {
            check_visitor(&mut cx, s.name);
        }
    }
    if live && want("live") {
        let exe = std::env::current_exe().unwrap_or_else(|_| "sand-desktop".into());
        live_checks(&mut cx, exe);
    }
    let failed = cx.checks.iter().filter(|c| !c.ok).count();
    let na = cx.checks.iter().filter(|c| c.na).count();
    let na = if na > 0 { format!(", {na} not applicable to this style") } else { String::new() };
    println!("\n{} checks, {failed} failed{na}, {:.0} s; report: {}", cx.checks.len(), t.elapsed().as_secs_f32(), out.join("report.md").display());
    if let Err(e) = cx.report() {
        eprintln!("validate: report: {e}");
    }
    if failed > 0 { 1 } else { 0 }
}

// --- sand style ---

/// The sand style every rig uses (`--sand-style`).
static SAND: std::sync::OnceLock<crate::config::SandStyle> = std::sync::OnceLock::new();

fn sand_style() -> crate::config::SandStyle {
    *SAND.get().unwrap_or(&crate::config::SandStyle::Normal)
}

/// Whether the sand style keeps grain colours apart (red stays red, blue stays blue).
fn keeps_colours() -> bool {
    crate::sand::keeps_colours(sand_style())
}

/// Sand at row `y`: the warm default colours in the normal style (exactly `sand`); in other
/// styles, which may recolour it, anything clearly off the fake desktop.
fn sandy(y: i32, p: [u8; 3]) -> bool {
    if sand_style() == crate::config::SandStyle::Normal {
        return sand(p);
    }
    let q = fake_bg(y);
    (0..3).any(|k| p[k].abs_diff(q[k]) > 12)
}

/// Median row of the pixels in `r` that changed from `base` (falling grains in styles that
/// recolour them).
fn median_y_changed(img: &Img, base: &Img, r: Rect) -> Option<i32> {
    let mut ys = Vec::new();
    for y in r[1]..r[3] {
        for x in r[0]..r[2] {
            let (p, q) = (img.px(x, y), base.px(x, y));
            if (0..3).any(|k| p[k].abs_diff(q[k]) > 30) {
                ys.push(y);
            }
        }
    }
    if ys.is_empty() { None } else { Some(ys[ys.len() / 2]) }
}

/// `ctl sand`: switch the sand style on a settled field the way the ctl handler does (save the
/// style, new render params, redraw) through every style and back; the grains must not change,
/// each style must redraw differently, and normal must come back pixel for pixel.
fn check_sand_switch(cx: &mut Ctx) {
    use crate::config::SandStyle;
    let (mut rig, _) = rig(0x5eed_0006);
    rig.run(1500);
    let set = |rig: &mut Rig, s: SandStyle| {
        rig.cfg.sand_style = s;
        crate::persist::save_sand_style(s);
        rig.sim.set_render_params(&rig.gpu, &rig.cfg, &Palette::load(), rig.cfg.cell_px as f32, false);
    };
    set(&mut rig, SandStyle::Normal);
    let a = frame(&mut rig);
    let cells = rig.sim.read_grid_blocking(&rig.gpu);
    let mut same = Vec::new();
    for s in SandStyle::ALL.into_iter().skip(1) {
        set(&mut rig, s);
        if frame(&mut rig).diff(&a, [0, 0, W as i32, H as i32], 0) < 0.01 {
            same.push(s.name());
        }
    }
    let kept = crate::persist::load_sand_style() == Some(SandStyle::ALL[SandStyle::ALL.len() - 1]);
    set(&mut rig, SandStyle::Normal);
    let back = frame(&mut rig).diff(&a, [0, 0, W as i32, H as i32], 0);
    let untouched = rig.sim.read_grid_blocking(&rig.gpu) == cells;
    cx.record(
        "sand style: switching redraws, keeps the grains, and normal comes back exactly",
        same.is_empty() && kept && back == 0.0 && untouched,
        format!("styles that looked like normal: {same:?}; saved style read back: {kept}; grains unchanged: {untouched}; {:.4}% pixels differ after switching back", back * 100.0),
        vec![],
    );
}
// --- end sand style ---
