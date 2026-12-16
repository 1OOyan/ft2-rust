# Parity audit — AREA: LOADERS (light pass)

C root: repo/ft2-clone/src (ft2_module_loader.c, ft2_sample_loader.c, modloaders/, smploaders/, ft2_diskop.c)
RS root: repo/ft2-clone-rs (ft2-core/src/loader/, ft2-gui/src/main.rs, ft2-gui/src/diskop.rs)

## Findings

P1 | module format support | C=ft2_module_loader.c:180-215 | RS=ft2-core/src/loader/mod.rs:38-58 | evidence: C dispatches XM/IT/S3M/MOD **plus STM (!Scream!/BMOD2STM/WUZAMOD!/SWavePro @0x14), STK (size 1624..984634 fallback), DIGI Booster, BEM**; port handles only XM/IT/S3M/MOD — everything else falls into load_mod which rejects unknown IDs, so .stm/.stk/.digi/.bem files fail to load with the generic corrupt message.

P1 | diskop file-list filter, module item | C=ft2_module_loader.c:55-60 (supportedModExtensions) + ft2_diskop.c:1321-1329 | RS=ft2-gui/src/diskop.rs:188 | evidence: C keeps xm,**ft,nst**,stk,mod,s3m,stm,fst,digi,bem,it and also shows .wav when save mode is WAV; port keeps only mod|xm|s3m|it — loadable .ft/.nst XM-alias files are hidden from the list, and .wav never appears in WAV-save browsing mode.

P1 | diskop file-list filter, items 1-4 | C=ft2_diskop.c:1330-1360 | RS=ft2-gui/src/diskop.rs:190 | evidence: C restricts instrument item to ".xi", sample item to supportedSmpExtensions (iff raw wav snd smp sam aif pat aiff flac ogg mp3 brr, ft2_sample_loader.c:49-53), pattern to ".xp", track to ".xt"; port's `_ => true` lists every file for all four items (loading a non-matching file then depends on content sniffing instead of being hidden).

P1 | post-load module fixups (setupLoadedModule) | C=ft2_module_loader.c:431-445 | RS=ft2-core/src/loader/xm.rs:130, s3m.rs:572 (min-32 only), MISSING | evidence: C (a) bumps odd channel counts to even then CLAMP(2..32) — port keeps 5/7-channel XM/S3M/MOD at odd counts and a "1CHN" MOD at 1 channel (IT loader even-up is mirrored, it.rs:1348 ✓); (b) CLAMP(BPM, MIN_BPM..MAX_BPM) — port stores raw u16 XM BPM (xm.rs:125, so BPM 0 or 300 loads and shows as-is; engine keeps stale tempo table); (c) CLAMP(speed,1,MAX_SPEED) — port keeps speed 0 (s3m.rs:551-552) whose play-time fallback also yields 0; (d) songLoopStart >= songLength → 0 — port keeps out-of-range RepSt.

P1 | post-load pattern-cell sanitize | C=ft2_module_loader.c:449-473 (note>97→0, instr>128→0, efx>35→0+data 0 across every pattern; patternNumRows<=0→64) | RS=ft2-core/src/loader/xm.rs:481-496 (raw cells stored) | evidence: s3m clamps during cell decode (s3m.rs:213-224) and xpat.rs clamps .xp/.xt, but the XM/IT/MOD loaders apply no equivalent pass, so out-of-range cells from a damaged module render in the port's pattern editor as raw codes where FT2 shows 00/---/--00.

P1 | module-load failure messaging + state | C=ft2_module_loader.c:184-192,211 (okBox "System message": "General I/O error during loading! Is the file in use? Does it exist?" / "This file is not a supported module!", per-loader loaderMsgBox e.g. ft2_load_xm.c:34-61 "Error loading XM: Unsupported file version (v%X.%02X)."; on failure the previously loaded song stays intact) | RS=ft2-gui/src/main.rs:883-898 | evidence: port writes lowercase status-bar text ("file is not a module, or is not supported", "unsupported XM version ...", "this file is corrupt") — different wording and no message box — and on any error sets `self.module = None`, so a failed double-click in diskop blanks the currently loaded song that C preserves.

P1 | sample load, empty file | C=ft2_sample_loader.c:123-127 ("Error loading sample: The file is empty!" okBox) | RS=MISSING (ft2-gui/src/main.rs:3949 diskop_load_sample_bytes; smp_load.rs load_raw accepts 0 bytes) | evidence: C refuses a 0-byte file with a box; the port installs a zero-length sample silently. Ledger CLAIM-WRONG (parity_gaps.md item "sample loader DONE ... C's error boxes and stereo-channel request" — the empty-file box is not ported).

P1 | sample load, zero-instrument guard | C=ft2_sample_loader.c:247-251 ("The zero-instrument cannot hold instrument data!", refuse) | RS=ft2-gui/src/main.rs diskop_install_sample (installs into `instruments[cur_instr]`, auto-growing; cur_instr==0 writes the zero-instrument slot) | evidence: C blocks with the message; the port happily stores the sample at instruments[0] (the guard is only ported for the .xi path, main.rs:3826-3828). Ledger CLAIM-WRONG (same item claims the zero-instrument guard).

P1 | play-mode restore after diskop/drop module load | C=ft2_module_loader.c:730-738,785 (handleOldPlayMode: EVENT_LOADMUSIC_DISKOP/DRAGNDROP resumes song play on the new module) | RS=ft2-gui/src/main.rs:920 (`self.playing = false` unconditionally after load) | evidence: loading a module from the diskop while the song was playing keeps playing the new song in C; the port always stops.

P2 | IT detection gate | C=ft2_module_loader.c:136-146 ("IMPM" AND D[0x1D]==0) | RS=ft2-core/src/loader/mod.rs:45 ("IMPM" magic only) | evidence: files starting with "IMPM" but with non-zero byte 0x1D are routed into the IT loader by the port; C falls through to STK/unknown.

P2 | startup-argument size guards | C=ft2_module_loader.c:570-588 (handleModuleLoadFromArg: >2GB or >=512MB → okBox "Error: The module is too big to be loaded!") | RS=ft2-gui/src/main.rs open_file (no size check on the argv path) | evidence: port reads and loads arbitrarily large argv files with no limit/message.

P2 | diskop openFile >2GB boundary | C=ft2_diskop.c:103-119,717-721 (getFileSize returns -1 for size > INT32_MAX, i.e. rejects a file of exactly 2147483648 B) | RS=ft2-gui/src/main.rs:3705 (`size > 2*1024*1024*1024`) | evidence: exactly-2GiB file loads in the port, is "too big" in C. Message texts for permission/2GB/128MB otherwise match verbatim.

P2 | .xt short-file load | C=ft2_pattern_ed.c:1205-1214 (loadTrack reads min(current pattern rows, file-declared rows) rows, so a truncated .xt whose data covers the current pattern loads) | RS=ft2-core/src/loader/xpat.rs:61-64 (requires file bytes for the full declared row count before applying the min) | evidence: C succeeds, port shows "General I/O error during loading!..." on such files.

P2 | MOD ID leading-zero acceptance | C=ft2_module_loader.c:115,126,131 (xCHN/xxCH/xxCN require first digit != '0') | RS=ft2-core/src/loader/mod_loader.rs:56-66 (`c.is_ascii_digit()` only) | evidence: "0CHN"/"08CH" style IDs are accepted by the port (yielding 0 or 8 channels) where C treats them as unrecognized.

## Surface verdicts
- detectModule / load_module_auto dispatch: WRONG (4 formats missing, IT gate missing)
- Supported-format list (module): WRONG; (sample, detect_sample/BRR gate): LIVE-OK
- diskop per-item extension filter: WRONG (both directions)
- diskop openFile permission/2GB/128MB boxes: LIVE-OK (exact texts; 2GiB edge P2)
- Unsaved-changes confirm before module load: LIVE-OK (main.rs LoadSongConfirm matches C ft2_diskop.c)
- Module-load failure messaging/state: WRONG
- sanitize_module post-load (instruments/samples/envelopes): LIVE-OK (re-verified, see below)
- Post-load module field + pattern clamps: WRONG (only IT even-up + XM/S3M row clamps present)
- Sample loaders RAW/IFF/WAV/BRR + WAV smpl/INAM/xtra: LIVE-OK (bitdepth/channel/data_len messages verbatim; conversion limits per ledger)
- Sample-load caller guards (empty file, zero-instrument): MISSING
- .xi instrument loader incl. zero-instrument guard, >16-sample and stereo warnings: LIVE-OK
- .xp/.xt loaders: LIVE-OK (one edge, P2 above)
- Startup module-arg load + autoplay: PARTIAL (autoplay ✓; size guards missing)
- Drag-drop load (load_dropped_file/drop_load_apply): PARTIAL (dispatch+size guards ✓, play-mode restore missing)
- Startup no-module default module: LIVE-OK (Song::new_empty == setupReplayer defaults, linear flag ✓)

## Re-verified DONE claim
parity_gaps.md "sanitize_module DONE (loader/sanitize.rs with C's sanitizeSample+sanitizeEnvelope pass)": TRUE. Fresh evidence: ft2-core/src/loader/sanitize.rs:9-10 midi_program/midi_bend == ft2_inst_ed.c:131-132; autoVib depth/rate/type == ft2_inst_ed.c:134-136; note2sample 16→15 == ft2_inst_ed.c:138-141; envelope 12/11 clamps + (uint16_t)-wrap point clamps 32767/64/63 == ft2_inst_ed.c:143-158; sample loopflag-merge, volume>64, relnote ±48/71, length MAX_SAMPLE_LEN, loop-invalidate == ft2_sample_ed.c:203-220. The ".xp/.xt loaders DONE" claim also verified (xpat.rs version/row/clamp pass vs ft2_pattern_ed.c:1177-1370). The sample-loader DONE claim is CLAIM-WRONG at the caller level (empty-file + zero-instrument boxes missing).

## Counts
- P0: 0
- P1: 9
- P2: 6
- INFO: 0 (audio-thread/busy-cursor→sync-load and symphonia compressed decode are ledgered/sanctioned)

## 3 worst
1. setupLoadedModule clamps missing (channels even/2..32, BPM 32..255, speed 1..31, loop-start reset) — affects every non-IT module load path.
2. Failed module load clears the GUI module and shows only status text — C preserves the song and boxes the exact loader error.
3. STM/STK/DIGI/BEM formats unsupported + diskop module filter hides .ft/.nst — formats/aliases FT2 loads are unreachable in the port.
