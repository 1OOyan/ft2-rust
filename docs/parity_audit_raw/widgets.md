# Parity audit — CORE WIDGET MECHANICS (scrollbars, radios, checkboxes, textboxes, pushbutton firing, mouse cursor)

Scope: C `ft2_scrollbars.c`, `ft2_radiobuttons.c`, `ft2_checkboxes.c`, `ft2_textboxes.c`, `ft2_pushbuttons.c`, `ft2_mouse.c` vs RS `framework.rs`, `main.rs` (widget/stack/caret handling), `config.rs`, `help.rs`.

## Findings

P0 | name text boxes (instrument/sample rows) | C=ft2_textboxes.c:740,746,751 | RS=main.rs:5896,5929-5945,6012-6025 | evidence: C `updateTextBoxPointers` binds row i to `song.instrName[1+instrBankOffset+i]` and `curIns->smp[sampleBankOffset+i].name` (and NULLs sample boxes when curInstr==0). Port `text_click` passes the raw display row, and `text_buf`/`text_set` use `instruments.get(idx)` / `samples.get(idx)` with no `+1 + instr_bank_offset` / no `sample_bank_offset` (display strings ARE banked: main.rs:10185,10192). Result: instrument row i renames instrument i (displayed instrument 1+bias+i) — always off by ≥1, typed chars never appear in the box because it re-renders the banked string; sample names edit the wrong slot once sample_bank_offset is 5/10. CLAIM-WRONG vs parity_gaps line 37 "DONE … in-place editing"; no test covers kind 0/1 model mapping (tests only cover rects and the song box).

P1 | config MOUSE-ANIM busy radios | C=ft2_radiobuttons.c:124-125 + ft2_config.c:1878-1888 | RS=main.rs:2892-2899, 3583-3589 | evidence: C radio (115,159) "Vogue" → `MOUSE_BUSY_SHAPE_GLASS`(2), (178,159) "Mr.H" → `MOUSE_BUSY_SHAPE_CLOCK`(0). Port arms (115,159)→`mouse_busy=0`, (178,159)→`1` and renders 0→clock, 1→glass: both radios select the opposite animation; the persisted 0/1 encoding also diverges from C's 0/2.

P1 | config Reset button (MISC page) | C=ft2_pushbuttons.c:333 → ft2_config.c:245-248 | RS=main.rs:2624-2629 + 3131-3143 | evidence: C `resetConfig` runs `okBox(2)` and resets ONLY on Yes. Port opens the Yes/No sysreq AND the MISC-page button loop (`"reset" => *st = ConfigState::default()`) fires in the same press — config is reset even when answering No (other pages only get the dialog, so behavior is page-dependent). The `"load/save config files: not ported yet"` comment at 3152 is stale (both handled at 2632-2634).

P1 | text-edit mouse cursor | C=ft2_mouse.c:342-378 (changeCursorIfOverTextBoxes), 306 | RS=main.rs:3576 (`in_text = sfx_input.text`) | evidence: C shows `MOUSE_IDLE_TEXT_EDIT` (block 12) while hovering any cmc=true visible box (song name, diskop path, 5 config dir boxes) and while editing an instrument/sample box. Port shows block 12 only while the sysreq text-input dialog is open — the I-beam never appears for the 15 main-screen boxes (hover or edit). Partially CLAIM-WRONG vs the "mouse cursor DONE" ledger row.

P1 | help screen scroll range | C=ft2_help.c:354-358 + ft2_scrollbars.c:332-348 | RS=help.rs:370-374, 311 | evidence: C `helpScrollDown` gates `fHlp_Line < subjLen-1` but `scrollBarScrollDown(SB_HELP_SCROLL,1)` then clamps to `endPos = end - page` for dynamic thumbs → max line = subjLen-15. Port clamps only at `subj_len-1` (and the render clamp at help.rs:311 uses subj_len) → subjects >15 pages scroll up to 14 blank lines past the end via arrow and wheel (wheel calls help_scroll_down twice like C, same wrong clamp).

P1 | diskop filename box max length | C=ft2_textboxes.c:55 (`PATH_MAX` = 4096) | RS=main.rs:5876 (`3 => (31,158,134,12,2,256)`) | evidence: comment claims "PATH_MAX cap" but the cap is 256 chars; C allows a full PATH_MAX filename in the disk-op filename box.

P2 | radio hit-zone height | C=ft2_radiobuttons.c:311,340,362 (`y .. y+RADIOBUTTON_H+1` = 12 px) | RS=main.rs:2640, 3216, 50-62 (WIDGET_RECTS radio entries), 2297+ (nibbles), config.rs:629-630 etc. (h=11) | evidence: most port radio rects use h=11 (audio-page radios use 12) → bottom row of every radio label strip is dead. 1 px, systematic.

P2 | radio clickAreaWidth uniform vs per-row | C=ft2_radiobuttons.c layout-page table (palette entries 88/79/97/52/63/61, interpolation 109/91/110/86/95/102) | RS=config.rs (palette entries w=90, interpolation w=100) | evidence: clicking dead pixels right of "Mouse"(52) in the palette list selects that entry in the port, not in C; "No/Quadratic/Cubic interpolation" lose their last ~9-10 px of clickable label.

P2 | "Accidental" checkbox sprite | C=ft2_checkboxes.c:144-146 (frame 4 row of checkboxGfx for CB_CONF_ACCIDENTAL) | RS=config.rs:612 + framework checkbox blit (frames 0-3 only) | evidence: port never references CHECKBOX_GFX frames 4-7; the special FT2 "Accidental" button look is missing (sheet data present, unused). Cosmetic.

P2 | trailing-space trim on commit | C=ft2_textboxes.c:724-730 (exitTextEditing commits verbatim) | RS=main.rs:6003-6007 | evidence: port strips trailing spaces on Enter/Escape/click-away; C keeps them in song/instr/sample names.

P2 | Alt+Enter while editing text | C=ft2_textboxes.c:898-903 (alt+enter → toggleFullscreen, stays editing) | RS=main.rs te_ops (`Enter | KpEnter` ends edit unconditionally) | evidence: port ends the edit and never toggles fullscreen from inside a text box.

P2 | Shift+Home / Shift+End | C=ft2_textboxes.c:1081,1109 (shift extends mark to line start/end) | RS=main.rs te_edit2 Home/End (clear mark unconditionally) | evidence: no keyboard selection-to-edge in the port.

P2 | caret blink gating | C=ft2_video.c:1114 (`counter < 128 && !textIsMarked() && !(leftButtonPressed | rightButtonPressed)`) | RS=main.rs:10420,10558,10580 (`mark.is_none() && text_blink < 128`) | evidence: port shows the caret while a mouse button is held (C hides it during drags); blink cadence is repaint-driven (≈1 s period at idle 50 ms repaints vs C's 6/frame @60 Hz ≈ 0.35 s, ft2_textboxes.h:39). Cosmetic.

P2 | diskop mouse wheel x-gate | C=ft2_mouse.c:497-511 (`if (mouse.x <= 355)` before the 3x list scroll) | RS=main.rs:8039-8044 | evidence: port scrolls the diskop list 3x for any lx under the top band; wheeling over the instrument switcher (x≥421, also live under diskop in both — that branch matches) additionally scrolls the diskop list in the port.

INFO | key→char map US-layout only | C=ft2_textboxes.c:1130-1148 (accepts any code ≥ 32 incl. cp850 Nordic) | RS=main.rs key_to_char | evidence: port can't type non-ASCII/cp850 chars into any name box; input-model deviation.

INFO | busy cursor duration | C=ft2_mouse.c:286-296 setMouseBusy brackets real ops | RS=main.rs fixed 6/12-frame countdowns | evidence: fixed-length simulation of C's operation-scoped busy cursor.

INFO | diskop screen radios/checkboxes commit on press | C=ft2_radiobuttons.c:340-360 release-commit | RS=main.rs:3213-3236 | evidence: same press-commit class as sanctioned pushbutton/config deviation, though these bypass the port's own widget_release release-commit model; callbacks (`refresh`) are idempotent.

INFO | already-checked radios | C=ft2_radiobuttons.c:313 skips press on CHECKED | RS=main.rs/config.rs press arms | evidence: port shows a pressed frame and re-runs the handler (visible only via config preset radios re-running `reset_contrast_bar()`); state outcome identical.

## Surface verdicts (LIVE-OK / DEAD / WRONG / PARTIAL / MISSING)

- Scrollbar core math (`framework.rs` `scrollbar_v_thumb`/`scrollbar_h_thumb`, jump+grab-bias, drag-follow): **LIVE-OK** — pos bar (end songLen+4, page 5, ext h=23 gate 21/23 matches C ft2_pattern_ed.c:512), chan bar (page=min(chans,64-visible), left/right step 1 clamp end-page), sample-list bar (566,112,18,28, end 16/page 5, clamp 0..11), diskop list bar (335,16,18,143, page 15, bias/jump/clamp, hidden-file guard), all with `round((len-thumb)*pos/(end-page))` matching C ft2_scrollbars.c:229-265.
- Config-screen bars (all 10: out/in page6, amp end31, master end256, palR/G/B end63 + `pal_guard` reject box like ft2_palette.c:122, contrast end100, midiSens end200): **LIVE-OK** — fixed mapping `round(x*end/(w-thumb))`, bias 7, pressed thumb, wheel gates x∈110..355 / 110..503 match ft2_mouse.c:516-530.
- Instrument-editor + IE-ext midi bars: **LIVE-OK** (drag/bias at main.rs:11407-11421, arrow steps match).
- Help scrollbar geometry/end (=subjLen): LIVE-OK; help down-arrow/wheel clamp: **WRONG** (finding above).
- Scroll arrows every bar: **PARTIAL** — sample-list ±1 (ledger line 6 re-verified: main.rs:12381-12391 clamp [0,11] == C dynamic end-page; rects match ft2_pushbuttons.c:134-135), pos/chan/audio-select/midi-list arrows OK; help over-scrolls.
- Radio buttons (exclusivity, pressed sprite frame 2, release-commit for non-config): **PARTIAL** — exclusivity and sprite correct; 11px heights, uniform widths, busy-radio swap.
- Checkboxes (release-commit + label hit widths, pressed frame): **PARTIAL** — every width matches the C tables; only the Accidental special frame missing.
- Pushbuttons fire-once-on-press incl. auto-repeat preDelay: **LIVE-OK** (sanctioned timing); Reset double-commit is the one wrong member (finding above).
- Mouse shape matrix: **PARTIAL** — idle/mode block `(mode*4+min(mouse,3))*26*23`, diskop-only delete/rename glyphs, text bias (-2,-6), clock ping-pong %7 and glass %22@5-frame tick all match ft2_mouse.c:286-330, ft2_video.c:1108-1120; busy-radio mapping swapped, text-edit hover missing, busy duration simulated.
- Text boxes caret/mark/click-mapping: **PARTIAL** — click caret incl. scroll-window snap, drag-mark extension, word boundary rules match; Shift+Home/End and alt+enter gaps, invented trim.

Counts: P0 ×1, P1 ×5, P2 ×8, INFO ×4.

3 worst: (1) P0 name-box row→model mapping off by (1+instr_bank_offset)/(sample_bank_offset) — instrument renaming broken in default bank, ledger DONE claim false; (2) P1 config Reset commits even when the user answers No (MISC page); (3) P1 text-edit I-beam never shown for the 15 main-screen text boxes (ledger "mouse cursor DONE" only true for the sysreq dialog).

```acceptance-report
{
  "criteriaSatisfied": [
    {
      "id": "criterion-1",
      "status": "satisfied",
      "evidence": "Every surface in area (pos/chan/sample-list/cfg-10/diskop/help scrollbars, per-bar arrows, radios, checkboxes, textboxes per-box rules, pushbutton firing, mouse matrix) got a verdict; 18 findings with C file:line + RS location; ledger DONE claims re-verified (line 6 sample-list arrows holds; line 37 name boxes CLAIM-WRONG; mouse-cursor row partially wrong)"
    }
  ],
  "changedFiles": [],
  "testsAddedOrUpdated": [],
  "commandsRun": [
    {
      "command": "grep/sed reads of ft2_scrollbars.c, ft2_radiobuttons.c, ft2_checkboxes.c, ft2_textboxes.c, ft2_pushbuttons.c, ft2_mouse.c, ft2_config.c, ft2_help.c, ft2_video.c and main.rs/framework.rs/config.rs/help.rs",
      "result": "passed",
      "summary": "read-only audit; no writes to repo"
    }
  ],
  "validationOutput": [
    "C ft2_textboxes.c:740/751 bank mapping vs port main.rs:5896/5929 raw idx",
    "C ft2_config.c:1878-1888 Vogue=GLASS/MrH=CLOCK vs port main.rs:2892-2899 inverted",
    "C ft2_config.c:245-248 reset-on-Yes-only vs port main.rs:3139-3143 immediate reset",
    "C ft2_scrollbars.c:342-348 end-page clamp vs port help.rs:372 subj_len-1",
    "C ft2_textboxes.c:55 PATH_MAX vs port main.rs:5876 cap 256"
  ],
  "residualRisks": [
    "IE/IE-ext and sample-editor bars trusted to prior rounds plus the ie_sb drag check; not re-derived end to end",
    "text_edit keyboard chain ordering (Enter note-trigger suppression after edit exit) not exercised live, only code-read",
    "wheel behavior in extended pattern editor (C ft2_mouse.c:464-473) only spot-checked at port main.rs:8015-8029"
  ],
  "noStagedFiles": true,
  "diffSummary": "none — read-only audit, artifact written to configured output path only",
  "reviewFindings": [
    "blocker-level parity defect: main.rs:5896/6012 name-box idx lacks C's +1+instr_bank_offset / +sample_bank_offset (P0)",
    "no other blockers for the port's existing test suite; findings are behavior deltas, listed above"
  ],
  "manualNotes": "Ledger corrections suggested: parity_gaps line 37 should move from DONE to OPEN (bank mapping), and the mouse-cursor DONE should be scoped to 'sysreq dialog only'. The stale comment at main.rs:3152 ('load/save config files: not ported yet') should be dropped since 2632-2634 handle both."
}
```
