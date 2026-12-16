# Pattern editor mouse/cursor parity audit (C ft2_pattern_ed.c/ft2_mouse.c vs RS pattern.rs/main.rs)

Method: read C hit-test/row-map/mark-limit/jump-slot/cursor-move hunks (ft2_pattern_ed.c:104-116,740-1005,1048-1175,1471+,2723; ft2_mouse.c:433-456,584-600,740-830; ft2_pattern_draw.c:55-62,160-270,795-910; ft2_tables.c:480-510,578-610,655-700; ft2_keyboard.c:432-700,724-780; ft2_scrollbars.c:310-360,668-671; ft2_replayer.c:2805-2830,3020-3045) and the matching Rust (pattern.rs:66,565-642,1174-1210,1453-1528; main.rs:3883-4110,6283-6297,7595-7707,9960-10000,10515-10710,4590-4595,9233).

## Surface verdicts

- Data-area press region (testPatternDataMouseDown): WRONG — see F1/F12; x-range 29..602 and y2 382/396 clamp otherwise match.
- Channel hit geometry (mouseXToCh): LIVE-OK for 4/6/8-col widths — CHAN_WIDTHS {141,141,93,69,45,45}+3 (pattern.rs:66,565-569) == chanWidths+3 (ft2_tables.c:480, ft2_pattern_ed.c:115); show-vol gate maxVisibleChans1/2 replicated (config.rs:935-941). PARTIAL for the no-vol "12" setting (F7b) and the >8-hardcoded window gate (F7).
- Row mapping upper band: KNOWN (sanctioned row_at_y off-by-one; the port's band edges sit 2px early — pattern.rs:632-642 vs ft2_pattern_ed.c:800-806 — and mid-band edges 279-282/292 are the same family).
- Row mapping stretch variant: WRONG — F2. Row mapping extended variant: WRONG — F1.
- Row mapping clamps (maxY, visible-bottom maxRow): PARTIAL — F5.
- First click single-cell mark: LIVE-OK stopped (main.rs:7634-7643 == ft2_pattern_ed.c:845-864, incl. markY2=row+1 + checkMarkLimits); WRONG while playing — F6.
- Drag extension: LIVE-OK modulo sanctioned movement-gating (INFO); anchor pair semantics [min,max]/[min,max+1] match ft2_pattern_ed.c:891-960.
- X-edge scroll (channel window): WRONG — F4.
- Y-edge scroll (row steps): LIVE-OK (main.rs:7662-7678 == ft2_pattern_ed.c:914-936: !songPlaying gate, y1 ext?71:176, ±1 row, setSongPos equivalent); bottom y2 in extended is wrong (folded into F7).
- Right-button mark clear: PARTIAL — F12.
- Mark limit clamps (checkMarkLimits): LIVE-OK shape (main.rs:3933-3947 == ft2_pattern_ed.c:740-763 incl. the markX1>markX2 kludge); pattern-source edge case P2 — F13.
- Current-row highlight band: LIVE-OK (pattern.rs:1465 FORGRND on row==curr == ft2_pattern_draw.c:865-868 noteTextColors).
- Cursor box draw: PARTIAL — F10, F11.
- Edit cursor movement (arrows slot/wrap, TAB channel steps): WRONG — F8, F9, and chans_vis=min(8) window math (main.rs:10521,3983,4001 vs ft2_pattern_ed.c:360-400 using ui.numChannelsShown).
- Alt+arrow mark move (up/down/left/right): LIVE-OK — main.rs:3883-4060 is line-for-line ft2_pattern_ed.c:1048-1175 (incl. rowOneUpWrap/chanLeft tails).
- Pattern jump slots F9-F12: LIVE-OK (re-verified, see below).
- Wheel row step: LIVE-OK — main.rs:7594-7607 + !playing gates == ft2_mouse.c:433-456 (wrap both ways, stopped-only).
- PAGEUP/PAGEDOWN/HOME/END: LIVE-OK — main.rs:10667-10683 vs ft2_keyboard.c:623-697 (−16 floor 0, +16 clamp len-1, 0, len-1; live while playing via seek == C moving song.row).
- Follow-song scroll while playing: LIVE-OK — main.rs:9969 view_row=playback row while playing == ft2_replayer.c:192/3500-3508 editor.row=song.row + ft2_video.c:1192 writePattern(editor.row,...).
- Mark block draw: WRONG — F3.
- Channel scrollbar show/gate + extended bottom bar: PARTIAL — F7.

## Ledger re-verification (DONE claim, fresh evidence)

parity_gaps.md:36 ("keyboard ... F9-F12 jump slots ... arrows matrix ... fully audited"): F9-F12 slots re-verified TRUE — C ft2_keyboard.c:499-570 (plain: song.row=ptnJumpPos[n], clamp len-1, editor follow when stopped) and :728-780 (ctrl: startPlaying(PLAYMODE_PATT, slot); shift: store editor.row) vs RS main.rs:4071-4100 + dispatch :4590-4595: store from cursor_row, ctrl play_mode(PLAYMODE_PATT, slot), plain min(nrows-1), playing via set_song_row. Verdict LIVE-OK.
**CLAIM-WRONG** (same ledger row): the "arrows ... cursor wrap ... fully audited" claim is false for the no-vol-column layout — see F8.

## Findings

P0 | pattern mark hit-test, extended editor | C=ft2_mouse.c:588 (+ft2_tables.c:487-499 ext rows {73,225,237,19}) | RS=main.rs:7629, pattern.rs:632 | evidence: C opens the mark region at y1=extended?71:176 and indexes pattCoordMouseTable[stretch][chanScroll][extended]; the port's in_data lower bound is a hardcoded 176 and row_at_y only knows the two non-extended bands — in the extended editor, presses on the top ~105px never start a mark and presses below 176 map with the 13/12-row non-extended bands instead of the 19-row ext table, marking wrong rows throughout.

P1 | row map, pattern stretch | C=ft2_pattern_ed.c:795 (charHeight=stretch?11:8) + ft2_tables.c:505-510 ({176,275,286,9} / {175,274,283,9}) | RS=pattern.rs:632-642 | evidence: C divides the upper band by 11px rows from y=176 with 9 upper rows when stretch is on; row_at_y uses the fixed 8px (mid−y+3)/8 formula for every config, so with stretch enabled a click at y=176 maps curr−13 in the port vs curr−9 in C — most of the visible area maps to wrong rows.

P1 | mark block draw, all non-default layouts | C=ft2_pattern_draw.c:209-217 (endCh=channelOffset+numChannelsShown−1; markCoordTable[stretch][chanScroll][ext]; rowHeight param) | RS=pattern.rs:575-630 | evidence: write_pattern_block_mark hardcodes end_ch=chan_offset+7 ("8 in normal editor"), the bands (177/274/286, 177/281/293) and 8px rows: with the 10/12-column layout a mark on the rightmost columns early-returns and draws nothing; with stretch or the extended editor the XOR block lands in the wrong y bands (rows there draw at y71+ / 11px pitch while the mark paints at 177+ / 8px).

P1 | drag x-edge channel scroll | C=ft2_pattern_ed.c:874-886 (scrollBarScrollUp/Down(SB_CHAN_SCROLL, 1) — one channel per event, ft2_scrollbars.c:310-330) | RS=main.rs:7653-7660 | evidence: the port shifts chan_offset by ±shown (a full page, e.g. 8 channels) per pointer event and min/max-clamps itself, so dragging at the left/right edge jumps whole pages and can overshoot C's reachable offsets, while C steps one channel per event.

P1 | mark row clamps while dragging | C=ft2_pattern_ed.c:791-792 (my=CLAMP(mouse.y, upperRowsY, maxY)) and :815-827 (bottom clamp to ptnNumRows[mode]+editor.row−ptnLineSub[mode], then patternLen) | RS=pattern.rs:632-642, main.rs:7694-7699 | evidence: row_at_y applies no y clamp and no visible-bottom maxRow clamp (port clamps only 0..1023); dragging above the region or below it while playing (C skips y edge-scroll while playing and instead clamps to the last visible row) extends the mark to rows outside the visible window that FT2 can never select.

P1 | first-click mark anchor while playing | C=ft2_replayer.c:192,3508 + ft2_pattern_ed.c:786-830 (mouseYToRow reads editor.row, which tracks song.row every tick) | RS=main.rs:7636-7641 | evidence: the port computes the press anchor from self.cursor_row, which is only re-synced to the playback row on stop (main.rs:7484); position is refreshed each frame (:9233) but cursor_row stays stale, so clicking to mark during playback anchors the mark (and mark_anchor) on the row playback started from, not the highlighted playing row the drag-extension path uses (:7689-7693 uses the live position row — the two disagree mid-drag).

P1 | channel-window gate hardcoded to 8 + extended bottom bar | C=ft2_replayer.c:2813-2814 (numChannelsShown=min(numChannels,gate); pattChanScrollShown=numChannels>gate, gate ∈ {4,6,8,12}) and ft2_pattern_draw.c:162-167 (showScrollBar(SB_CHAN_SCROLL) regardless of extendedPatternEditor) | RS=main.rs:7617, 6283-6285, 3983/4001/10521, 4107 | evidence: the port uses num_channels>8 for chan_scroll/chan_bar_visible and nch.min(8) for chans_vis in chan_left/chan_right/arrow-scroll/jump_to_channel, and forces the bar away when extended; consequences: with the 4/6-col layouts the scrollbar is live in C but the port's mark path never edge-scrolls and row_at_y picks the wrong band while the drawer uses the scrolled band; TAB/arrows scroll the window at column 8 so the cursor goes invisible in 4/6/10/12-col layouts; in the extended editor of a >gate-channel song C keeps the bottom bar and clamps the data area to y=382, the port hides the bar and uses 396.
P1 (same gate) | RS=main.rs:7619-7628 vs C=ft2_pattern_ed.c:774-780: C's chEnd clamp uses ui.numChannelsShown (12 with no-vol-col "12" setting), the port's uses the draw-clamped 10 — the rightmost hit strip marks phantom channels 10-11 in C but column 9 in the port.

P1 | edit cursor slot rules, no-vol-column layout | C=ft2_pattern_ed.c:427-435,445-455 (cursorLeft/Right: `while (cursor.object==CURSOR_VOL1||CURSOR_VOL2) object--/++` when !ptnShowVolColumn) | RS=main.rs:10525-10553 | evidence: the port steps cursor_slot by ±1 unconditionally, so with the volume column hidden LEFT/RIGHT walk through the two invisible VOL slots (6 usable cells become an 8-step cycle with two "dead" stops) and the wrap into the neighbor channel happens after 8 steps instead of C's 6. Ledger CLAIM-WRONG vs parity_gaps.md:36.

P1 | UP/DOWN row keys while playing | C=ft2_pattern_ed.c:963-1005 (rowOneUpWrap edits song.row during playback; rowOneDownWrap sets song.tick=2 to force the next row) + ft2_keyboard.c:594-621 | RS=main.rs:10646-10655 with the seek gate at :10677 (`&& !self.playing`) | evidence: the port only moves cursor_row while playing and never touches the player, and cursor_row is overwritten from the playback position on stop (:7484) — UP/DOWN (and the mark-move arrows' row step) are dead during playback where C jumps/back-steps the running row.

P2 | current-row cursor box y | C=ft2_pattern_draw.c:60 (ptnCursorY=pattCoord->lowerRowsY−9, e.g. 292−9=283) | RS=pattern.rs:1451 (band_y=co.frm_lower_y−9, and frm_lower_y is defined as C−1, giving 282) | evidence: the 9px cursor XOR box paints 1px higher than C in every layout variant.

P2 | cursor box x table | C=ft2_pattern_draw.c:182-185 + ft2_tables.c:693-700 (pattCursorXTab/WTab[volCol][columnModeTab[shown−1]][object], zero width on hidden slots) | RS=pattern.rs:1509-1516 | evidence: CURSOR_X8/W8 hardcode the vol-shown, 8-columns row; in the 4/6/12-col and no-vol layouts the slot boxes land on the wrong cells (C's 4-col row is {32,88,104,0,0,120,136,152}, not {32,56,64,...}).

P2 | right-click mark clear bounds | C=ft2_mouse.c:584-600 (handlePatternDataMouseDown only reached inside x 29..602, y y1..y2) | RS=main.rs:7630-7634 | evidence: the port clears patt_mark on any right press whose y lies in 176..bottom with no x-bounds check (and no extended y1=71 variant), so a right-click on the far-left/right margins clears the mark where C leaves it intact.

P2 | check_mark_limits pattern source | C=ft2_pattern_ed.c:748 (patternNumRows[editor.editPattern] — the pattern actually on screen) | RS=main.rs:3937-3940 (pattern_num_rows[orders[m.song.song_pos]]) | evidence: the port clamps mark rows against the module's stopped-state order mirror; after an order change during playback (position tuple refreshed at :9233, module.song.song_pos only synced on stop/seek) the clamp uses the stale pattern's row count.

INFO | sanctioned: movement-gated mark extension / single-cell click (C forceMarking=songPlaying, ft2_pattern_ed.c:868); row_at_y upper-row off-by-one family (band edges 2px early + mid-band 279-282/292 strips, pattern.rs:632-642); extended-editor draw table (patt_coords matches pattCoordTable — verified).

## Counts

- P0: 1
- P1: 8 (incl. the no-vol "12" clamp sub-item inside F7; the F8 CLAIM-WRONG flag against parity_gaps.md:36 rides this finding)
- P2: 4
- INFO: 3

## 3 worst

1. P0 extended-editor marking (F1): top third of the extended pattern area is click-dead and every press maps rows with the non-extended coordinate table.
2. P1 stale mark anchor while playing (F6): first click marks/anchors on the row playback started from, and the anchor disagrees with the extension path's live row mid-drag.
3. P1 hardcoded 8-column window gate (F7): wrong scrollbar visibility/edge-scroll/row-band selection in every non-8-column layout, dead-looking cursor in 4/6/10-col layouts, and the missing extended-mode bottom bar with a 396-instead-of-382 data clamp.
