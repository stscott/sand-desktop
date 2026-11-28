# sand-desktop

An animated falling-sand layer for Hyprland (Omarchy). The sand sits **on top of windows**:
windows are slippery tilted glass, so sand that lands on one briefly covers it, then slides
toward the window's nearer side edge and pours off onto whatever is below. On the bare desktop
the sand forms wind-shaped dunes. Closing a window crumbles it into sand in the window's own
colours, which then mixes into the desert. With draw mode on you can carve grooves with the
mouse.

It is a standalone Wayland client (Rust, wgpu on Vulkan, smithay-client-toolkit), so if it
misbehaves only this process dies. It never runs inside omarchy-shell.

## How it works

- One `zwlr_layer_shell_v1` surface per output on the **Top** layer (above normal windows),
  anchored on all edges with exclusive zone 0, so it stays out of the bar's reserved strip.
  No keyboard; the input region is empty unless draw mode is on, so every click goes to the
  windows underneath.
- The simulation runs on the GPU in WGSL compute shaders on a grid of `cell_px`-sized cells,
  using the Margolus neighbourhood (2x2 blocks, offsets cycling every pass): every block only
  writes its own cells, so grains are never lost or duplicated. Each step is 6 passes, a
  wind pass and 3 avalanche-relaxation passes; at most 60 steps/s.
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
  downsamples it to grid resolution, closes the window, and releases its area as grains in
  the window's colours, crumbling from the edges inward over ~0.45 s, blown outward in a
  widening cloud (up to ~35% wider than the window) with a gust of wind. A grain's colour is
  part of its cell value, so it travels with the
  grain through every move. Windows closed any other way (app quit, the X button, a crash)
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

## Control

```
sand-desktop ctl draw on|off|toggle    # mouse carving; off by default
sand-desktop ctl carve X1 Y1 X2 Y2     # carve a groove (logical px, first output)
sand-desktop ctl pour X Y AMOUNT       # drop a heap of AMOUNT grains centred on X,Y
sand-desktop ctl dissolve ADDRESS|active  # crumble a window into sand, then close it (target required)
sand-desktop ctl status                # grid, state (active/idle/hidden), grains, steps
sand-desktop ctl quit
sand-desktop debug-render --scenario dune|window-slide|dissolve|stream|spike [--frames N] [--out PREFIX]
```

The control socket is `$XDG_RUNTIME_DIR/sand-desktop.sock`. The binary is also linked as
`~/.local/bin/sand-desktop`.

`debug-render` runs the same compute and render shaders offscreen at 3840x2160 (on the RTX
3080 Ti when present) with synthetic windows and writes PNG frames composited over a fake
desktop, for checking the look without touching the live screen.

While draw mode is on, the layer takes pointer input over the whole screen (it is on top of
the windows): left-drag carves a groove, and nothing else gets clicks until you switch draw
mode off again.

### Suggested keybinds (not installed; add them yourself)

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

Restart after editing: `systemctl --user restart sand-desktop`.

## Running

It runs as a systemd user service tied to the graphical session:

```
systemctl --user status sand-desktop
systemctl --user restart sand-desktop
systemctl --user disable --now sand-desktop   # stop it and keep it from starting again
journalctl --user -u sand-desktop             # log
```

Build: `cargo build --release` (binary at `target/release/sand-desktop`).

## Limitations

- Hyprland emits no event while a window is dragged or moved by a dispatcher. Tracking starts
  on the next window event (focus change, open, close, workspace, floating toggle) and then
  follows the window at ~30 Hz; dragging an already-focused window is picked up only after
  that next event. Reading the mouse button directly would need `/dev/input` access.
- Overlapping windows: the topmost floating window decides the glass tilt.
- A resize of the output regenerates the sand.
