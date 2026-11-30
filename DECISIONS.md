# Decisions

Reversible choices made without asking, one line each with the reason.

## Portability (2026-11-29)

- No usable GPU adapter: print one paragraph and exit with status 69 (sysexits `EX_UNAVAILABLE`) instead of panicking; the systemd unit lists 69 in `RestartPreventExitStatus`, since restarting cannot help.
- The unit gives up after 5 starts in 30 s (`StartLimitBurst=5`, `StartLimitIntervalSec=30`): with `RestartSec=3` a startup crash loop reaches 5 starts in about 15 s, while systemd's default (5 in 10 s) is never reached at 3 s spacing. The window is short because manual `systemctl restart`s count too (a 120 s window refused the 5th manual restart in a review test); the cost is that a crash more than about 3 s after start keeps looping. Checked with throwaway `systemd-run --user` units: the old settings were still restarting after 7 tries, the new ones stop with `start-limit-hit` after 5, and exit 69 does not restart.
- A window surface that cannot be created because no Vulkan driver loaded is reported as the no-GPU case (same paragraph, exit 69); other surface errors still panic.
- The wgpu instance honours all `WGPU_*` instance flags (`InstanceFlags::default().with_env()`), not only the noncompliant-adapter one: they are wgpu's standard switches and change nothing when unset.

## Theme check per sand style (`check_theme`, `theme_use` in `src/validate.rs`)

The check renders the same sand with the built-in theme (warm; terminal colours included, so `SAND_THEME` does not change the verdict) and with a blue one, and counts pixels whose hue moved toward blue by more than 0.15 and ended up blue (hue measure: b − r over r + g + b; ending with b > r keeps a warm colour that only goes dark or grey from counting). What has to turn blue depends on what the style's shader draws theme-coloured grains with:

- normal, pixel, term, woodcut, comic, cutout, clay, monet, dali, mosaic: the sand colours (brown, orange, yellow), alone or blended with fixed colours (dali, mosaic); term snaps them to the nearest terminal colour. Rule: over 40% of the bottom strip turns bluer when the sand colours turn blue.
- marble, vangogh: fixed colours tinted by a small share of the sand colours (marble warms its cream stone 12% toward them; vangogh mixes 35% into its ochre strokes, half that into shadow strokes, and its underpainting, accents and surface dashes are fixed). The full-strength rule gave marble 0% and vangogh 44%, a coin toss at the 40% line. Rule: over 40% of the strip shifts toward blue by more than 0.04 (tower: marble 99%, vangogh 85%).
- mono: draws only the theme foreground on the background (`u.ink`/`u.paper`); the sand colours set only the dither brightness. Rule: the strip turns bluer when foreground and background turn blue.
- crt, blueprint: draw only shades of the theme accent; the sand colours set only which shade (crt) or nothing (blueprint). Rule: the strip turns bluer when the accent turns blue. (From the shader, the laptop patch's b − r rule passed crt only because a darker accent shade has a smaller b − r gap, not because it followed the theme.)
- ascii, constellation: the grain colours are only in the bright marks (glyphs; stars), over a dim cell ground or a faint haze that fills most of the strip. Rule: of the marks bright in both renders (at least 200), over 40% turn bluer when the sand colours turn blue. Marks bright in only one render are left out because ascii picks dimmer glyphs for a darker palette: counting glyphs that went out let an ascii shader with fixed orange glyphs pass at 91% in review.
- deco: fixed gold fans on a fixed dark ground; only dissolved-window grains fill the fans with their own colour, theme grains never take a theme colour. Reported as `n/a: style does not use the sand palette`, not as a pass.
- psychedelic: fixed saturated band colours; only dissolved-window grains turn the hue, theme grains never take a theme colour. Reported as n/a for the same reason.
- An n/a style is still rendered with both themes: if its strip changes, the check fails and asks for a rule, so the n/a claim cannot go stale.

## Visitors and tooling (2026-11-29)

- 2026-11-29: The elephant stops pulling sand once it has eaten what it was fed (it used to keep sucking until the spot ran dry, 45-54k grains for a 30k feed). Why: `ctl feed N` and the grain cap mean "eat N"; visits are now shorter (about 18 s instead of 26-32 s in the validate scene). Undo: revert "Elephant: stop eating once it has had what it was fed".
- 2026-11-29: The validate elephant check counts grains on the grid (ate within 10% of the feed, over half of it window-coloured) instead of requiring the blue pixels to halve. Why: blue is only the third of the coloured heap that ends up under the elephant's body; with correct eating that rule failed 11 of 40 runs at a 0.42-0.56 ratio. Undo: revert "validate: judge the elephant by the grains it eats".
- 2026-11-29: `check.sh` fails on clippy errors but not clippy warnings, and on any compiler warning. Why: matches CI; the tree still has 30-odd clippy warnings. Undo: edit the clippy line in check.sh.
