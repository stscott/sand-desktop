#!/usr/bin/env bash
# Build sand-desktop and install it as a systemd user service.
#   ./install.sh              build, install to ~/.local/bin, turn it on
#   ./install.sh --no-start   install but leave it off (turn on later: sand-desktop on)
#   ./install.sh --link       symlink the binary and plugin to this checkout instead of copying (for hacking on it)
#   ./install.sh --uninstall  turn it off and remove what install.sh added (keeps config and saved sand)
# On Omarchy it also adds the stscott.sand-desktop bar widget (an on/off switch).
set -euo pipefail

cd "$(dirname "$(readlink -f "$0")")"
BIN="$HOME/.local/bin/sand-desktop"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
PLUGIN_ID=stscott.sand-desktop
PLUGIN_DIR="$HOME/.config/omarchy/plugins/$PLUGIN_ID"

link=0 start=1 uninstall=0
for arg; do
  case $arg in
  --link) link=1 ;;
  --no-start) start=0 ;;
  --uninstall) uninstall=1 ;;
  -h | --help) sed -n '2,7s/^# \{0,1\}//p' "$0"; exit 0 ;;
  *) echo "install.sh: unknown option $arg (see --help)" >&2; exit 2 ;;
  esac
done

omarchy_present() { command -v omarchy >/dev/null && [[ -d $HOME/.config/omarchy ]]; }

if (( uninstall )); then
  systemctl --user disable --now sand-desktop.service 2>/dev/null || true
  rm -f "$UNIT_DIR/sand-desktop.service" "$BIN"
  systemctl --user daemon-reload
  if [[ -e $PLUGIN_DIR || -L $PLUGIN_DIR ]]; then
    omarchy plugin disable "$PLUGIN_ID" >/dev/null 2>&1 || true
    rm -rf "$PLUGIN_DIR"
    omarchy-shell shell rescanPlugins >/dev/null 2>&1 || true
  fi
  echo "sand-desktop removed. Config (~/.config/sand-desktop) and saved sand (~/.local/state/sand-desktop) are kept."
  exit 0
fi

[[ -n ${WAYLAND_DISPLAY:-} && -n ${HYPRLAND_INSTANCE_SIGNATURE:-} ]] ||
  echo "install.sh: warning: not running inside a Hyprland session; sand-desktop only works under Hyprland" >&2
command -v cargo >/dev/null || { echo "install.sh: cargo not found; install Rust first (e.g. sudo pacman -S rust)" >&2; exit 1; }

cargo build --release --locked

mkdir -p "$(dirname "$BIN")" "$UNIT_DIR"
if (( link )); then
  ln -sfn "$PWD/target/release/sand-desktop" "$BIN"
else
  rm -f "$BIN"
  install -m755 target/release/sand-desktop "$BIN"
fi
install -m644 contrib/sand-desktop.service "$UNIT_DIR/sand-desktop.service"
systemctl --user daemon-reload

if omarchy_present; then
  rm -rf "$PLUGIN_DIR"
  mkdir -p "$(dirname "$PLUGIN_DIR")"
  if (( link )); then ln -sfn "$PWD/omarchy" "$PLUGIN_DIR"; else cp -r omarchy "$PLUGIN_DIR"; fi
  omarchy-shell shell rescanPlugins >/dev/null 2>&1 || true
  sleep 0.5
  omarchy plugin enable "$PLUGIN_ID" >/dev/null 2>&1 &&
    echo "Added the Sand Desktop bar widget (click: on/off, right-click: a visitor)." ||
    echo "Bar widget installed; enable it with: omarchy plugin enable $PLUGIN_ID"
fi

if (( start )); then
  systemctl --user enable --now sand-desktop.service
  systemctl --user restart sand-desktop.service # pick up a rebuilt binary if it was already running
  echo "sand-desktop is on. Turn it off with: sand-desktop off"
else
  echo "Installed. Turn it on with: sand-desktop on"
fi
[[ :$PATH: == *":$HOME/.local/bin:"* ]] || echo "Note: ~/.local/bin is not on your PATH."
