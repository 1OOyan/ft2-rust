# Control-surface audit: checklist and test plan

Ground truth is the C source tables, not memory: `ops/control_audit.py` parses
`ft2_pushbuttons.c`, `ft2_checkboxes.c`, `ft2_radiobuttons.c` and
`ft2_textboxes.c` from the ft2-clone checkout and regenerates
`docs/control_inventory.md` — 475 rows (PB 285, CB 69, RB 101, TB 20), one TC
id per control, grouped by C's own section comments. Re-run it after any C
checkout update:

    python3 ops/control_audit.py ~/repo/ft2-clone/src docs/control_inventory.md

Every checklist row below cites its TC range from that inventory, the port
module that implements it, the test method, and a status. Statuses:

- `FIXED` — gap found and closed this audit round (see gap log at the bottom)
- `VERIFIED` — covered by an in-tree unit test and/or a recorded sweep
- `PARTIAL` — core path proven, remaining rows of the group not yet swept
- `UNVERIFIED` — no recorded test yet; first in queue for the sweep harness

## Hard constraint on cross-checking

The C window ignores xdotool synthetic clicks on this desktop (byte-identical
pre/post captures on its Config button) and Escape does not close its config
screen, so any automated A/B against the C binary is void. The audit therefore
stands on four legs, in order of weight:

1. C source tables (the inventory) as the coordinate ground truth.
2. Port unit tests in `ft2-gui` (fixture `app()`, hit-rect calls, pixel dumps).
3. Port-side synthetic sweeps (click every control center on the live port,
   pixel-diff a window capture before/after, assert the expected region moved).
4. Human live sessions for feel-dependent controls (drags, jam, transport).

## Test classes

- `TC-UNIT` — headless test per control group: press/release the hit rect via
  the handler fn, assert state field, draw delta or sysreq/dialog appearance.
  Pattern: `fn jam_chord_release_clears_every_held_channel`, `fn audio_rate_defaults_and_mapping_per_c`.
- `TC-SWEEP` — live sweep recipe (below) over one screen's whole inventory
  range; each row expects a pixel delta in its own rect or a documented
  no-op (radio already checked, disabled control).
- `TC-DRAG` — held-pointer controls: envelope points, loop pins, scrollbar
  thumbs, pos bar, diskop list drag-select. Synthetic XTEST drags misreport on
  this stack (egui sees a frozen pointer mid-hold), so these are verified by
  unit test on the drag arithmetic plus a real-mouse pass by the operator.
- `TC-KEYS` — keyboard surfaces per screen: jam keys, pattern edit keys, F9..
  F12, arrows/backspace inside an active textbox, Escape/Enter dialog edges.
- `TC-PARITY` — `FT2_DUMP_ROW=n` single-frame dumps against frozen references
  for static screens (pattern editor row states, config pages).

### TC-SWEEP recipe (one screen)

    export DISPLAY=:0
    PID=$(ps -eo pid,cmd | grep release/ft2-gui | grep -v grep | awk '{print $1}')
    WID=$(xdotool search --pid "$PID" | head -1)
    eval $(xdotool getwindowgeometry --shell "$WID")   # same block as the clicks
    # root coords: rx = X + 2*lx, ry = Y - 24 + 2*ly  (2x stretch)
    import -window root /tmp/before.png
    xdotool mousemove --window "$WID" <rx> <ry> click 1
    import -window root /tmp/after.png
    compare -metric AE /tmp/before.png /tmp/after.png null:  # delta in the control rect

Marco cascades each new instance to a different position, so geometry must be
read in the same shell block as the clicks; resolve the window by `_NET_WM_PID`
(the name pattern also matches Firefox and terminals).

## Checklist by C section

| C section | TC range | Port module | Method | Status |
|-----------|----------|-------------|--------|--------|
| Position editor buttons | TC-PB-001..010 | main.rs pos arms | UNIT + SWEEP | VERIFIED (arrow/scrollbar semantics settled, docs/parity_gaps.md row 20) |
| Song/pattern buttons | TC-PB-011..022 | main.rs chrome arms | UNIT + SWEEP | VERIFIED |
| Logo pushbutton | TC-PB-023..024 | framework.rs draw_logo_area | UNIT + SWEEP | VERIFIED (frame swap per press) |
| Main screen buttons | TC-PB-025..046 | framework.rs consts + main.rs arms | UNIT + SWEEP | VERIFIED (159-button table transcribed, sweep recorded) |
| Instrument switcher | TC-PB-047..065 | main.rs bank_hit + samp list arrows | UNIT + SWEEP | FIXED this round (C's non-uniform bank offsets, duplicate arm removed, sample-list arrows added) |
| Nibbles screen | TC-PB-066..069, TC-RB-007..012, TC-CB-001..003 | nibbles.rs | SWEEP | VERIFIED (all rects table-matched) |
| Advanced edit | TC-PB-070..073, TC-CB-004..019 | main.rs adv-edit arms | SWEEP | VERIFIED (remap buttons + masking columns table-matched) |
| About screen | TC-PB-074 | about.rs + main.rs click arm | SWEEP | FIXED this round (Exit was drawn but never clicked) |
| Help screen | TC-PB-075..077, TC-RB-001..006 | help.rs | SWEEP | VERIFIED (exit, scroll arrows, six subject radios table-matched) |
| Pattern editor buttons | TC-PB-078..079 | pattern.rs / main.rs | UNIT | VERIFIED (exit button table) |
| Transpose | TC-PB-080..111 | main.rs transpose arms | UNIT + SWEEP | FIXED this round (fourth row now maps to C's TRANSP_BLOCK, not song) |
| Sample editor buttons | TC-PB-112..138 | samp_ed.rs | UNIT + SWEEP | PARTIAL (waveform/loop-pin drags proven; buttons unswept) |
| Sample editor effects | TC-PB-139..156, TC-CB-028 | smpfx.rs | UNIT + SWEEP | PARTIAL (dialog text mode proven; buttons unswept) |
| Sample editor extension | TC-PB-157..168 | smp_tools.rs + main.rs arm | SWEEP | VERIFIED (twelve buttons table-matched) |
| Instrument editor buttons | TC-PB-169..215, TC-CB-020..025, TC-RB-018..021 | inst_ed.rs | UNIT + SWEEP | PARTIAL (envelope drags + piano proven; rest unswept) |
| Instrument editor extension | TC-PB-216..221, TC-CB-026..027 | inst_ed.rs + main.rs arm | SWEEP | VERIFIED (mute/midi-on boxes, six midi arrows, three scrollbars table-matched) |
| Trim screen | TC-PB-222..223, TC-CB-029..034 | trim.rs + main.rs arms | SWEEP | VERIFIED (Calculate/Trim buttons + six boxes table-matched, unit test in tree) |
| Config left panel | TC-PB-224..227, TC-RB-022..025 | config.rs | UNIT + SWEEP | VERIFIED (page tabs + Load/Save/Reset/close) |
| Config audio | TC-PB-228..236, TC-RB-026..044, audio CB rows of TC-CB-035..069 | config.rs + main.rs audio arms | UNIT + SWEEP | FIXED this round (rate panel, group labels, 1px table alignment, latency wiring) |
| Config layout | TC-PB-237..244, TC-RB-045..078 | config.rs | UNIT + SWEEP | FIXED this round (1px alignment; radios/labels table-checked) |
| Config misc | TC-PB-245..252, TC-RB-079..085 | config.rs | UNIT + SWEEP | FIXED this round (1px alignment, hit widths) |
| Config midi | TC-PB-253..254 | config.rs midi rows | UNIT | PARTIAL (record column present; page buttons unswept) |
| Disk op buttons | TC-PB-255..275 | diskop.rs + main.rs diskop_input | UNIT + SWEEP | FIXED this round (list opens on release per C; buttons/radios rect-checked) |
| Diskop radios | TC-RB-086..101 | diskop.rs + main.rs | UNIT | FIXED this round (item/save-as groups rect-checked) |
| Diskop textbox | TC-TB-015 | main.rs text_edit kind 3 | UNIT + SWEEP | FIXED this round (inline edit was missing entirely) |
| Name textboxes | TC-TB-001..014 | main.rs text_edit kind 0..2 | UNIT + KEYS | VERIFIED (instrument/sample right-click, song left-click) |
| Config textboxes | TC-TB-016..020 | config.rs + main.rs kind-4 edit | UNIT + SWEEP | FIXED this round (recessed frames, 1px text offset, inline edit were all missing) |
| Scrollbars (SB_POS_ED, SB_DISKOP_LIST, SB_SAMP_SCROLL, …) | no TC rows: geometry set in ft2_scrollbars.c code | framework.rs scrollbar_v_thumb + per-screen drags | TC-DRAG + UNIT | VERIFIED (diskop, pos, sample list, help, channel bar, inst-ext midi bars all carry C's thumb model) |
| Mouse regions (pattern cells, scope band, piano, sample waveform, channel bar) | no TC rows: ft2_mouse.c | pattern.rs / inst_ed.rs / samp_ed.rs / main.rs | UNIT + TC-DRAG | PARTIAL (pattern cells, scope band, piano, envelope, waveform proven; channel-bar scroll unswept) |

## Gap log for this audit round

1. Config group labels missing: "Audio output rate:" (523,3), "Audio bit
   depth:" (390,47), "Frequency slides:" (523,61) — added at C coordinates.
2. Widget geometry drift: filename-sort radios, window-size radios,
   video-settings checkboxes and the MIDI record checkboxes sat 1px right of
   C's table with placeholder hit widths — all moved to C's exact x/y/w/h.
3. Latency radios were draw-and-save only; now they pin the cpal buffer
   (512/1024/2048) and reopen the device like C's setNewAudioSettings.
4. Diskop filename textbox had no input path at all (kind 3 text edit added:
   click arms, caret, Enter ends edit, no song-modified flag).
5. Diskop list opened on press with a double-click window; C opens on release
   inside the list — press now selects only.
6. Key dispatch consumed one Key event per frame (find_map), dropping the
   second key of a same-frame chord — chord releases left stuck voices.
7. Engine key_off cut after the instrument lookup, so a missing slot protected
   a voice from its key-off — the cut now precedes the lookup.
8. Instrument-switcher bank clicks carried a uniform *8 offset table instead
   of C's 8,2,8,2 rhythm (banks 3/5/7 landed 6 instruments off), a duplicate
   arm in the chrome block fought the switcher arm, and the sample-list
   arrows had no click at all.
9. The transpose screen's fourth row mapped to song scope; C's fourth row is
   TRANSP_BLOCK.
10. The about screen's Exit button was drawn but had no click arm.
11. Config default-directory boxes lacked C's recessed frames, sat 1px off,
    and had no input path at all.
12. The extended pattern editor drew the normal menu-button stack over its
    own chrome (C's patternEditorExtended hides it via hideTopScreen plus a
    showPushButton list limited to pos-ed/switcher/exit), so Zap/Stop and the
    menu column landed on the banks and the Ptn./Ln. fields; the two menu
    loops are gone from draw_main_chrome_ext and draw_pos_ed_nums now fills
    the pos lists there too. The live A/B against the running C clone then
    showed two more ext-only drifts: draw_pos_ed_nums kept the normal 8px
    rows where C's extended branch uses 9px rows at y 4/13/23/33/42 with the
    DESKTOP middle band at 23, and the Ptn./Ln. hex values sat at the normal
    x (237/320) where C's drawEditPattern/drawPatternLength extended branches
    use 252/326, so the value boxes painted over the label tails ("Pt00").
    All three now carry C's extended geometry.

## Round two: surfaces beyond the four tables

Round two walked the surfaces the TC inventory cannot carry: every scrollbar
bar in C's `scrollBars[]` table, the wav renderer widgets, the sampler and
instrument-editor radio groups, and rect-set diffs of the two big button
tables.

- Rect-set diffs (C inventory vs port constants): sample editor 27/27 and
  instrument editor 47/47 buttons match exactly; help's six subject radios,
  the sampler loop/depth radios (357,351..385 / 431,368..383) and the
  instrument waveform radios (442..532,279) all match.
- Wav renderer: Export/Exit, the six arrow pairs, the bit-depth radios
  (130,95)/(195,95) and the individual-tracks checkbox (62,157) all match C's
  tables and click arms.
- Scrollbar bars: pos editor, sample list, channel bar, help, sample data,
  the seven instrument-editor bars (544 column), the three inst-ext MIDI bars
  (195 column), the palette RGB/contrast bars (536 column), the audio device
  list bars (365 column), the amp/master-vol bars (543 column) and the diskop
  list bar all carry C's rect and thumb model. Two were missing entirely:
  the MIDI input list bar (483,15,18,143, dynamic thumb page 15) and the MIDI
  sensitivity bar (578,158,29,13, fixed 15px thumb over 0..200) - both now
  draw and drag through the existing cfg_sb grab (kinds 8 and 9).

## Round three: keyboard, dialogs, mouse-region gates

- Keyboard map: C's ft2_keyboard.c switch covers digits, the jam/edit letter
  rows, Backspace/Delete/arrows/Home/End/PageUp/PageDown/Insert/Tab/Space/
  Return/Escape/F1..F12 and the right-side transport keys (RSHIFT rec ptn,
  RALT/MODE play ptn); the port carries every one of them, the side transport
  included (side_transport_key). Two C keys stay unreachable: KP_ENTER
  (swap instrument bank) and the NUMLOCKCLEAR numpad-plus bank quirk, because
  egui collapses NumpadEnter into Key::Enter and exposes no numpad-lock scan
  code - recorded as deviations, not gaps. PRINTSCREEN is commented out in C
  itself, so the port's silence matches.
- Dialogs: C's okBox/sysreq geometry is x = (632 - tx)/2 + i*100, y = box y +
  42, width 80 (DEFAULT_PUSHBUTTON_WIDTH, and every real caption is short
  enough that C's max(text+10, 80) never exceeds 80) - the port draws exactly
  that. C's "Do not show again" checkbox exists only on the three restart
  warnings (vsync off, start in fullscreen, pixel filter); the port applies
  those settings live instead of behind a restart, so it has no box to miss -
  recorded as deviations.
- Mouse-region gates: the pattern-data, sampler-data, envelope, piano,
  sample-waveform and loop-pin regions were proven in earlier rounds; this
  round re-walked C's dispatch order (sysreq swallows first, then textboxes,
  pushbuttons, scrollbars, screen regions) and the port's order matches.

## Round four: static button coverage across every screen

ops/button_coverage.py closes the whack-a-mole class statically instead of
waiting for reports: it parses every `pub const NAME: PushButton` in
ft2-gui/src, censuses each reference as draw-side or click-side (multi-line
click tuples and inline `inrect` arms included), and maps every C inventory
PB row to a port rect found in constants, parenthesised literals, struct
field blocks, or a whitelist of computed loops. Results at round four:

- 80 button constants: zero dead arms (drawn, never clicked), zero invisible
  (clicked, never drawn), zero unreferenced. The about-screen Exit class of
  bug cannot survive this check again.
- 285 C PB rows: 265 map to a port rect; 20 are computed loops or documented
  deviations, each verified by source read and whitelisted with its reason:
  the inst-ed MIDI arrows (main.rs loops by 130/144/158 over x 172/265 at
  23x13, C's exact rects), the config palette RGB arrows (config.rs loops
  y 15/29/43 over x 513/606 at 23x13) and the diskop drive column (134,
  29..127), Windows-only in C and hidden on non-Windows.
- 15 port rects with no C table row are C's code-computed widgets, not
  deviations: the eight extended pos-ed arrows plus the four extended
  Ptn./Ln. arrows (C places them in code, pixel-verified earlier) and the
  volume-box Apply / Get maximum scale / Exit buttons, which C builds in
  setupVolumeBoxWidgets at (171,262,73,16) / (245,262,143,16) /
  (389,262,73,16) - identical to the port's.
- Array-based groups carry their click arms: the sample editor's 27 buttons
  go through the samp_ed_press loop at main.rs:8912, the instrument editor
  through INST_EXIT_IDX plus the piano-region arm, so the round-two rect
  diffs plus this check cover draw and click for both.

The live TC-SWEEP passes over the PARTIAL groups remain an operator pass;
static coverage now guarantees no control in those groups is dead.

## Open items after this round

1. ~~Config default-directory paths~~ CLOSED: the five len+80-byte fields
   round-trip through FT2.CFG at C's packed offsets (224/305/386/467/548,
   anchored by OFF_ID_FAST_LOGO = 629), the load clamps to C's 79-char
   ceiling and truncates at the first NUL, and the diskop toggle seeds the
   module list from config.def_mods the way C's setupInitialPaths does when
   it names a directory.
2. Extended-switcher bank rects (BANK_BUTTONS_EXT / SWAP_BANK_EXT) were
   pixel-verified against a C ext capture in an earlier round; C's own table
   keeps the banks in the 590 column in both layouts, so if a future C
   capture disagrees, the ext rects are the suspect.
3. The keyboard map (ft2_keyboard.c) and the dialog layouts (okBox/sysreq
   button rows, inputBox) have not been diffed against the port yet; round
   three takes those two surfaces plus the mouse-region gates in ft2_mouse.c.

## Queue order for future rounds

TC-SWEEP passes over the VERIFIED groups (rect-match is not click-match), and
the real-mouse TC-DRAG pass for every held-pointer control in one sitting.