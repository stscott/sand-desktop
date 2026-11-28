# sand-desktop

An animated falling-sand layer for Hyprland (Omarchy). It draws above the wallpaper and below
every window: sand settles into a rolling dune, rests on window tops, heaps against window
sides, gets shoved aside when a window opens over it, and falls when a window closes. With draw
mode on you can carve grooves into it with the mouse.

It is a standalone Wayland client (Rust, wgpu on Vulkan, smithay-client-toolkit), so if it
misbehaves only this process dies. It never runs inside omarchy-shell.

## How it works

- One `zwlr_layer_shell_v1` surface per output on the **Bottom** layer, anchored on all edges,
  exclusive zone -1, no keyboard, empty input region unless draw mode is on.
- The simulation runs on the GPU in a WGSL compute shader: a cellular automaton on a grid of
  `cell_px`-sized cells using the Margolus neighbourhood (2x2 blocks, offsets cycling every
  pass), so every block only writes its own cells and grains are never lost or duplicated.
  Each step is 4 passes; at most 60 steps/s.
- Angle of repose: grains slide diagonally only when the drop is deep enough (see `repose`).
  Grains along a carved groove are "packed" (pressed damp sand): they hold while they have
  sideways support, so grooves keep their shape.
- Windows on the monitor's active (and visible special) workspace become walls. Their rects
  come from Hyprland IPC (`j/monitors`, `j/clients`), re-queried after window events on
  `.socket2.sock` and then at 2 Hz while geometry keeps changing (there is no resize event).
- Edits that need exact bookkeeping (new window rects, carving) read the grid back
  asynchronously, are applied on the CPU (sand under a new window is pushed out of its nearest
  side or burst upward, never deleted), and are uploaded again.
- Idle is idle: a movement counter (atomic in the compute pass) is read back asynchronously;
  after `settle_steps` motionless steps the program stops dispatching and stops requesting
  frame callbacks, and sleeps in `poll()` until a window event, ctl command, draw input or
  theme change.
- Fullscreen: when the active workspace has a fullscreen (or maximised) window the layer
  renders one transparent frame and stops completely until it ends.
- Colours come from `~/.local/state/omarchy/current/theme/colors.toml` (brown, orange, yellow,
  accent), watched with inotify, so theme switches re-tint the sand.

## Control

```
sand-desktop ctl draw on|off|toggle   # mouse carving; off by default
sand-desktop ctl carve X1 Y1 X2 Y2    # carve a groove (logical px, first output)
sand-desktop ctl status               # grid, state (active/idle/hidden), grains, steps
sand-desktop ctl quit
```

The control socket is `$XDG_RUNTIME_DIR/sand-desktop.sock`.

While draw mode is on the layer takes pointer input wherever no window covers the desktop:
left-drag carves a groove. That also means the stock desktop double-clicks (wallpaper picker,
theme switcher) don't reach `omarchy-background` until you switch draw mode off again.

Suggested Hyprland keybind for the draw toggle (not installed; add it yourself if you want it,
for example in `~/.config/hypr/bindings.lua`):

```lua
o.bind("SUPER + ALT + D", "Toggle sand drawing", "sand-desktop ctl draw toggle")
```

## Config

`~/.config/sand-desktop/config.toml` (all keys optional; defaults shown):

| key | default | meaning |
| --- | --- | --- |
| `cell_px` | 4 | logical pixels per sand cell (4 gives 960x540 on 4K) |
| `density` | 0.07 | initial coverage: rolling dune plus a light dusting |
| `opacity` | 0.92 | layer opacity |
| `stroke_width` | 32.0 | carved groove width in logical px |
| `steps_per_sec` | 60 | simulation steps per second (capped at 60) |
| `accent_strength` | 0.15 | how strongly the theme accent tints some grains |
| `settle_steps` | 90 | motionless steps before going idle |
| `repose` | 2 | 1 = 45 degree slopes, 2 = rough mix of 45 and 63 degrees, 3 = steep 63 degrees |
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

- Programmatic window moves and interactive drags produce no Hyprland event; geometry is
  picked up on the next window event (focus, open, close, workspace) and then followed at 2 Hz.
- Sand is a side view under gravity: horizontal strokes are held up only by the packed groove
  walls, and big rim heaps can still slump back into a groove.
- A resize of the output regenerates the sand.
