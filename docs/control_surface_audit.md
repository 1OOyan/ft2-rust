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
| Instrument switcher | TC-PB-047..065 | main.rs bank arms + samp list arrows | SWEEP | UNVERIFIED |
| Nibbles screen | TC-PB-066..069, TC-RB-007..012, TC-CB-001..003 | nibbles.rs | SWEEP | UNVERIFIED |
| Advanced edit | TC-PB-070..073, TC-CB-004..019 | main.rs adv-edit arms | SWEEP | UNVERIFIED |
| About screen | TC-PB-074 | about.rs | SWEEP | UNVERIFIED |
| Help screen | TC-PB-075..077, TC-RB-001..006 | help.rs | SWEEP | UNVERIFIED |
| Pattern editor buttons | TC-PB-078..079 | pattern.rs / main.rs | UNIT | VERIFIED (exit button table) |
| Transpose | TC-PB-080..111 | main.rs transpose arms | SWEEP | UNVERIFIED |
| Sample editor buttons | TC-PB-112..138 | samp_ed.rs | UNIT + SWEEP | PARTIAL (waveform/loop-pin drags proven; buttons unswept) |
| Sample editor effects | TC-PB-139..156, TC-CB-028 | smpfx.rs | UNIT + SWEEP | PARTIAL (dialog text mode proven; buttons unswept) |
| Sample editor extension | TC-PB-157..168 | smp_tools.rs | SWEEP | UNVERIFIED |
| Instrument editor buttons | TC-PB-169..215, TC-CB-020..025, TC-RB-018..021 | inst_ed.rs | UNIT + SWEEP | PARTIAL (envelope drags + piano proven; rest unswept) |
| Instrument editor extension | TC-PB-216..221, TC-CB-026..027 | inst_ed.rs ext arms | SWEEP | UNVERIFIED |
| Trim screen | TC-PB-222..223, TC-CB-029..034 | trim.rs | SWEEP | UNVERIFIED |
| Config left panel | TC-PB-224..227, TC-RB-022..025 | config.rs | UNIT + SWEEP | VERIFIED (page tabs + Load/Save/Reset/close) |
| Config audio | TC-PB-228..236, TC-RB-026..044, audio CB rows of TC-CB-035..069 | config.rs + main.rs audio arms | UNIT + SWEEP | FIXED this round (rate panel, group labels, 1px table alignment, latency wiring) |
| Config layout | TC-PB-237..244, TC-RB-045..078 | config.rs | UNIT + SWEEP | FIXED this round (1px alignment; radios/labels table-checked) |
| Config misc | TC-PB-245..252, TC-RB-079..085 | config.rs | UNIT + SWEEP | FIXED this round (1px alignment, hit widths) |
| Config midi | TC-PB-253..254 | config.rs midi rows | UNIT | PARTIAL (record column present; page buttons unswept) |
| Disk op buttons | TC-PB-255..275 | diskop.rs + main.rs diskop_input | UNIT + SWEEP | FIXED this round (list opens on release per C; buttons/radios rect-checked) |
| Diskop radios | TC-RB-086..101 | diskop.rs + main.rs | UNIT | FIXED this round (item/save-as groups rect-checked) |
| Diskop textbox | TC-TB-015 | main.rs text_edit kind 3 | UNIT + SWEEP | FIXED this round (inline edit was missing entirely) |
| Name textboxes | TC-TB-001..014 | main.rs text_edit kind 0..2 | UNIT + KEYS | VERIFIED (instrument/sample right-click, song left-click) |
| Config textboxes | TC-TB-016..020 | config.rs | SWEEP | UNVERIFIED |
| Scrollbars (SB_POS_ED, SB_DISKOP_LIST, SB_SAMP_SCROLL, …) | no TC rows: geometry set in ft2_scrollbars.c code | framework.rs scrollbar_v_thumb + per-screen drags | TC-DRAG + UNIT | PARTIAL (diskop + pos drags proven; channel/help/sample bars unswept) |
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

## Queue order for the remaining UNVERIFIED groups

Instrument switcher, transpose, trim, nibbles, advanced edit, about/help,
sample-editor extension, instrument-editor extension, config textboxes,
scrollbar bars, channel-bar scroll. Each gets TC-UNIT first (hit rects against
the inventory), then TC-SWEEP on the live port, then a real-mouse TC-DRAG pass
where the group contains a held-pointer control.