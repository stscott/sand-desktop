# sand-desktop

An animated falling-sand layer for Hyprland, made for [Omarchy](https://omarchy.org). The sand
sits **on top of windows**: windows are slippery tilted glass, so sand that lands on one
briefly covers it, then slides toward the window's nearer side edge and pours off onto
whatever is below. On the bare desktop the sand forms wind-shaped dunes. Closing a window
crumbles it into sand in the window's own colours, which then mixes into the desert. Now and
then a visitor wanders in: an elephant that vacuums up heaps, a pug, a cat, an ostrich, a
dung beetle, an ant colony and its anteater, a camel, a sandworm, and a robot groundskeeper
that rakes the dunes flat. If you'd rather keep your windows clear, set `behind_windows = true`
(or run `sand-desktop ctl layer behind`) and the sand lives on the desktop behind them instead.

![Sand poured onto two windows slides off their sides and settles into dunes below](docs/over-windows.jpg)

![Close-up: sand sliding across a live terminal window and pouring off its side edges](docs/glass.jpg)

![Depth: the dunes on the desktop floor sit in front of a window that reaches down into them, hiding its lower lines](docs/depth.jpg)

![A painting in a window crumbling into sand of its own colours and pouring into a heap](docs/dissolve.jpg)

![Visitors: the sandworm and a pug](docs/visitors.jpg)

It is a standalone Wayland client (Rust, wgpu on Vulkan, smithay-client-toolkit), so if it
misbehaves only this process dies. It never runs inside omarchy-shell; the optional Omarchy
bar widget is just an on/off switch for it.

## Why it exists

Things that live on the desktop have a long history: [xsnow](https://sourceforge.net/projects/xsnow)
and XPenguins on X11, and today [Snowhush](https://github.com/mbezruchko/Snowhush),
[LayerSnow](https://github.com/flipkips/desktop-snow-overlay), [Toplings](https://toplings.com/en)
and many others, where snow settles on your windows or creatures walk along them. sand-desktop
asks a narrower question: what happens if that layer is a persistent, conserved world, a
falling-sand simulation where closed windows become sand that stays and visitors change the
terrain, and can it live there all the time without getting in your way? For that it has to:

- **persist**: the dunes and the ant colony are saved and restored across restarts and
  logins, so the desert you come back to is the one you left;
- **cost nothing at rest**: once the sand settles it stops computing and stops drawing, and
  it is guaranteed to settle;
- **react to the desktop**: sand slides off windows as you move them, closed windows crumble
  into sand in their own colours, and the colours follow the theme;
- **get out of the way**: it never takes clicks unless asked, and it goes quiet in
  fullscreen, while a game or GPU-heavy job runs, and while the screen is locked or off.

Once that worked, there was room for things that live there: ants that dig a colony in sand
left alone, and visitors that wander in now and then.

## Sand art

Because a dissolved window becomes grains in its own colours, and every grain keeps its
colour as it moves, you can build layered sand art: open pictures one after another in the
same spot and close each with `sand-desktop ctl dissolve`. Each one pours onto the heap and
avalanches down its slopes as a new stratum.

![Sunflowers open in a window, crumbling into yellow sand, and the finished layered heap](docs/sand-art-steps.jpg)

![A heap of five strata, each one a dissolved painting](docs/sand-art.jpg)

The layers, bottom to top, are public-domain paintings from Wikimedia Commons: Turner's *The
Fighting Temeraire*, Van Gogh's *The Starry Night* and *Sunflowers*, Monet's *Water Lilies*
(1906), and Hokusai's *The Great Wave off Kanagawa*.

## Styles

Visitors and sand can each be drawn in a different style, and the two settings are
independent: pixel-art visitors on painted sand is fine. Styles only change the look; the
sand keeps its real colours underneath, switching back restores the normal look exactly, and
settled sand still stops being drawn. `mono`, `term`, `crt`, `blueprint` and `woodcut` take
their colours from the Omarchy theme and follow it when it changes; `deco` and `psychedelic`
sand use their own fixed colours whatever the theme.

```
sand-desktop ctl visitors STYLE|toggle   # toggle steps to the next style
sand-desktop ctl sand STYLE|toggle
```

```toml
# ~/.config/sand-desktop/config.toml (ctl changes are kept across restarts too)
visitor_style = "smooth"  # smooth pixel ascii mono term cutout comic crt blueprint woodcut clay sand
                          # constellation deco monet vangogh dali psychedelic mosaic marble
sand_style = "normal"     # normal pixel term mono ascii crt blueprint woodcut comic cutout clay
                          # constellation deco monet vangogh dali psychedelic mosaic marble
```

![The camel drawn in each visitor style, plus the dali elephant on stilt legs](docs/styles-visitors.jpg)

![The same settled dune and dissolved-window grains drawn in each sand style](docs/styles-sand.jpg)

| family | style | looks like |
| --- | --- | --- |
| default | `smooth` / `normal` | soft shaded drawing and lit, speckled sand |
| pixel | `pixel` | chunky pixel art with hard edges and a dark outline |
| | `mono` | 1-bit pixel art in the theme's foreground and background, dithered |
| | `term` | pixel art in the theme's 16 terminal colours |
| | `crt` | an old handheld screen: four accent shades, dot grid, scanlines |
| | `mosaic` | small stone tiles with dark mortar; the sand gets a Greek-key border |
| line | `ascii` | text characters in the grain or visitor colours |
| | `blueprint` | thin glowing accent lines over a faint fill |
| | `constellation` | stars joined by thin lines; the sand is a star field |
| print and paper | `comic` | flat colour, halftone dots, black ink outline |
| | `woodcut` | a two-ink print with carved hatching |
| | `cutout` | torn construction paper with small drop shadows |
| | `deco` | Art Deco poster: gold outlines, fans and chevrons |
| | `psychedelic` | a 1960s poster: swirling bands of saturated colour |
| painting | `monet` | short Impressionist brush dabs |
| | `vangogh` | thick swirling impasto strokes |
| | `dali` | smooth surrealist light with long hard shadows; visitors get long thin legs |
| sculpted | `clay` | lumpy matte modelling clay |
| | `marble` | polished veined marble |
| | `sand` (visitors only) | visitors sculpted from the dune sand itself |

- `cutout` steps visitor poses at 16 frames per second, and `clay`, `monet` and `vangogh` at
  12, for a stop-motion feel. `visitor_fps` sets one rate for every style but `smooth` (0 =
  these defaults, every other style every frame).
- `mono`, `crt`, `blueprint`, `psychedelic` and `mosaic` sand draw every grain from a few
  fixed colours, so dissolved windows lose their own colours while one of them is active
  (they come back when you switch).
- In `dali` the elephant walks on towering stilt legs. Its shape is chosen when it arrives,
  so after switching it applies from its next visit.
- The heavier styles cost real GPU time. Measured on an Apple M1 Max (Asahi Mesa Vulkan) at
  3456x2234, where a 120 Hz frame has 8.3 ms: the default styles take 0.7 ms to redraw
  settled sand and 2.5 ms while it moves; `vangogh` sand takes 8.4 ms settled and 15.5 ms
  moving; a visitor drawn in the `dali`, `vangogh` or `blueprint` style takes 19.7, 14.9 and
  11.3 ms a frame (`psychedelic`, `mosaic` and `constellation` 8.4-9.7 ms, `smooth` 1.6 ms).
  Those are wall-clock times with the GPU waited on every frame, so they somewhat overstate
  the live cost. Settled sand is not redrawn, so the cost only applies while something moves.
- `dali` is the most expensive visitor style. Timed offscreen on an RTX 3080 Ti (a second GPU
  in the same machine) at 3840x2134, drawing one visitor takes about 2-3 ms of a frame (camel
  2.55 ms, elephant 2.94 ms, ostrich 1.79 ms) against about 0.05 ms in `smooth`; the whole
  frame with the Dali elephant is 3.3 ms, inside the 8.3 ms of a 120 Hz frame.

More detail per sand style is in [Sand styles](#sand-styles) under Config.

## Status: an experiment, lightly tested

It was also a test of how quickly this could be built with AI: it was written in about a day,
almost entirely by an AI coding agent working from prompts and feedback. It has been run on
exactly one machine: Omarchy (Arch, Hyprland) with an NVIDIA RTX 4090 at 4K, 120 Hz, a
single monitor. The offscreen checks (`sand-desktop validate`, not `--live`) also pass on an
Apple M1 Max (Arch Linux ARM, aarch64, Mesa's Asahi Vulkan driver), but the live layer has not
been run there. It has not been tried on AMD or Intel GPUs, multiple monitors, fractional
scaling, or any other distro or compositor. Expect rough edges. By default it draws over your
windows (with no input unless you turn draw mode on); `behind_windows = true` keeps it under
them, and `sand-desktop off` turns it off.

Issues and pull requests are welcome; there is no roadmap or promise of maintenance.

## Requirements

- **Hyprland**: it uses Hyprland IPC for window geometry and the `hyprland_toplevel_export_v1`
  protocol to capture a window before it crumbles. The example keybinds below use Hyprland's
  Lua config syntax, as on current Omarchy.
- A Vulkan GPU and driver that wgpu accepts: `vulkaninfo --summary` (from `vulkan-tools`)
  should list your GPU. wgpu hides drivers that report no Vulkan conformance, such as
  development Mesa builds (`conformanceVersion = 0.0.0.0` in that output); set
  `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1` to use one anyway (see
  [Troubleshooting](#troubleshooting)).
- Rust (`cargo`, edition 2024) to build it.
- Optional: Omarchy (sand colours follow the current theme; otherwise built-in sand colours
  are used), an NVIDIA GPU (NVML is used to stay quiet while the GPU is busy; with other
  GPUs only games are detected, see the quiet rule), `foot` and `jq` for `demo.sh`.

## Install

```sh
git clone https://github.com/stscott/sand-desktop
cd sand-desktop
./install.sh
```

`install.sh` builds a release binary, copies it to `~/.local/bin/sand-desktop`, installs the
systemd user service `sand-desktop.service` (tied to the graphical session) and turns it on.
On Omarchy it also adds the **Sand Desktop** bar widget. Options: `--no-start` (install
but leave it off), `--link` (symlink the binary and widget to the checkout instead of
copying, for hacking on it), `--uninstall` (removes everything it added; your config and
saved sand are kept). After a `git pull`, run `./install.sh` again to rebuild.

## Turning it on and off

```sh
sand-desktop off      # stop it and keep it off across logins (saves the sand first)
sand-desktop on       # start it and start it at every login
sand-desktop toggle
```

These are `systemctl --user enable --now` / `disable --now sand-desktop.service`. On Omarchy,
click the bar widget (a grain icon, dimmed when off) to toggle; right-click it to summon a
random visitor. If the widget isn't on your bar: `omarchy plugin enable stscott.sand-desktop`.
A keybind works too:

```lua
o.bind("SUPER + CTRL + ALT + S", "Toggle sand desktop", "sand-desktop toggle")
```

Try `./demo.sh` in a terminal for a guided tour of every trick.

## How it works

- One `zwlr_layer_shell_v1` surface per output on the **Top** layer (above normal windows;
  the **Bottom** layer, under them and above the wallpaper, with `behind_windows`),
  anchored on all edges with exclusive zone 0, so it stays out of the bar's reserved strip.
  No keyboard; the input region is empty unless draw mode is on, so every click goes to the
  windows underneath.
- The simulation runs on the GPU in WGSL compute shaders on a grid of `cell_px`-sized cells,
  using the Margolus neighbourhood (2x2 blocks, offsets cycling every pass): every block only
  writes its own cells, so grains are never lost or duplicated. Each step is 18 passes (every
  third runs the full rules, the others only let airborne grains fall), a wind pass and 3
  avalanche-relaxation passes; at most 60 steps/s.
- **Gravity:** each grain carries a fall speed in its cell value. A released grain starts
  slowly and accelerates to about 2200 px/s (at `cell_px = 2`) over ~0.45 s, reaching full
  speed after falling about 450 px; landing resets it. A grain held up by a falling one takes
  on its speed, so a clump falls as a body and stretches into streaks instead of hanging in the
  air. `debug-render --scenario drop` prints the fall curve.
- **Desktop sand:** grains slide diagonally (probabilistically) off 2-cell drops, loose
  grains creep sideways over 1-cell steps, and falling streams fan out a little.
  **Avalanches:** each relaxation pass measures every column's resting pile (the contiguous
  run from the floor up) and, where the pile is steeper than the angle of repose
  (`repose_deg`, default 32 degrees, varied slightly per column so slopes settle rough rather
  than as straight cones) over the next 12 columns, moves a slab of up to 24 top grains
  down-slope onto the lower pile. That is what keeps piles fed by a pouring stream, or a
  dissolved window, from growing into spikes: a 20-cell-wide, 700-cell-tall test column
  collapses to about 35 degrees in 3 s and stops. Wind (saltation): exposed surface grains on
  the windward side occasionally hop a few cells downwind, which builds asymmetric dunes. These
  passes move grains beyond a 2x2 block and claim the landing cell with an atomic
  compare-exchange, so they are still conservative. Wind only blows for `wind_steps` steps
  after an event and decays to zero.
- **Windows:** cells inside a window rect are glass tilted toward the window's nearer side
  edge (and slightly down). Grains on glass never rest: they slide sideways, slip down when
  blocked, pour off the side edges with some outward momentum, and fall onto the desktop, a
  lower window or the dunes. A heap that grows up into a window from below rests like a heap.
  Window rects come from Hyprland IPC (`j/monitors`, `j/clients`); after any window event the
  geometry is polled at ~30 Hz until it has been stable for 500 ms, so the glass follows a
  window smoothly while it moves. Rect changes are a small upload; no grid edits are needed.
- **Dissolving windows:** `sand-desktop ctl dissolve` captures the window alone with
  Hyprland's `hyprland_toplevel_export_v1` protocol (our own layer is not in the capture),
  downsamples it to grid resolution and closes the window. The layer keeps drawing the
  captured image where the window was and crumbles it from the bottom up in clumps over
  ~0.9 s: each pixel is replaced, in the same frame, by a grain of its colour in the same
  place (a `dissolve_density` share of the pixels; the rest just vanish), so the picture visibly
  turns into sand and pours down as a curtain. A grain's colour is part of its cell value, so
  it travels with the grain through every move. Windows closed any other way (app quit, the X button, a crash)
  crumble from a snapshot taken when they last lost focus (at most one per window per 2.5 s,
  only on focus-change events, never on a timer), or in the theme's background colour if there
  is no snapshot. The total is capped at `max_grains`: near the cap a dissolve uses a sparser
  sample and old palette grains make room.
- **Rendering:** a compute pass blurs occupancy at grid resolution; the fragment shader uses
  it for a soft surface (smoothed edges, normals lit from the top-left, a brighter rim on
  exposed grains, darker deeper down) plus per-grain colour and sub-cell speckle. Grains over
  windows use `window_opacity`.
- **Idle is idle:** a movement counter (atomic in the compute pass) is read back
  asynchronously; once nothing has moved for `settle_steps` steps and the wind has died down,
  it stops dispatching and stops requesting frame callbacks, and sleeps in `poll()` until a
  window event, ctl command, draw input or theme change. **Settle guarantee:** if motion goes
  on for more than `max_active_secs` (default 15) after the last event, friction ramps up over
  5 s, damping every sideways move, and the field is then declared at rest, so idle is always
  reached.
- **Fullscreen:** when the active workspace has a fullscreen (or maximised) window the layer
  renders one transparent frame and stops completely until it ends.
- **Theme:** palette grains are tinted from `~/.local/state/omarchy/current/theme/colors.toml`
  (brown, orange, yellow, accent), watched with inotify; window-coloured grains keep their
  colours.
- **The elephant:** when the total passes `max_grains` (or on `ctl feed`), a small SDF-drawn
  elephant walks in from the nearer screen edge, lowers its trunk onto the biggest heap
  (window-coloured sand first), vacuums it up in a visible stream (a GPU suck pass removes
  the grains and turns them into particles flying into the trunk tip), curls the trunk, shoots
  the load into its mouth, chews, and walks off. It eats what it was fed (the `ctl feed`
  amount, or enough to bring the total back below `max_grains`) and then stops pulling, so
  visits are short: about 18 s in the validation scene, where it used to keep eating until
  the spot ran dry and stayed 26-32 s. `feed all` takes several visits.
- **Ants:** after `ants_after_mins` of undisturbed sand (or `ctl ants spawn`), a few ants walk
  in, found a colony in the deepest sand and dig: a slanted shaft, branches and chambers,
  carrying one grain at a time up to a gentle cone-shaped mound a little way from the entrance;
  more ants arrive as it grows, up to `ants_max` (`ctl ants grow N` adds N now). Tunnel walls
  are packed two cells thick and the shaft mouth has a packed rim. The ant
  world is CPU-side; each ant tick applies its take/put operations on the GPU and reads back
  only the colony's region, so no simulation steps run while they dig, and only those frames
  are re-rendered (`ants_fps`, default 10). They work `ants_awake_secs`, then sleep
  `ants_sleep_secs` with no ticks at all. A pour, an elephant visit or a window over the
  colony collapses the tunnels; the ants burrow out and re-dig from the new surface. Ants run
  from the trunk (and can be sucked up). The anteater (a surprise visitor that only comes to a
  colony of 8 or more) wakes them, eats some, and the rest flee out across the open sand and
  come back once it has gone. They stop in fullscreen, while the screen is locked
  or off (no frame callbacks), and while a window covers the colony.
- **Surprise visitors** (`src/creatures/`): one file per creature plus its SDF drawing in
  `<name>.wgsl`, listed in `creatures/mod.rs` `REGISTRY`. Each comes at random
  (`<name>_visits_per_hour`, Poisson, at least a minute apart) when the sand has been idle a
  minute, there is sand to eat, nobody else (incl. the elephant) is on screen, the screen is
  not locked or off, and the quiet rule allows; `ctl visit <name>` summons one any time
  (except in fullscreen). The visitors: `elephant`, `pug`, `cat`, `ostrich`, `beetle`,
  `anteater`, `camel`, `sandworm` and `rake` (the robot groundskeeper). **The pug** trots
  in, sniffs (dust puffs), digs (sand flies back
  between its legs and lands behind it), licks up about `pug_appetite` grains, sneezes about
  a tenth of them back out of its nose, maybe does a zoomie, and trots off. While a visitor
  that can be petted is on screen, the layer's input region is its tight bounding box
  (updated as it moves; empty again when it leaves), with a hand cursor: a click pets it
  (^^ eyes, fast wag, tongue out, hearts in the theme accent, a wiggle); holding or three
  quick pets give a belly-up roll. Status shows the pet count.
- **Quiet rule:** no spontaneous activity (surprise visits, the automatic elephant, ants
  waking) while a game or a GPU-heavy process runs: a Proton/Wine `*.exe` that is not a
  launcher or Wine service (Battle.net alone does not count), a native Steam game
  (SteamAppId), gamescope, a `game_process_patterns` match, a GPU above `gpu_busy_pct` for two
  samples 1 s apart (NVML, sampled only while we are idle), or another process using more than
  `gpu_busy_mem_mb` of VRAM for compute. The two GPU tests need NVML, so they only see NVIDIA
  GPUs: on AMD, Intel or Apple GPUs (or without the NVIDIA driver) the log says `NVML
  unavailable (...); game detection by process only`, and only the game tests apply. Checked
  on a worker thread only before a spawn or wake and about every 30 s while ants are
  scheduled. If a game starts while a visitor is on
  screen it hurries off and the ants go to sleep. Manual ctl commands still work.
  `ctl status` shows `quiet: game Overwatch.exe` / `quiet: gpu 0 at 78%` / `quiet: compute
  pid 1234 6.0GB` / `quiet: no`.
- **Persistence:** on exit (SIGTERM/SIGINT/`ctl quit`) and every 5 minutes while something
  changed, the grid and colony are saved to `~/.local/state/sand-desktop/`
  (`OUTPUT-WxH.grid`, `OUTPUT-WxH.colony.json`, atomic writes). They are restored only when
  the output name and grid size match; otherwise fresh dunes are generated.

## Control

```
sand-desktop on|off|toggle             # start/stop the service (persists across logins)
sand-desktop ctl draw on|off|toggle    # mouse carving; off by default
sand-desktop ctl layer front|behind|toggle  # sand over windows (front) or behind them, until restart
sand-desktop ctl carve X1 Y1 X2 Y2     # carve a groove (logical px, first output)
sand-desktop ctl pour X Y AMOUNT       # drop a heap of AMOUNT grains centred on X,Y
sand-desktop ctl dissolve ADDRESS|active  # crumble a window into sand, then close it (target required)
sand-desktop ctl feed [AMOUNT|all]     # call the elephant to eat AMOUNT grains (default all)
sand-desktop ctl visit NAME            # summon a visitor (pug, elephant, sandworm, ...)
sand-desktop ctl pug                   # same as visit pug
sand-desktop ctl pet                   # pet the visitor on screen (same as a click on it)
sand-desktop ctl visitors smooth|pixel|ascii|mono|term|cutout|comic|crt|blueprint|woodcut|clay|sand|constellation|deco|monet|vangogh|dali|psychedelic|mosaic|marble|toggle  # how visitors are drawn; toggle cycles (kept across restarts)
sand-desktop ctl ants on|off|spawn     # enable/pause the ants (kept across restarts); spawn founds a colony now or adds 3 ants
sand-desktop ctl ants grow N           # add N ants to the colony now (and wake it)
sand-desktop ctl sand STYLE|toggle     # how the sand is drawn (see sand_style); toggle cycles (kept across restarts)
sand-desktop ctl status                # grid, state (active/idle/hidden), grains, steps, elephant, ants
sand-desktop ctl quit
sand-desktop debug-render --scenario dune|window-slide|dissolve|drop|stream|spike|elephant|ants|visit:NAME|frametime:NAME [--frames N] [--out PREFIX]
```

The control socket is `$XDG_RUNTIME_DIR/sand-desktop.sock`.

`debug-render` runs the same compute and render shaders offscreen at 3840x2134 with synthetic
windows and writes PNG frames composited over a fake desktop, for checking the look without
touching the live screen (`SAND_ADAPTER=<GPU name substring>` picks the GPU, e.g. to keep it
off the one driving the display). `ants` runs a colony at
accelerated time (`--frames` ant ticks, default 9000 = 15 min) and then collapses it with a
pour and lets the ants dig out. `visit:NAME` (or `visit:a,b` for several in turn) pours a heap
and runs the visit. `frametime:NAME` measures what drawing one visitor costs in the configured
`visitor_style`: it freezes the visit `SAND_FRAMETIME_AT` seconds in (default 6) and times
`--frames` renders (default 400) with and without the visitor, printing the medians and the
difference. Environment knobs: `SAND_FPS` (creature frame rate, default 60; live runs at
the display rate, so `SAND_FPS=120` checks frame-rate independence; the sim still steps at
`steps_per_sec`), `SAND_SNAP_EVERY` (frames between snapshots), `SAND_HEAP_X` (heaps to pour,
`x[:grains],...` in px), `SAND_POUR_AT` (`secs:x[:grains]`, a pour during the visit). The
surface height profile and its roughness are written before and after a visit.

While draw mode is on, the layer takes pointer input over the whole screen (it is on top of
the windows): left-drag carves a groove, and nothing else gets clicks until you switch draw
mode off again.

### Suggested keybinds (not installed; add them to `~/.config/hypr/bindings.lua`)

Omarchy's close binding is `o.bind("SUPER + W", "Close window", hl.dsp.window.close())`
(`/usr/share/omarchy/default/hypr/bindings/tiling.lua`). To make it crumble windows into
sand instead, put this in `~/.config/hypr/bindings.lua`:

```lua
o.bind("SUPER + W", "Close window (dissolve into sand)", "sand-desktop ctl dissolve active || hyprctl dispatch 'hl.dsp.window.close()'")
```

(The fallback closes the window normally if sand-desktop isn't running.)

Draw toggle:

```lua
o.bind("SUPER + ALT + D", "Toggle sand drawing", "sand-desktop ctl draw toggle")
```

## Config

`~/.config/sand-desktop/config.toml` (all keys optional; defaults shown):

| key | default | meaning |
| --- | --- | --- |
| `cell_px` | 2 | logical pixels per sand cell (2 gives 1920x1080 on 4K) |
| `density` | 0.07 | initial coverage: dunes plus a light dusting |
| `opacity` | 0.92 | opacity of sand over the desktop |
| `window_opacity` | 0.85 | opacity of sand over windows |
| `window_slip` | 1.0 | how freely sand slides off windows (0.05..1; 1 clears a window in ~1-3 s) |
| `behind_windows` | false | draw the sand behind windows instead of over them; windows are then not glass and sand falls past them |
| `stroke_width` | 32.0 | carved groove width in logical px |
| `steps_per_sec` | 60 | simulation steps per second (capped at 60) |
| `accent_strength` | 0.15 | how strongly the theme accent tints some grains |
| `settle_steps` | 90 | motionless steps before going idle |
| `loose` | 0.55 | fraction of grains that creep over 1-cell steps |
| `repose_deg` | 32 | angle of repose enforced by the avalanche passes |
| `max_active_secs` | 15 | after this long without a new event, friction ramps up until everything rests |
| `wind` | 0.8 | wind strength during active phases; sign is the direction (+ blows right); 0 = off |
| `wind_steps` | 300 | steps the wind takes to die down after the last event |
| `max_grains` | 600000 | cap on the total number of grains |
| `dissolve_density` | 0.4 | fraction of a dissolving window's cells that become grains (1 = one per cell) |
| `adapter` | "" | GPU name substring to force an adapter; empty = first one that can present |
| `elephant_auto` | true | call the elephant automatically when grains exceed `max_grains` |
| `elephant_speed` | 440 | elephant walking speed, px/s |
| `elephant_scale` | 1.0 | elephant size |
| `trunk_reach_px` | 36 | the elephant pulls only grains this close to its trunk opening |
| `pug_scale` | 1.0 | pug size (about 190 px tall at 1.0) |
| `pug_appetite` | 5000 | grains a pug eats per visit |
| `<name>_visits_per_hour` | per visitor | surprise visits per hour (defaults: cat, beetle, ostrich 6; camel 4; anteater 3; sandworm, rake 2; pug, elephant 0) |
| `<name>_scale` | 1.0 | size of each visitor (e.g. `camel_scale`) |
| `visitor_style` | "smooth" | `"pixel"` draws every visitor as pixel art on the sand grid: flat shading bands, hard edges, a one-block dark outline. `"ascii"` draws them as terminal text art: one glyph per character cell in the visitor's colours on a dimmed cell, denser glyphs for brighter parts, `_ - \| / \` along the edges, `o` for eyes. `"mono"` is 1-bit pixel art in the theme's foreground and background: solid outline, dithered shading. `"term"` is the pixel art in the theme's 16 terminal colours: every block takes the closest one (keeping light parts lighter than dark ones), the outline the darkest; it follows theme changes. `"cutout"` draws them at full resolution as construction-paper cutouts: flat slightly faded paper colours with a faint fibre grain, scissor-cut edges, small drop shadows under the pieces, big white oval eyes with dot pupils, stop-motion poses at 16 fps. `"comic"` draws them at full resolution as a printed comic book: a bold black ink outline (heavier on the shadow side), thin ink lines between parts, flat saturated colours shaded with halftone dots, solid black deep shadows, slightly off-register colour, white eyes with bold pupils and a highlight; HONK gets comic lettering on a yellow burst. `"crt"` is the pixel art seen on an old handheld screen: four shades of the theme accent, an LCD grid and scanlines, a soft glow. `"blueprint"` draws them as thin glowing lines in the theme accent along their outline and part boundaries, over a faint tint. `"woodcut"` is a two-ink print on paper: a bold outline, an accent tone block and carved hatching that wraps round the form. `"clay"` is claymation: lumpy plasticine lit by one studio light, glossy ball eyes, poses stepping at 12 fps. `"sand"` sculpts them from the dune sand: the sand's own grains shaded in bands of light, a darker damp edge, features carved in or packed. `"mosaic"` lays them in small stone tesserae with dark mortar: rows of tiles following the outline (the outer row darker), the rest on a grid matching the mosaic sand, colours snapped to natural stones (cream, ochre, terracotta, umber, slate, olive, black, white), eyes as a dark tile on white. `"marble"` carves them as polished marble statues: white-cream stone with soft grey and warm veins that stay put on the body, smooth sculptural light and shade from their own drawing, a polished highlight, darker creases between parts, blank statue eyes with a drilled pupil. `"constellation"` draws them as a star-atlas plate: stars at their joints (eyes brightest, a slow twinkle), thin lines joining them along the skeleton, a very faint outline and tint of the animal behind; dust becomes tiny star sparkles and hearts outlined glyphs. `"deco"` is an Art Deco poster: a bold gold outline in a black keyline, colours mapped to black, bronze, gold, teal and cream, shading replaced by ornament fixed to the body (stepped lines, chevrons, arcs and sunburst rays from the head), almond eyes in a gold ring. `"monet"` paints them in short Impressionist brush dabs with no outline: broken colour (violet-blue shadows, warm lights), edges melting into the background, a faint canvas weave, poses stepping at 12 fps. `"vangogh"` paints them in long thick impasto strokes swirling round the body, a Prussian-blue contour, chrome-yellow lights and ultramarine shadows, poses stepping at 12 fps. `"dali"` is a surrealist dreamscape: legs drawn long and thin, a long hard shadow thrown across the sand by a low sun from the left, smooth polished shading in warm ochre light and cool blue shade with no outline and inner lines softened; the elephant becomes a lean, weightless creature on towering crane-fly legs with a long thin trunk, carrying a saddle cloth and a floating stone monument (from its next visit after switching). `"psychedelic"` is a 1960s poster / liquid light show: saturated rainbow bands in complementary pairs that follow the form and flow slowly outward while a visitor is on screen, a gently wavy outline with a thick double outline in complementary colours and two faint echoes, spiral eyes, rainbow sparks; no flashing. `ctl visitors` switches it live |
| `visitor_pixel` | 2 | pixel, mono, term, crt and sand style block size, in sand cells; mosaic tiles are 1.5 blocks across; ascii character cells are 3 blocks wide and 6 tall; comic halftone dots are spaced 1.25 blocks apart |
| `visitor_fps` | 0 | every style but smooth: step visitor poses at this rate for a sprite feel (e.g. 12; 0 = every frame, except cutout, which steps at 16, and clay, monet and vangogh, at 12); the sand keeps running smoothly |
| `game_process_patterns` | [] | extra process names that count as games (quiet rule) |
| `gpu_busy_pct` | 40 | a GPU above this for two samples 1 s apart means quiet |
| `gpu_busy_mem_mb` | 2000 | another compute process using this much VRAM means quiet |
| `sand_style` | "normal" | how the sand itself is drawn; only the look changes, grains keep their colours and switching back restores the normal look exactly. `ctl sand` switches it live. Styles: see the table below |
| `sand_pixel` | 3 | block size of the blocky sand styles, in sand cells |
| `ants` | true | ants arrive on their own |
| `ants_after_mins` | 10 | minutes of undisturbed sand before they arrive |
| `ants_max` | 40 | most ants in a colony |
| `ants_fps` | 8 | ant ticks (and re-renders of the colony's own sub-surface) per second while awake |
| `ants_awake_secs` | 60 | ants work this long... |
| `ants_sleep_secs` | 240 | ...then sleep this long (0 = never sleep) |
| `ant_scale` | 1.0 | ant size (about 16 px long at 1.0) |

Restart after editing: `systemctl --user restart sand-desktop`.

### Sand styles

`sand_style` (or `ctl sand STYLE`) changes only how the sand is drawn. Settled sand still
stops being redrawn, and switching back to `normal` gives exactly the normal look again.

| style | look | dissolved windows and coloured layers |
|---|---|---|
| `normal` | soft lit sand with grain speckle (the default) | keep their colours |
| `pixel` | flat blocks `sand_pixel` cells wide in one sand tone with a few lighter and darker blocks, three flat light bands, a stepped dune edge with a one-block dark surface line | keep their colours, one grain per block |
| `term` | the theme's 16 terminal colours: every cell snapped to the nearest one (bright twin where lit, normal twin in shade); terminal black is skipped | snapped to the nearest terminal colour (similar colours merge) |
| `mono` | 1-bit: the theme foreground on the background, a solid surface line and ordered-dither shading | flattened to the two colours (brightness only) |
| `ascii` | text: character cells (2 by 4 blocks) of `. : ~ ^ #` by brightness, `^ _ ~` along the surface, in the grain colours on dimmed cells; loose grains are small dots | keep their colours, one per character cell |
| `crt` | an old LCD: four shades of the theme accent in block dots, a thin dot grid and scanlines | flattened to the accent shades (brightness only) |
| `blueprint` | a glowing accent contour line along the surface over a faint fill, thin contours 10, 20 and 30 cells down | flattened to the accent |
| `woodcut` | two inks (dark brown on the theme yellow): a bold surface line and diagonal hatching that thickens and crosses in shade | tint the paper like a hand-coloured print |
| `comic` | flat colour, halftone dots in shadow and a black inked outline | keep their colours, flat |
| `cutout` | stacked torn paper: flat yellow, orange and brown bands by depth with torn edges and a small shadow under each layer | scraps of their own colour (the bands only use theme sand) |
| `clay` | soft, lumpy, matte modelling clay with a broad highlight along the top | keep their colours, smoothed flat |
| `constellation` | a still star field: tiny stars over a faint haze, denser and brighter toward the surface, a line of brighter stars along the dune edge; loose grains are single stars; fainter over windows | tint their stars and the haze |
| `deco` | Art Deco: overlapping gold fan motifs on a dark ground and a bold double gold line along the surface | fill the fans in their own colours |
| `monet` | Impressionist brush dabs: warm sand broken with violet-blue shadow strokes, bright warm highlights along the surface, level strokes like light on water, a faint canvas weave | vivid dabs of their colour |
| `vangogh` | thick impasto strokes following the slope and curling into swirls deeper in, ochre and gold with blue-violet shadows, a bright dashed yellow line along the surface | vivid strokes of their colour |
| `dali` | a smooth, flat-lit desert plain without grain: warm ochre at the surface deepening to umber below, a sharp bright horizon line along the top, long hard shadows thrown to the right by the dunes | smooth inlaid colour |
| `psychedelic` | a 1960s poster marbling: swirling paisley bands of saturated complementary colours through the sand, hue drifting with depth and position, a bright band along the surface; static | turn the bands' hue by their own colour, so they still stand apart |
| `mosaic` | a floor of stone tesserae `sand_pixel` cells across with dark mortar, on the same grid as mosaic visitors, under a border along the dune surface: a cream fillet over a dark Greek key three tiles deep | take the nearest natural stone |
| `marble` | a polished marble slab: cream stone with grey and warm veins running on through the whole body, a bright polished line along the surface, darker deeper in; loose grains are small marble chips | coloured stone inlay: their own hue, veined |

## Running

It runs as a systemd user service tied to the graphical session:

```
systemctl --user status sand-desktop
systemctl --user restart sand-desktop
journalctl --user -u sand-desktop             # log
```

Build by hand: `cargo build --release` (binary at `target/release/sand-desktop`).

### Troubleshooting

- **It does not start** (`journalctl --user -u sand-desktop` shows `cannot start: found no
  Vulkan GPU`, exit status 69): wgpu found no GPU it accepts. Check `vulkaninfo --summary`.
  If it lists your GPU with `conformanceVersion = 0.0.0.0` (a development driver, such as a
  Mesa git build), allow it for the service with `systemctl --user edit sand-desktop` and
  ```
  [Service]
  Environment=WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1
  ```
  then `systemctl --user restart sand-desktop` (or prefix a manual run with
  `WGPU_ALLOW_UNDERLYING_NONCOMPLIANT_ADAPTER=1`). The service does not restart on this
  error, and for any other crash it stops trying once it has been started 5 times within
  30 seconds (manual restarts count too); `systemctl --user reset-failed sand-desktop` lets
  it start again. Installs from before this rule pick up the new unit when `./install.sh` is
  run again.
- **Wrong GPU**: the log names the adapter it uses. `adapter` in the config (or
  `SAND_ADAPTER` for `validate`/`debug-render`) picks one by name; a name that matches no GPU
  is reported in the log along with the GPU it fell back to.

## Validation

`sand-desktop validate` checks every feature by looking at what it draws:

```
sand-desktop validate                  # offscreen checks (about 2 minutes)
sand-desktop validate --sand-style pixel  # draw the sand in another sand_style (default normal)
sand-desktop validate --live           # plus checks on the real desktop (about 2 more minutes)
sand-desktop validate --vision         # plus a local vision model's opinion on some frames
sand-desktop validate --only cat       # just the checks whose name contains "cat"
sand-desktop validate --style pixel    # draw the visitors in another style (default smooth)
```

- **Offscreen** (the real shaders on a fake desktop, with built-in defaults rather than your
  config): dunes form and settle to the angle of repose, a settled field stops changing, sand
  slides off a window, a dissolving window keeps its image and crumbles from the bottom into
  a heap of its own colours with nothing left hanging, falling sand accelerates, a tall column
  slumps, ants dig visible tunnels, palette grains follow the theme, saved sand comes back
  pixel-identical, and every visitor is drawn, changes the sand, can be petted (where it
  can), and leaves; the elephant eats what it was fed (within 10%), mostly window-coloured
  grains.
- **Live** (`--live`, needs Hyprland, `foot`, `mpv` and `grim`, and the service stopped:
  `sand-desktop off`): a second instance runs on a free workspace with visitors off. It checks
  that sand is drawn over a real window and slides off it, the dunes sit in front of a window
  that reaches into them, a settled screen stops changing, in behind mode sand passes behind
  the window and shows again when switched back, fullscreen hides the sand, and a real
  window dissolves from the bottom into a heap of its colours.
- **Vision** (`--vision`): asks a vision model in ollama yes/no questions about frames that
  pixel rules can't judge, such as whether each visitor reads as its animal or a dissolve
  looks like a picture breaking into sand. `SAND_VISION_MODEL` (default `gemma4-abl:12b`) and
  `SAND_VISION_URL` (default `http://localhost:11434`) pick the model.

Each check prints PASS or FAIL with its measurements (or N/A, with the reason, when it does not
apply to the style under test); frames and `report.md` go to
`validate-out/` (`--out DIR`). The exit status is 1 if anything failed. `SAND_ADAPTER` keeps
the offscreen renders on a given GPU. `SAND_THEME=/path/to/theme` (a directory holding a
`colors.toml`, such as one under `/usr/share/omarchy/themes/`) draws in that theme's colours
instead of the current one, here and in `debug-render`.

## Limitations

- Hyprland emits no event while a window is dragged or moved by a dispatcher. Tracking starts
  on the next window event (focus change, open, close, workspace, floating toggle) and then
  follows the window at ~30 Hz; dragging an already-focused window is picked up only after
  that next event. Reading the mouse button directly would need `/dev/input` access.
- Overlapping windows: the topmost floating window decides the glass tilt.
- A resize of the output regenerates the sand (saved state is only restored at the same size).
- Ants work on a snapshot of their region; while grains are actively falling there they may
  act on a slightly stale view for a frame (ops that no longer apply are rejected on the GPU).
- Only tested on one machine (see [Status](#status-an-experiment-lightly-tested)).

## Author

Steven Scott ([@stscott](https://github.com/stscott), also
[@tostart-pickagreatname](https://github.com/tostart-pickagreatname)).

## License

MIT, see [LICENSE](LICENSE). Dependencies are MIT/Apache-2.0/Zlib/ISC-style permissive,
except `wayland-protocols-hyprland` (generated Hyprland protocol bindings), which is
LGPL-3.0. This repository ships source only; if you distribute binaries, mind its terms.
