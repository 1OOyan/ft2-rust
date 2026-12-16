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
