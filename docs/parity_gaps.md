# ft2-gui parity gap audit vs ft2-clone (C)

Method: every row of C's pushbutton table (ft2_pushbuttons.c, 284 rows), the
scrollbar/checkbox/radio tables, the keyboard table (ft2_keyboard.c) and the
mouse handlers were extracted and cross-referenced against the Rust dispatch
(main.rs hit lists, samp_ed_press, sfx_press, inst_ed block, config_input,
diskop_button). Statuses: DONE / PARTIAL / DEAD (drawn, no handler) / MISSING.

## 1. Screens and subsystems never ported

| # | Area | C source | Status |
|---|------|----------|--------|
| 1 | ~~Extended pattern editor~~ | DONE: the Extend button enters `ui.extendedPatternEditor` (all top screens hidden like C), Exit at (115,35,46,16) leaves it; ext coord-table rows (19/20-row bands at y71), ext framework lines, `draw_main_chrome_ext` with C's ext widget rects (pos-ed y38/20/35/3/17, Swap B., Ptn./Ln. arrows, Sng.len./Repst. readouts, y56 status row, two-column switcher, two-row bank buttons) and ext hit dispatch |
| 2 | ~~Trim screen~~ | DONE (trim.rs): C's drawTrimScreen layout (two frameworks, six checkboxes at C's rects, Calculate/Trim buttons, three right-aligned readouts with formatBytes or "Unknown"), C's size estimation (calculateXMSize with packed pattern size and instrument/sample header accounting, calculateTrimSize dry run on a clone) and the live wipe pipeline (unused samples with LUT reorder, sample data after loop, 8-bit conversion via >>8, channel shrink to even count, unused pattern relocation with order-list remap, unused instrument relocation with note remap); the Trim button raises C's confirmation request and the done path clamps the channel offset/cursor and refreshes the readouts |
| 3 | ~~Wav. Render screen~~ | DONE (wav.rs): C's screen layout (frameworks, labels, bit-depth radios, individual-tracks checkbox, the six readouts, Export/Exit and the eight arrow buttons with C's arrow glyphs), C's frequency step table, amp clamps 1..32, start/stop pos chains clamped to songLength-1, and the offline render: a fresh Engine at the render rate with C's amp/master/32-bit setup, global volume 64, play from the start position until the stop position at row 0/tick 1 (or speed 0), written as 16-bit PCM or 32-bit float WAV with C's header. Entered from the disk-op screen when a module save uses WAV mode (C ft2_diskop.c:911); the overwrite request gates the write. | render_offline_channel isolates one channel via dont_render_this_channel set after the start-of-play reset, and the GUI writes C's "%s (ch %02d of %02d).wav" per channel |
| 4 | Extended sample editor operations | 12 buttons: Clr. c.bf, Sign, Backw., B. swap, Fix DC, Copy ins., Copy smp., Xchg ins., Xchg smp. are wired (Sign/Backw./B.swap/Fix DC corrected to C's exact semantics: sign-bit XOR, marked-range reversal, byte-pair swap with C's 8-bit confirmation request, rounded-mean DC subtraction over the marked range, pads/taps refixed like C's fixSample). Echo, Resample and Mix smp. are ported as C's modal boxes (ft2_sample_ed_features.c): double-framed windows with C's widget rects, readouts (signed h.tones + new-size hex, echo num/distance<<4/fade% + add-memory checkbox, balance dec3), arrow clamps, scrollbar drags and C's apply algorithms (nearest-neighbour 32.32 resample with relative-note/loop scaling, echo taps at distance*16 with fade ratio and optional memory extension, balance-weighted mix at the destination depth); Enter applies like C's sysReqEnter |
| 5 | ~~MIDI input subsystem~~ | DONE: midir backend (ft2_midi.c semantics); startup enumeration into the config MIDI list, row-click open, midiInKeyAction/midiInControlChange/midiInPitchBendChange on the GUI thread, Command::MidiChans live sync; the instrument-editor extension MIDI widgets (enable, mute computer, transmit channel, program, bender range) are drawn and scrollable per commit cdf0a71 |

## 2. Drawn but not wired (dead controls)

| # | Control | C callback | Location |
|---|---------|------------|----------|
| 6 | ~~Sample-list up/down arrows~~ | sampleListScrollUp/Down | DONE: dispatched as scrollbar pos +-1 (C scrollBarScrollUp/Down on SB_SAMPLE_LIST, page 5 / end 16) |
| 7 | ~~"Extend" menu button~~ | patternEditorExtended | DONE: the extend arm sets ui.extendedPatternEditor and hides every top screen like C |
| 8 | ~~12 extended-sample-editor buttons~~ | see #4 | DONE: all twelve wired per row 4 (the row was stale - they dispatch from the ext-SE block, not dead) |

## 3. Partial coverage

| # | Area | Gap detail |
|---|------|------------|
| 9 | Disk op. screen | wired: root, parent, refresh, setpath, list up/down, exit, Make dir (text inputBox + C's empty-name/create-failed boxes), Rename (mouse mode + prefilled inputBox + C's dir/file messages), Delete (mouse mode + yes-confirm okBox + C's access-denied boxes), Save (C's filename validation chain + overwrite okBox + sample WAV writer). drive 1-8 buttons are Windows-only in C (N/A on Linux); the instrument (.xi), pattern (.xp) and track (.xt) savers are DONE (saver.rs save_instr/save_pattern/save_track with the C header layouts and boxes); The .xp/.xt loaders are DONE (loader/xpat.rs with C's sanitize pass and row clamps, dispatched per item from the file list with C's openFile permission/2GB/128MB boxes); the .xi instrument loader is DONE (loader/xi.rs: v1.01/v1.02 headers, delta-decoded data with C's stereo L+R mixing, fixString name trimming, sanitize/fix-edges tail, >16-sample and stereo warning boxes, zero-instrument guard); the sample loader is DONE for the uncompressed formats (loader/smp_load.rs: detection, RAW, IFF 8SVX/16SV with VHDR/NAME/BODY, WAV with fmt/data/smpl/xtra/INAM chunks, 8/16-bit paths with C's stereo decimation quirks and 24/32/float peak-normalized 16-bit conversion, C's error boxes and the stereo channel request); FLAC/OGG/MP3/AIFF are DONE via the symphonia crate (probe + per-track decode copied to signed 16-bit interleaved, C's stereo request and decimation, C's per-format mono/stereo messages); BRR is DONE too (loader/smp_load.rs detect_brr/load_brr with C's block walk and decodeSample); the XM and MOD module savers are DONE (ft2-core saver.rs save_xm/save_mod with round-trip tests) (ft2-core saver.rs, wired into the disk-op save with a save-reload round-trip test) |
| 10 | ~~Save rng. button~~ | DONE: C's saveRange chain ported (ft2_sample_ed.c:1669): range guard, "No range specified!", filename input box with C's validation chain, .wav extension replacement, overwrite request, range-limited WAV writer |
| 11 | ~~Config screen~~ | DONE: config_io.rs mirrors C's FT2.CFG (packed offsets, xor obfuscation, NI checksum) with Reset/Load/Save/Exit wired and startup pickup |
| 12b | Pattern layout variants | DONE: ptnFont frame selection (font4 frames 0-3, font5 frames 4-7 for the no-vol-column glyphs), the accidental sharp/flat note tables (ptnAcc), the no-volume-column layout (C's showInstrNumNoVolColumn/showEfxNoVolColumn offsets and FONT5 16-wide cells), C's alt-layout marker gates on the zero cases, the per-tier marker xStart/xDelta fixes (the instrument font3 tier is 1/4 and the vol/efx dots follow C's tiers), and the Misc page checkbox remap (recTrueInsert at (212,133,180,24), alt pattern layout at (212,159,174,12)); the row-8 dump is bit-exact vs the reference with all flags live |
| 12 | ~~Record mode~~ | DONE: the non-quantized record path writes C's note-delay effect (efx 0x0E + 0xD0+tick); record_note_v now also carries C's guard form and volume-column write |
| 13 | Keyboard | numpad bank switcher (KP_ENTER = swap bank, KP_DIVIDE/MULTIPLY/MINUS + Plus-held banks 11-15, C ft2_keyboard.c) not ported - egui 0.38 collapses numpad keys to main-row logical keys, permanent exclusion; the rest of the key table fully audited against C ft2_keyboard.c this round: grave editRowSkip cycle with both wraps, F9-F12 jump slots, F1-F8 modifier variants, arrows+shift/alt matrix (inc/dec instrument, mark move, cursor wrap), TAB/shift+TAB channel steps with slot reset, INSERT/BACKSPACE line+note variants, side-key transports, and the two gates found missing are now wired: Backspace in the disk-op list walks to the parent directory (C :582 diskOpGoParent) and Delete in the sample editor cuts the marked range (C :371 sampCut); insertPatternLine/deletePatternLine now carry C's recTrueInsert-gated setPatternLen (ft2_edit.c:754/858) and the delete shift starts at the cursor row like C :831; held-key retriggering while entering notes in edit mode is C's own OS auto-repeat behavior - the repeat gate (ft2_keyboard.c:131-138) only suppresses repeats in Nibbles, so every OS repeat re-runs recordNote in edit mode (cell write plus immediate tone) - the port is 1:1 and must not be 'fixed'; in jam mode C's kch guard swallows repeats so a held key plays once, which the port mirrors |
| 14 | ~~Name text boxes~~ | DONE: right-click activates the sample/instrument name boxes, left-click the song name, with C's caret placement, in-place editing and maxc caps |
| 15 | Pushbutton hold-repeat | C's per-button preDelay/delayFrames auto-repeat while held is not ported (all buttons fire once per press) — known accepted deviation; related timing deviation: C fires pushbutton callbacks on mouse release (ft2_mouse.c testPushButtonMouseRelease) while the port fires on press, so a press dragged off the button fires here and not in C — same single-fire count, different instant |
| 15b | ~~Sample hand-edit audio~~ | User-ordered deviation (2026-12-15): C pauses the device while hand-drawing (pauseAudio ft2_audio.c:767, resumeAudio :788); the port keeps the song playing through hand-edit/draw - no Command::Pause is sent. The pause plumbing (Player::pause, engine device_paused gate) stays for future use |
| 16 | Mouse cursors | DONE: gen_gfxdata decodes C's ft2_bmp_mouse.c sheets (13 idle blocks = 3 mouse modes x 4 idle shapes + text-edit, busy clock 5 frames, busy hourglass 22 frames) into palette-index arrays; ft2-gui hides the OS cursor and blits the selected 26x23 block at the pointer with C's text-edit bias (-2,-6), disk-op delete/rename mode blocks and C's busy animation rates (clock ping-pong every 7 frames, hourglass cycle every 5); winit cannot install a custom X cursor image so both mouse modes draw the sprite (documented deviation) |
| 17 | Note-off key | C-faithful: Caps Lock or the non-US <>| key (ft2_keyboard.c:48). Two user-requested alternatives were tried and rejected: left Alt never reaches the app on this desktop, and the left Windows key is intercepted by the OS |
| 20 | Pos-editor arrows | Settled by user reports: the song-position arrows step the order list the way it reads (up = previous order, floor 0; down = next order, clamp at the last) and, stopped, the position lives in module.song.song_pos like C's songPos - the chrome and the arrows both read/write that mirror instead of the player's polled position, which is pinned at 0 while stopped and made the arrows look dead or reversed; the pattern-number arrows gained C's stopped-state follow (song.pattNum tracks the new order, the row clamps and editor.editPattern/editor.row follow the !songPlaying branches of pbPosEdPattUp/Down) so the editor actually shows the pattern being stepped |
| 19 | Config theme at startup | DONE: FT2.CFG is read once at startup and applied over the live state including the saved theme (C initConfig / ft2_config.c:190 setPalette(palTable[cfg_StdPalNum])); the palette follows explicit changes only - preset radios, palette-entry edits and contrast arrows - and opening or closing Config never re-reads the file or resets the theme (the Load button on the config screen remains the explicit re-read) |
| 18 | Note-off cut | Parity restored (deviation retired): a note-off cell no longer cuts a plain voice. ft2-clone calls resetVolumes right after keyOff (ft2_replayer.c:1449-1455), restoring outVol from oldVol, so its note-off only cuts through envelope sustain release or the fadeout-on-key-off branch; key_off now mirrors C verbatim (flag + envelope-tick clamp + volume zeroing, pan clamp keyed on the pan envelope flags per the :434 "FT2 logic bug!" line) with no fadeout-speed forcing. Pinned by parity_smoke note_off_cell_keeps_plain_voice_sounding_per_c (plain voice keeps sounding through note-off), note_off_cuts_envelope_instruments_too_per_c (sustain release cuts) and note_off_fades_high_fadeout_instrument_per_c (fadeoutSpeed > fadeoutVol zeroes on the first key-off tick, C's outright cut) |
| 19 | Scope window centering | User-requested deviation: the port centers each scope window on its own mean (ft2-core scope::window_mean, applied in both the unlined and lined draw branches) so a sub-cycle waveform - a long sine played at a pitch whose scope delta packs less than one period into the 288 columns - sits on the line instead of riding above it; C draws the raw window, whose sub-cycle mean offsets the trace (reproduced headlessly at -9.3 px for a 512-sample sine at one sample per column) |
| 20 | Window resize policy | User-ordered: no maximize button at all - the window carries a non-resizable hint from the first frame (winit Resizable(false), restored by the pump on the way out of fullscreen) and fullscreen exists only as the Alt+Enter borderless toggle; before this, clicking the WM maximize button produced a blank strip because this WM presents a maximized GL surface at ~93.5% width while the pixmap underneath is complete (measured: content ends at x=1796 of 1920, pixmap and content_rect both full); the old snap-back watchdog that fought the WM is gone with it |
| 21 | Palette editor visibility | C showPaletteEditor runs unconditionally on the layout page (ft2_config.c:1283) and its scrollers mirror the live palette entry (updatePaletteEditor reads palTable[cfg_StdPalNum]); the port gated the R/G/B + contrast rows behind the user-defined theme and omitted drawCurrentPaletteColor's "Palette:" hex readout + entry swatch — now drawn always with the edits staying behind paletteDragMoved's okBox guards, and the shades/arrows/scrollers read the entry color through FTC_EditOrder (the old radio-slot index shaded Buttons from the wrong base, leaving the button face flat) |
| 22 | Alt+Enter fullscreen | Port-side convenience, C carries no fullscreen binding; this WM ignores winit's fullscreen state so the port maximizes instead, lifting the fixed-size parity pin a frame before the request and returning it after; a per-frame snap-back watchdog keeps C's unresizable-window behavior against user resize attempts while fullscreen is down |
| 23 | Live-voice sample resolution | C resolves every note voice through the instrument's note-to-sample LUT: playTone (ft2_replayer.c:3071) and the replayer tick (:574) both map `note2SampleLUT[note-1]`; `editor.curSmp` feeds only the sample-editor display and its preview command (`curPlaySmp`, :3162/:3225), never a note voice. The port matches everywhere - entry previews, playback and jam alike. A user-ordered deviation pinned the jam voice to the bank pick (`tone_sample_override`); the user retired it the same day ("let's keep back the parity, let's not invent drift") and the machinery is removed, so the keyboard jam maps through the LUT like C |

## 4. Verified done (no action)

Main chrome (transport, rec, pos editor, BPM/speed, edit-patt, patt-len,
transpose screen 32 buttons, add/sub chan, bank switcher + swap, logo/badge
toggle), instrument editor (fields, scrollbars, env add/del/nudge, predef
read/store, radios, piano, playback marker), sample editor (waveform zoom in/
out, range, loop pins, scrollbar, cut/copy/paste/crop, volume modal, effects
sub-screen incl. x-fade/undo, live sampling with device+rate selection),
scopes (mute/solo/rec clicks, per-variant cross), help, about, nibbles, zap,
disk-op navigation, config audio/layout/misc pages, pattern mark drag, block
transpose, wheel scrolling, clock, playback position line.

## 5. Permanent exclusions (do not re-propose)

- Song order list stays inert: C has no click handling for it anywhere in ft2_mouse.c.
- Pos/Ins/Ptn/Len/Rep have no textboxes in C (TB_ enum covers only instrument/
  sample/song-name/diskop/config-dir boxes): display-only plus arrows.

## 6. Suggested fix order (size vs value)

1. Sample-list arrows + Extend button dispatch (small, dead controls)
2. Disk op. drives/make-dir/rename/delete/save (medium)
3. Save rng. dialog (medium)
4. Extended sample editor 12 operations (medium-large)
5. Trim screen (large)
6. Wav. Render screen (medium-large)
7. Extended pattern editor (large)
8. Numpad bank switcher + remaining key-table verification (medium)
9. Name textbox editing (medium)
10. MIDI subsystem (large, engine-level)

## Key bindings audit (2026-12-15, 1:1 against ft2_keyboard.c)

Full sweep of the keycode switch (ft2_keyboard.c:367-1440) against the
port's key chain. Fixed this pass: plain F1-F8 octave setting (the port
handled only the modifier branches; C :434-497 sets curOctave 0-6 on the
plain key, F8 included at 6 - C's own quirk), A/C/R/X/Z sample-editor
modifier branches (rangeAll, sampCopy, sampCrop, sampCut, zoomOut),
ctrl+F fullscreen toggle with extended exit, ctrl+R trim screen, ctrl+D
open-only guard, X alt cut under the SE. Verified already parity: side
keys (RSHIFT rec-pattern, RCTRL song, RALT/MODE pattern, guarded by
!ctrl), SPACE play/stop, TAB cursor tab, arrows incl. mark/ins variants,
PAGEUP/DOWN/HOME/END row jumps, INSERT/BACKSPACE pat trio, ENTER,
F9-F12 jump slots with shift store, letters B/G/H/I/J/K/L?/N/P/Q/T/U/Z
ctrl-alt jumps and screen toggles, digits ctrl = config pages.
Correction (2026-12-15): bare F1-F8 setting the octave is C PARITY, not a
deviation. handleKeys (ft2_keyboard.c:173) runs its switch (:367, F1-F8
cases at :434-497 with the plain curOctave branches) on every event the
modifier gate does not consume; checkModifiedKeys (:703) is the function
behind the keyModifierDown gate (:167) and owns only the letter/digit
combos and the F9-F12 modifier variants. The port mirrors this with
bare_octave_key ahead of the modifier gate. The earlier "user-ordered
deviation" label and the Win-key story were misreads of which switch
holds the F cases.
Closed 2026-12-15: macro slots (writeToMacroSlot/writeFromMacroSlot,
ft2_edit.c:644/667, wired to alt/alt+shift on digits 0-9), showRange
(ft2_sample_ed.c:1473, wired to S-alt under the SE) and the
scale-fade-volume family (ft2_edit.c:1875-1964 with the askForScaleFade
pair dialog, wired to V alt/ctrl/shift). Macros stay session-scoped: C
persists them inside FT2.CFG, the port keeps them out of the serialized
layout to stay byte-compatible with C's file.

## Pressed-state audit round (2026-12-15)

Closed this round: every checkbox and radio blit now switches to C's pressed
sprite (ft2_checkboxes.c:149-153 checked+pressed frame rows, ft2_radiobuttons.h
:205-207 the PRESSED state frame; the port's inst_ed radio blit had been
reading a stale two-frame local array, now it reads the three-frame
gfxdata sheet), the held scan (Ft2App::held_scan) covers the 32 widget rects
screen-gated like their input arms (C tests pushbuttons first and hides the
other screens' widgets, ft2_mouse.c:754-757), and the non-config widget
groups commit on mouse release like C (ft2_checkboxes.c:222-246, radio group
up-commit) through Ft2App::widget_release.

Known remaining deviations (deliberate, not yet fixed):
- Commit timing: the port fires pushbutton actions and config-page widget
  commits on mouse PRESS; C fires them on mouse RELEASE (funcOnUp / checkbox
  up-commit). The pressed-frame animation is parity; only the instant of the
  state change differs. Moving every press arm to a release path is a large
  rework queued as its own round.
- X11 window icon: eframe 0.38's runtime icon setter is Windows/macOS-only
  (native/app_icon.rs) and its winit integration ignores the viewport icon,
  so _NET_WM_ICON stays empty on Linux; the .desktop icon covers the menu.
- Chrome visibility model (resolved 2026-12-16, exact C parity): C's
  hideTopScreen hides the two menu button columns, the pos-ed buttons and
  arrows, the logo/badge, the pos scrollbar, the instrument switcher (bank
  buttons, swap, sample-list arrows and its list scrollbar) and the song
  box, while frameworks, labels, the song-list numbers and the hex fields
  keep drawing; showTopScreen (ft2_gui.c:1228-1252) ends with
  showTopRightMainScreen for every top-left resident (transpose / adv edit
  / wav / trim / se-ext / ie-ext), so under those panels the menus stay
  visible and clickable. They stay hidden only under the full pages (about
  / config / help / nibbles) and the extended editor (hideTopScreen without
  a re-show, ft2_pattern_ed.c:623), where the extended editor re-shows only
  the normal swap button (ft2_pattern_ed.c:656). The port's draw gates now
  follow exactly that set (ChromeState.live = stack chrome_live, per-widget
  gates inside draw_main_chrome), replacing the 2026-12-15 user-ordered
  "right menu row always drawn" deviation, which the 2026-12-16 rule
  "UI/UX always same as original, no drifts unless explicitly ordered"
  revoked. stack.rs chrome_live encodes that set and the zone tree owns the
  input side. Pinned by right_menu_and_banks_survive_residents_but_die_under_pages,
  residents_keep_the_center_columns_extended_drops_them and the stack
  zone-tree tests.

## Nibbles parity round (2026-12-16, 1:1 against ft2_nibbles.c + ft2_sysreqs.c)

Resolved this round (all pinned in nibbles.rs tests or the btn_tests suite):
levels now paint the NIBBLES_STAGES sprite column like C redrawNibblesScreen
(the old "levels not ported" gap is closed; the 6px "empty boxes" in earlier
screenshots were the unrendered sheet, not a color bug); P2 is drawn with
body color like C (5/7 single, 6 pair death); the pair check bleeds BOTH
lives when both heads die in the same tick; the level-up flow is C's:
countdown 0 -> eating number blocks -> okBox "Level N finished!" -> bonus
`0x10000 + (int16_t)((12 - NI_CurSpeed) * 0x2000)` (the Average/Expert wrap
is reproduced, the old u32 bonus was a drift) -> level++, reset round,
countdown from cur_speed (Novice is C's 17, the port had 6); player radios
no longer reset a running game (C only flips config.NI_NumPlayers);
NI_EternalLives is app-global now, it survives leaving the page (C global);
Ctrl+N during play works (C nibblesKeyAdministrator); ESC on the screen runs
C's quit confirmation instead of the app quit box; walls-dark warns and
still starts; the level/cheat boxes pause the tick like C's blocking okBox;
the name prompt is the full C inputBox dialog — window frame, shadow title,
prompt text, real OK/Preview/Cancel pushbuttons with pressed frames drawn
at SYSTEM_REQUEST_Y (91 under the extended editor, matching the input zone,
for every sysreq dialog), release-time commit, Preview auditions the filter
like C sfxPreviewFilter. Remaining Nibbles deltas, deliberate: the
highscore table lives in memory only (C persists Nibbles.dat via
nibblesWriteHighscores — table entries survive within a session, not across
runs); the "cheated" guard uses the port's own insert path; the C config
checkboxes Sur/Scl mirror config.NI_* per C, stored in NibblesState.
