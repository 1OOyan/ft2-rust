# docs/DEBT.md — the lint ledger

The lint standard lives in the root Cargo.toml (`[workspace.lints]`), with the
thresholds in clippy.toml and the formatting/toolchain pins in rustfmt.toml and
rust-toolchain.toml, all adopted from ~/repo/endpoint_compliance. The rule that
standard carries is: a level is the level the tree actually carries, measured
the day it was written, and every exception is written down — here, with its
count. Gates that are red cannot prove the rest green, so the lints below stay
unadopted (or site-allowed) until a dedicated round pays them down; the counts
are the ratchet: a round that lowers one rewrites its entry.

## Measured 2026-12-13, rustc/clippy 1.100.1, `--workspace --all-targets`

| lint | sites | state | why it stands |
| --- | --- | --- | --- |
| clippy::needless_range_loop | 0 | denied | paid down 2026-12-13: all 63 index-only loops became iterator-first (iter/iter_mut/enumerate/take/skip, slice fills, extend_from_slice) across loaders, replayer, mixer, tables, savers and the GUI chrome; the follow-up unnecessary-cast and deref findings from the rewrite were paid in the same round |
| clippy::unwrap_used | 0 | denied | paid down 2026-12-13: mutex locks go through the new ft2_core::mtx_lock poison-recovering helper, examples and ft2-cli propagate with ? / unwrap_or_else-exit, guaranteed-present Options became let-else / match / map_or, config reads assemble fixed-width bytes manually |
| clippy::expect_used | 0 | denied | paid down in the same round (the ppm dump write reports through eprintln, examples propagate) |
| clippy::print_stdout | 0 | denied | paid down 2026-12-13: the 33 sites were all tool output (examples, ft2-cli pipes, one test diagnostic) - product code already traces on stderr; the tool binaries keep stdout with a file-level allow carrying that reason, and the smoke test moved its one diagnostic to eprintln |
| clippy::too_many_lines | 69 | warn, ft2-core at zero | paid down 2026-12-14/15 in slices 3a-4p (ft2-core to zero) and GUI slices 5a-6m (chrome/pattern draw stages, song_nudge, transpose, text_edit_keys, sfx presses/confirms, diskop load, key families, sysreq actions, dump_video, draw_nibbles, self-inflicted small sites, CellCtx/PattCoord argument-cap refactor); owner decision 2026-12-15: the C-mirror dispatch tables (ui(), config_input, key/action tables, chrome drawers) and the verbatim C transcriptions (xfade math, help parser, struct-literal constructors) stay as they are - they are line-for-line C mirrors and splitting them buys nothing - so the lint stays at warn while those remain; two documented ft2-core allows stand: Channel::new's flat field literal (the field list IS the C resetChannels mirror) and get_mod_type's flat ID chain (line-for-line parity reading) |
| clippy::cognitive_complexity | 88 | warn, ft2-core at zero | same round: ft2-core clean (IT vol-column range match, ping-pong bounce clamp, env_search/convert_* helpers, get_mod_type documented allow); the 88 remaining sites are ft2-gui and dominated by the C-mirror tables the owner ruled leave-as-is - the lint counts every flat if/else-if chain and match arm, so table dispatchers re-offend at any split shape; stays at warn
| clippy::useless_let_if_seq | 0 | denied | paid down 2026-12-13: let-mut + if-seq blocks became single if-expressions or hoisted flags (sample loop geometry, S3M name/length paths, mixer loop type, replayer env sustain hold, saver header tuple, record_note vol, nibbles eat hits, scrollbar thumb) |
| clippy::branches_sharing_code | 0 | denied | paid down 2026-12-13: shared tails hoisted out of if/else (MOD row reset, S3M xtra offset, inst-ext digit glyph, sample view publish, track paste sync, channel move slot reset) |
| clippy::needless_pass_by_ref_mut | 0 | denied | paid down 2026-12-13: nine signatures dropped the unused mut (engine piano snapshot, mixer scope_trigger, help/sample-editor draw surfaces, samp_sync/samp_play/sync_cur_instrument/seek/sync_midi_chans) |
| clippy::cast_* (pedantic family) | 206 cast_possible_truncation alone | unadopted (pedantic off) | the engine is a bit-width mirror of C; every cast is a parity decision |
| clippy::too_many_arguments | 7 | site-allowed with reasons | widget/draw parameter lists mirror C's rect+state tuples |

Denied and at zero: clippy::all (needless_range_loop included, paid to zero),
useless_let_if_seq, branches_sharing_code, needless_pass_by_ref_mut, unwrap_used,
expect_used, print_stdout (denied with file-level allows on the tool crates,
reasons in place), derive_partial_eq_without_eq,
needless_collect, literal_string_with_formatting_args, undocumented_unsafe_blocks,
rustc warnings, unsafe_op_in_unsafe_fn. Measuring a lint this tree does not carry
needs a temporary per-lint workspace entry: the command-line -W flags lose to the
workspace levels, cargo emits the per-lint flags before the group flag so a lint
inside `all` can never be downgraded per-lint, and `[workspace.lints.rust]
warnings = "deny"` escalates every clippy warning to an error — so measuring an
in-`all` lint means setting `all` to warn for the run, and measuring an
out-of-`all` lint means a per-lint warn entry plus the relaxed warnings level.

## Supply chain (cargo-deny 0.22.3, checked 2026-12-13)

advisories ok, bans ok, licenses ok, sources ok. The license allow list carries
two copyleft entries with reasons: self_cell 1.3.0 (GPL-2.0-only) reaches the
binary through epaint's own dependency choice (egui -> epaint -> self_cell), and
r-efi 7.2.0 (LGPL-2.1-or-later) resolves in the lockfile but is not compiled
into this workspace's Linux target. Neither crate is modified or redistributed;
revisit both before publishing.

## Unsafe inventory (cargo-geiger 0.14.0)

First-party code carries zero unsafe blocks and zero unsafe fns (measured by
grep and by geiger's per-package lines). The unsafe surface of the build graph
lives entirely in dependencies (audio backends, windowing, decoders: 21 unsafe
crates / 992 unsafe fns in the ft2-core graph); those pins move with
cargo-deny's advisory gate, not with this tree.

## User-approved product deviations (not debt, decisions)

Wheel-pattern scrolling is discrete notches, the edit cursor is keyboard-only,
the mouse cursor is a framebuffer sprite because winit cannot install a custom
X cursor image, note-off cuts envelope-less instruments outright at the user's
request, and top panels swallow the frame's input while they are up (C's
per-region ui.scopesShown gates).
