# Full-feature parity audit (2026-12-16) — interim, 4 of 14 areas

Method: one read-only auditor per area, each reading the original C
(`/home/stoyan/repo/ft2-clone/src`) against the port line-by-line, every
finding carrying `C=<file:line>` + port location. P0 = normal-use behavior
differs; P1 = edge/message/range; P2 = cosmetic. Parent session
spot-verified flagged claims against the C source before listing them.
Sanctioned deviations (user-ordered: single-cell mark, no-maximize, scope
centering, no hand-edit pause, press-time commit, chrome zone model) are
excluded from counts.

Status: DONE — chrome, pattern-ed, edit-ops, samp-ed.
RUNNING — inst-ed, config, diskop, smpfx-wav-trim, widgets, replayer-gui,
keyboard, about-help-sysreq, midi, loaders.

## A. Main-screen chrome — 2 P0, 5 P1, 2 P2

- P0 BPM arrows go below C's floor 32 (C ft2_pattern_ed.c:1741-1752; port
  nudge_bpm floors at 1 — verified personally). Port can show/push BPM 1..31.
- P0 Speed arrows cannot reach 0 (C ft2_pattern_ed.c:1792-1803 floors at 0;
  port floors at 1 — verified personally). FT2's tick-stop state unreachable.
- P1 Expd./Srnk. never remap the cursor row (C halves/doubles+clamps it).
- P1 Sample-list scrollbar thumb drawn frozen at 0 (C tracks bank offset).
- P1 Extended editor draws a phantom "Swap Bank" at (590,144) C never draws
  (C repositions the same button to (162,35) "Swap B.").
- P1 Row numbers always hex: the "Hex row numbers" config checkbox is inert
  for the pattern draw (C ft2_pattern_draw.c:339 decimal mode missing).
- P1 Channel scrollbar page hardcoded 8 vs C's numChannelsShown (thumb/
  geometry disagree at 4/6/12 shown).
- P2 2-channel/10-channel empty-column border boxes missing;
  P2 ext Sng.len/Repst hexOutBg-vs-fg (cosmetic).

## B. Pattern editor — 1 P0, 8 P1, 4 P2

- P0 Extended editor mouse mapping: press region hardcoded y>=176 and row
  map uses the non-extended band table (C ext table: y1=71, 19 upper rows).
  Top ~105px click-dead, rows mis-mapped throughout. Matches the user's
  "extended is broken" complaint pattern.
- P1 Stretch mode row map uses 8px pitch (C 11px, 9 upper rows) — most of
  the visible area mis-maps with stretch on.
- P1 Mark block overlay: hardcoded end-channel +8, non-extended bands, 8px
  pitch — rightmost columns/stretch/extended draw XOR garbage or nothing.
- P1 Drag x-edge scroll pages ±shown per event; C steps ONE channel per event.
- P1 Mark drag: no y clamp, no visible-bottom row clamp (C clamps both).
- P1 First-click mark anchor uses stale cursor_row while playing (anchor
  disagrees with the live-row extension path mid-drag).
- P1 Hardcoded 8-column window gate (chan-scroll visibility, chans_vis,
  TAB/arrows window steps, extended bottom bar forced away, data clamp 396
  vs 382 in ext). Wrong in 4/6/10/12-col layouts.
- P1 Edit-cursor slot walk ignores the hidden volume column (C skips the two
  VOL slots; port walks dead slots, wraps after 8 not 6).
- P1 UP/DOWN row keys dead while playing (C edits song.row / forces next row).
- P2 cursor box y 1px high; P2 cursor x table only the vol-shown-8-col row;
  P2 right-click clear has no x bounds; P2 mark clamp reads stale order mirror.

## C. Edit operations — 2 P0, 11 P1, 6 P2

- P0 Adv-edit masking page is cosmetic: checkboxes toggle mirror arrays;
  copy_mask_enable/copy_mask/transp_mask never change; initial state also
  wrong (C: enable+C+P checked).
- P0 Remap Block remaps patterns numbered like the mark channels (C remaps
  the EDITED pattern, rows markY1..markY2-1; port also off-by-one inclusive).
- P1 pastePattern: C's "Adjust pattern length...?" Yes/No never asked.
- P1 Transpose overflow: C's "N note(s) will be erased! Proceed?" never asked.
- P1 Shift+Backspace deletes the CURSOR row; C deletes the row ABOVE cursor
  (C ft2_edit.c:829-831 does row-- before the shift loop). Ledger DONE claim
  was CLAIM-WRONG.
- P1 Insert/Backspace row ops dead in REC-PATT/REC-SONG (C allows them).
- P1 No modified-flag on insert/delete/cell-delete/remap/expand/shrink —
  port quits without asking after those edits.
- P1 remap* never re-syncs the audio thread (inaudible until another op).
- P1 Remap Song scope: port walks order list; C walks all allocated patterns.
- P1 transpose/remap/expand/shrink ignore the Edit-patt arrow override
  (act on order-slot pattern, not editor_pattern, after Ptn. arrows).
- P1 Expd./Srnk. leave row+mark stale, dead on unallocated patterns (C still
  doubles/halves the length), never pushed to engine.
- P1 Patt-len dn arrow doesn't clamp cursor/mark like C's setPatternLen.
- P2 copy* over-sets modified; Alt+F5 paste-block stale row; Ctrl+Alt+Enter
  skips insert; cutBlock arms buffer on unallocated pattern; degenerate-case
  cursor clears missing; Delete skips killPatternIfUnused.

## D. Sample editor — 4 P0, 12 P1, 4 P2

- P0 Crop is INVERTED: C keeps ONLY the marked range; port keeps head+tail
  and drops the mark. (C ft2_sample_ed.c:2122-2152)
- P0 Cut silences instead of cutting: C memmoves the tail over the range and
  shrinks the sample; port zeroes in place. Loop rebase + DISABLE_LOOP missing.
- P0 Paste with a marked range: C resizes (head+copy+tail, loop adjust,
  Rx2=Rx1+copySize, "Not enough room" box); port overwrites in place and
  destroys the tail.
- P0 8/16-bit radios: C asks "Pre-convert sample data?" (No = reinterpret
  bytes, no data change); port always converts, never asks, flips flag even
  on empty samples.
- P1 loop radios: No-loop keeps loop fields in C (port zeroes); Forward/
  Pingpong default the loop to the whole sample when empty (port leaves 0-len).
- P1 Paste overwrite confirm ("sample is not empty...") missing.
- P1 Clear S. confirm missing; Min. messages+confirm missing.
- P1 "Show r." band button with empty range: C pops "Cannot show empty
  range!"; port button does nothing.
- P1 Wheel over waveform: Shift+wheel must scroll (port zooms); wheel must
  die while a sysreq/text box is open (port zooms behind the box).
- P1 Range/pin/hand-edit drags stall outside y 174..328 (C keeps dispatching
  to the grabbed object, clamped).
- P1 SE note readout hardcodes sharps (ignores the flats config flag).
- P1 "Get maximum scale" ignores the marked range.
- P1 Sign + 16-bit Byte-swap apply only to the mark; C always processes the
  whole sample (ledger CLAIM-WRONG for "exact semantics").
- P1 Resample: missing C's sanitize (relativeNote clamp -48..71, loop
  disable when out of range).
- P2 mix rounding truncates vs C round-to-nearest; right-shift scope;
  wheel scrolls banks behind the modal volume box; waveform separator rows
  173/328 never cleared.

## Ledger corrections found so far

- "insertPatternLine/deletePatternLine ... delete shift starts at the cursor
  row like C :831" — WRONG (off-by-one, see C above).
- Keyboard row: "arrows ... cursor wrap fully audited" — WRONG for the
  no-vol-column layout (slot walk) and playing-time UP/DOWN.
- "Chrome visibility model ... extended re-shows the normal swap button" —
  WRONG (C re-shows the REPOSITIONED button only; (590,144) is never drawn
  under extended).
- Section-4 "SE cut/copy/paste/crop verified done" — WRONG (P0s above).

## Fix queue (interim, by user-impact)

1. Sample editor data ops: Crop inversion, Cut, Paste, bit-depth radios,
   confirm boxes (4 P0 + confirmations — data-loss bugs).
2. Chrome tempo arrows (BPM floor 32, Speed floor 0) — trivial, always seen.
3. Pattern editor non-8-column + extended + stretch geometry (press region,
   row map, mark overlay, gate, one-step edge scroll) — one coherent round
   with the pattCoord tables ported properly.
4. Mark anchor while playing + playing-time UP/DOWN.
5. Adv-edit masking page wiring + Remap Block/Song + transpose overflow box
   + paste length box + modified flags + row-above delete.
6. Expd./Srnk./Patt-len row-mark-engine tails.
7. Rest of the P1s per area.

Remaining 10 areas will append to this file as their auditors land.

## Status after parity round 1 (commit 06b2ae2, 2026-12-16)

Fixed in 06b2ae2 (198 tests green, clippy 0, release 0/0):

- samp-ed P0 x4: Cut deletes+rebases (was zero-out), Crop keeps ONLY the mark
  (was inverted), Paste resizes head+copy+tail with C loop adjust and the
  "Not enough room in sample!" box, depth radios ask "Pre-convert sample
  data?" (No = reinterpret same bytes).
- samp-ed P1: paste-overwrite confirm, Clear/Minimize confirms + the two
  minimize messages, loop radios keep loop fields and default whole-sample
  loops, "Show r." band button pops the empty-range box.
- edit-ops P0 x2: Adv-edit masking page now drives the real copyMaskEnable/
  copyMask/transpMask (P column mirrors C's decorative pasteMask) with C's
  initial state; Remap Block now remaps the EDITED pattern rows markY1..markY2
  (exclusive), and remap* re-syncs the engine + flags modified; remapSong
  walks every allocated pattern.
- edit-ops P1: pastePattern "Adjust pattern length...?" confirm; transpose
  "%u note(s) will be erased! Proceed?" confirm; Shift+Backspace deletes the
  row ABOVE the cursor (C row--); insert/delete row ops live in RECPATT/
  RECSONG; all row/cell ops + expand/shrink/transpose flag modified;
  expand/shrink use the edited-pattern override, remap cursor+mark, push to
  the engine; Patt-len arrows clamp cursor/mark into the new length.
- chrome P0 x2: BPM down floors at 32, speed down reaches 0.

Still open (queued, next rounds):

- pattern-ed P0/P1 cluster: extended-editor mouse map (press region y1=71,
  ext row table), stretch row map, mark-block draw endCh/stretch bands,
  x-edge drag scroll step (verify C branch first), row_at_y clamps, first-
  click anchor while playing, numChannelsShown window rules, no-vol slot
  skipping, UP/DOWN row move while playing.
- chrome P1: Expd./Srnk. cursor remap is now FIXED (06b2ae2); remaining:
  sample-list scrollbar thumb tracks sampleBankOffset, phantom Swap Bank in
  extended, hex/dec row numbers from the config flag, channel scrollbar page
  = numChannelsShown.
- samp-ed P1: Shift+wheel scrolls sample data (plain wheel zooms), wheel dead
  while a dialog is open, drags keep updating outside the waveform band, flat
  note table with the flats flag, Get-max-scale uses the marked range,
  Sign/Byte-swap always whole-sample, Resample sanitizes loop+rel-note.
- inst-ed: 1 P0 (env point insert off-by-one), 4 P1 (selected-point
  lifecycle, song-modified on editor edits, empty-slot display, transpose
  overlay input) - see docs/parity_audit_raw/inst-ed.md.
- Remaining audit areas still running serially: config, disk-op,
  smpfx/WAV/trim, widget mechanics, transport/loops/VU/scope, keyboard,
  about/help/dialogs/events, MIDI, loaders.

## Status after parity round 2 (commits 19e6f1a + inst-ed batch)
- Pattern editor batch DONE: ext hit-test/row map, mark geometry, one-channel edge scroll, hex/dec rows, chan-bar page/shown, cursor tables, no-vol slot skip, UP/DOWN while playing, ext Swap B., sample-list thumb.
- Instrument editor batch DONE: env Add tail shift (P0), selected-point lifecycle (reset on instr change, clamp on refresh/delete), song_modified on every edit path (env buttons, graph drag, field arrows, scrollbar drag, octave buttons, checkbox/radio release, preset read), empty-slot display falls back to instrument 0 with VOL 40/PAN 80 pins and "0Hz"/"C-3" readouts, editor stays fully live behind the transpose overlay, port-only envelope playback tick line removed (C has none).
- Audit run stopped per user order after 5/14 areas (chrome, pattern-ed, edit-ops, samp-ed, inst-ed). Remaining un-audited: config, diskop, scope, sysreq, keyb, wav, trim, replayer, misc.
- Fix queue left: chrome P1s (Expd./Srnk. row remap DONE in round 1; sample-list thumb DONE round 2; phantom Swap DONE round 2) -- chrome queue is now clear; samp-ed/inst-ed queues clear. Next: re-run the 9 missing audit areas (serial) when the user asks.

## Second audit half (serial run ed199d0a): verdicts + round 3
Areas: config, diskop, smpfx-wav-trim, widgets, replayer-gui, keyboard, about-help-sysreq, midi, loaders.
P0 counts (verified against C before fixing): config 1, diskop 1, keyboard 2, midi 3, widgets 1, smpfx 2, about-help-sysreq 1. ALL FIXED in round 3:
- diskop Ctrl+D now builds the state (was: stale pixels + dead clicks under a click-swallowing page).
- SPACE inside a name box is text, never transport (C ft2_keyboard.c:143).
- Instrument/sample name boxes bind through the bank offsets like C updateTextBoxPointers (row i edits instrument 1+bank+i); sample boxes dead for instrument 0 like C's NULL pointers.
- Volume column types via C key2VolTab (0-4, '-', '+', d u s v p l r m -> 0..14; digits 5-9 are NOT valid there), effect column via key2EfxTab (a-f = 0..15, g-z = 0x10..0x23).
- smpfx Saw: C's int16 narrowing WRAPS (full-range saw); X-Fade pingpong: C's single-branch dispatch on x1<=loopStart.
- MIDI: Enable-MIDI checkbox now gates all input (drain+zero live pitch/vibrato like C's callback gate); device-list row click moved to the config dispatcher (was trapped in the Nibbles handler); note-off releases held channels via replayer key-off (recRelease cell write not carried; C default off = same behavior); pitch bend now bends the voice period in the replayer, both branches, after the 32000 check like ft2_replayer.c:1787.
- File drag-and-drop loads: eframe dropped_files -> loadDroppedFile C flow (dialog-up ignore, 2GB box, 128MB confirm, INSTR-by-magic -> instrument, MODULE -> unsaved-confirm + load, else sample).
P1 queue (75) is next; loaders report still pending when this landed.

## Round 4 (loaders/replayer/transport/config chrome)
Loaders: setupLoadedModule fixups for every format (odd-channel even-up + 2..32 clamp, len 1..256, BPM 32..255, speed 1..31 + initial, RepSt wrap, globalVol 64, pattern rows/cells sanitize); failed loads keep the loaded song and answer with C's okBoxes; play mode resumes after diskop/drop loads (handleOldPlayMode); empty-file and zero-instrument sample boxes; diskop extension filters per C (module xm/ft/nst/stk/mod/s3m/stm/fst/digi/bem/it + wav in WAV mode; instr .xi; sample iff..brr; .xp/.xt).
Replayer: live BPM mirrored to the chrome like setSyncedReplayerVars (F xy now updates the readout and pos-editor pushes no longer stomp it); playback clock resets on play start (startPlaying resetPlaybackTime); Seek restores initial speed at speed 0 (setNewSongPos FT2 fix); every setNewSongPos family lands on row 0; all four play/rec buttons start at row 0; pbPosEd* arrows set the modified flag (BPM/Speed/edit-patt do not); Len down clamps RepSt. and songPos.
Config/help/about: mouse-busy radios corrected (Vogue=GLASS(2), Mr.H=CLOCK(0), persisted in C's encoding); quit type-1 messages get C's OK+Cancel pair; About/Help exit the extended editor on open; help scroll keeps a full 15-row page per the scrollbar end-page clamp; About version line matches C's "v2.30 (__DATE__)".
Already fixed by earlier rounds: cfg reset confirm (CfgReset), stop cleanup matches C's default killNotes-on-stop.
Still queued: config persistence for latency/scope + ten Misc/Layout fields, audio device list clicks, amp/master-vol steps, MIDI transp range -72..72, recMIDIChn wrap, autosave checkbox, window-size radios, dir textboxes, wheel clamps, contrast-bar sync, keyboard repeat (G6), diskop path bar/sort/hold-drag/per-item paths, wav stop-down clamp, sysreq accelerators.

## Round 4c (diskop cluster)
Set path = C inputBox(1) "Enter new directory path:" prompt (prefilled, empty-name and bad-path boxes); list hides dot entries and starts at dir_pos 0 like the read thread; sort = case-insensitive, EXT.FILENAME key by default honoring the Dir-sorting-priority radios; save-as group shows the item's real radios (XI / RAW,IFF,WAV / XP / XT) and the filename follows the format via changeFilenameExt; list refreshes after save; cd keeps the typed save name; Enter is not a diskop key (C has no handler); wheel over diskop scrolls the list only on the disk-op column while the instrument/sample rows stay live at x>=421 like ft2_mouse.c:547.

## Round 4d (config persistence + key repeat)
Auto save hit-tests on every config page; the page-level Reset asks the okBox first and only resets on Yes; specialFlags now round-trips latency (BUFFSIZE_*), scope style (LINED_SCOPES) and BITDEPTH_16/32; multiRec/multiKeyJazz/ptnCutToBuffer/cfg_SortPriority persist at C's offsets; load sanitation matches C (interp>=6 -> Sinc8, quantize must be 1/2/4/8/16 else 16, font clamped 0..3, mouse-busy only CLOCK=0/GLASS=2); load re-opens the audio device like setNewAudioSettings; defaults move to C's template (software mouse unchecked, boost '01', lined scopes). Key auto-repeat now feeds the main handler exactly like C's SDL loop (everything but Nibbles): held note keys re-record, arrows walk.

## Round 4e (audio output device selection)
Player::new_dev opens the CHOSEN cpal device by description name (C setNewAudioSettings opens audio.currOutputDevice); config row click on the output list now reopens the device, C's 'Couldn't open audio output device!' box on failure with fallback to the previously working device (C lastWorkingAudio); the selection persists through audiodev.ini next to FT2.CFG (line 1 out, line 2 in, space = none, C saveAudioDevicesToConfig) and is picked up at startup and on the Load button like C's init read.

## Round 4f (dialog key accelerators)
okBox-style dialogs answer to C's shortCut table: O (OK), C (Cancel/Mix-to-mono), Y/N, E/S/I (song-clear), L/R (stereo loader), M/S (sampling), P (Preview) — in sysreq dialogs and in the sample-effect filter dialog (O/P/C via its own button row). ESC ignores auto-repeat like C's guard against a held-down ESC closing a fresh box; Enter still selects button 1; letters that match no button are swallowed while a box is up, as in C's blocking loop.

## Round 4g (config not-applied, wav/smpfx tail, P2 tail)
VSync/Fullscreen toggles now raise C's 'This setting is not applied until you close and reopen the program.' okBox with the working Don't-show-again checkbox (dontShowAgainFlags bit 32 persisted at gcc-verified offset 53). Wav renderer: changeFilenameExt(.wav) + raw disk-op filename (no invented 'render.wav'), overwrite prompt gated on cfg_OverwriteWarning, setAudioAmp fed config.boostLevel/masterVol like C, 2GB cap box. smpfx: every apply sets the modified flag; Preview no longer poisons Undo or clears the mark (C applies to the memcpy'd copy); sub-bass/sub-treble honor the mark range; square-wave length box checks the range before evenness; amplitude box drops the un-C range message. P2: Help stays above About per handleRedrawing, diskop size column shows '>2GB' and jumps k->MB, '..' stays renamable, window title tracks C updateWindowTitle ('Fasttracker II clone v2.30 - "file" (unsaved)').
Ledger (open P2/INFO, deliberate): diskop list held-drag autoscroll and arrow-button repeat, list press x-bounds, Preview audition length/loop handling, delete/rename mouse-mode key revert, okBox chrome 1px/button auto-widen, config device-list wheel bounds.
