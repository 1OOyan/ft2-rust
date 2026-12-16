# Keyboard area parity audit (C ft2_keyboard.c full pass vs ft2-gui)

Method: walked every `case` of ft2_keyboard.c (scancode switch :188-365, keycode
switch :367-701, checkModifiedKeys :703-1440, gates :107-173) plus handleEditKeys/
testEditKeys (ft2_edit.c:93-568) and the note/efx/vol key tables
(ft2_keyboard.c:32-40, ft2_tables.c:723-741). Cross-checked against the port key
chain (main.rs:12496-12740), the pattern-key blocks (main.rs:10799-11069),
check_modified_key/keys_letters*/jump_key/bump_edit_skip (main.rs:4290-5336),
note entry/release/jam/digit (main.rs:8571-9560, 13861+), sysreq/nibbles/diskop
arms. C line numbers below were read directly.

## Ledger re-verification
- DONE claim CONFIRMED: "plain F1-F8 set octave, F8→6 quirk" — C ft2_keyboard.c:434-495
  vs port bare_octave_key main.rs:4810-4822 + bare branch 12627 + test 15840-15843. LIVE-OK.
- DONE claim CONFIRMED: diskop Backspace→parent (C :582-584, port main.rs:10962) and
  SE Delete→sampCut (C :370-373, port main.rs:10967) — both real, but see gate findings G13/G18.
- **CLAIM-WRONG**: ledger row 13 "held-key retriggering ... every OS repeat re-runs
  recordNote in edit mode — the port is 1:1". The port's press scan filters
  `repeat: false` (main.rs:12536) and feeds repeat:true events only to text boxes
  (main.rs:12736-12740); egui key_pressed also ignores repeats. C *does* process
  repeats outside Nibbles (ft2_keyboard.c:129-139; testEditKeys sets
  keyb.keyRepeat=editmode, ft2_edit.c:100), so a held note key in edit mode keeps
  writing rows+tones and a held arrow keeps scrolling. See G6.

## Findings (one line each)

P0 | text boxes: SPACE while editing a name box | C=ft2_keyboard.c:143-145 (editTextFlag → handleTextEditControl, return) | RS=main.rs:10994-10996 | evidence: C only edits the text (space inserts a char); the port's space block gates on sysreq only, so typing a space in the song/sample/instr name also runs space_key → stops playback / toggles edit mode every keystroke.

P0 | digit entry in VOL and VFX(effect-type) columns | C=ft2_edit.c:112-146 + ft2_tables.c:723-736 (key2VolTab d,u,s,v,p,l,r,m + MINUS/PLUS hack; key2EfxTab letters g..z = effects 0x10..0x1F) | RS=main.rs:9488-9506 (single hex table 0-9a-f for every slot) | evidence: in C the volume column is typed with its own letter codes and the effect column accepts G-Z; the port writes only hex nibbles, so d/u/s/v/p/l/r/m in VOL write nothing (or a-f write wrong-branch values) and effect types G-Z cannot be entered at all.

P1 | Shift/Ctrl/Alt + Left/Right | C=ft2_keyboard.c:1397-1436 (checkModifiedKeys consumes the key, cursorLeft/Right in handleKeys :429-430 never run) | RS=main.rs:10885,10906 (slot-step block has no modifier gate) + keys_arrows 5025 | evidence: port does the modifier action AND steps the cursor slot (shift+Left = decSongPos plus slot-left; ctrl+Right = patt-up plus slot-right; alt+arrow = mark move plus slot move).

P1 | F9-F12 with Ctrl+Shift | C=ft2_keyboard.c:728-782 (leftCtrlPressed checked FIRST → plays pattern from jump slot) | RS=main.rs:4301-4304 jump_key checks `shift` first | evidence: Ctrl+Shift+F9 plays from the slot in C, silently overwrites the slot in the port.

P1 | Alt+Ctrl+Enter | C=ft2_keyboard.c:713-725 (fullscreen only when Alt AND !Ctrl; with Ctrl falls to the ctrl branch → insertPatternNote/Line) | RS=main.rs:12578-1286 (branch is `Enter && emods.alt`, no !ctrl) | evidence: port consumes Alt+Ctrl+Enter as fullscreen and never inserts.

P1 | held-key auto-repeat (notes in edit mode, arrows, INSERT…) | C=ft2_keyboard.c:129-139 + ft2_edit.c:100 (repeats processed whenever keyRepeat set, i.e. everything but Nibbles; note keys keep re-recording in edit mode) | RS=main.rs:12536 (`repeat: false` filter), 12736-12740 (repeat fed only to text_edit) | evidence: holding a note key in edit mode or an arrow key repeats in C, fires once in the port. Ledger row 13 claims the opposite — CLAIM-WRONG.

P1 | Enter key as a note key | C=ft2_keyboard.c:38 (table entry 0x22 for SDL_SCANCODE_RETURN → Enter plays a note while octave*12+34 ≤ 96) + ft2_edit.c:43 ignoreNoteEnterKey kludge | RS=main.rs:13861-13902 (no Key::Enter entry) | evidence: port never jams the Enter note (and its Enter branch is gone too).

P1 | GRAVE (editRowSkip cycle) | C=ft2_keyboard.c:331-357 (scancode switch: shift variant decrements with 0→16 wrap; runs on ANY screen incl. inst/sample editors) | RS=main.rs:12669 Backtick arm inside the no-modifier pattern branch only, bump_edit_skip(up=true) only | evidence: shift+grave never decrements and grave does nothing under the instrument/sample editors in the port; also logical Key::Backtick vs C's scancode lookup on non-US layouts.

P1 | Ctrl+X "back to pattern editor" | C=ft2_keyboard.c:1155-1195 (hides everything incl. wavRendererShown :1192 and trimScreenShown :1193) | RS=main.rs:5288-5301 ctrl_x_hide_all (no trim_shown/wav_shown clears) | evidence: Ctrl+X leaves the Trim and WAV-render screens open in the port.

P1 | any keypress reverts disk-op delete/rename mouse modes | C=ft2_keyboard.c:110-112 (mouse.mode != NORMAL → setMouseMode(NORMAL) on every keydown) | RS=main.rs:188,3631-3632,3377 (diskop_mode cleared only by a list click) | evidence: after clicking Rename then pressing e.g. Space, the port still renames the entry under the cursor; C has already reverted to normal mode.

P1 | keys while a Nibbles game is running | C=ft2_keyboard.c:147-151 (editor.NI_Play → nibblesKeyAdministrator + return: every key but cheat codes/arrows/ESC swallowed) | RS=main.rs:12576-12683 (only ESC is nibbles-gated; RCTRL 12619, side transports 12625, bare F1-F8 12627, all modifier combos 12633 run through) + 10994 Space, 10932 Tab | evidence: RCTRL/RSHIFT/RALT start song/patt/rec playback and Space toggles stop/edit behind the running game in the port; C ignores all of them (only the ESC quit-confirm and P1/P2 direction keys exist).

P1 | ESC on the Nibbles screen when no game is running | C=ft2_keyboard.c:155-159 (falls through to quitBox — no keyboard way to close the page) | RS=main.rs:12598-12606 (non-playing branch just clears nibbles_shown) | evidence: port closes the page, C shows the quit-application box.

P1 | pattern/page keys fire behind modal text boxes | C=ft2_keyboard.c:121-130 (sysReqShown consumes ALL keys) and :143 (editTextFlag consumes all) | RS=main.rs:10962 (diskop Backspace→parent while the Rename/MakeDir input box is open — walks the list out from under the edit), 10967 (SE Delete→sampCut while any sysreq is up), 10974/10981/10989 (Insert/Backspace/Delete act on the pattern while a song/sample/instr name box is being edited) | evidence: C touches nothing but the dialog/textbox; the port performs the page action in parallel with the text edit.

P1 | Delete while the sample editor is open in record mode | C=ft2_edit.c:569-620 (handleEditKeys consumes SDL_DELETE in edit/rec mode BEFORE the SE sampCut branch, C ft2_keyboard.c:371) | RS=main.rs:10967 (samp_ed_shown → sampCopyRange(cut), no play-mode gate; delete_cell arm 10989 unreachable under the SE) | evidence: in rec mode C clears the pattern cell, the port cuts the marked sample range.

P1 | arrows under the instrument/sample editors and transpose page | C=ft2_keyboard.c:429-430,590-621 (cursorLeft/Right, rowOneUpWrap/rowOneDownWrap run unconditionally — under IE/SE patternEditorShown is false but the row/cursor still move, and during playback the row seek is live) | RS=main.rs:10885,10906,11011,11025 gated on tracker_surface_visible (6541-6552 excludes inst/samp/transpose) | evidence: arrow keys are dead behind those editors in the port.

P2 | Shift+Ctrl+F FPS counter | C=ft2_keyboard.c:913-921 (resetFPSCounter; video.showFPSCounter ^= 1; exits extended editor) | RS=MISSING (no showFPSCounter anywhere in ft2-gui; the port instead binds plain Ctrl+F to fullscreen at main.rs:5128-5137, which in C exists only in the __APPLE__ Cmd+Ctrl branch :904-909) | evidence: FPS toggle absent; Ctrl+F is a port-only extra binding on Linux.

P2 | AltGr (Mode) play-pattern key | C=ft2_keyboard.c:395-399 (SDLK_MODE plays the pattern) | RS=main.rs:13292-13295 (AltRight suppressed whenever ctrl is reported — AltGr reports Ctrl+Alt on Linux) | evidence: AltGr starts nothing in the port; pattern playback via that key lost on layouts where AltGr is the only right-alt-class key.

P2 | ESC during live sampling | C=ft2_events.c:409-415 (KEYDOWN of any key incl. ESC stops sampling before handleKeys) | RS=main.rs:12607 vs 12614 (Escape branch precedes the sampler branch) | evidence: ESC opens the quit box but leaves the sampler recording in the port.

P2 | CapsLock/non-US note-off key press when idle | C=ft2_edit.c:47-75 (NOTE_OFF writes the pattern cell only in edit/rec mode; no tone, no voice cut when idle) | RS=main.rs:8581-8591, 9183-9191 (jam_note(NOTE_OFF) when idle) | evidence: the port additionally key-offs the jam voice (harmless superset, still a behavior delta).

INFO | sanctioned/permanent | numpad bank switcher + KP_ENTER swap + KP0-8 setNewInstr + KP_PERIOD clear-instr + Ctrl+KP±/KP_PLUS master volume (C ft2_keyboard.c:188-329) — numpad collapse, already ledgered; | Alt+Enter maximize/fullscreen pump; note-off via CapsLock/non-US key; frKeybHack shift-digit hex entry mirrored at main.rs:12642-12662.

## Surface verdicts (one line each)
- ESC quit box: LIVE-OK (port 12607 = C:155)
- sysReq key capture (Enter=btn1, Esc=cancel, others swallowed): LIVE-OK in chain (12878-12896) — but side blocks bypass it (G13)
- text-edit control keys (Esc, ctrl+A/X/C/V, arrows, BS/Del, chars): LIVE-OK (te_ops/te_cursor/te_type ≈ ft2_textboxes.c:808+) — but Space side-block breaks it (G1)
- Nibbles in-play keys (arrows, WASD, ESC confirm, cheat codes under S+C+A): PARTIAL (G11 leaks; cheat/direction/ESC arms live at 10811-10871)
- Nibbles idle ESC: WRONG (G12)
- disk-op Backspace→parent: LIVE-OK (G13 gate caveat)
- disk-op rename/delete mouse-mode key revert: MISSING (G10)
- sample-editor letter keys A/C/R/S/X/Z (rangeAll/copy/crop/showRange/cut/zoomOut) under ctrl|alt: LIVE-OK (main.rs:5056-5254 vs C :788-1220)
- SE Delete→sampCut: LIVE-OK (G14 rec-mode caveat, G13 sysreq caveat)
- side keys: RSHIFT rec-patt LIVE-OK, RCTRL play-song LIVE-OK, RALT play-patt LIVE-OK, MODE/AltGr: PARTIAL (G17) — all match C's !ctrl guard on RALT
- SPACE play/stop/edit: LIVE-OK at 10994 vs C :403-417 — WRONG under text edit (G1), leaks under nibbles game (G11)
- TAB/shift+TAB channel step + slot reset: LIVE-OK (10930-10959 vs C :420-427)
- Left/Right plain slot step: WRONG with modifiers (G3)
- Up/Down ±shift/±alt cascade (ins inc/dec, mark move, row wrap): LIVE-OK (11011-11038 vs C :590-621)
- arrows under editor screens: MISSING (G15)
- PageUp/PageDown/Home/End row jumps with C clamps: LIVE-OK (11041-11065 vs C :623-700)
- INSERT / shift+INSERT line|note: LIVE-OK incl. recTrueInsert setPatternLen (10974 vs C :573, edit/rec gates match C)
- BACKSPACE / shift+BACKSPACE: LIVE-OK (10981 vs C :582)
- DELETE cell variants (shift/ctrl/alt/vol-slot): LIVE-OK (delete_cell 2186 vs ft2_edit.c:569-620)
- F1-F8 plain octave (F8→6 quirk): LIVE-OK (bare_octave_key, verified fresh)
- F1-F5/F7/F8 shift|ctrl|alt transpose+cut/copy/paste: LIVE-OK (keys_fn_transpose/keys_fn_edit vs C :434-497)
- F6 modifier-invariant octave: LIVE-OK (4838 vs C :479)
- F9-F12 plain row jump with currNumRows clamp: LIVE-OK (jump_key plain branch vs C :499-568) — only under the pattern surface (MISSING under inst/samp editors where C still jumps, part of G15 family)
- F9-F12 ctrl/shift variants: WRONG for ctrl+shift combo (G4); single-mod LIVE-OK
- Enter key as note: MISSING (G7)
- KP_ENTER/NUMLOCK/KP ops bank switcher + KP0-8 + KP_PERIOD + Ctrl+KP± volume: MISSING, sanctioned numpad collapse (INFO)
- GRAVE edit-skip cycle: PARTIAL (G8)
- digit Ctrl+1..4 config pages (+ MIDI page): LIVE-OK (config_tab_jump vs C :1224-1310)
- Alt / Alt+Shift macro slots 1-9,0: LIVE-OK (4906-4926 vs C :1224-1395)
- letters ctrl/alt jumps & screen toggles (Q,W,E,R,T,Y,U,I,O? …B,G,H,J,K,L-none,M,N,P,Q,R,S,T,U,V,X,Z): LIVE-OK; verified C has NO SDLK_L case (ledger "L?" resolved: none); A/C/D/E/F/H/I/M/P/R/S/T/V/X/Z branches match C except Ctrl+F (P2) and Ctrl+X trim/wav (G9)
- V alt/ctrl/shift scale-fade + SE paste: LIVE-OK (4846-4864 vs C :1108-1142)
- Alt+Enter: INFO sanctioned (C :713-718, port 12578; Ctrl-combo caveat G5)
- Ctrl+Shift+F FPS: MISSING (G16); Ctrl+F fullscreen: port-only extra on Linux (G16)
- note-off key (CapsLock / IntlBackslash): LIVE-OK sanctioned; idle-press jam-keyoff superset (G19)
- note key table (B..Z, digits 2/3/5/6/7/9/0, =,[,],\,;,,,.,/): LIVE-OK — table-by-entry match vs C :32-40 after exact index recount (equals=0x1F, [=0x1E, ]=0x20, \=0x13, ;=0x10, ,=0x0D, .=0x0F, /=0x11)
- note release (testNoteKeysRelease, cursor-slot+no-mod gate): LIVE-OK (12695-12702 + 9026)
- jam vs edit vs record routing (editmode requires pattern surface, multiRec/multiEdit channel pick, kch guard): LIVE-OK (8633-8700 vs ft2_edit.c:336-503)
- recRelease note-off cell write during recording: not observed in the port release path (C ft2_edit.c:527-565) — release never writes the NOTE_OFF cell; possible gap, marked PARTIAL
- held-key auto-repeat (edit mode / arrows): WRONG (G6, ledger CLAIM-WRONG)
- help/about/config/transpose pages: no page-local keys in C beyond ESC+the global table; port matches (config digits via chain, ESC quit)
- WAV renderer any-key stopWavRender (ft2_events.c:416): not surfaced by the port key chain (render is click-driven) — INFO/edge

## Counts
- P0: 2
- P1: 13
- P2: 4
- INFO: 4 groups (numpad block, Alt+Enter, note-off key, frKeybHack)

## 3 worst
1. G1 (P0) Space inside any name text box toggles transport/edit mode — C's editTextFlag gate (ft2_keyboard.c:143) has no counterpart at main.rs:10994.
2. G2 (P0) VOL-column letter codes and effect types G-Z cannot be typed — single hex table (main.rs:9488) vs key2VolTab/key2EfxTab (ft2_tables.c:723-736).
3. G6 (P1, CLAIM-WRONG) held-key auto-repeat dropped by the `repeat:false` filter at main.rs:12536 — C repeats notes in edit mode and arrows everywhere (ft2_keyboard.c:129-139, ft2_edit.c:100); ledger row 13 asserts parity falsely.
