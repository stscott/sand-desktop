//! Sand styles (`sand_style`, `ctl sand`): how the sand itself is drawn. Display only: grains
//! keep their stored colours, and switching back restores the exact normal look. `normal`
//! adds nothing to the render shader (its sand entry point stays `fs`); every other style
//! appends the shared helpers plus only its own drawing (`src/sand/<style>.wgsl`) and draws
//! the sand with `fs_sand`. Nothing here depends on time, so settled sand stays still.

use crate::config::{Config, SandStyle};

const COMMON: &str = include_str!("sand/common.wgsl");

/// The WGSL appended to the render shader for the configured sand style ("" for normal).
pub fn shader_addendum(cfg: &Config) -> String {
    let Some(&(_, body)) = STYLES.iter().find(|s| s.0 == cfg.sand_style) else {
        return String::new();
    };
    let mut s = format!("\n// Sand style: {}\nconst SAND_BLOCK: f32 = {}.0;\n", cfg.sand_style.name(), cfg.sand_pixel);
    s.push_str(COMMON);
    s.push_str(body);
    s
}

/// Each non-normal style's drawing.
const STYLES: &[(SandStyle, &str)] = &[
    (SandStyle::Pixel, include_str!("sand/pixel.wgsl")),

    (SandStyle::Term, include_str!("sand/term.wgsl")),

    (SandStyle::Mono, include_str!("sand/mono.wgsl")),

    (SandStyle::Ascii, include_str!("sand/ascii.wgsl")),

    (SandStyle::Crt, include_str!("sand/crt.wgsl")),

    (SandStyle::Blueprint, include_str!("sand/blueprint.wgsl")),

    (SandStyle::Woodcut, include_str!("sand/woodcut.wgsl")),

    (SandStyle::Comic, include_str!("sand/comic.wgsl")),

    (SandStyle::Cutout, include_str!("sand/cutout.wgsl")),

    (SandStyle::Clay, include_str!("sand/clay.wgsl")),

    (SandStyle::Constellation, include_str!("sand/constellation.wgsl")),

    (SandStyle::Deco, include_str!("sand/deco.wgsl")),

    (SandStyle::Monet, include_str!("sand/monet.wgsl")),

    (SandStyle::Vangogh, include_str!("sand/vangogh.wgsl")),

    (SandStyle::Dali, include_str!("sand/dali.wgsl")),

    (SandStyle::Psychedelic, include_str!("sand/psychedelic.wgsl")),

    (SandStyle::Mosaic, include_str!("sand/mosaic.wgsl")),

    (SandStyle::Marble, include_str!("sand/marble.wgsl")),
];

/// The sand fragment entry point for an addendum from `shader_addendum`.
pub fn entry_point(addendum: &str) -> &'static str {
    if addendum.is_empty() { "fs" } else { "fs_sand" }
}

/// Whether the style keeps grain colours apart (dissolved windows keep their hues); the
/// limited-palette styles flatten them while active.
pub fn keeps_colours(style: SandStyle) -> bool {
    !LIMITED.contains(&style)
}

/// Styles that draw every grain from a few fixed colours (psychedelic: theme sand is rainbow
/// too, so grain colours can't be told apart by hue).
const LIMITED: &[SandStyle] = &[SandStyle::Mono, SandStyle::Crt, SandStyle::Blueprint, SandStyle::Psychedelic, SandStyle::Mosaic];
