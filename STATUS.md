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

- Dali visitors are by far the costliest style to draw. Visitor draw time per frame at
  3840x2134 on the RTX 3080 Ti (`debug-render --scenario frametime:NAME`, median of 400
  renders, render only, no sim steps; machine load 15-17, so borderline "under load"):

  | visitor | smooth | dali before clean legs (7a7a6b2) | dali now | legs add |
  |---|---|---|---|---|
  | camel | 0.04 ms | 1.02 ms | 2.55 ms | +1.53 ms |
  | elephant (stilts) | 0.06 ms | 2.29 ms | 2.94 ms | +0.65 ms |
  | ostrich | 0.05 ms | 0.84 ms | 1.79 ms | +0.95 ms |

  The whole frame with the Dali elephant is 3.3 ms of the 8.3 ms a 120 Hz frame allows, so no
  optimisation was made. An RTX 4090 was not timed; it is usually about twice as fast as the
  3080 Ti at this kind of shader work, so expect roughly 1-1.5 ms there [not measured].
- The ostrich's "drawn over its box" share is 15.1% in the cutout style against a 15% minimum:
  it does not vary between runs, but a small art change could tip it over.
- Validate needs a free GPU: with a local LLM filling the card, device creation fails
  (exit 101, no report).
- `cargo clippy` still reports about 30 warnings; the tree is not rustfmt-clean.
- The live layer has only run on one machine (NVIDIA, Hyprland); the offscreen checks also
  pass on an Apple M1 Max (Mesa Asahi Vulkan).

## Next

1. If Dali gets heavier: share the leg-run samples between neighbouring pixels (they test the
   same grid points) instead of 45 `creature_at` calls per leg pixel.
2. Give the ostrich check headroom by measuring its drawn share against its own silhouette
   rather than its box, or confirm the 15% floor is meant for thin visitors.
3. Clear the clippy warnings, then make CI and check.sh fail on them.
