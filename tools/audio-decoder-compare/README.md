# audio-decoder-compare

Measures Swiftify's file decoder (`swiftify-native-audio`, Symphonia 0.6)
against rodio 0.21's decoder (Symphonia 0.5, which played local files until
the 2026-12-03 audit) and against the uncompressed source signal:

- `compare FILE...`: frames, duration, decode time and seek accuracy for both
  decoders, and how far their PCM differs
- `against REFERENCE.wav FILE...`: each decoder's offset, extra frames and
  error against the source, which shows untrimmed encoder delay or padding
- `packets FILE [COUNT]`: the Symphonia 0.6 packet timing (pts, duration,
  trims) and decoded frame counts
- `decode old|new FILE [REPEAT]`: one decoder alone, for `/usr/bin/time -v`

```sh
tools/audio-decoder-compare/make-fixtures.sh /tmp/fixtures 30
cargo run --release --manifest-path tools/audio-decoder-compare/Cargo.toml -- \
  compare /tmp/fixtures/*
```

It is not part of the product build; it has its own workspace and lockfile.
The measurements and the decision are in `docs/history/audits/2026-12-03.md`.
