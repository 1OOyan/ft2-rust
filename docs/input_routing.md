# Input routing table (spooky-action audit, 2026-12-15)

Every control surface receives input only while it is actually visible.
The port used to spread the gating across ~15 hand-written conditions
that drifted apart from each other and from C; the 2026-12-15 audit
converged them on one predicate, `Ft2App::tracker_surface_visible()`
(ft2-gui/src/main.rs), pinned by the unit test
`tracker_surface_visible_matrix`.

## The predicate

`tracker_surface_visible()` is false when any of these is up: the modal
sysreq dialog, nibbles, trim, wav renderer, help, about, instrument
editor, sample editor, transpose dialog, disk-op. The config screen is
deliberately absent: C's `showConfigScreen` leaves `ui.patternEditorShown`
true and `showBottomScreen` keeps drawing the pattern editor under the
config band, so C clicks and keys the pattern surface while config is
open - the port matches (see ft2_mouse.c:584 `testPatternDataMouseDown`,
ft2_gui.c:1257 `showBottomScreen`).

A second predicate, `top_band_visible()`, guards the band residents the
editors never hide: pos editor, pos scrollbar, chrome columns and
switcher wheel. C's `showInstEditor`/`showSampleEditor` replace only the
bottom screen, so the band keeps taking input behind the editors while
the panel overlays, the modal, transpose and the config page hide it
(the band itself). Using the tracker predicate there would have killed
live controls behind the editors - the other half of the same bug class.

## C oracle

- `ft2_mouse.c:762` - `if (ui.sysReqShown) return;` before the env/diskop/
  piano/sampler/pattern/scopes/device-list tests: a modal dialog eats
  every click that is not a widget click above it.
- `ft2_keyboard.c:118` - `if (ui.sysReqShown)` consumes every key except
  the dialog's own ENTER/ESCAPE.
- `ft2_pattern_ed.c:468/480` + `ft2_gui.c:1257` - `ui.patternEditorShown`
  tracks which bottom screen is up; the data-region tests gate on it.
- Widget tests (textbox/pushbutton/checkbox/scrollbar/radio) run before
  the sysreq return in C; the port swallows textbox clicks under a
  dialog (`!self.sysreq` at the text_click gate), which is the stricter
  and user-safer direction.

## Entry points and their gate (after the audit)

| entry point | location (main.rs ui()) | gate |
|---|---|---|
| pattern data click / mark seed | pattern click block | te + `tracker_surface_visible` |
| pattern mark drag, right-click clear | held-mark block | `pattern_mode` = predicate |
| arrow keys, PageUp/Down/Home/End, seek-on-key | keys block | te + `tracker_surface_visible` |
| Insert / Backspace / Delete | `pat_keys` | predicate |
| SPACE | space_key | `sysreq.is_none()` (C: general key, dialog eats it) |
| wheel, extended branch | wheel block | predicate |
| wheel, right/left chrome columns | wheel block | predicate |
| wheel, pattern rows | wheel block | predicate + `!playing` |
| channel scrollbar drag / arrows | scrollbar block | te + predicate |
| config page widgets | config click block | `config_shown` region gate (unchanged) |
| sysreq dialog | sysreq_click + sysreq_key | modal: mouse swallow sets lx/ly = MAX; keys all consumed, Enter/Escape act |
| textboxes | text_click | `!sysreq` + band swallows (stricter than C, intentional) |
| pos scrollbar drag | scrollbar block | predicate + `!config_shown` |
| sample tool panel | tool block | `smp_tool != 0` + SE screens shown; Ctrl+P/Ctrl+X clear the tool |
| instrument/sample editor widgets | IE/SE click blocks | their own shown flags (unchanged) |
| note/digit/F-jump keys | general key chain tail | `pattern_keys_active` (C patternEditorShown gate) |
| scope band clicks | scope click block | panel overlay list + SE/IE shown + not help/trim/wav (mirrors draw) |
| sample-list arrows / scrollbar | sample list blocks | top_band_visible (band resident) |
| corner (0,0) press | mouse tail | swallow flag; opens the quit box (C ft2_mouse.c:711) |
| pos scrollbar drag | dragging_pos block | top_band_visible (band resident) |
| TAB / shift+TAB | keys block | pattern_keys_active + textbox check (C handleEditKeys) |
| note release (key-up) | released-keys loop | pattern_keys_active + no modifier (C cursor.object == CURSOR_NOTE) |
| switcher clicks / wheel | switcher blocks | swallow flag (hidden under band + panel overlays + dialog) |

## Leaks the audit closed

1. Clicks behind an open sysreq dialog seeded/extended the pattern mark
   (the dialog swallow ran after the pattern blocks).
2. Arrow/Page/seek keys moved the pattern cursor and re-seeked the song
   behind every overlay and the modal dialog.
3. Wheel scrolled pattern rows, the pos-editor column and the chrome
   columns behind nibbles/trim/wav/help/about/IE/SE/diskop.
4. The channel scrollbar and its arrows stayed clickable behind the
   full-screen overlays and the instrument/sample editors.
5. SPACE reached space_key behind a modal dialog.
6. Second pass: the pos scrollbar drag (and its seek-on-move) stayed
   live under the config band, nibbles and diskop; a stale `smp_tool`
   (opened in the sample editor, then closed with Ctrl+P / Ctrl+X) made
   the main screen swallow every click into the invisible tool panel;
   main-screen textbox clicks and text drags stayed live under the
   config/nibbles/diskop bands where those boxes are not drawn.
7. Third pass: the general key chain had no dialog arm at all, so note
   entry, F-key jumps and modified-key actions fired behind an open
   okBox; C gives the dialog every key (Enter = first button,
   Escape = close). The chain now opens with `sysreq_key`, which also
   restores the missing keyboard close/confirm for the dialog.
8. Fourth pass: the scope-click band was live on every screen that is
   not one of the panel overlays, while the scope band is only drawn
   inside the instrument/sample editors (and not under help/trim/wav) -
   clicks on the main screen hit invisible scope rects and toggled mute/
   solo; the click block now mirrors the draw condition. Note/digit/F-jump
   keys stayed live behind the instrument and sample editors and their
   extended panels, where C's handleEditKeys gate (patternEditorShown)
   keeps them off - a new `pattern_keys_active` predicate carries that
   gate, pinned by its own matrix test. The extended sample-editor block
   swallows lx/ly after acting, like the wav and trim blocks.
9. Fifth pass: the top screens could stack. Opening config with trim or
   transpose up left both band handlers taking the same click (nibbles +
   config, diskop + transpose, ext editors + config were the same
   class), and C forbids the stacking: showConfigScreen/showTrimScreen/
   showWavRenderer/showNibblesScreen/the ext editors call
   hideTopScreen, and showConfigScreen additionally exits the extended
   editor. `hide_top_left` mirrors hideTopLeftMainScreen and runs at
   every top-screen open site; the config open also clears `extended`
   like C. Pinned by top_screen_open_drops_top_left_residents.
10. Sixth pass: three entry points had no screen gate at all. Note
    releases (key-up) fired behind every overlay and the dialog where C
    gates on cursor.object == CURSOR_NOTE and on no modifier being held;
    the instrument/sample switcher clicks (bank buttons, swap, src/dest
    rows) and the switcher wheel stayed live under the config band,
    nibbles, disk op, the panel overlays and the dialog where the
    switcher is not drawn - both now gate on the swallow flag.
11. Seventh pass: the editors and the transpose modal could double-fire.
    C's showInstEditor hides the sample editor (and its ext panel) and
    showSampleEditor hides the instrument editor; the port's open sites
    left the other editor up, and both editors' top-band widget rows
    overlap the transpose modal's box, so one click could hit the
    transpose handler and an editor widget row. The open sites now clear
    the sibling editor and its ext panel, the IE and SE click blocks gate
    on !transpose_shown, and the ext-editor blocks swallow lx/ly after
    acting like the rest of the overlay family.
12. Ninth pass: the second position-scrollbar block (the dragging_pos
    thumb-drag seek) ran on every screen, arming and seeking under the
    config page, nibbles, disk op, the panel overlays, transpose and the
    modal; it gates on top_band_visible now. TAB / shift+TAB moved the
    channel cursor behind the editors, the modal and open textboxes
    where C's handleEditKeys gate keeps it off; it gates on
    pattern_keys_active plus the textbox check like the arrows.
13. Eleventh pass: the sample-list arrows and the sample-list scrollbar
    drag (top-band residents) took clicks under the config page, nibbles,
    disk op, the panel overlays and the dialog; both gate on
    top_band_visible. The C corner-click parity arrived with it:
    ft2_mouse.c:711 opens the exit dialog on a press at design (0,0),
    the fullscreen escape hatch; no widget rect covers the corner, so the
    arm sits after every earlier test behind the swallow flag. The
    switcher/menu-column two-pixel sliver where a menu button and a
    switcher column overlap is left as C has it: C's dispatch runs the
    switcher first and consumes nothing, so the sliver double-fires in C
    too.

Pre-existing stricter-than-C gates (pat_keys excluding help/about,
text_click under sysreq) were kept: the audit's direction is that
controls never react while hidden, never that hidden controls must stay
clickable for C-parity quirks.

## Scrollbar drag audit (2026-12-15, all of C's ft2_scrollbars.h list)

Every bar follows C's handleScrollBarsWhileMouseDown: a press inside the
track arms the grab (outside-thumb track clicks jump with C's bias),
the held motion applies anywhere the pointer is and clamps, and release
disarms. The 2026-12-15 first pass fixed the bars that applied only
inside the arm rect (pos ed x2, channel, sample list, help subject, IE
ext midi x3); this pass finished the sample-data bar. Table = C id ->
port state -> drag shape:

| C scrollbar | port field | shape |
|---|---|---|
| SB_POS_ED | pos_sb_drag + dragging_pos | arm in track; held applies anywhere (two implementations coexist) |
| SB_SAMPLE_LIST | dragging_smp_sb | arm in track; held applies anywhere |
| SB_CHAN_SCROLL | dragging_chan | arm in track; held applies anywhere |
| SB_HELP_SCROLL | dragging_help_sb | arm in track; held applies anywhere |
| SB_SAMP_SCROLL | samp_ed_state.dragging_sb | arm in track; held applies anywhere |
| SB_INST_* (7) | inst_ed_state.sb_drag | sb_press arms, miss disarms; held applies (one-frame gesture safe) |
| SB_INST_EXT_MIDI_* (3) | ie_sb | arm in bar; held applies anywhere |
| SB_AUDIO_* / SB_AMP / SB_MASTERVOL / SB_PAL_* / SB_MIDI_SENS / SB_MIDI_INPUT | cfg_sb ids 0..9 | arm on press in bar; held match-arm applies |
| SB_DISKOP_LIST | dp_sb_drag | arm in track; held applies outside the rect |
| (tool panel bars) | tool_sb / tool_sb_drag | arm in panel; held applies |
| (vol box bars) | vol_drag | arm on press; held applies outside the rect |

## Rule for future slices

Any new clickable or key-handling surface must gate on
`tracker_surface_visible()` (or on its own overlay flag when it belongs
to an overlay), and the matrix test gains the flag. A control that can
be clicked "through" another screen is a bug, not a quirk.