#!/usr/bin/env bash
# Fast checks (well under 2 minutes once built): clippy errors (as CI), a release build with
# no compiler warnings, the unit tests, and two real offscreen render checks (dunes, and the
# elephant visit, which exercises the creature, suction and readback paths). Needs a Vulkan
# GPU. SAND_ADAPTER picks one by name; unset, a GPU with no connected display is used if
# nvidia-smi lists one (scripts/adapter.sh), otherwise wgpu's default.
# Full suite: target/release/sand-desktop validate (about 2 minutes more).
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")"

echo "== clippy (errors fail, warnings are reported, as in CI)"
cargo clippy --release --locked --quiet

echo "== build"
log=$(cargo build --release --locked 2>&1) || { echo "$log"; exit 1; }
if grep -q '^warning' <<<"$log"; then
  echo "$log"
  echo "check: the build has warnings" >&2
  exit 1
fi

echo "== unit tests"
cargo test --release --locked --quiet

source scripts/adapter.sh
out=target/check
for only in dunes visit-elephant; do
  echo "== validate --only $only"
  target/release/sand-desktop validate --only "$only" --out "$out/$only" | grep -E '^(PASS|FAIL)'
  # validate exits 1 on any FAIL; pipefail carries it through the grep.
done
echo "check: all passed"
