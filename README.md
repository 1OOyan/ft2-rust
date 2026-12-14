# ft2-rust

A Rust port of the [Fasttracker II](https://en.wikipedia.org/wiki/FastTracker_2) tracker
frontend and replayer engine, built to reproduce
[ft2-clone](https://github.com/8bitbubsy/ft2-clone) — the open-source FT2 clone by Olav
Sørensen (8bitbubsy) — 1:1, pixel for pixel and sample for sample: same screens, same coordinates,
same fonts and palettes, same mixer arithmetic, same module format behaviour.

![ft2-rust playing camelmag.xm](screenshot.png)

*camelmag.xm playing: live scope waveforms, advancing song position and the pattern
editor's current-row band, all drawn by the port's own 632x400 palette-indexed
framebuffer.*

## What this is

The window is a software framebuffer: a 632x400 palette-indexed image drawn with the
exact C coordinates, bitmap fonts and palettes of the original, upscaled 2x with
nearest-neighbour filtering as the only thing the window shows. Every screen —
pattern editor, instrument editor, sample editor, config, disk op, Trim, Wav. Render,
Nibbles, the extended editors — is transcribed from the C source of ft2-clone, and the
engine (loaders, replayer, mixer, savers) mirrors the C replayer's arithmetic including
its fast-math emitted forms, so rendered audio matches bit-for-bit.

## Crates

| crate | contents |
| --- | --- |
| `ft2-core` | module loaders (XM / IT / S3M / MOD), replayer, mixer, envelopes, sample PCM, savers (XM, MOD), offline rendering; optional `playback` feature wraps cpal for live output |
| `ft2-gui` | the 632x400 framebuffer replica, all screens and editors, input handling, FT2.CFG config IO, disk-op filesystem operations, MIDI input, live sampling |
| `ft2-cli` | headless module rendering to WAV for parity checks and tooling |

## Building and running

The toolchain, formatter and lints are pinned by `rust-toolchain.toml`, `rustfmt.toml`
and the workspace `[workspace.lints]` (see `docs/DEBT.md` for the lint ledger):

```sh
cargo build --release
cargo run --release -p ft2-gui -- path/to/module.xm     # the tracker, live audio
cargo test --release --workspace                        # 11 suites, parity + widget tests
```

Useful environment switches (all env-gated traces and dump paths used during parity
work): `FT2_PLAY=1` starts playback on launch, `--dump-video out.ppm` renders a single
frame without a window (with `FT2_DUMP_POS` / `FT2_DUMP_EXT` modifiers), `FT2_RECDBG=1`
traces edit/record junctions.

## Quality gates

- `cargo clippy --workspace --all-targets` and `cargo fmt --all --check`: zero findings.
- `cargo deny check`: advisories, licenses, bans and sources all green (`deny.toml`).
- `cargo geiger`: zero first-party unsafe code; the unsafe surface of the graph lives
  entirely in dependencies and moves with the advisory gate.

## Parity status

`docs/parity_gaps.md` tracks every screen and feature against the C original, and
`docs/DEBT.md` is the ledger carrying each unadopted lint with its measured count.
Audio parity against ft2-clone is closed (bit-exact on the reference module set); the
remaining gaps are listed, not hidden.

## License

BSD-3-Clause — see [LICENSE](LICENSE).