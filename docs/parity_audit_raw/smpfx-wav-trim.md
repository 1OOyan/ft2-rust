# Parity audit: SAMPLE EFFECTS + WAV RENDER + TRIM
C: ft2_smpfx.c / ft2_wav_renderer.c / ft2_trim.c (+ sampXFade in ft2_sample_ed.c, tables in ft2_pushbuttons.c / ft2_checkboxes.c / ft2_radiobuttons.c / ft2_sysreqs.c)
RS: ft2-gui/src/smpfx.rs / wav.rs / trim.rs + main.rs wiring

## Ledger re-verification (fresh evidence)
- parity_gaps.md:14 Trim DONE — VERIFIED TRUE. C drawTrimScreen (ft2_trim.c:1029-1071) frameworks (0,92,136,81)/(136,92,155,81), labels 19,109/122/135/148/161 + 155,96 + 140,111/124/137, right-aligned readouts at 287-w with formatBytes(x,true)/(x,true)/(x,false) or "Unknown"; checkboxes at ft2_checkboxes.c:82-87 rects (3,107,113),(3,120,132),(3,133,110),(3,146,115),(3,159,130),(139,94,149); buttons Calculate(139,155,74,16)/Trim(214,155,74,16) (ft2_pushbuttons.c:328-329). Port main.rs:10612-10666 reproduces all rects/labels/format-arg split; TRIM_BUTTONS (framework.rs:1044) match; confirm text byte-identical (C ft2_trim.c:1188 vs main.rs:6731); initial flags match setInitialTrimFlags (C ft2_trim.c:1122-1137 vs trim.rs:494-505); wipe order samp→smpdata→8bit→chans→patts→inst matches C trimThreadFunc (ft2_trim.c:861-930 vs trim.rs:597-625); calc clamp (size-saved).max(0) matches C ft2_trim.c:1160-1162.
- parity_gaps.md:15 Wav DONE — CLAIM-WRONG (partial). "start/stop pos chains clamped to songLength-1" is false for the stop-DOWN arrow: C pbWavSongEndDown (ft2_wav_renderer.c:802-808) applies stop = MIN(MAX(start,stop), songLength-1) after decrement; port wav.rs end_down (wav.rs:90-94) only does `stop -= 1` — see finding below. Rest of the claim checked out (header, global vol 64, per-channel "%s (ch %02d of %02d).wav" at wav.rs/main.rs:6644 matches C ft2_wav_renderer.c:477).
- parity_gaps.md:10 Save rng DONE — VERIFIED. C saveRange chain (ft2_sample_ed.c:1669-1727): "No range specified!", empty-name / leading-dot / illegal-chars boxes, .wav ext swap, unconditional overwrite okBox. Port main.rs:1844 + validate_filename (main.rs:13909-13915) + sfx_conf_saverange overwrite (main.rs:7360-7370). Messages byte-identical.

## Surface verdicts
- Effects screen enter/Back (pbEffects/hideSampleEffectsScreen): LIVE-OK — 18 buttons + normalization checkbox rects/labels byte-match C tables (ft2_pushbuttons.c:233-250, ft2_checkboxes.c:77 vs smpfx.rs:28-50, draw at smpfx.rs:699-735)
- Normalization checkbox: LIVE-OK (toggle at widget_release idx 19, main.rs:5707)
- Cycles up/down (1..256, "%03d"): LIVE-OK (smpfx.rs:5731-5732 vs ft2_smpfx.c:159-175)
- Resonance up/down (0..99, "off"/"%02d"): LIVE-OK (smpfx.rs:5734-5735, 712-716 vs ft2_smpfx.c:407-441)
- Triangle generator: LIVE-OK — prompt, 3..9999, phase math, newLength=waveLen*cycles, forward-loop 16-bit replace all match (ft2_smpfx.c:177-235 vs smpfx.rs:461-475)
- Saw generator: WRONG (see P0)
- Sine generator: LIVE-OK (6..9999; smpfx.rs:485-490 vs ft2_smpfx.c:292-341)
- Square generator: PARTIAL (formula LIVE-OK smpfx.rs:492-507 vs ft2_smpfx.c:382-400; wrong message path, see P1)
- lp/hp filter: LIVE-OK — prompts, 1..99999, message text, cutoff normalization vs sample C4Hz, filter coefficients, range-vs-whole rule, peak-normalize branch all match (ft2_smpfx.c:445-580, 653-716 vs smpfx.rs:160-316)
- Filter Preview button: PARTIAL (see P1; buttons OK/Preview/Cancel match ft2_sysreqs.c:40)
- Sub Bass / Sub Treble: WRONG (range + normalization ignored, see P1)
- Add Bass / Add Treble: LIVE-OK (±0.25 mix, 0.015/0.27 absolute cutoffs, clamp + peak-scale paths match ft2_smpfx.c:841-1183 vs smpfx.rs:341-413)
- Amplitude: PARTIAL (math LIVE: fixed-point >>22 + clamp matches ft2_smpfx.c:1231-1256 vs smpfx.rs:415-444; validation deviates, see P1)
- Undo: LIVE-OK (instr/smp guard, restore of flags/length/loops/data, mark handling, one-shot consume: ft2_smpfx.c:1261-1310 vs smpfx.rs:511-546 + main.rs:5800-5836)
- X-Fade: PARTIAL (forward-loop branch byte-matches ft2_sample_ed.c:2342-2436 vs smpfx.rs:646-695; ping-pong branch broken, see P0)
- Song-modified flag on all effects: WRONG (see P1)
- WAV screen layout/readouts (Hz "%6d", amp "%02d"+'x', hex start/stop): LIVE-OK (ft2_wav_renderer.c:53-137 vs wav.rs:263-289)
- Freq arrows (table 8000..384000), amp arrows (1..32), start-up/end-up chains: LIVE-OK (ft2_wav_renderer.c:722-799 vs wav.rs:9,41-89)
- Stop-position DOWN arrow: WRONG (chain missing, see P1)
- Bit-depth radios + individual checkbox: LIVE-OK (radios 130,95,52 / 195,95,93 vs ft2_radiobuttons.c:221-222; cb 62,157,159 vs ft2_checkboxes.c:132; defaults 16-bit/off vs ft2_wav_renderer.c:41-45)
- Export (whole song): PARTIAL (overwrite-warning config ignored, no 2GB box, see P1s)
- Export (individual tracks): LIVE-OK — per-channel files "%s (ch %02d of %02d).wav", no overwrite prompt, I/O-error box, channel isolation via dontRenderThisChannel after reset + unmute-all (ft2_wav_renderer.c:470-530 vs main.rs:6619-6668, wav.rs:131-166)
- Offline engine setup (fresh engine, rate, global vol 64, speed-0 stop, stop-pos row0/tick1 stop): LIVE-OK except amp/master sourcing (see P1)
- Trim screen (all: layout, checkboxes, Calculate, Trim confirm, wipe pipeline, readouts): LIVE-OK
- Save rng.: LIVE-OK

## Findings
P0 | smpfx: Saw generator | C=ft2_smpfx.c:277-279 | RS=ft2-gui/src/smpfx.rs:479-483 | evidence: C stores `(int16_t)round(dPoint)` — the int32→int16 narrowing WRAPS (40000→-25536), so the ramp keeps descending past +full-scale and each cycle forms a full-range saw; port does `d_point.round() as i16`, and Rust float→int casts SATURATE, so the first half-cycle clamps at +32767 and the rest of the sample is flat +full-scale (dPoint never wraps). Every multi-cycle saw and every saw past 32767 is wrong.
P0 | smpfx: X-Fade on ping-pong loops | C=ft2_sample_ed.c:2213-2216,2276 | RS=ft2-gui/src/smpfx.rs:588-617 | evidence: C dispatches on `x1 <= loopStart` into exactly ONE branch (first or last loop point). Port loops over BOTH points and validates each independently; point-1 requires x2<loopEnd while point-2 requires x2>loopEnd, so with a mark covering one loop point the other point's check always fails → port returns Err("Error: No loop point found inside marked data.") and discards the already-blended buffer for every valid ping-pong mark (mark over loop-start passes point1 then fails point2; mark over loop-end fails point1 immediately). X-Fade is fully broken for ping-pong in the port; forward-loop samples are fine.
P1 | smpfx: Sub Bass / Sub Treble ignore mark and Normalization | C=ft2_smpfx.c:509-535,826-840,1005-1018 | RS=ft2-gui/src/smpfx.rs:329-337 | evidence: C routes pbSfxSubBass/pbSfxSubTreble through applyResoFilter, which respects the marked range (smpEd_Rx1<Rx2) and honors the global `normalization` flag (peak-normalize instead of clamp). Port hardcodes `apply_reso_filter(s, &mut f, -1, -1, false)` — always whole sample, always clip mode. With a mark or Normalization on, both buttons produce different data than C.
P1 | smpfx: song-modified flag never set | C=ft2_smpfx.c:682,716,839,1016,1180,1259,1299 + ft2_sample_ed.c:2438 | RS=main.rs:7094-7114 (sfx_op), 7424-7495 (confirm), 5838-5855 (xfade) | evidence: every C effect ends in setSongModifiedFlag(); no port smpfx path (filters, generators, shelves, amplitude, X-Fade, Undo) ever sets `self.song_modified` — module never flags modified after sample effects.
P1 | smpfx: Preview clears the sample mark and overwrites Undo | C=ft2_smpfx.c:786-795 | RS=main.rs:7184-7224 → sfx_op(...,false) at main.rs:7109-7111 | evidence: C's sfxPreviewFilter saves and restores smpEd_Rx1/Rx2 and never touches sampleUndo; port runs the audition through sfx_op with keep_mark=false, which zeroes rx1/rx2 (user's mark erased) and installs an undo snapshot C would not create.
P1 | smpfx: Amplitude input validation not in C | C=ft2_smpfx.c:1216-1231 (ampStr[3+1], atoi, NO range check) | RS=main.rs:5795-5806 + 7430-7441 | evidence: C caps the box at 3 chars and accepts anything it can parse; port caps at 5 digits like every numeric prompt, then rejects >999 with okBox "Illegal range! Allowed range is 0..999" — a message that exists nowhere in C (4-5-digit input errors in port, silently untypable in C).
P1 | smpfx: Square generator out-of-range shows wrong message | C=ft2_smpfx.c:356-365 (range check FIRST: "Illegal length! Allowed range is 2..9999", then evenness) | RS=main.rs:7428-7437 | evidence: port picks the message by the `even` flag alone — entering e.g. 50000 for Square reports "Illegal length! Length must be an even number (2, 4, 6, 8, ...)" where C reports the 2..9999 range message; the 2..9999 variant string is absent from the port.
P1 | wav: Export ignores File-overwrite-warning config | C=ft2_wav_renderer.c:690,712-718 (wavRender(config.cfg_OverwriteWarning); prompt only when set AND file exists) | RS=main.rs:6605-6615 | evidence: port prompts whenever the path exists; `file_warn` (config.rs:101, loaded main.rs:6449, toggleable in config screen) is consulted by NO save/export path, so disabling the config checkbox changes nothing for WAV export.
P1 | wav: render amp/master not sourced from config | C=ft2_wav_renderer.c:44-45,92-96,213,496 (WDAmp=config.boostLevel, setAudioAmp(amp, config.masterVol,...), sync on config change) | RS=ft2-gui/src/wav.rs:26 (amp:10 literal), wav.rs:152 (set_audio_amp(st.amp, 256, ...)) | evidence: port seeds panel amp from a literal 10 instead of the user's boostLevel, and renders with master volume hardcoded 256 — a user with masterVol<256 or boostLevel≠10 gets a different export level than C; config screen changes never sync (C updateWavRendererSettings).
P1 | wav: 2GB cap message missing | C=ft2_wav_renderer.c:403-408,428-430,663-665 (render aborts at 2GB with "Rendering stopped, file exceeded 2GB!") | RS=ft2-gui/src/wav.rs:170-178 | evidence: port has only a silent loop cap of freq*60*20*2 samples (~40 min of frames); hitting it truncates the render with no okBox, and at 384 kHz the cap alone buffers ~9.2G frames per channel pair in RAM with no 2GB bail-out or message.
P1 | wav: stop-pos down arrow skips C's chain | C=ft2_wav_renderer.c:802-808 (pbWavSongEndDown: stop--, then stop=MIN(MAX(start,stop),songLength-1)) | RS=ft2-gui/src/wav.rs:90-94 (end_down: plain stop-=1) | evidence: with start==stop, C keeps the readout pinned at start while the port lets the displayed stop drop below start (only repaired later by clamp_range at export time). Also contradicts ledger line 15's "chains clamped" claim (CLAIM-WRONG, partial).
P2 | smpfx: X-Fade loop-type 3 routed wrong | C=ft2_sample_ed.c:2213 (GET_LOOPTYPE==2 → ping-pong, anything else incl. 3 → forward branch) | RS=ft2-gui/src/smpfx.rs:587 | evidence: port sends flags&3==3 ((LOOP_FORWARD|LOOP_PINGPONG)) into the ping-pong branch; C treats 3 as forward.
P2 | wav: empty filename fallback invented | C=ft2_wav_renderer.c:676-687 (fopen of the raw disk-op filename; empty name fails → "General I/O error while writing to WAV (is the file in use)?") | RS=main.rs:6592-6601 | evidence: port silently substitutes "render.wav" when the disk-op filename box is empty instead of raising the I/O-error box.
P2 | smpfx: Preview audition differs in length/loop handling | C=ft2_smpfx.c:760-805 (marked section copied to a temp loop-disabled sample, played, hard-stopped after a fixed 1 s) | RS=main.rs:7184-7224 (filters the live sample, plays the range via samp_play, no loop-disable for the marked audition, no 1 s cut) | evidence: marked-section previews on looped samples with >1 s content play differently/longer than C.
P2 | smpfx: numeric/text input caps off by design | C=ft2_smpfx.c:1216 (amp box 3 chars) and ft2_sample_ed.c:1686 (name box 63 chars) | RS=main.rs:7276, 7234 | evidence: port caps digit boxes at 5 chars for ALL numeric prompts (amp included) and text boxes at 64 (vs 63) — visible only at the length boundary.
INFO | smpfx: peak==0 normalization guard | C=ft2_smpfx.c:615 (INT16_MAX/0 → NaN→UB truncation on silent input) | RS=smpfx.rs:284-290,377-383 (writes skipped) | evidence: port leaves the original bytes where C would store NaN-derived garbage; deviation is an improvement, permanent.
INFO | smpfx/wav press-time commit, effects-screen chrome redraw on Back, preview restore-via-Arc model | sanctioned deviation classes (press-commit of pushbuttons; chrome draw model).

## Counts
- P0: 2
- P1: 9
- P2: 4
- INFO: 2

## 3 worst
1. P0 saw generator: saturating `as i16` instead of C's wrapping narrowing → every saw wave beyond half a cycle is flat +32767 (smpfx.rs:479 vs ft2_smpfx.c:277-279).
2. P0 X-Fade on ping-pong loops: dual-point validation loop makes every valid mark fail with a spurious "No loop point found inside marked data." box and no fade (smpfx.rs:588-617 vs ft2_sample_ed.c:2213-2216).
3. P1 WAV export level: masterVol hardcoded 256 and panel amp seeded from literal 10 instead of config.masterVol/config.boostLevel — exports silently at the wrong level for non-default config (wav.rs:26,152 vs ft2_wav_renderer.c:213,92-96).
