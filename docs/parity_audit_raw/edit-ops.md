# Parity audit: EDIT OPERATIONS (ft2_edit.c + pattern-ed handlers vs ft2-gui main.rs)

Audited 2026-12 cycle, read-only. C root /home/stoyan/repo/ft2-clone/src, RS root /home/stoyan/repo/ft2-clone-rs.
Sanctioned deviations honored (press-time commit, chrome model, etc.). pause/resume-music around ops vs
snapshot pattern_edit push treated as architecture-sanctioned, not reported.

## Ledger re-verification (DONE claims)

- parity_gaps row 13 "insertPatternLine/deletePatternLine now carry C's recTrueInsert-gated setPatternLen
  (ft2_edit.c:754/858)" — RE-VERIFIED TRUE: C ft2_edit.c:754 `setPatternLen(curPattern, patternNumRows+config.recTrueInsert)`
  before the shift = RS main.rs:1902-1905 (add = rec_true_insert ? 1 : 0, set_pattern_len before shift);
  C ft2_edit.c:858 `if (config.recTrueInsert && numRows > 1) setPatternLen(curPattern, numRows-1)` = RS main.rs:2046-2049.
- Same row-13 sub-claim "the delete shift starts at the cursor row like C :831" — **CLAIM-WRONG**: C ft2_edit.c:829-831
  executes `row--; editor.row = song.row = row;` BEFORE `for (i = row; ...)`, so the loop starts at cursor-1.
  RS main.rs:2031 decrements only `self.cursor_row` and runs the loop from the pre-decrement row (see finding below).
- Section 4 "transpose screen 32 buttons" — button rects/dispatch RE-VERIFIED TRUE (framework.rs:49-82 == C
  ft2_pushbuttons.c:168-199 exactly; RS main.rs:11783-11810 mode/add decode matches). But the doTranspose
  overflow confirmation (C ft2_edit.c:993-1000) is NOT ported and is not ledgered (finding below).

## Findings

P0 | adv-edit masking page (C/P/T + enable checkboxes) | C=ft2_pattern_ed.c:124-159, ft2_edit.c:1301-1349, ft2_edit.c:1966-1981 | RS=ft2-gui/src/main.rs:10940-10955 | evidence: C's checkboxes toggle the live editor.copyMaskEnable/copyMask/transpMask that copyNote/pasteNote read (ft2_checkboxes.c:44-59 → toggleCopyMaskEnable etc.); RS click toggles mirror arrays adv_mask_enable/adv_copy_mask/adv_paste_mask/adv_transp_mask that are only consumed by the checkbox blit (pattern.rs:1003-1008) — copy_mask_enable/copy_mask/transp_mask (main.rs:417-419, 713-715) never change, so every mask toggle is cosmetic. Mirrors also init all-false (main.rs:750-753) while C inits copyMaskEnable=1, copyMask=1, pasteMask=1 (ft2_main.c:323-325), so the page shows the wrong initial state (C opens with Masking-enable and C/P columns checked).

P0 | adv-edit Remap "Block" | C=ft2_edit.c:1699-1720 (remapBlock → remapInstrXY on editor.editPattern, y2=markY2-1) | RS=ft2-gui/src/main.rs:12750-12758, 12769 | evidence: C remaps the EDITED pattern over rows markY1..markY2-1 within the mark columns; RS builds the pattern list from the mark CHANNEL range `(mk[0]..=mk[1]).collect()` — e.g. marking channels 2..5 remaps patterns 2..5 instead of the edited pattern — and its in_range test uses `row <= mk[3]` (markY2 inclusive) so it also rewrites one row past C's range.

P1 | pastePattern length-adjust confirm | C=ft2_edit.c:1483-1487 | RS=ft2-gui/src/main.rs:4379-4383 | evidence: C asks okBox(2,"System request","Adjust pattern length to match copied pattern length?") and only calls setPatternLen on Yes (on No it pastes the pattern's own rows); RS unconditionally calls set_pattern_len — the dialog never appears and "No" behavior (keep length) is unreachable.

P1 | transpose overflow confirm (all 32 buttons + F1/F2/F7/F8) | C=ft2_edit.c:989-1000 | RS=ft2-gui/src/main.rs:8948-8964 | evidence: C countOverflowingNotes() counts notes that would erase and shows okBox "%u note(s) will be erased! Proceed?" (ft2_edit.c:995-997), aborting the whole transpose on No; RS shift_note (main.rs:9044-9051) erases silently, no count, no dialog — string "erased" absent from ft2-gui.

P1 | Shift+Backspace deletePatternLine deletes the wrong row | C=ft2_edit.c:821-851 | RS=ft2-gui/src/main.rs:2029-2040 | evidence: C does `row--; editor.row = song.row = row;` then shifts `for i = row` — so the row ABOVE the old cursor is removed and the cursor lands on the old cursor row's content; RS loops `for i in row..num_rows-1` from the pre-decrement row, deleting the cursor's own row and leaving row-1 untouched (compare RS delete_pattern_note at 2034 which correctly uses `row - 1`). Ledger row-13 is CLAIM-WRONG on this sub-claim; test patt_and_len/main.rs:18154 only asserts length, not content.

P1 | Insert/Shift+Ins/Backspace/Shift+Backspace dead in record modes | C=ft2_edit.c:720-721,751-752,787-788,829-830 (`if (!editmode && playMode != RECPATT && playMode != RECSONG) return;`) | RS=ft2-gui/src/main.rs:1856,1888,1927,2016 | evidence: C permits all four ops in PLAYMODE_RECPATT/RECSONG (acting on the playing row, editor.row tracked by pattSync ft2_replayer.c:3500-3508); RS gates on `self.edit_mode`, which start_transport_mode clears on entering either record mode (main.rs:12882-12885), so row insert/delete does nothing while recording. (delete_cell does carry the recmode gate at main.rs:1964-1967 — the four row-ops do not.)

P1 | modified flag missing on insert/delete/cell-delete/remap/expand/shrink | C=ft2_edit.c:739,775-776,816-817,866-867 (setSongModifiedFlag in all four), ft2_edit.c:629 (Delete key), ft2_edit.c:1719-1720/1732/1753/1775-1776 (remap*), ft2_pattern_ed.c:2771/2819 (expand/shrink) | RS=ft2-gui/src/main.rs:1855-1925, 1926-1960, 2015-2053, 1963-2013, 12728-12783, 12899-12975 | evidence: none of insert_pattern_note, delete_pattern_note, delete_pattern_line (default recTrueInsert=0 path never reaches set_pattern_len), delete_cell, remap_range, expand_pattern, shrink_pattern sets self.song_modified; C sets it in every one of these paths. Symptom: edit a song, insert/delete rows, Exit → C asks "unsaved changes", the port quits silently.

P1 | remap* never re-syncs the audio thread | C=ft2_edit.c:1722-1777 (shared memory, mixer sees change under pauseMusic) | RS=ft2-gui/src/main.rs:12728-12783 | evidence: remap_range mutates only the GUI module copy; no pattern_edit/sync_pattern/song_edits call in the function (contrast cut/paste family calling sync_pattern_to_engine at 4256, 4345, 4410) — a remap during playback is inaudible/invisible to playback until some other op pushes the pattern.

P1 | remapSong scope | C=ft2_edit.c:1766-1771 (`for i = 0..MAX_PATTERNS` — every allocated pattern, order-list irrelevant) | RS=ft2-gui/src/main.rs:12739-12746 | evidence: RS iterates the order list (`orders.take(song_length)`), so patterns not referenced by any order entry keep their old instrument numbers after Remap Song.

P1 | transpose/remap/expand/shrink act on the wrong pattern after the Ptn arrows | C=ft2_pattern_ed.c:1897,1927 (pbEditPattUp/Down set editor.editPattern; doTranspose ft2_edit.c:991 and expand/shrink ft2_pattern_ed.c:2732/2779 read editor.editPattern) | RS=ft2-gui/src/main.rs:8996-9013, 9034-9036, 9056, 9076, 12735, 12781-12786, 12900, 12938, 12955 | evidence: the port keeps the arrow override in editor_pattern (set at 8137) and cut/copy/paste honor it via patt_idx (1831-1833), but transpose_track/pattern/block_mark index orders[song_pos] directly and remap/expand/shrink use edit_pattern_idx (12781) which ignores editor_pattern — while stopped after Edit-patt up/down, C transposes/remaps/expands the pattern on screen, RS acts on the untouched order-slot pattern.

P1 | Expd./Srnk. do not move the row nor the mark | C=ft2_pattern_ed.c:2762-2768 (shrink: song.row /= 2, clamp, editor.row = song.row) and :2810-2813 (expand: song.row *= 2, clamp, editor.row = song.row); setPatternLen path checkMarkLimits ft2_replayer.c:197 | RS=ft2-gui/src/main.rs:12899-12935, 12954-12975 | evidence: expand_pattern/shrink_pattern rebuild notes and num_rows but leave cursor_row, song.row and patt_mark where they were; after expand C shows the cursor on the doubled row, RS leaves it pointing at a different (now differently-content) row.

P1 | Expd./Srnk. dead on unallocated patterns | C=ft2_pattern_ed.c:2784-2819 (expand: `if (p != NULL)` guards only the data copy; patternNumRows doubles regardless; shrink :2743-2760 likewise) | RS=ft2-gui/src/main.rs:12903-12909, 12940-12949, 12960-12962 | evidence: RS reads rows via `patterns.get(idx).and_then(as_ref)` and returns early when the slot is None — for a freed/never-allocated pattern C still doubles/halves patternNumRows (visible in every order slot referencing it), RS does nothing (shrink not even asks).

P1 | Expd./Srnk. not pushed to the engine | C=ft2_pattern_ed.c:2746 lockMixerCallback (shared data) | RS=ft2-gui/src/main.rs:12018-12024, 12613-12618, 12899-12975 | evidence: neither expand_pattern nor shrink_pattern (nor the SysAction::Shrink dispatch) calls pattern_edit/song_edits; the click path Some("expand") is consumed at 12018 before song_nudge, so the nudge_patt_len push at 7944 never runs — a pattern expanded mid-playback keeps playing the old row count until another op pushes it.

P1 | Patt-len dn shrink leaves cursor/mark out of range | C=ft2_pattern_ed.c:1959-1977 (pbPattLenDown → setPatternLen → ft2_replayer.c:189-196 clamps song.row/editor.row and checkMarkLimits) | RS=ft2-gui/src/main.rs:8091-8126 (nudge_patt_len) | evidence: nudge_patt_len truncates notes and sets pattern_num_rows but never clamps cursor_row or patt_mark (the file's own set_pattern_len at 4196-4219 does) — shrink past the cursor row from the arrow leaves the cursor beyond the new end.

P2 | copy* over-sets the modified flag | C=ft2_edit.c:1382-1397,1457-1475,1572-1615 (copyTrack/copyPattern/copyBlock call no setSongModifiedFlag) | RS=ft2-gui/src/main.rs:4259, 4349, 4492 | evidence: each copy_* sets self.song_modified = true at entry; after F4-copy on an unmodified song C quits with the plain farewell box, the port shows the unsaved-changes warning.

P2 | Alt+F5 pasteBlock while playing anchors at the stale row | C=ft2_edit.c:1619-1622 (curRow = editor.row, kept live by pattSync ft2_replayer.c:3500-3508) | RS=ft2-gui/src/main.rs:4525 | evidence: RS paste_block uses self.cursor_row, which patt_follow (7582-7592) only refreshes when stopped; delete_cell demonstrates the position-tracking pattern (1970-1973) that paste_block lacks.

P2 | Alt+Ctrl+Enter skips note-insert | C=ft2_keyboard.c:717-725 (ctrl branch fires regardless of alt) | RS=ft2-gui/src/main.rs:10601-10608 | evidence: RS requires `ctrl && !alt`, so Ctrl+Alt+Enter inserts nothing where C inserts a note/line.

P2 | cutBlock on an unallocated pattern arms the paste buffer | C=ft2_edit.c:1543-1570 (markXSize/blockCopied set only inside `p != NULL` guard) | RS=ft2-gui/src/main.rs:4444-4490 | evidence: RS sets mark_x_size/mark_y_size/block_copied under ptn_cut_to_buffer even when the pattern slot is None and nothing was copied; a later F5-paste pastes stale block data C would not have.

P2 | edge clamps in the row-ops | C=ft2_edit.c:730-734 (insertPatternNote memsets the cursor cell even when numRows==1), ft2_edit.c:806-812/849-855 (delete moves editor.row/song.row up even when pattern is NULL) | RS=ft2-gui/src/main.rs:1868-1870, 1936-1938, 2026-2028 | evidence: RS early-returns on num_rows < 2 / unallocated pattern, skipping C's cursor-cell clear and cursor step in those degenerate cases.

P2 | delete_cell skips killPatternIfUnused | C=ft2_edit.c:622 | RS=ft2-gui/src/main.rs:1996 (comment self-declares the skip) | evidence: after Delete clears a pattern's last note C frees the pattern slot (killPatternIfUnused ft2_pattern_ed.c:80); the port leaves it allocated — affects later save/trim accounting only.

INFO | clone pattern / exchange pattern up-down | C=MISSING (grep -riE "clone|exch" over ft2-clone/src finds no such operation) | RS=MISSING | evidence: neither operation exists in the C reference; port absence is correct parity.

INFO | "clear pattern" | C=MISSING (no clear-pattern control; the Zap box ft2_pattern_ed.c:2670-2696 clears song/instruments) | RS=ft2-gui/src/main.rs:12011-12017, 12716-12725 | evidence: Zap choice mapping Everything/Song/Instruments/Cancel matches C okBox(3) order and the modified flag C sets at ft2_pattern_ed.c:2693 is covered by zap_instrs/zap_song.

INFO | nudge_patt_len "expand" arm does sequential append (main.rs:8121-8124) vs C's row-interleave (ft2_pattern_ed.c:2795-2801) — the arm is unreachable from clicks (Some("expand") consumed at 12018 before song_nudge); the live expand_pattern path interleaves correctly. Sanctioned as dead code.

## Verdicts (one per surface)

- Shift+Ins / Ins (insertPatternNote/Line): PARTIAL (correct shift + recTrueInsert grow; missing record-mode, modified on note-insert path, numRows==1 cell clear)
- Shift+Backspace / Backspace (deletePatternLine/Note): WRONG for Line (off-by-one row deletes wrong content), PARTIAL for Note (right row, missing modified/record gate)
- Delete-key cell clear (handleEditKeys): PARTIAL (field semantics incl. VOL-slot + record gate correct; missing modified flag + kill-if-unused + C's setSongPos row advance nuance)
- Ctrl/Cmd(+Shift)+Enter insert: LIVE-OK (P2 alt variant only)
- F3/F4/F5 shift/ctrl/alt cut/copy/paste track/pattern/block: LIVE-OK (masks, clamp incl. markY2-numRows quirk, empty-clip guards, ptnCutToBuffer honor all match; P2 modified/cutBlock-arm edges)
- copyNote/pasteNote mask semantics: LIVE-OK
- Adv-edit page layout + remap buttons + hex readouts (92,113 / 92,126): LIVE-OK for layout/Track/Pattern cells; masking checkboxes WRONG (P0); Remap Block WRONG (P0); Remap Song WRONG (P1); remap modified-flag/engine-sync MISSING (P1)
- Transpose screen (32 buttons, labels, rects, toggle/exit): LIVE-OK
- Transpose F1/F2/F7/F8 (+octave-6 F7/F8 quirk): LIVE-OK for mapping; overflow okBox MISSING (P1); wrong-pattern-after-Ptn-arrow (P1)
- Expd. button: PARTIAL (interleave + 128-guard + too-long box correct; row/mark/modified/engine updates MISSING, dead on unallocated)
- Srnk. button: PARTIAL (too-short box + "Shrink pattern?" yes/no correct — dialog presence re-verified live; same missing tails as Expd.)
- Patt-len up/down arrows: PARTIAL (clamp 1..256 and target pattern correct; shrink lacks C's setPatternLen row/mark clamps)
- Edit-patt up/down arrows: LIVE-OK (re-checked against ft2_pattern_ed.c:1878-1936 incl. !songPlaying editPattern follow)
- Zap clear box: LIVE-OK
- Clone pattern / exchange up-down: N/A in C — absence correct (INFO)

## Counts

P0: 2 | P1: 11 | P2: 6 | INFO: 4 (incl. 2 sanctioned/N-A)

## 3 worst

1. P0 adv-edit masking page is a dead mirror with wrong initial state — mask edits never reach copyNote/pasteNote (main.rs:10940-10955 vs ft2_edit.c:1301-1349).
2. P0 Remap Block remaps patterns numbered like the mark's channels, over one row too many (main.rs:12750-12769 vs ft2_edit.c:1699-1720).
3. P1 Shift+Backspace deletes the cursor's own row where C deletes the row above (main.rs:2031-2039 vs ft2_edit.c:829-831) — and the ledger's DONE claim for it is CLAIM-WRONG.
