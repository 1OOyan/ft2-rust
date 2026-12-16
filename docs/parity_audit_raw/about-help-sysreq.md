# Parity audit — ABOUT + HELP + DIALOGS + EVENTS

Read-only pass over C ft2_about.c / ft2_help.c / ft2_sysreqs.c / ft2_events.c vs
Rust ft2-gui/src/{about.rs, help.rs, help_data.rs, smpfx.rs, main.rs}.

## Ledger re-verification (DONE claims)

- parity_gaps.md §4 claims "help, about ... verified done (no action)".
  FRESH evidence for the data half: C `helpData[30141]` (ft2_help_data.h) vs RS
  `HELP_DATA` (help_data.rs) compared byte-for-byte: 30141 vs 30141, **0 diffs**.
  Layout claims also hold (frameworks 0/128/130 rects, radios at ft2_radiobuttons.c:34-39
  = HELP_RADIOS, buttons = ft2_pushbuttons.c:153/157-159, subject labels verbatim).
  However the "no action" verdict is **CLAIM-WRONG** at the behavioral level: the help
  down-scroll clamp (finding H1), the extended-editor exit on open (finding A1) and the
  About version line (finding A2) are live gaps.
- quit_box test (main.rs:16396) asserts the port's *own* 1-button choice for type-1 quit
  messages; C's type 1 has OK+Cancel — the test pins the deviation (finding S1).

## Surface verdicts

| Surface | Verdict |
|---|---|
| About screen draw (frameworks, black-key field, logo blit @((632-541)/2,30), 4 credit lines y=123/145/145/157, starfield algorithm, shine blend, skip-rects) | LIVE-OK (about.rs ports ft2_about.c 1:1 incl. 2048 stars, z-speed 3, -0.0003/-0.0002/+0.0001 rotation) |
| About version line text | WRONG (A2) |
| About Exit button (4,153,59,16) + Ctrl+B open | LIVE-OK (press-commit sanctioned; toggle vs show unreachable) |
| About open from extended pattern editor | WRONG (A1) |
| About/Help stacking when both flags set | WRONG (X1) |
| Help screen chrome (frameworks, "Subjects:" + 6 shadow labels at (4,4)/(21,19..99), radios, scrollbar (611,15,18,143) page 15, arrows (611,2,18,13)/(611,158,18,13)) | LIVE-OK |
| Help subject switching (6 radios, fHlp_Line reset) | LIVE-OK (release commit, matches C) |
| Help data blob + parser (@L/@X/@C/@T, word wrap, bigFont half-glyphs) | LIVE-OK (byte-exact blob; port matches C's addText/flush quirks) |
| Help Exit / scroll arrows / scrollbar drag / wheel 2x | LIVE-OK, except down-clamp WRONG (H1) |
| Help open from extended pattern editor | WRONG (A1) |
| okBox message strings ("System message"/"System request", unsaved-changes QUIT/LOAD texts, 11 random quit texts verbatim, stereo/zap/big-file/2GB texts) | LIVE-OK (all spot-checked strings verbatim) |
| okBox dialog geometry (y 249 / ext 91, width formula +100 clamp 600, buttons y+42) | LIVE-OK |
| okBox window chrome (fill/borders/title line/height) | WRONG (S2) |
| okBox button widths | WRONG (S3) |
| okBox type-1 quit dialog buttons | WRONG (S1) |
| okBox letter button shortcuts (O/C/Y/N/E/S/I/L/R/M/P) | MISSING (S4) |
| okBox "Don't show again" checkbox flow | MISSING (S5) |
| okBox Escape/Enter close, ESC-repeat guard | LIVE-OK (Enter→choice 1, Esc→cancel; ESC-repeat guard unreachable in egui model) |
| inputBox port (smpfx.rs draw_sfx_input: 250x12 box at y+24 with C's BUTTON2/BUTTON1 border pair, headline y+4, 80px buttons y+42, OK/Cancel/Preview sets) | LIVE-OK |
| Window close (WM) quit gate: sysreq-up ignores, unmodified exits direct, modified prompts unsaved | LIVE-OK (quit_gate matches ft2_events.c:468-497 + quitBox) |
| Escape quit gate (quitBox(false): unsaved dialog if modified, random message otherwise) | LIVE-OK |
| File drag-and-drop load | MISSING (E1) |
| Window title updates | WRONG (E2) |
| Crash backup (backupXXX.xm + crash box) | INFO (E3) |
| Modal input swallowing while dialog up | LIVE-OK |
| okBox reentrancy guard (C ignores nested okBox; port replaces the open one) | INFO — port defers chained boxes via drain_warns, no reachable divergence found |

## Findings

P0 | events/drag-drop | C=ft2_events.c:453-466 (+ft2_module_loader.c:658-720) | RS=MISSING | C SDL_DROPFILE: clears autoPlayOnDrop, restores/raises the window, then loadDroppedFile runs the full 2GB / 128MB-confirm / unsaved-changes-confirm chain and loads module/instr/sample; the port has no drop handler at all (no `FileDrop`/`DroppedFile`/`on_event` anywhere in ft2-gui/src) — dragging a file onto the window does nothing. (argv startup load+autoplay is ported, main.rs:13836-13839.)

P1 | sysreq quit dialog | C=ft2_sysreqs.c:33 (type 1 = {"OK","Cancel"}), ft2_sysreqs.c:717 | RS=ft2-gui/src/main.rs:12807 | 3 of the 11 random quit messages are type 1 and in C show **OK + Cancel** buttons; the port maps any non-type-2 to a single "OK" button, so the Cancel affordance is absent (Escape is the only decline path). Port test main.rs:16410 pins the deviation instead of the C behavior.

P1 | sysreq dialogs, all types | C=ft2_sysreqs.c:46-55 (shortCut table), ft2_sysreqs.c:311-322 | RS=ft2-gui/src/main.rs:12882-12895 | C fires dialog buttons on letter keys: O (OK), C (Cancel), Y/N (Yes/No), E/S/I (zap dialog), L/R/C (stereo dialog), M/S/C (sampling), O/P/C (filter Preview); the port's sysreq_key handles only Enter/Escape and swallows every other key, so keyboard dialog operation beyond Enter/Esc is dead.

P1 | help screen scroll | C=ft2_help.c:354-360 + ft2_scrollbars.c:332-352 | RS=ft2-gui/src/help.rs:370-374 | C's down arrow goes through scrollBarScrollDown with dynamic thumb, which refuses past end-page = subjLen-15 (and refuses entirely when end<page); the port's help_scroll_down allows st.line up to subj_len-1, so arrows/wheel can push up to 14 blank lines into view where C stops with the thumb at the bottom.

P1 | About/Help open from extended pattern editor | C=ft2_about.c:217-219, ft2_help.c:375-377 | RS=ft2-gui/src/main.rs:5074-5079 (Ctrl+B), 5144-5150 (Ctrl+H), 12325-12327 ("about" arm) | C's showAboutScreen/showHelpScreen call exitPatternEditorExtended() before drawing, so closing them returns to the normal editor; the port's open sites set the shown flag (hide_top_left leaves `extended` alone) — the extended editor survives the round trip and its separate chrome state stays armed underneath.

P1 | about screen version line | C=ft2_about.c:255 (`sprintf(customText3, "v%s (%s)", PROG_VER_STR, __DATE__)`, PROG_VER_STR="2.30" ft2_header.h:17) | RS=ft2-gui/src/main.rs:10396 | C renders `v2.30 (<build date)>`; the port renders `v0.1.0 (rust)` (CARGO_PKG_VERSION of the workspace crate) — wrong version number and build tag on a normal-use screen.

P1 | sysreq "not yet applied" dialog | C=ft2_config.c:2141-2155 (cbVsyncOff/cbFullScreen), ft2_sysreqs.c:273-281, 383-388 | RS=MISSING | C's VSync-off and start-in-fullscreen checkbox clicks raise okBox "This setting is not applied until you close and reopen the program." with a "Don't show again" checkbox (at x+5,y+50, label x+21,y+52, gated by dontShowAgainFlags); the port has no equivalent string anywhere in ft2-gui — no warning, no checkbox.

P2 | sysreq okBox window chrome | C=ft2_sysreqs.c:108-131 (drawWindow), 381-382 | RS=ft2-gui/src/main.rs:512-513 | C draws a 67px dialog: PAL_BUTTONS fill, BUTTON1/BUTTON2 outer + inner bevels, title divider at y+16/y+17, headline at y+4 (shadow PAL_BUTTON2); the port draws a 64px TYPE1 framework (PAL_DESKTOP fill, DESKTOP1/2 edges, no inner bevel, no title divider) with headline at y+8 shadowed PAL_DESKTOP — every okBox reads visibly different (dark 3px-shorter box, headline 4px low). The inputBox port (smpfx.rs:760-761) uses the same window but the correct y+4, so the two dialog families are also inconsistent with each other.

P2 | sysreq okBox button widths | C=ft2_sysreqs.c:253-268 (buttonWidthHi = max(80, textWidth+10)) | RS=ft2-gui/src/main.rs:520, 12929-12931 | C widens all dialog buttons to the widest caption: "Right channel" → 89px, "Left channel" → 84px (computed from font1Widths, ft2_tables.c:377); the port hardcodes w=80 for draw and hit-test, so the stereo loader dialog's two right buttons are cramped vs C (inputBox's fixed 80 matches C and is fine).

P2 | About/Help simultaneous display | C=ft2_video.c:1016-1022 | RS=ft2-gui/src/main.rs:10392-10401 | Ctrl+H over About (or Ctrl+B over Help) sets both flags; C's redraw gives Help precedence (About only animates when neither config nor help is shown), while the port's `if about_shown { ... } else if help_shown` puts About on top — opposite visible screen for the same double-open sequence, and closing either reveals different content.

P2 | window title | C=ft2_video.c:848-872 via ft2_events.c:135-139 (updateWindowTitle) | RS=ft2-gui/src/main.rs:13828 | C retitles to `Fasttracker II clone v2.30 - "<file>"` / `... (unsaved)` on load/save/modify; the port keeps the static `ft2-gui — FastTracker II clone (Rust)` forever — no filename, no unsaved marker.

INFO | crash backup | C=ft2_events.c:270-330 (exceptionHandler, backup000-999.xm + CRASH_TEXT box) | RS=MISSING | permanent platform robustness gap (Rust panics carry their own diagnostics); flagged for completeness only.

INFO | sanctioned/permanent: press-time commit of About/Help/dialog buttons, no-ESC-repeat-guard, argv-load auto-play, help blob static copy, 6-subject parse cap (blob carries exactly 6) — no action per brief.

## Counts

- P0: 1
- P1: 6
- P2: 4
- INFO: 3
- Verdict tally: LIVE-OK 15, WRONG 6, MISSING 3, PARTIAL 0, DEAD 0

## 3 worst

1. **P0 E1** — file drag-and-drop is entirely missing; loading by drop (with C's unsaved/big-file prompts) is a core desktop workflow that simply does nothing in the port.
2. **P1 A1** — About/Help opened from the extended pattern editor don't exit it (C does); the extended editor silently persists under and after the overlay, for both the key and button paths.
3. **P1 S1** — the type-1 quit dialogs ("Hope ya did some good...", "Quit? Only for a good reason...", "...Exit ceremony...") lost their Cancel button vs C; decline is Escape-only, and the port test enshrines the deviation. (Closely followed by S4: no Y/N/O/C/E/S/I/L/R/M/P dialog shortcuts at all.)
