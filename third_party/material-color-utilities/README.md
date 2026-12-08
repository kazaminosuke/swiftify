# material-color-utilities (C++ subset)

From https://github.com/material-foundation/material-color-utilities at
`5b3618b16fdc3825e21d5679bafd144662088ea1`, Apache-2.0 (see `LICENSE`).

Swiftify uses it to build Material 3 schemes from a seed colour: the built-in
fallback scheme and the artwork-tinted player scheme.

Changes from upstream:

- Only `cpp/` is kept, without the quantizers (`celebi`, `wsmeans`, `wu`) and
  `score`. `quantize/lab` stays because the temperature cache uses it.
- `utils.cc` formats `HexFromArgb` with `snprintf` instead of Abseil, so the
  subset has no dependencies beyond the C++ standard library.
- `contrast.cc`, `dynamic_color.cc`, `material_dynamic_colors.cc` and
  `temperature_cache.cc` call `std::abs` where upstream calls an unqualified
  `abs` on a `double`. With only `<cmath>` included, libstdc++ resolves that
  call to the C library's `int abs(int)`, which truncates the argument: the
  temperature cache's complement and analogous colours, the content scheme's
  chroma search and the contrast checks come out wrong. Upstream still has the
  unqualified calls at `fac5217ed82f8e9674d4b23e590afd33862fcd2b`.
