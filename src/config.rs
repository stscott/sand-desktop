use serde::Deserialize;
use std::path::PathBuf;

/// How visitors are drawn (`visitor_style`, `ctl visitors`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VisitorStyle {
    #[default]
    Smooth,
    Pixel,
    Ascii,
    Mono,
    Term,
    Cutout,
    Comic,
    Crt,
    Blueprint,
    Woodcut,
    Clay,
    Sand,
    Constellation,
    Deco,
    Monet,
    Vangogh,
    Dali,
    Psychedelic,
    Mosaic,
    Marble,
}

impl VisitorStyle {
    /// Every style, in `ctl visitors toggle` order; the index is the shader's style number.
    pub const ALL: [VisitorStyle; 20] = [
        VisitorStyle::Smooth,
        VisitorStyle::Pixel,
        VisitorStyle::Ascii,
        VisitorStyle::Mono,
        VisitorStyle::Term,
        VisitorStyle::Cutout,
        VisitorStyle::Comic,
        VisitorStyle::Crt,
        VisitorStyle::Blueprint,
        VisitorStyle::Woodcut,
        VisitorStyle::Clay,
        VisitorStyle::Sand,
        VisitorStyle::Constellation,
        VisitorStyle::Deco,
        VisitorStyle::Monet,
        VisitorStyle::Vangogh,
        VisitorStyle::Dali,
        VisitorStyle::Psychedelic,
        VisitorStyle::Mosaic,
        VisitorStyle::Marble,
    ];

    pub fn name(self) -> &'static str {
        match self {
            VisitorStyle::Smooth => "smooth",
            VisitorStyle::Pixel => "pixel",
            VisitorStyle::Ascii => "ascii",
            VisitorStyle::Mono => "mono",
            VisitorStyle::Term => "term",
            VisitorStyle::Cutout => "cutout",
            VisitorStyle::Comic => "comic",
            VisitorStyle::Crt => "crt",
            VisitorStyle::Blueprint => "blueprint",
            VisitorStyle::Woodcut => "woodcut",
            VisitorStyle::Clay => "clay",
            VisitorStyle::Sand => "sand",
            VisitorStyle::Constellation => "constellation",
            VisitorStyle::Deco => "deco",
            VisitorStyle::Monet => "monet",
            VisitorStyle::Vangogh => "vangogh",
            VisitorStyle::Dali => "dali",
            VisitorStyle::Psychedelic => "psychedelic",
            VisitorStyle::Mosaic => "mosaic",
            VisitorStyle::Marble => "marble",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == s)
    }

    /// Whether creatures draw their simplified pixel-art shapes (`pixel_style()` in the shaders).
    pub fn pixel_based(self) -> bool {
        !matches!(self, VisitorStyle::Smooth | VisitorStyle::Blueprint | VisitorStyle::Woodcut | VisitorStyle::Clay | VisitorStyle::Marble | VisitorStyle::Constellation | VisitorStyle::Deco | VisitorStyle::Monet | VisitorStyle::Vangogh | VisitorStyle::Dali | VisitorStyle::Psychedelic)
    }

    /// The next style in `ALL`, wrapping around.
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Logical pixels per sand cell.
    pub cell_px: u32,
    /// Initial sand coverage as a fraction of the screen (0..1).
    pub density: f32,
    /// Sand layer opacity (0..1).
    pub opacity: f32,
    /// Width of a carved groove in logical pixels.
    pub stroke_width: f32,
    /// Simulation steps per second (capped at 60).
    pub steps_per_sec: u32,
    /// How strongly the theme accent colour tints some grains (0..1).
    pub accent_strength: f32,
    /// Consecutive motionless steps before the simulation goes idle.
    pub settle_steps: u32,
    /// Fraction of grains that creep over 1-cell steps (the rest stop at 45 degrees); sets
    /// the angle of repose (0.55 gives roughly 30-34 degrees).
    pub loose: f32,
    /// Wind strength during active phases (sign = direction, + blows right). 0 disables.
    pub wind: f32,
    /// Steps the wind takes to die down after the last event.
    pub wind_steps: u32,
    /// How freely sand slides off windows (0.1..1; 1 clears a window in about 1-3 s).
    pub window_slip: f32,
    /// Opacity of grains over windows.
    pub window_opacity: f32,
    /// Draw the sand behind windows (on the desktop only) instead of on top of them; windows
    /// are then not glass, sand falls straight past them.
    pub behind_windows: bool,
    /// Cap on the total number of grains (dissolved windows add grains).
    pub max_grains: usize,
    /// Fraction of a dissolved window's cells that become grains (1 = one per cell).
    pub dissolve_density: f32,
    /// Angle of repose (degrees) enforced by the avalanche relaxation.
    pub repose_deg: f32,
    /// Hard settle guarantee: after this many seconds of activity since the last event,
    /// friction ramps up (over 5 s) until everything is at rest.
    pub max_active_secs: f32,
    /// Summon the elephant automatically when grains exceed max_grains.
    pub elephant_auto: bool,
    /// Elephant walking speed in pixels per second (at scale 1).
    pub elephant_speed: f32,
    /// Elephant size (1 = about 340 px tall on the 4K screen).
    pub elephant_scale: f32,
    /// Ant colony on/off.
    pub ants: bool,
    /// Minutes of undisturbed sand before ants arrive on their own.
    pub ants_after_mins: f32,
    /// Most ants in a colony.
    pub ants_max: usize,
    /// Ant world ticks (and re-renders) per second while the ants are awake.
    pub ants_fps: f32,
    /// Ants work for this long, then sleep (no ticks at all) for ants_sleep_secs.
    pub ants_awake_secs: f32,
    pub ants_sleep_secs: f32,
    /// Ant size: 1.0 is about 16 logical px long.
    pub ant_scale: f32,
    /// The elephant pulls only grains within this many px of its trunk opening.
    pub trunk_reach_px: f32,
    /// How visitors are drawn: smooth shapes, or pixel art on the sand grid.
    pub visitor_style: VisitorStyle,
    /// Pixel, mono, term, crt and sand style: block size in sand cells; ascii character cells are 3 blocks wide.
    pub visitor_pixel: u32,
    /// Every style but smooth: visitor poses step at this rate for a sprite feel (0 = every frame; cutout then steps at 16 fps and clay at 12).
    pub visitor_fps: f32,
    // Visitor creatures read their own keys (`<name>_scale`, `<name>_visits_per_hour`, ...)
    // from the raw table via `Config::num`.
    /// Extra process names (substrings of the command name or argv[0]) that count as games.
    pub game_process_patterns: Vec<String>,
    /// A GPU above this utilisation (%) for two samples 1 s apart counts as busy.
    pub gpu_busy_pct: u32,
    /// Another process with this much VRAM in compute use (MB) counts as busy.
    pub gpu_busy_mem_mb: u64,
    /// Optional substring of the GPU adapter name to use (empty = automatic).
    pub adapter: String,
    // --- sand style (`sand_style`, `ctl sand`) ---
    /// How the sand itself is drawn (display only; grains keep their colours).
    pub sand_style: SandStyle,
    /// Sand pixel style: block size in sand cells (ascii character cells are 2 blocks wide).
    pub sand_pixel: u32,
    // --- end sand style ---
    /// The whole config file, for creature-specific keys.
    #[serde(skip)]
    pub raw: toml::Table,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cell_px: 2,
            density: 0.07,
            opacity: 0.92,
            stroke_width: 32.0,
            steps_per_sec: 60,
            accent_strength: 0.15,
            settle_steps: 90,
            loose: 0.55,
            wind: 0.8,
            wind_steps: 300,
            window_slip: 1.0,
            window_opacity: 0.85,
            behind_windows: false,
            max_grains: 600_000,
            dissolve_density: 0.4,
            repose_deg: 32.0,
            max_active_secs: 15.0,
            elephant_auto: true,
            elephant_speed: 440.0,
            elephant_scale: 1.0,
            ants: true,
            ants_after_mins: 10.0,
            ants_max: 40,
            ants_fps: 8.0,
            ants_awake_secs: 60.0,
            ants_sleep_secs: 240.0,
            ant_scale: 1.0,
            trunk_reach_px: 36.0,
            visitor_style: VisitorStyle::Smooth,
            visitor_pixel: 2,
            visitor_fps: 0.0,
            game_process_patterns: Vec::new(),
            gpu_busy_pct: 40,
            gpu_busy_mem_mb: 2000,
            adapter: String::new(),
            sand_style: SandStyle::Normal,
            sand_pixel: 3,
            raw: toml::Table::new(),
        }
    }
}

pub fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/".into()))
}

impl Config {
    pub fn load() -> Self {
        let path = home().join(".config/sand-desktop/config.toml");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let mut cfg: Config = toml::from_str(&text).unwrap_or_else(|e| {
            if !text.is_empty() {
                eprintln!("sand-desktop: bad config {}: {e}; using defaults", path.display());
            }
            Config::default()
        });
        cfg.raw = toml::from_str(&text).unwrap_or_default();
        cfg.cell_px = cfg.cell_px.clamp(1, 64);
        cfg.density = cfg.density.clamp(0.0, 0.6);
        cfg.opacity = cfg.opacity.clamp(0.0, 1.0);
        cfg.stroke_width = cfg.stroke_width.max(1.0);
        cfg.steps_per_sec = cfg.steps_per_sec.clamp(1, 60);
        cfg.settle_steps = cfg.settle_steps.max(4);
        cfg.loose = cfg.loose.clamp(0.0, 1.0);
        cfg.wind = cfg.wind.clamp(-4.0, 4.0);
        cfg.window_slip = cfg.window_slip.clamp(0.05, 1.0);
        cfg.window_opacity = cfg.window_opacity.clamp(0.0, 1.0);
        cfg.max_grains = cfg.max_grains.max(10_000);
        cfg.dissolve_density = cfg.dissolve_density.clamp(0.02, 1.0);
        cfg.repose_deg = cfg.repose_deg.clamp(15.0, 60.0);
        cfg.max_active_secs = cfg.max_active_secs.clamp(2.0, 600.0);
        cfg.elephant_speed = cfg.elephant_speed.clamp(30.0, 2000.0);
        cfg.elephant_scale = cfg.elephant_scale.clamp(0.3, 3.0);
        cfg.ants_after_mins = cfg.ants_after_mins.max(0.0);
        cfg.ants_max = cfg.ants_max.clamp(1, 120);
        cfg.ants_fps = cfg.ants_fps.clamp(1.0, 30.0);
        cfg.ants_awake_secs = cfg.ants_awake_secs.max(5.0);
        cfg.ants_sleep_secs = cfg.ants_sleep_secs.max(0.0);
        cfg.ant_scale = cfg.ant_scale.clamp(0.4, 3.0);
        cfg.trunk_reach_px = cfg.trunk_reach_px.clamp(10.0, 200.0);
        cfg.visitor_pixel = cfg.visitor_pixel.clamp(1, 16);
        cfg.visitor_fps = cfg.visitor_fps.clamp(0.0, 60.0);
        cfg.gpu_busy_pct = cfg.gpu_busy_pct.clamp(5, 100);
        cfg.sand_pixel = cfg.sand_pixel.clamp(1, 8);
        cfg
    }

    /// A number from the config file (any key, e.g. a creature's `pug_scale`), or `default`.
    pub fn num(&self, key: &str, default: f32) -> f32 {
        match self.raw.get(key) {
            Some(toml::Value::Float(f)) => *f as f32,
            Some(toml::Value::Integer(i)) => *i as f32,
            _ => default,
        }
    }
}

/// Sand colours from the Omarchy theme, linear 0..1 sRGB-encoded floats.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub brown: [f32; 4],
    pub yellow: [f32; 4],
    pub orange: [f32; 4],
    pub accent: [f32; 4],
    /// Theme background: flat colour for dissolving a window with no snapshot.
    pub background: [f32; 4],
    /// Theme foreground: ink of the mono and ascii visitor styles.
    pub foreground: [f32; 4],
    /// The theme's 16 terminal colours (black, red, green, yellow, blue, magenta, cyan, white,
    /// then the bright ones), as its terminal configs map them: the term visitor style's palette.
    pub ansi: [[f32; 4]; 16],
}

pub fn theme_dir() -> PathBuf {
    home().join(".local/state/omarchy/current")
}

fn parse_hex(s: &str) -> Option<[f32; 4]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() < 6 {
        return None;
    }
    let v = u32::from_str_radix(&s[..6], 16).ok()?;
    Some([
        ((v >> 16) & 255) as f32 / 255.0,
        ((v >> 8) & 255) as f32 / 255.0,
        (v & 255) as f32 / 255.0,
        1.0,
    ])
}

impl Palette {
    /// The built-in colours, used where the theme has none.
    pub fn builtin() -> Self {
        Palette {
            brown: [0.55, 0.40, 0.25, 1.0],
            yellow: [0.86, 0.74, 0.47, 1.0],
            orange: [0.80, 0.55, 0.30, 1.0],
            accent: [0.90, 0.56, 0.05, 1.0],
            background: [0.07, 0.07, 0.07, 1.0],
            foreground: [0.85, 0.85, 0.85, 1.0],
            ansi: [0x121212, 0xcc5555, 0x77aa66, 0xd8b060, 0x6688cc, 0xb077b0, 0x66aaaa, 0xd8d8d8, 0x707070, 0xee8888, 0xa8d090, 0xf0d890, 0x99b8ee, 0xd8a8d8, 0x99d8d8, 0xf0f0f0]
                .map(|v| [((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0, 1.0]),
        }
    }

    pub fn load() -> Self {
        let mut p = Palette::builtin();
        // `SAND_THEME` (a theme directory holding colors.toml) overrides the current theme, for
        // checking the look in other themes offscreen.
        let path = match std::env::var_os("SAND_THEME") {
            Some(d) => PathBuf::from(d).join("colors.toml"),
            None => theme_dir().join("theme/colors.toml"),
        };
        if let Ok(s) = std::fs::read_to_string(&path) {
            if let Ok(t) = s.parse::<toml::Table>() {
                let get = |k: &str| t.get(k).and_then(|v| v.as_str()).and_then(parse_hex);
                if let Some(c) = get("brown") {
                    p.brown = c;
                }
                if let Some(c) = get("yellow") {
                    p.yellow = c;
                }
                if let Some(c) = get("orange") {
                    p.orange = c;
                }
                if let Some(c) = get("accent") {
                    p.accent = c;
                }
                if let Some(c) = get("background") {
                    p.background = c;
                }
                if let Some(c) = get("foreground") {
                    p.foreground = c;
                }
                // The theme's terminal colours, as Omarchy's terminal templates map them; a
                // missing bright colour falls back to its normal one.
                const NORMAL: [&str; 8] = ["background", "red", "green", "yellow", "blue", "magenta", "cyan", "foreground"];
                const BRIGHT: [&str; 8] = ["muted", "bright_red", "bright_green", "bright_yellow", "bright_blue", "bright_magenta", "bright_cyan", "bright_foreground"];
                for i in 0..8 {
                    if let Some(c) = get(NORMAL[i]) {
                        p.ansi[i] = c;
                        p.ansi[i + 8] = c;
                    }
                    if let Some(c) = get(BRIGHT[i]) {
                        p.ansi[i + 8] = c;
                    }
                }
            }
        }
        p
    }
}

// --- sand style (`sand_style`, `ctl sand`) ---

/// How the sand is drawn (`sand_style`, `ctl sand`). Display only: grains keep their colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SandStyle {
    #[default]
    Normal,
    Pixel,
    Term,
    Mono,
    Ascii,
    Crt,
    Blueprint,
    Woodcut,
    Comic,
    Cutout,
    Clay,
    Constellation,
    Deco,
    Monet,
    Vangogh,
    Dali,
    Psychedelic,
    Mosaic,
    Marble,
}

impl SandStyle {
    /// Every style, in `ctl sand toggle` order.
    pub const ALL: [SandStyle; 19] = [SandStyle::Normal, SandStyle::Pixel, SandStyle::Term, SandStyle::Mono, SandStyle::Ascii, SandStyle::Crt, SandStyle::Blueprint, SandStyle::Woodcut, SandStyle::Comic, SandStyle::Cutout, SandStyle::Clay, SandStyle::Constellation, SandStyle::Deco, SandStyle::Monet, SandStyle::Vangogh, SandStyle::Dali, SandStyle::Psychedelic, SandStyle::Mosaic, SandStyle::Marble];

    pub fn name(self) -> &'static str {
        match self {
            SandStyle::Normal => "normal",
            SandStyle::Pixel => "pixel",
            SandStyle::Term => "term",
            SandStyle::Mono => "mono",
            SandStyle::Ascii => "ascii",
            SandStyle::Crt => "crt",
            SandStyle::Blueprint => "blueprint",
            SandStyle::Woodcut => "woodcut",
            SandStyle::Comic => "comic",
            SandStyle::Cutout => "cutout",
            SandStyle::Clay => "clay",
            SandStyle::Constellation => "constellation",
            SandStyle::Deco => "deco",
            SandStyle::Monet => "monet",
            SandStyle::Vangogh => "vangogh",
            SandStyle::Dali => "dali",
            SandStyle::Psychedelic => "psychedelic",
            SandStyle::Mosaic => "mosaic",
            SandStyle::Marble => "marble",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == s)
    }

    /// The next style in `ALL`, wrapping around.
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// `a|b|c`, for usage messages.
    pub fn names() -> String {
        Self::ALL.map(|s| s.name()).join("|")
    }
}
// --- end sand style ---
