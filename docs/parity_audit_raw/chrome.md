# Main-screen chrome parity audit (ft2-clone C vs ft2-clone-rs)

Read-only audit. C refs: ft2_pushbuttons.c table, ft2_gui.c (show/hideTopScreen, hex/text outs),
ft2_pattern_ed.c (showTopLeftMainScreen callers, updateInstrumentSwitcher, pb* callbacks,
updatePatternEditorGUI ext remap), ft2_pattern_draw.c (borders, row nums, channel numbering),
ft2_scrollbars.c table, ft2_textboxes.c table, ft2_tables.c (chanWidths, dec2/3StrTab),
ft2_video.c (updatePosSections/mode text/playback time), ft2_replayer.c (updateChanNums),
ft2_scopes.c (drawScopeFramework), ft2_diskop.c (right-menu re-show).
RS refs: ft2-gui/src/framework.rs (chrome draw + button tables), main.rs (dispatch/held scan),
stack.rs (chrome_live gate), pattern.rs (borders/rows/channel numbers/chan scrollbar), video.rs,
config.rs/config_io.rs (hex_lines).

## Findings

P0 | BPM arrow (song/pattern box) | C=ft2_pattern_ed.c:1741-1752 | RS=ft2-gui/src/main.rs:8035 | evidence: C pbBPMDown refuses below 32 (`if (song.BPM == 32) return; if (song.BPM > 32)`); port `nudge_bpm` decrements while `song.bpm > 1` — port reaches BPM 2..31, values C can never produce or display (dec3StrTab has 256 entries and the whole UI treats 32 as floor); the out-of-range value is also pushed to the replayer.

P0 | Speed arrow (song/pattern box) | C=ft2_pattern_ed.c:1792-1803 | RS=ft2-gui/src/main.rs:8045 | evidence: C pbSpeedDown decrements to 0 (`if (song.speed == 0) return; if (song.speed > 0) song.speed--`); port `nudge_speed` only decrements while `song.speed > 1` — speed 0 (FT2's tick-stopped state) is unreachable via the chrome down arrow in the port.

P1 | Expd./Srnk. cursor-row remap | C=ft2_pattern_ed.c:2764-2770 (shrink: `song.row /= 2`, clamp, `editor.row = song.row`) and ft2_pattern_ed.c:2812-2817 (expand: `song.row *= 2`, clamp) | RS=ft2-gui/src/main.rs:12899-12934 (expand_pattern), main.rs:12953-12972 (shrink_pattern) | evidence: C remaps and clamps the cursor row through the row doubling/halving; the port changes pattern length but leaves cursor_row untouched — after expand/shrink the cursor sits on the wrong row (and after shrink can sit past the new end where C clamps to numRows-1). The confirmation okBoxes themselves ARE ported (main.rs:12909/12947/12949 vs C :2739/:2743/:2786) — only the row remap is missing.

P1 | Sample-list scrollbar thumb frozen | C=ft2_scrollbars.c:56 (SB_SAMPLE_LIST 566,112,18,28) + ft2_replayer.c:3359/3376 (`setScrollBarPos(SB_SAMPLE_LIST, editor.sampleBankOffset, ...)`) | RS=ft2-gui/src/framework.rs:842 | evidence: port draws `draw_scrollbar_v(v,566,112,18,28,5,16,0)` — pos hard-coded 0; `ChromeState.sample_bank_offset` (framework.rs:337) feeds the list rows but never the thumb; arrows/drag/wheel change sample_bank_offset (main.rs:11974-11983, smp_sb_pointer main.rs:7833) yet the thumb never leaves the top, while C moves it with the bank offset.

P1 | Extended-editor chrome: phantom "Swap Bank" button | C=ft2_pattern_ed.c:518-521 + :656 | RS=ft2-gui/src/framework.rs:1039 | evidence: C's `updatePatternEditorGUI` (called at ft2_pattern_ed.c:628, BEFORE the show at :656) moves PB_SWAP_BANK to (162,35,53,16) caption "Swap B." — in ext C shows exactly ONE swap button at (162,35); the port draws SWAP_BANK_EXT (162,35 ✓) AND additionally SWAP_BANK (590,144,39,27 "Swap\nBank") inside draw_main_chrome_ext — a button C never draws there; it lands inside the ext pattern area and shows wherever channel-column frameworks don't repaint (narrow modules), and it is not in the ext hit set (EXT_CHROME_BUTTONS framework.rs:225-258 has only SWAP_BANK_EXT; dispatch main.rs:11710 picks SWAP_BANK_EXT when extended) — drawn-only artifact. Related ledger CLAIM-WRONG: parity_gaps.md ("Chrome visibility model" round + row 1) says "the extended editor re-shows only the normal swap button (ft2_pattern_ed.c:656)" — line 656 re-shows the SAME button already repositioned to the ext rect, not the normal (590,144) one.

P1 | Row numbers always hex (decimal mode missing) | C=ft2_pattern_draw.c:339 (`if (!config.ptnHex) row = hex2Dec[row];` before glyph lookup) | RS=ft2-gui/src/pattern.rs:1468 + draw_row_nums pattern.rs:200-224 | evidence: PatternState has no hex/dec field (pattern.rs:470-530) and draw_row_nums always splits the raw row into nibbles (hex); the port has the Config checkbox and toggle (config.rs:611, main.rs:2645 `st.hex_lines = !st.hex_lines`, load main.rs:6194) but it never reaches the pattern draw — with "Hex row numbers" unchecked the port still shows hex while C shows decimal rows via hex2Dec (ft2_tables.c:545).

P1 | Channel scrollbar/arrow page hard-coded to 8 | C=ft2_replayer.c:2832 (`setScrollBarPageLength(SB_CHAN_SCROLL, ui.numChannelsShown)`) | RS=ft2-gui/src/main.rs:11351 (drag `let page = 8i32`) and main.rs:11386 (arrows `let page = 8u32`) | evidence: C's thumb width and max offset use the real visible-channel count (4/6/8/12 from config); the port's drag/arrow logic uses page 8 everywhere while pattern_chan_scrollbar (pattern.rs:1419-1438) draws the thumb with `page = chans_vis` — with "channels shown" 4/6/12 the drawn thumb and the interaction geometry disagree and the max offset is wrong (end-8 instead of end-chans_vis).

P2 | Empty-channel columns missing from pattern borders | C=ft2_pattern_draw.c:68-71 (`if (chans == 2) chans = 4; else if (chans == 10 && !config.ptnShowVolColumn) chans = 12;` before drawing the per-column framework) | RS=ft2-gui/src/pattern.rs:1192-1193 (`chans_vis = chans.min(num_channels).min(gate)` used for both borders and cells) | evidence: on a 2-channel song (and 10-channel without volume column) C frames two extra empty channel boxes on the right; the port draws only the real columns, leaving bare background there.

P2 | Ext Sng.len./Repst. glyph blit mode | C=ft2_pattern_ed.c:2072/2090 (`hexOutBg(..., PAL_DESKTOP, ...)` in the ext branch) | RS=ft2-gui/src/framework.rs:942-943 (`hex_out_fg`) | evidence: port blits fg-only where C blits opaque fg/bg cells; visually identical because the (112,0,106,33) type-1 framework painted DESKTOP there the same frame — cosmetic-only, noted for the hexOut/hexOutBg-usage mandate.

INFO | BPM readout clamp | C=ft2_pattern_ed.c:2108-2114 (`if (val > 255) val = 255` then dec3StrTab) | RS=framework.rs:557 (`dec3` clamps .min(999)) | evidence: identical for all in-range values; a corrupt-module BPM 256..999 renders "300"-style in the port where C clamps to 255 — only reachable with out-of-spec modules.

## Verified this pass (re-verified DONE evidence)

- Pushbutton chrome rects 1:1 (re-verified fresh against the C table ft2_pushbuttons.c:57-160): pos-ed 10, song/pattern 12, logo (112,0,154,32)/badge (266,0,25,32), left menu 11 (294 column + Add/Sub 30px), right menu 10 (359 column), Exit (115,35,46,16), banks (x590 w39, y {2,19,36,53,73,90,107,124} both halves, captions incl. C's own 09-10/19-20/29-30 quirks), Swap (590,144,39,27 two-line), sample-list arrows (566,99)/(566,140), transpose 32 — all match framework.rs:27-141/49-104/260-297.
- drawPushButton port parity (framework.rs:521-544 vs ft2_pushbuttons.c:422-544): face/borders, glyph widths (arrows 6/7, small digits 5, diskop parent 10), pressed +1/+1 text shift, two-line caption bias (cap2 at +6, cap1 shifted -5) — parity.
- Chrome gating set (stack.rs:113 chrome_live) matches C: full chrome under every top-left resident (showTopScreen ends with showTopRightMainScreen, ft2_gui.c:1228-1252), disk-op re-shows the right chrome only (ft2_diskop.c:2284-2288; panel frameworks ft2_diskop.c:2193-2203 cover the left chrome x0..356 exactly), widgets-only hidden under pages/extended — matches hideTopLeft/hideTopRightMainScreen (ft2_gui.c:1087-1186) since C's page screens repaint the whole band (ft2_about.c:223, ft2_help.c:382-384, ft2_nibbles.c clearRect(152,7,409,162)+frameworks, ft2_config.c:1106+).
- Pos-list/song-list rows: clears (8,4,39,15)/(8,22,39,7)/(8,32,39,15), rows y 4/12/22/32/40 (ext 9px 4/13/23/33/42), top-skip-on-wrap, bottom break-on-overrun, PAL_PATTEXT with PAL_FORGRND center — framework.rs draw_pos_ed_nums vs ft2_pattern_ed.c:1980-2050 exact.
- Hex/label readouts (non-ext): Songlen. (4,52) + hexOutBg(59,52), Repstart (4,64) + hexOutBg(59,64), BPM textOutFixed(145,36) 3-digits, Spd. (152,50), Add. (152,64) editRowSkip, Ptn. hexOutBg(237,36) 2-d, Ln. hexOutBg(230,50) 3-d, Global volume (4,80)+dec2(87,80), mode strings "> Editing <" etc. centered in the x101 w102 area with the 76px clear at 114 (ft2_video.c:1049-1078), Time (204,80)+colons 250/270, time fixed-out 235/255/275 — all match framework.rs chrome_song_box/chrome_status_bar.
- Ext chrome: frameworks (0,0,112,53)/(112,0,106,33)/(112,33,106,20)/(218,0,168,53)/(0,53,632,15), Sng.len.(116,5)/Repst.(116,19)/Ptn.(222,39)/Ln.(305,39), hexes 165,5/165,19/252,39/326,39, pos scrollbar h23, status y56 + mode area 443 + Time 545/591/611/576/596/616, ext widget rects per ft2_pattern_ed.c:512-548 (incl. Swap B. 162,35,53,16), ext bank grid 221/262/303/344 x {2,19} w{40,40,40,39} per ft2_pattern_ed.c:35-38 — all match draw_main_chrome_ext.
- Instrument switcher (non-ext): clears 424/446 with w 15/139 (instr) and 15/115 (samp), highlight y = base + (sel-off-δ)*11 with δ=1 instr / 0 samp, index hexOut at 424, textbox geometry per ft2_textboxes.c:38-51 (INST 446+tx1 → text 447 renderW 138; SAMP → renderW 114; SONG (424,158,160,12,tx2,ty1) → text 426,159 renderW 156) — match; ext 4+4 two-column layout with 15/98 highlights and 407/530 text — match.
- SB_POS_ED: rect (55,15,18,21) ft2_scrollbars.c:52, page 5 (ft2_scrollbars.c:674), end (songLength-1)+5 (ft2_video.c:1085) — match; thumb tracks song_pos.
- Status mode-text map: playMode 1/3/4/5 → the four strings matches ft2_replayer.h enum + ft2_video.c:1052-1055.
- Channel-title row: x=30 start, single char or two chars 9px apart (FONT1_CHAR_W+1), PAL_MOUSEPT charOutOutlined, y = pattCoord2.upperRowsY+2, step = chanWidths[chans/2-1]+3 (chanWidths table ft2_tables.c:480 == pattern.rs:66), gated by ptnChnNumbers — parity (pattern.rs:227-242, 1459-1460).
- Add/Sub chan (2..32 even), rowadd 0..16 wrap, Ins (≤255)/Del (≥1 with repstart/pos clamp) — parity (main.rs:9124-9132, 11965-11972, 7955-7982).
- Logo/badge: bitmap frames type*2 + pressed, toggle xor per pbToggleLogo/pbToggleBadge (ft2_pattern_ed.c:2709-2719) — parity (framework.rs draw_logo_area, main.rs:12044-12049).
- Scope band: framework (0,92,291,81) (ft2_scopes.c:490) drawn only when scopesShown-class gates hold — parity (pattern.rs:796-797, stack.rs scope_live).
- Ledger row #6 re-verified: sample-list arrows dispatch as pos ±1 with 0..(16-5) clamp (main.rs:11974-11983) — DONE for the arrows (the thumb DRAW is the separate finding above).

## Verdicts per surface

- Chrome pushbutton rects (pos-ed / song-pattern / menus / logo-badge / banks / swap / transpose / exit / expd-srnk / smp-arrows): LIVE-OK
- Button faces, arrow glyphs, pressed frames, two-line captions: LIVE-OK
- Hide/show split (residents keep chrome, pages + extended kill widgets, diskop right-only re-show): LIVE-OK
- Pos-ed frameworks, labels, pos-list (song-list) rows, hexes: LIVE-OK
- Pos scrollbar (SB_POS_ED incl. ext h23, page/end, follow): LIVE-OK
- BPM/Speed arrows + readouts: WRONG (P0 ×2, floor limits; Add./rowadd LIVE-OK)
- Ptn./Ln. arrows + hexes + expand/shrink dialogs: PARTIAL (dialog + bounds LIVE-OK; cursor-row remap MISSING)
- Status bar (Global volume, mode text incl. ext area, Time): LIVE-OK
- Logo/badge sprites + click toggle: LIVE-OK
- Left menu (11) / right menu (10) buttons + dispatch: LIVE-OK
- Instrument switcher (frames, highlights, indices, name boxes, song-name box): LIVE-OK in normal chrome; WRONG in ext (phantom (590,144) swap)
- Sample-list up/down arrows: LIVE-OK; sample-list scrollbar thumb: PARTIAL (drag/pos logic live, thumb draw frozen at 0)
- Bank buttons + swap (incl. ext two-row grid): LIVE-OK except ext phantom
- Channel-title numbering row: LIVE-OK
- Pattern borders + row-number boxes: PARTIAL (missing 2→4 / 10→12 empty-column fix)
- Row numbers decimal mode (ptnHex off): MISSING (always hex; toggle inert for the draw)
- SB_CHAN_SCROLL + scroll arrow buttons: PARTIAL (fire + drag LIVE-OK; page pinned to 8 vs chans_vis)
- Scope framework/grid gating: LIVE-OK
- Ext chrome overall (frameworks, labels, pos list, banks, swap B., status, time): LIVE-OK except the phantom swap button and the hexOutBg-vs-fg cosmetic

## Counts

P0: 2 | P1: 5 | P2: 2 | INFO: 1

## 3 worst

1. P0 Speed arrows cannot reach 0 (C ft2_pattern_ed.c:1794-1801 vs main.rs:8045) — a legal, functionally meaningful tempo value is unreachable in the main chrome.
2. P0 BPM arrows descend past C's floor into 1..31 (C ft2_pattern_ed.c:1743-1750 vs main.rs:8035) — out-of-range state shown and pushed to the engine.
3. P1 Decimal row-number mode missing (C ft2_pattern_draw.c:339 vs pattern.rs:1468) — Config "Hex row numbers" checkbox changes nothing in the pattern display.
