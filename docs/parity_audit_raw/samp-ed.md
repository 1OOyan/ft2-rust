# Sample editor parity audit (C ft2_sample_ed.c + ft2_sample_ed_features.c vs ft2-gui samp_ed.rs + smp_tools.rs + main.rs SE input)

Read-only pass. C roots: /home/stoyan/repo/ft2-clone/src, port roots: /home/stoyan/repo/ft2-clone-rs/ft2-gui/src.

## Surface verdicts

- Waveform draw (writeWaveform / getScaledSample / getSampleDataPeak / sampleLine inversion rule, center line, zoomed + zoomed-out branches): **LIVE-OK** (samp_ed.rs:378-436 mirrors ft2_sample_ed.c:1094-1168 incl. the x==W kludge and `(int8_t)` truncation).
- Range highlight (writeRange XOR-2, first-sample special case, both off-view tests): **LIVE-OK** (samp_ed.rs:439-460 vs C:770-800).
- Playing-position cursor line (XOR-1 column, curSmpChannel/130-marker resolution): **LIVE-OK** (main.rs:10111-10129 vs C:2894-2947).
- Readouts (Display 536,350 / Length 536,362 / Repeat 536,375 / Replen. 536,387): **LIVE-OK** (samp_ed.rs:465-466,628-629 vs C:629-630,1374-1375).
- Play note readout: **WRONG** under ptnAcc=flat (finding F13).
- Per-frame sanitize (range swap/clamp, scrPos clamp, old_* tracking): **LIVE-OK** (main.rs:10110,10132-10133 vs C writeSample:1186-1234).
- Coordinate mapping smpPos2Scr/scr2SmpPos (view<=0, pos/len clamps, rounding bias, mul caches): **LIVE-OK** (samp_ed.rs:188-206 vs C:564-606).
- Mouse mapping mouseYToSampleY (my-174, 256/154 scale, round, invert, clamp): **LIVE-OK** (samp_ed.rs:211-215 vs C:3020-3028).
- Range drag (press collapses to a point, min/max via scr2SmpPos, band-only grab, hidden-pin fall-through to marking): **LIVE-OK** inside the band; **PARTIAL** for drags leaving the band (finding F12).
- Loop pins: draw (both normal/pressed frames, -8 offsets, ±8 visibility), grab bands my<183 / my>318, setLeft/setRightLoopPinPos math incl. the left-pin length-collapse rebase: **LIVE-OK** (samp_ed.rs:463-499, main.rs:3804-3853 vs C:614-661,2969-3018,3204-3238); Repeat/Replen arrows match C:2681-2751 exactly.
- Hand editing right-drag (single point `(vl<<8)^0x8000` / `vl^0x80`, slope i-from-clamped-start quirk, end=min(len,lastDrawX+1), shift value-lock, release-time fixSample + song-modified): **PARTIAL** (findings F12, F18); audio-pause absence is sanctioned INFO.
- Sample-data scrollbar (26,331,580,13; grab bias, outside-thumb jump, end-page clamp, view==len dead zone): **LIVE-OK** (main.rs:11151-11204 vs ft2_scrollbars.c:474-555 + C scrollSampleData:1442-1456); scroll left/right buttons (view/32 min 1, view==len no-op): **LIVE-OK** (main.rs:921-943 vs C:1396-1440).
- Wheel over waveform: **WRONG** (findings F10, F11).
- Band pushbuttons Stop / Wave / Range / Display / Range all / Zoom out / Show all / note arrows / repeat-replen arrows: **LIVE-OK** (main.rs samp_ed_press:1634-1736, view_op:1574-1631 vs C:1378-1395,1458-1471,1499-1667,2681-2751; Range with empty mark: C plays a zero-length voice = silent, port skips = silent).
- Band button Cut: **WRONG** (F2). Crop: **WRONG** (F1). Paste: **WRONG** (F3). Copy: LIVE-OK (main.rs:1029-1053 vs C sampCopyThread:1863-1892, guard `Rx2==0||Rx2<Rx1` at C:1897 mirrored).
- Clear S. / Min.: **PARTIAL** (F6, F7).
- Show r.: **PARTIAL** (F9). Range all: LIVE-OK (op9; empty-sample result identical to C's guard).
- Save rng.: **LIVE-OK — DONE claim re-verified with fresh evidence** (ledger row 10). C saveRange chain ft2_sample_ed.c:1669-1730 (dataPtr guard → "No range specified!" → inputBox → empty/dot/illegal-char boxes → ext replace → overwrite request → SAVE_RANGE writer) mirrored at main.rs:1666-1696 (guards+box+action-10 input), sfx_conf_saverange main.rs:7128-7152, validate_filename main.rs:13451-13462 (all three messages verbatim), wav_path_for main.rs:13466-13471, SysAction::SaveRange overwrite main.rs:7136-7140 → sysreq_save_range main.rs:12701, writer write_wav_range main.rs:13476+; pinned by test save_range_writes_wav_with_c_validation_per_c (main.rs:17086). RAW/IFF save modes have no port selector (C default = WAV, selector lives in disk-op, out of area).
- Loop-type radios: **WRONG** (F5). Bit-depth radios: **WRONG** (F4).
- Volume box (geometry 166,230,301,52, labels, >200 readout, signed right-aligned digits, arrows ±1 floor clamped ±200, scrollbar ±200 with snap <10 of 0/±100, Apply 100/100 = close-only, range-vs-whole ramp math): **LIVE-OK** (samp_ed.rs:639-778, main.rs:7261-7350 vs ft2_sample_ed_features.c:1100-1273,1381-1595); Get maximum scale: **WRONG** (F14).
- Sample list interactions (slot click dest col 446..560 / src col ~424..438, spacer row consumed; arrows = scrollbar pos ±1 clamped 0..11; scrollbar (566,112,18,28) drag with bias; wheel columns y<=93 ins / y>=94 smp): **LIVE-OK** — ledger row 6 DONE re-verified (main.rs:11974-11983 + test main.rs:14491 vs ft2_pattern_ed.c:2588-2597, ft2_scrollbars.c:677-679; samp_list_pick main.rs:8826-8836 vs ft2_inst_ed.c:2760-2788; wheel main.rs wheel_dispatch vs ft2_mouse.c:540-550).
- SE-extension data ops Sign / Backw. / B.swap / Fix DC: **PARTIAL** (F15). Fix DC exact ((sum+(n>>1))/n, clamp) verified vs C:3610-3614/3647-3651.
- Tool boxes Resample / Echo / Mix (geometry, default state rel=0/echo1/dist0x100/fade30/balance50, 32.32 nearest-neighbor, echo tap accumulation loop incl. `echoRead<=0||--cycle<=0` short-circuit, mix balance/normalization, same-slot mix guard): **LIVE-OK except** F16, F17 (smp_tools.rs:220-400 vs ft2_sample_ed_features.c:82-169,406-545,802-934).
- Exit button, band-swap exclusivity, effects-panel press ownership: **LIVE-OK** (main.rs:1729-1734,11128-11143 vs C exitSampleEditor:2796).

## Ledger re-verification

- Row 10 "Save rng." DONE: **CONFIRMED** (evidence above).
- Row 6 "Sample-list up/down arrows" DONE: **CONFIRMED** (evidence above).
- Section 4 "sample editor … cut/copy/paste/crop … volume modal" verified-done: **CLAIM-WRONG** for cut/crop/paste (F1, F2, F3); volume-modal claim holds except F14.
- Row 4 "Sign/Backw./B.swap/Fix DC corrected to C's exact semantics": **CLAIM-WRONG (partial)** — Sign and 16-bit B.swap are range-restricted in the port while C always processes the whole sample (F15).

## Findings

P0 | Crop | C=ft2_sample_ed.c:2122-2152 | RS=main.rs:1404-1436 | evidence: C sampCropThread = cutRange(true,0,Rx1)+cutRange(true,Rx2-Rx1,length), i.e. crop KEEPS ONLY the marked range (drops head+tail), then Rx1=0,Rx2=new length; the port builds `out = (0..rx1).chain(rx2..len)` — it DROPS the marked range and keeps head+tail, exactly inverted.

P0 | Cut button / Delete key | C=ft2_sample_ed.c:1732-1832,1846-1861 | RS=main.rs:1029-1053 (cut=true branch; also key path main.rs:4999) | evidence: C sampCut → cutRange(false,Rx1,Rx2) removes the range (memmove tail over it, reallocate, loop start/length rebase, DISABLE_LOOP if length 0, Rx2=Rx1); port only copies to the clipboard and ZEROS the range in place — sample length and everything after it stay, so Cut silences instead of deleting.

P0 | Paste with marked range | C=ft2_sample_ed.c:1997-2094 | RS=main.rs:1342-1400 (marked branch 1389-1398) | evidence: C sampPasteThread builds head+copy+tail (newLength = length + copySize − rangeLen), converts bit depths, adjusts loop points by the delta, sets Rx2=Rx1+copySize; port pastes over [Rx1,Rx1+min(copy,len−Rx1)) in place — never resizes, destroys tail data the C version preserves, no loop adjust, no range update, no "Not enough room in sample!" MAX_SAMPLE_LEN box (C:2020/2030).

P0 | 8-bit/16-bit radio buttons | C=ft2_sample_ed.c:2525-2560,2593-2628,2497-2523,2562-2591 | RS=main.rs:1763-1796 | evidence: C asks okBox(2,"System request","Pre-convert sample data?"); YES converts the samples (>>8 / <<8 + reallocate), NO reinterprets the same bytes (8bit: length<<=1; 16bit: length>>=1, no data change); port always pre-converts (>>8 / <<8 rescale), never shows the question, and flips the SAMPLE_16BIT flag even on an empty sample where C returns at :2528.

P1 | No-loop/Forward/Pingpong radios | C=ft2_sample_ed.c:2426-2495 | RS=main.rs:1739-1760 | evidence: C rbSampleNoLoop only DISABLE_LOOP (loop fields keep their values, Repeat/Replen readouts keep showing them); port zeroes loop_start/loop_length on t==0. C rbSampleForwardLoop/PingpongLoop default the loop to 0..length when loopStart+loopLength==0 (C:2457-2461,2483-2487); port has no such default, enabling forward on a loop-less sample yields a 0-length loop where C loops the whole sample.

P1 | Paste overwrite confirm | C=ft2_sample_ed.c:2101-2109 | RS=main.rs:1353-1388 | evidence: with no range marked on a non-empty sample, C asks "The current sample is not empty. Do you really want to overwrite it?" and aborts on No; port overwrites immediately with no request.

P1 | Clear S. button | C=ft2_sample_ed.c:2637 | RS=main.rs:1440-1453 | evidence: C clearSample asks okBox(1,"System request","Clear sample?") and frees only on Yes; port frees unconditionally (its own comment admits it).

P1 | Min. button | C=ft2_sample_ed.c:2644-2679 | RS=main.rs:1457-1476 | evidence: C shows "Only a looped sample can be minimized!" (unlooped), "This sample is already minimized." (loopEnd>=length) and confirms "Minimize sample?" before trimming; the port returns silently in both error cases and trims without any confirmation.

P1 | "Show r." button with empty range | C=ft2_sample_ed.c:1473-1497 (table entry ft2_pushbuttons.c:210) | RS=main.rs:1584-1593 (view_op op 8) | evidence: C showRange pops okBox "Cannot show empty range!" when Rx1>=Rx2 — the port's keyboard path (S-alt, main.rs:1322-1336 show_range) has the box but the band-button path samp_ed_press(8)→samp_ed_view_op(8) does nothing, so the button appears dead.

P1 | Mouse wheel over waveform, Shift+wheel | C=ft2_mouse.c:555-565 | RS=main.rs:11144-11150 | evidence: C: inside y 174..328 under the SE, leftShift+wheel = scrollSampleDataLeft/Right, plain wheel = mouseZoomSampleDataIn/Out; the port's inline branch checks no modifier — Shift+wheel zooms instead of scrolling, and Shift+scroll (the only wheel scroll path) is MISSING. (Also C accepts wheel at y==328, port uses 174..328 exclusive.)

P1 | Wheel while a system request/text box is open over the SE | C=ft2_mouse.c:457-460 | RS=main.rs:11147-11149 | evidence: C mouseWheelHandler returns on ui.sysReqShown||editor.editTextFlag before any region; the port's inline SE zoom runs before wheel_dispatch and is gated only by help/about/transpose/vol_box, so with e.g. the "No range specified!" box up the waveform still zooms.

P1 | Range / loop-pin / hand-edit drags leaving the waveform band | C=ft2_mouse.c:810-820 (OBJECT_SMPDATA held re-dispatch), ft2_sample_ed.c:3030-3297 | RS=main.rs:11216,11237-11246,11259,11282 (all inside `(174..328).contains(&ly)`) | evidence: C keeps dispatching handleSampleDataMouseDown(held) to the last grabbed OBJECT_SMPDATA wherever the pointer goes (clamped to screen), so range extension, pin move and the hand-edit line keep updating above/below the waveform; the port only updates while the pointer is inside y 174..327, so drags stall outside and resume on re-entry.

P1 | Play: note readout flats | C=ft2_sample_ed.c:1351-1369 (config.ptnAcc selects sharpNote*/flatNote* tables) | RS=samp_ed.rs:20-21,623-625 | evidence: port hard-codes the sharp table; with the port's own "show flats" config flag (config.rs:132 `accidental`, honored by the pattern editor per ledger 12b) the SE note readout still spells C#,D#,F#… where C shows Db,Eb,Gb…

P1 | Volume box "Get maximum scale" with marked range | C=ft2_sample_ed_features.c:1284-1303,1325-1351 | RS=samp_ed.rs:782-803 (max_scale, whole-buffer scan), caller main.rs:7352-7367 | evidence: C computes the peak over the marked range (x1=Rx1,x2=min(Rx2,length)) and only falls back to the whole sample when nothing is marked; port scans [pad, pad+length) always, so with a mark the suggested percentage differs from C (and the unmarked len<=0 → 100/100 reset at C:1308 is also absent).

P1 | Extension ops Sign and Byte-swap (16-bit) honor the mark incorrectly | C=ft2_sample_ed.c:3476-3501 (sampleChangeSignThread, whole sample, no Rx1/Rx2 use) and 3525-3553 (sampleByteSwapThread, whole sample, 8-bit length>>=1) | RS=main.rs:6756-6817 | evidence: port applies op1 (sign XOR) and op3 on 16-bit data to `b[pad+r1 .. pad+r2]`, i.e. only the marked range when one exists; C always transforms the whole sample regardless of the mark (only Backw. and Fix DC are range-aware in C:3393-3434/3595-3600). CLAIM-WRONG against ledger row 4's "exact semantics" for these two ops with an active mark. (Port's 8-bit B.swap-whole branch main.rs:6792-6799 does match C.)

P1 | Resample missing sanitizeSample | C=ft2_sample_ed_features.c:151-157 (sanitizeSample call) + ft2_sample_ed.c:198-220 | RS=smp_tools.rs:253-258 | evidence: after resampling C sanitizes: relativeNote clamped to −48..71, and if loopStart<0 || loopLength<=0 || loopStart+loopLength>length the loop is disabled and zeroed (integer truncation of loop*ratio can push loopEnd past the truncated new length → C disables the loop); port wraps relative_note (i8 wrapping_add, no clamp) and keeps an out-of-range loop, so a down-resample of a looped sample can keep a loop C would have killed and a relative note outside C's legal window.

P2 | Mix rounding | C=ft2_sample_ed_features.c:910 (putSampleValue → `(int32_t)round(dSample)`, ft2_sample_ed.c:503-517) | RS=smp_tools.rs:382-387 | evidence: port stores `mixed as i16/i8` (truncation toward zero) where C rounds to nearest; results differ by 1 LSB on negative fractional mixes.

P2 | Hand-edit value-lock modifier scope | C=ft2_sample_ed.c:3069 (`keyb.leftShiftPressed` only) | RS=main.rs:11283 (`ui.modifiers.shift`, either shift) | evidence: right-shift held locks the painted value in the port but not in C.

P2 | Wheel over the top chrome while the volume box is open | C=ft2_sample_ed_features.c:1612 (ui.sysReqShown for the whole modal loop) + ft2_mouse.c:459 | RS=main.rs:11340 (wheel_dispatch, no vol_box gate; only sysreq/sfx_input/scale_fade/text_edit return it) | evidence: with the modal volume box up, wheeling over the instrument/sample list columns scrolls the banks in the port; C's sysReqShown gate ignores it.

P2 | Waveform separator rows | C=ft2_sample_ed.c:2869-2870 (`hLine(0,173,…,PAL_BCKGRND)`, `hLine(0,328,…)` at SE open) | RS=samp_ed.rs:378-381 (write_waveform clears only y 174..327) / no equivalent anywhere (grep of samp_ed.rs + main.rs SE draw) = MISSING | evidence: rows 173 and 328 around the waveform are never cleared to BCKGRND in the port; cosmetic only.

INFO | sanctioned/permanent, not reported as gaps: no audio pause during hand-drawing (ledger 15b; port main.rs:11277-11280,11316-11317 mirrors C pause/resume at ft2_sample_ed.c:3048 minus the sanctioned pause); press-time commit of the SE band buttons (ledger 15 — C fires these on release via funcOnUp, port on press; sanctioned); chrome/zone input model; C `getScaledSample`/`getSampleDataPeak` fixed-tap "pristine" special cases (C:816-830,1052-1077) are structurally moot in the port since fix_sample_edges never overwrites the logical region — equivalent behavior; C wheel "one notch = one zoom" vs port's per-frame smooth-delta consumption (visually equivalent for discrete wheels); RAW/IFF sample save formats (C editor.sampleSaveMode) unexposed — WAV matches C's default.

## Counts

- P0: 4
- P1: 12
- P2: 4
- INFO: 6 (sanctioned/equivalent, incl. re-verified DONE rows 6 and 10)

## 3 worst items

1. F1 Crop semantics inverted (P0) — C keeps only the marked range, the port deletes exactly that range; pressing Crop in the port destroys the data C would keep and vice versa.
2. F2 Cut does not cut (P0) — C removes the range, shrinks the sample and rebases the loop (Rx2=Rx1); the port merely zeroes the range in place, so every downstream position (and the Delete-key parity claim, ledger row 13) drifts.
3. F3 Paste never inserts (P0) — C rebuilds head+copy+tail with depth conversion, loop delta and Rx2 update (plus MAX_SAMPLE_LEN boxes); the port overwrites in place, silently truncates the copy at the sample end and corrupts the tail the C version relocates.
