# Status

## Works

- Sand on (or behind) windows, dunes, window dissolve, persistence, ants, nine visitors, 20
  visitor styles and 19 sand styles; offscreen `validate` covers all of it.
- Visitor checks are stable: after the elephant fix, 40 of 40 full visitor runs passed on the
  RTX 3080 Ti and 40 of 40 (20 styles x 2) on the RTX 4090.
- The elephant eats what it was fed (exactly 30000 of 30000 in validate), about 80% of it
  window-coloured grains.
- `./check.sh` (clippy errors, warning-free build, tests, two GPU checks) runs in about 25 s.
- `debug-render --scenario frametime:NAME` measures a visitor's draw cost at 3840x2134.

## Weak

- Dali visitors are expensive to draw: about 1.8-2.9 ms per frame on the 3080 Ti at 4K
  against 0.04-0.06 ms for the smooth style; the clean-legs pass roughly doubles it for the
  camel and ostrich. Within a 120 Hz budget, but by far the costliest style.
- The ostrich's "drawn over its box" share is 15.1% in the cutout style against a 15% minimum:
  it does not vary between runs, but a small art change could tip it over.
- Validate needs a free GPU: with a local LLM filling the card, device creation fails
  (exit 101, no report).
- `cargo clippy` still reports about 30 warnings; the tree is not rustfmt-clean.
- Only tested on one machine (NVIDIA, Hyprland).

## Next

1. If Dali gets heavier: share the leg-run samples between neighbouring pixels (they test the
   same grid points) instead of 45 `creature_at` calls per leg pixel.
2. Give the ostrich check headroom by measuring its drawn share against its own silhouette
   rather than its box, or confirm the 15% floor is meant for thin visitors.
3. Clear the clippy warnings, then make CI and check.sh fail on them.
