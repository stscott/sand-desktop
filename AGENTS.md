# sand-desktop: notes for agents

A falling-sand layer for Hyprland/Omarchy: a standalone Wayland client in Rust (wgpu on
Vulkan, smithay-client-toolkit). Sand sits on top of windows (or behind them), forms dunes,
dissolved windows turn into sand of their own colours, ants dig, and visitors (elephant, pug,
cat, ostrich, beetle, anteater, camel, sandworm, rake robot) wander in. Public MIT repo
(`stscott/sand-desktop`); the README pitches it as an experiment in long-lived desktop
changes. README.md is the user documentation; keep it in step with user-visible changes.

## Run

- Build: `cargo build --release` (binary `target/release/sand-desktop`).
- Installed copy: `./install.sh` (systemd user service `sand-desktop.service`, plus an Omarchy
  bar widget); `sand-desktop on|off|toggle`; `sand-desktop ctl ...` talks to the running one.
- Offscreen renders without touching the screen: `sand-desktop debug-render --scenario NAME`
  (`dune`, `window-slide`, `dissolve`, `drop`, `stream`, `spike`, `elephant`, `ants`,
  `visit:cat,beetle`, `frametime:camel`; `--out PREFIX` for the PNGs). It reads the user's
  config: point `HOME` at a scratch dir with `.config/sand-desktop/config.toml` to pick a
  style (`visitor_style = "dali"`).

## Test

- `./check.sh`: clippy errors, a build with no warnings, unit tests, two offscreen validate
  checks. Run it before every commit.
- `sand-desktop validate`: every offscreen check (about 2 minutes). `--only SUBSTRING`,
  `--style STYLE`, `--sand-style STYLE`, `--out DIR`. `--live` draws on the real desktop and
  needs the service stopped; `--vision` asks the local ollama model about frames.
- Checks are judged from rendered frames and grid readbacks; each prints its measurements.
  The GPU sand sim races on purpose (atomics), so runs differ slightly: when touching a
  check, run it many times in parallel (`scripts/sweep.sh`) and look at the spread, not one
  result.

## Layout

- `src/main.rs`: the live app (outputs, Hyprland events, frame loop, ctl handling).
- `src/gpu.rs`: wgpu setup and the per-frame passes; `src/*.wgsl`: sim (`sim`, `hop`,
  `cells`, `suck`, `prep`) and drawing (`render.wgsl`, including every visitor style).
- `src/creatures/`: one `NAME.rs` (behaviour, rig) and `NAME.wgsl` (drawing) per visitor;
  `mod.rs` has the registry, `Zoo`, `Env`; `stylegeo.rs` per-style geometry.
- `src/sand/`: sand styles. `src/colony.rs`: ants. `src/grid.rs`: CPU grid helpers.
- `src/validate.rs`: the validate command; `src/debug.rs`: the offscreen rig and debug-render.
- `src/config.rs`: config file and defaults. `install.sh`, `contrib/`, `omarchy/`: packaging.

## Traps

- Multi-GPU machines: set `SAND_ADAPTER` (GPU name substring) for validate/debug-render so
  test renders run on a secondary GPU, not the one driving the display (and maybe a game).
  `check.sh` and `scripts/sweep.sh` pick a GPU with no connected display themselves when `nvidia-smi`
  lists one (`scripts/adapter.sh`).
- A GPU nearly full of other work (a local LLM) makes device creation fail with
  `request_device: ... OutOfMemory` (exit 101, no report). That is the machine, not a check:
  free memory or retry.
- Never start the service or `validate --live` while someone is using the desktop: both draw
  on the real desktop.
- Shaders are compiled at run time from `include_str!` sources: a WGSL error only shows when
  the style that uses it is drawn (`validate --style STYLE`), not at `cargo build`.
- CI (`.github/workflows/ci.yml`) runs build and tests on x86_64 and arm64 and clippy on
  x86_64 (errors fatal, warnings not), but no GPU checks: validate only runs locally.
- Frame times are only meaningful on a quiet machine: record the load average with them.

## Never commit

`target/`, `debug/` (scratch renders and sweep output), `validate-out/`, `screenshots/`, user
config or saved sand, model files, or captures of a real desktop.
