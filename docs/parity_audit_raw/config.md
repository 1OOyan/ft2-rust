# Parity audit — CONFIG PAGE (C `ft2_config.c` + `ft2_audioselector.c` + widget tables vs RS `ft2-gui/src/config.rs` + `config_io.rs` + `main.rs` config input arms)

Read-only pass. C roots: `/home/stoyan/repo/ft2-clone/src`. Port roots: `/home/stoyan/repo/ft2-clone-rs/ft2-gui/src`.
Every finding cites a C `file:line` that was actually opened plus the matching port location.

## Re-verified ledger claim (fresh evidence)

`docs/parity_gaps.md:33` — row 11 "~~Config screen~~ DONE: config_io.rs mirrors C's FT2.CFG (packed
offsets, xor obfuscation, NI checksum) with Reset/Load/Save/Exit wired and startup pickup".
**HOLDS for the parts it names:** `cfg_default.rs:2` `DEFAULT_CFG` is byte-identical to C
`ft2_tables.c:789 defConfigData` (compared all 1736 bytes: 0 diffs), and every `OFF_*` in
`config_io.rs:11-62` matches the packed offsets recomputed from the `config_t` declaration in
`ft2_config.h:104-163` (spot-checked 47 offsets incl. `userPal`=80, `recQuant`=204,
`specialFlags`=222, `mouseType`=907, `ptnMaxChannels`=1695, `cfg_OverwriteWarning`=1729,
`audioInputFreq`=1735; total size 1736 = `CONFIG_FILE_SIZE`). **PARTIAL for the rest of the row** —
see findings P1-13/P1-14 (fields C persists and the port silently drops) and P1-3 (Reset semantics).

`docs/parity_gaps.md:17` — row 5 claims the MIDI list "row-click open" is DONE. **CLAIM-WRONG** —
see P0-1: the handler is unreachable while the Config page is up.

## Findings

P0 | MIDI page: input-device list row click | C=ft2_midi.c:468-498 (`testMidiInputDeviceListMouseDown`, gated `ui.configScreenShown && currConfigScreen==CONFIG_SCREEN_MIDI_INPUT`, rect x 114..479 y 4..166, selects + `closeMidiInDevice`/reopens) | RS=main.rs:2288-2295 | evidence: the port's row-click arm lives inside `nibbles_input`, which `main.rs:11142` calls only when `zone_at` returns `Owner::Nibbles`; `stack.rs:24-26` pushes the Config zone `[0,0,632,173]` at z=100 *before* Nibbles (z=100) and `stack.rs:281` sorts with a stable `sort_by_key(Reverse(z))`, so Config owns every point of the MIDI list and the arm never runs → clicking a MIDI input device row does nothing, the port can only ever use the device `midi_sel` was seeded with.

P1 | All pages: "Auto save" checkbox | C=ft2_checkboxes.c:90 (`{3,91,77,12,cbToggleAutoSaveConfig}`), state+label drawn for every page at ft2_config.c:1110/1125 | RS=main.rs:2709-2712 (rect `(3,91,77,12)`) inside the `if st.screen == config::SCREEN_AUDIO` gate opened at main.rs:2649; drawn unconditionally at config.rs:331 | evidence: the box is visible on all four pages but only hit-tests on the Audio tab — clicking it on Layout/Misc/MIDI is a no-op.

P1 | Misc page: window-size radios | C=ft2_radiobuttons.c:179-183 (`{114,58}=Auto, {114,72}=1x, {156,72}=3x, {114,86}=2x, {156,86}=4x`) → `rbWinSize*` set `WINSIZE_*` bits (ft2_config.h:79-83) | RS=main.rs:3067-3076 assigns `st.window_size = i` over the rect list `[(114,58),(114,72),(156,72),(114,86),(156,86)]` | evidence: the port's index order follows the rect list, so clicking **3x** stores 2 (`WINSIZE_2X`, `win_scale(2)=2`) and clicking **2x** stores 3; the draw map (config.rs:1059-1063) uses the correct `==3`/`==2` positions, so the dot lands under the other label and the window scales to the size printed on the neighbouring radio.

P1 | Left panel: "Reset config" | C=ft2_pushbuttons.c:333 → `resetConfig` ft2_config.c:245-247 (`okBox(2,…)` **returns early unless Yes**) | RS=main.rs:2624-2629 opens the Yes/No box **and** main.rs:3141-3145 applies `*st = ConfigState::default()` in the same press pass | evidence: the port resets on press and again in `sysreq_cfg_reset` (main.rs:13090-13101); answering **No** still leaves the whole config reset, so the confirmation only suppresses the second reset.

P1 | Misc page: the five "Default directories" text boxes | C=ft2_textboxes.c:59-63 (`TB_CONF_DEF_*_DIR`, `rmb=false` → activate on left click; shown/drawn per ft2_config.c:1378-1388) | RS=main.rs:6038-6047 (`text_activate(4,…)`), reached only from `text_click`, whose sole caller main.rs:11103 requires `stack_flags().song_box_live()` = `chrome_live()` = `!config` (stack.rs:113-120,139) | evidence: while the Config page is up `song_box_live()` is false, so `text_click` never runs and the branch at 6038 is unreachable — the boxes render (rects/`maxc` correct, main.rs:5878 vs C's `486,16+i*15,143,12,2,1,80`) but no default path can be typed into; only the unit test at main.rs:15667 calls `text_activate` directly.

P1 | Audio page: audio output device selection | C=ft2_audioselector.c:228-268 (`testAudioDeviceListsMouseDown` → stores `audio.currOutputDevice`, `setNewAudioSettings()`, `okBox "Couldn't open audio output device!"` on failure, redraws list) | RS=main.rs:2744-2750 (sets `st.dev_out_sel` only) | evidence: `dev_out_sel` is never consumed — `playback.rs` opens `host.default_output_device()` unconditionally and `push_audio_config` (main.rs:6504-6509) pushes only interp/amp/master/bit-depth/vol-ramp/precise-BPM; the highlight moves and nothing else happens, there is no failure box, and the choice is not persisted (C writes `audiodev.ini`, ft2_config.c:392 `saveAudioDevicesToConfig`). Input list is genuinely wired (main.rs:5409 → `sampling::start`).

P1 | Audio page: amplification range/step | C=ft2_scrollbars.c:687 (`setScrollBarEnd(SB_AMP_SCROLL, 31)`) + ft2_config.c:2250-2258 (`boostLevel = pos+1`, so 1..32) + ft2_config.c:130 (`CLAMP(boostLevel,1,32)` on load) | RS=main.rs:2763 (`.min(31)`), main.rs:2534 (`(pos+1).clamp(1,31)`), main.rs:6447 (`clamp(1,31)`), default `amp: 10` (config.rs:199) | evidence: the port tops out at 31 (C reaches 32) and its arrows can reach 0, which draws scrollbar pos `-1`; the port's default readout is "10" where C's template byte is 0 and the load clamp makes it "01".

P1 | Audio page: master-vol arrows | C=ft2_config.c:2281-2289 (`configMasterVolDown/Up` → `scrollBarScrollLeft/Right(SB_MASTERVOL_SCROLL, **1**)`) | RS=main.rs:2766,2769 (`±8`) | evidence: one arrow click moves 8 in the port, 1 in C (range 0..256 and the scrollbar itself match, ft2_scrollbars.c:688).

P1 | Misc page: MIDI record-transpose arrows | C=ft2_config.c:2213-2228 (`configMIDITransUp/Down`, range **-72..72**, `drawMIDITransp` at :755 prints sign only when |val|>0 and a plain digit below 10) | RS=main.rs:3115,3118 (`.min(12)` / `.max(-12)`), readout config.rs:1071 (`format!("{:+03}")`) | evidence: the port clamps at ±12 so octaves beyond ±1 semitone are unreachable, and it prints "+00"/"+05" where C prints " 0"/"+5" (P2 on its own, folded here).

P1 | Misc page: vel./a.t. sensitivity arrows | C=ft2_config.c:2229-2239 (`configMIDISensDown/Up` → `scrollBarScrollLeft/Right(SB_MIDI_SENS, **1**)`, end 200 per ft2_scrollbars.c:699) | RS=main.rs:3121,3124 (`±10`, `.min(200)`) | evidence: step 10 in the port vs 1 in C; the readout is also `%d` (config.rs:1072) vs C's `%03d` (ft2_config.c:780) — values under 100 lose the leading zeros.

P1 | Misc page: "Record MIDI chn." up arrow | C=ft2_config.c:2197-2203 (`recMIDIChn++; recMIDIChn = ((recMIDIChn-1)&15)+1` → 15→16) | RS=main.rs:3109 (`((st.midi_chn & 15) % 15) + 1`) | evidence: the extra `% 15` maps 15→1, so channel 16 is unreachable going up (down arrow at main.rs:3112 matches C's ft2_config.c:2205-2211).

P1 | Misc page: "Original FT2 pattern layout" checkbox state | C=ft2_config.c:1030 (`checked = !config.ptnAlternativeLayout`; template byte 218 = 1 → **unchecked** by default) | RS=config.rs:1045 draws `st.alt_pattern` and config.rs:219 defaults it to `true` | evidence: the port draws the un-inverted flag (and `alt_layout` at main.rs:10325 uses it as the flag), so the box shows checked by default where C shows it unchecked, and it is the opposite of C after every click.

P1 | Layout page: "Mouse busy shape" radios | C=ft2_radiobuttons.c:124-125 (`{115,159}`→`rbConfigMouseBusyVogue`→`MOUSE_BUSY_SHAPE_GLASS`, `{178,159}`→Mr.H→`MOUSE_BUSY_SHAPE_CLOCK`) with `MOUSE_BUSY_SHAPE_CLOCK = 0`, `GLASS = 2` (ft2_config.h:29-30); load sanitation ft2_config.c:149 | RS=main.rs:2892-2899 (`0` at 115, `1` at 178), config.rs:224 `mouse_busy: 0`, config_io.rs:204 writes the raw 0/1, main.rs:6446 `clamp(0,1)` on load | evidence: the port's numbering is inverted relative to C's enum, so (a) the default shows **Vogue** checked where C's template byte 0 = CLOCK = **Mr. H**, (b) a C-written file with Vogue (2) loads as Mr. H, and (c) a port-written file loads in C as CLOCK because 1 is not a legal value.

P1 | Layout page: "Software mouse" default | C=ft2_config.c:903 (`checked = (specialFlags2 & HARDWARE_MOUSE) ? false : true`; template `specialFlags2` = 3 → HARDWARE_MOUSE set → **unchecked**) | RS=config.rs:225 `software_mouse: true` (drawn checked at config.rs:619 / click arm main.rs:2853-2855) | evidence: on a first run (no FT2.CFG) the port shows the box checked and writes `specialFlags2 = 0` where C's default byte is 3; it also unlocks the palette "Mouse" entry, which C refuses by default (`showMouseColorErrorMsg`, ft2_palette.c:227).

P1 | Layout page: "Maximum visible chn." default | C=ft2_config.c:1904-1933 (`MAX_CHANS_SHOWN_4/6/8/12` = 0..3, ft2_config.h:32-35; template `ptnMaxChannels` = 3 = **12 channels**) | RS=config.rs:220 `max_chans: 2` | evidence: first-run default is 8 channels where C's is 12, so the pattern editor's channel-window gate differs before any radio is touched.

P1 | Persistence: latency + scope style never round-trip | C=ft2_config.c:1586-1606 (`rbConfigAudio*Latency` writes `BUFFSIZE_*` into `specialFlags`), ft2_config.c:1894-1901 (`rbConfigScope*` writes `LINED_SCOPES`, bit 128; template byte 222 = 146 = lined scopes **on**), load reads the same byte ft2_config.c:130-176 | RS=config_io.rs:146-153 (`sf` rebuilt from only `NO_VOLRAMP_FLAG`|`BITDEPTH_32`, so `BUFFSIZE_*`, `LINED_SCOPES` and `BITDEPTH_16` are dropped), `LoadedCfg` has no latency/scope field and `config_apply_loaded` (main.rs:6424-6500) never assigns `st.latency`/`st.scope` | evidence: Save config writes a byte that cannot express the chosen latency or scope style; Load/Reset/startup always land on Medium latency and the FT2 scope radio; a file saved by the port and opened by C also loses `BITDEPTH_16`, which C's own loader (ft2_config.c:179-181) requires to be clear of `BITDEPTH_32`.

P1 | Persistence: ten Misc/Layout fields are neither saved nor loaded | C=ft2_config.h:120-141 (`multiRec`, `multiKeyJazz`, `multiEdit`, `recRelease`, `ptnAcc`, `ptnAlternativeLayout`, `smpCutToBuffer`, `ptnCutToBuffer`, `killNotesOnStopPlay`, `cfg_SortPriority`) — `saveConfig` dumps the whole struct (ft2_config.c:382-401) | RS=config_io.rs:11-62 has no offsets for them (C offsets: multiRec=168, multiKeyJazz=169, multiEdit=170, recRelease=203, ptnAcc=78, ptnAlternativeLayout=218, smpCutToBuffer=219, ptnCutToBuffer=220, killNotesOnStopPlay=221, cfg_SortPriority=1730) and `config_apply_loaded` never touches the matching `ConfigState` fields | evidence: those ten checkboxes/radios revert to the template after Save+restart and always write the template value back, so a C install sees them flip.

P1 | Misc page: missing "needs restart" and "fullscreen" okBoxes | C=ft2_config.c:2140-2154 (`cbVsyncOff`/`cbFullScreen` → `okBox "This setting is not applied until you close and reopen the program."` with the don't-show-again hook), ft2_config.c:1982-2046 (all five `rbWinSize*` refuse in fullscreen: `"You can't change the window size while in fullscreen mode!"`) | RS=main.rs:3091-3103 (vsync/fullscreen just flip + `fs_pending`, no box; fullscreen applied live), main.rs:3067-3076 (no fullscreen guard) | evidence: two message boxes the port never shows, plus the port applies fullscreen immediately where C only stores the flag.

P1 | Load config side effects | C=ft2_config.c:362-380 (`loadConfig2`: after load → `showTopScreen`/`showBottomScreen`, `setWindowSizeFromConfig(UPDATE_RENDERER)`, `updateImageStretchAndPixelFilter`, `SDL_ShowCursor` per `HARDWARE_MOUSE`) and ft2_config.c:180 (`setNewAudioSettings()` when a device is open) | RS=main.rs:6372-6383 → `config_apply_loaded` + `apply_saved_palette` + `push_audio_config` only | evidence: after the Load button the port never resizes the window for a changed `windowFlags`, never re-opens the audio device for a loaded rate/latency (`pending_audio_reinit` is only set by the radio arms main.rs:2662/2692), and never re-applies stretch/filter or cursor visibility.

P1 | Load config: value sanitation | C=ft2_config.c:130-176 (`interpolation >= NUM_INTERPOLATORS → INTERPOLATION_SINC8`, `recQuantRes` must be 1/2/4/8/16 else 16, `ptnFont CLAMP 0..3`, `boostLevel CLAMP 1..32`) | RS=main.rs:6427 (`l.interp.min(5)`), 6441 (`clamp(0,255)`), 6447 (`clamp(1,31)`), 6459 (`st.quantize = l.quantize` unvalidated) | evidence: out-of-range bytes land on different values than C (e.g. interp 7 → Sinc16 here vs Sinc8 in C; quantize 3 stays 3; font 7 stays 7 and indexes a 4-entry font table).

P1 | Config lists: wheel scroll has no upper clamp | C=ft2_audioselector.c:457-473 + ft2_midi.c:450-466 (`scrollAud*DevListUp/Down`, `scrollMidiInputDevListUp/Down` → `scrollBarScrollUp/Down`, which clamps at `end - page`) | RS=main.rs:8045-8054 (`(scroll + dir).max(0)` only) | evidence: wheeling down past the end of the output (6 rows), input (4 rows) or MIDI (15 rows) list scrolls into blank space in the port while C stops at the last page; the arrow arms (main.rs:2723-2735, 2836-2842) do clamp, so the two paths disagree.

P1 | Layout page: contrast arrows leave the scrollbar stale | C=ft2_pushbuttons.c:358-359 → `configPalContDown/Up` (ft2_palette.c:285-301) → `scrollBarScrollLeft/Right(SB_PAL_CONTRAST,1)` → `sbPalContrastPos` (ft2_palette.c:214-221) redraws the thumb at the new pos | RS=main.rs:2991-3000 writes `pal_contrast_table` and re-shades but never touches `pal_contrast_bar_pos` (drawn from that field, config.rs:856-857) | evidence: after an arrow click the bar stays at the old position and the next drag re-reads from the stale thumb, discarding the arrow's value; only entry/preset changes re-sync it (`reset_contrast_bar`, config.rs:957).

P2 | Layout/Misc/left panel: radio hit height | C=ft2_radiobuttons.c:311,325-340 (`mouse.y < y + RADIOBUTTON_H + 1`, i.e. 12 rows) | RS=main.rs:2638-2643 (page selector, h=11), main.rs:2885-2927 (layout group, h=11), main.rs:2933-2951 (preset group, h=11), main.rs:3067-3076 (window size, h=12 ok) | evidence: the bottom pixel row of every layout/misc/selector radio is dead in the port while C accepts it (the Audio page arms at main.rs:2651-2696 correctly use 12).

P2 | Layout page: radio hit widths flattened | C=ft2_radiobuttons.c:89-94 (interp widths 109/91/110/86/95/102), :148-153 (palette entries 88/79/97/52/63/61) | RS=main.rs:2672-2678 (uniform w=100), main.rs:2921-2926 (uniform w=90) | evidence: clicks to the right of a short label ("Mouse", "Cubic") select the radio in the port and are ignored in C.

P2 | Layout page: "Accidental" checkbox sprite | C=ft2_checkboxes.c:144-149 (`CB_CONF_ACCIDENTAL` draws `checkboxGfx` frame base 4, checked +2, pressed +1) | RS=config.rs:1163-1176 `blit_checkbox` always uses frame base 0 | evidence: the port shows the ordinary box where C shows the special half-dimmed variant (frames 4..7 exist in the port's sheet, just never selected).

P2 | MIDI page: list draw details | C=ft2_midi.c:410-444 (`fillRect(114,y,365,10,PAL_BOXSLCT)` on the open device; `textOutClipX(...,479)`) | RS=config.rs:1128-1140 | evidence: no selection band at all (the only cue for the open device) and no clip width, so a long device name runs over the scrollbar/framework.

P2 | Audio page: initial list highlight | C=ft2_audioselector.c:168-175 (highlights the current device, else index 0 "default audio device always on top") | RS=config.rs:495,512 keyed on `dev_out_sel`/`dev_in_sel`, which default to -1 (config.rs:266,269) | evidence: on first open nothing is highlighted although the port's list also leads with the default entry (`enumerate_devices`, tested at main.rs:17677).

P2 | Load config: invalid-file message | C=ft2_config.c:328,353 (`"Error loading config: the config file is not valid!"` for a bad id/checksum, distinct from :305 "Error opening config file for reading!") | RS=main.rs:6374-6381 maps every failure to "Error opening config file for reading!" | evidence: a corrupt-but-openable FT2.CFG reports the wrong reason (the port does parse `checksum_ok` at main.rs:6489 but only for the high-score table).

P2 | Palette shading at contrast 0 | C=ft2_palette.c:143-146 (`if (contrast < 1) contrast = 1;`) | RS=config.rs:903-904 (no clamp, `y = contrast/40`) | evidence: with the bar dragged to 0 the port multiplies by `exp(0)=1` (flat shades) where C uses contrast 1.

P2 | Config page hotkeys: modifier side | C=ft2_keyboard.c:1236-1305 (Ctrl+1..4 → `editor.currConfigScreen = n; showConfigScreen(); checkRadioButton(RB_CONFIG_*)`, all gated on **left** Ctrl; Alt+Shift/Alt macro slots gated on left Alt/Shift) | RS=main.rs:4924-4926 + main.rs:5323-5336 (`ctrl`/`alt` from any side; page mapping 1..4 correct) | evidence: right-Ctrl+digit opens a config page in the port and not in C.

INFO | Sanctioned / no action | C=ft2_config.c:2163-2175 (`cbPixelFilter` recreates the texture; `cbStretchImage` only matters in fullscreen) | RS=main.rs:3102-3103 | evidence: the port applies the filter per frame in its draw model and stretch is fullscreen-only in C too, so both checkboxes match in effect; the always-visible "Re-scan" button (main.rs:2736-2743, drawn unconditionally at config.rs) vs C's `if (audio.rescanAudioDevicesSupported)` gate (ft2_config.c:1149-1150) is a permanent single-device-build difference; press-time commit of every config widget is on the sanctioned list.

## Per-surface verdicts

- Config open/close (Exit, Ctrl+1..4, page selector radios): **LIVE-OK** (P2 modifier side).
- Left panel Reset / Load / Save / Exit: **WRONG** / **PARTIAL** / **PARTIAL** / **LIVE-OK** (P1-3, P1-15, P1-13+14, P2 msg).
- Left panel Auto save + its label: **WRONG** (P1-1).
- Audio page radios (latency, bit depth, interpolation, output rate, input rate, freq slides): **LIVE-OK** — rects/labels match C's tables and rate/latency queue `pending_audio_reinit` (main.rs:2662,2692) like C's `setNewAudioSettings()`.
- Audio page output device list (rows/arrows/scrollbar/wheel/Re-scan): **PARTIAL** (P1-4 selection is cosmetic; arrows, scrollbar rects (365,29,18,43) = C ft2_scrollbars.c, and wheel band 110..355 match).
- Audio page input device list: **LIVE-OK** (drives `sampling::start`, main.rs:5409; rate map matches C's `INPUT_FREQ_*`).
- Audio page amp + master-vol (arrows, scrollbar, readouts): **WRONG** (P1-6, P1-7).
- Audio page Precise BPM / Vol. ramp checkboxes: **LIVE-OK** (rects 389,158 / 522,158 = ft2_checkboxes.c:91-92; pushed via `push_audio_config`).
- Layout page pattern checkboxes + max-chans + font + scopes + mouse-shape radios: **LIVE-OK** (rects = ft2_radiobuttons.c:117-137, ft2_checkboxes.c:92-101) except the P1 defaults and P2 hit rects.
- Layout page mouse-busy radios: **WRONG** (P1-11).
- Layout page Accidental: **LIVE-OK** behaviour, **P2** sprite.
- Layout page palette editor (entry radios, preset radios, R/G/B arrows+bars, contrast row, guard boxes, "Palette:" hex + swatch, live theme): **LIVE-OK** except P1-16 (stale contrast bar) and the P2 contrast-0 shading; guards match `paletteDragMoved` (ft2_palette.c:122-138).
- Misc page dir-sort radios, checkbox groups, quantize/transp/sens arrows, MIDI-record checkbox group: **LIVE-OK** except P1-9/10/12 and the P2 readouts.
- Misc page "Original FT2 pattern layout": **WRONG** (P1-8).
- Misc page window-size radios: **WRONG** (P1-2, plus the missing fullscreen refusal box).
- Misc page video checkboxes (VSync off / Fullscreen / Stretched / Pixel filter): **PARTIAL** (behaviour OK per sanctioned notes, two missing okBoxes).
- Misc page default-directory text boxes: **DEAD** (P1-5) — draw rects/content/maxc correct.
- MIDI page list arrows + scrollbar + wheel: **LIVE-OK** (rects 483,2 / 483,158 / 483,15,18,143 = ft2_pushbuttons.c CONFIG MIDI group + ft2_scrollbars.c).
- MIDI page device row click: **DEAD** (P0-1).
- MIDI page list draw: **PARTIAL** (P2 band/clip).
- Config page input routing/ownership (chrome dead under the band, page gating): **LIVE-OK** (matches C's per-page show/hide sets; sanctioned draw/input model).

## Counts

- **P0: 1**
- **P1: 15**
- **P2: 8**
- **INFO: 1** (grouped)

### Three worst

1. **P0-1** MIDI input-device row click is unreachable (`nibbles_input` never owns the Config zone) — the MIDI page's core action is missing, and ledger row 5 records it as DONE.
2. **P1-2 / P1-1 pair** on-screen controls that do the wrong thing: window-size 2x↔3x swap (visible dot + wrong scale) and the Auto save box that is dead on three of four pages.
3. **P1-13/P1-14 + P1-6/P1-9/P1-10/P1-12** Save/Load loses a whole set of page state (latency, scope style, ten Misc/Layout checkboxes, amp ceiling, arrow steps and ranges differ from C), so a saved configuration drifts between the two programs.
