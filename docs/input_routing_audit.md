# Mouse input routing audit (2026-12-15)

The port grew its mouse routing as per-screen patches (swallow lists,
exempt rects, "pushbuttons-first" exceptions, snapshot flags). Every panel
round then leaked one class: scope clicks under config, chrome under the
sample editor, config widgets double-firing with the chrome column. This
doc replaces the pile with C's actual model, taken from the C sources with
line numbers, and the port refactor that follows it.

## C's model

One global table per widget class, each entry with a `visible` flag that the
show/hide functions set per screen, and one dispatch order:

- ft2_mouse.c:754-757: `testPushButtonMouseDown()` returns true on the
  first **visible** pushbutton hit and the frame bails; then checkboxes,
  then radios; only then the screen-specific drag regions.
- ft2_pushbuttons.c:635-659: the hit loop skips `!pushButton->visible`, so
  an occluded or screen-switched button never receives the press.
- ft2_gui.c:1168-1180 `hideTopRightMainScreen` hides all ten chrome
  pushbuttons; ft2_gui.c:1213-1225 `hideTopScreen` calls it plus the
  left-side hides, sets `scopesShown = false`.
- ft2_gui.c:1144-1150 `showTopRightMainScreen` re-shows them.

Net effect per screen state (chrome = the ten-button right column plus
logo/badge, scope = the channel strip band, pos = the position scrollbar):

| screen state            | chrome | scope | source (C) |
|-------------------------|--------|-------|------------|
| main / pattern          | live   | live  | ft2_gui.c:969 |
| sample editor           | live   | dead  | ft2_sample_ed.c:3355 |
| instrument editor       | live   | dead  | ft2_inst_ed.c:2686 |
| disk op                 | LIVE   | dead  | ft2_diskop.c:2284-2288 (hideTopScreen then showTopRightMainScreen) |
| config / about / help / nibbles | dead | dead | show*Screen -> hideTopScreen (ft2_config.c:1103, ft2_about.c:221, ft2_help.c:379, ft2_nibbles.c:742) |
| transpose / adv edit / wav / trim | dead | dead | ft2_pattern_ed.c:301/229, ft2_wav_renderer.c:154, ft2_trim.c:1105 |

The earlier port note "C pushes pushbuttons before every editor test so the
chrome column stays live under every screen" was half right: the order is
real, but under the top screens and the top-left screens the chrome buttons
are **invisible**, so the order never gets the chance to fire them. Disk op
is the only panel that re-shows chrome.

## Consequences the port got wrong

1. Chrome stayed live (and drew) under config/about/help/nibbles and under
   transpose/adv edit/wav/trim, so a press could fire a chrome button the
   user could not even see, or double-fire with a page widget sitting on the
   same pixel (the config latency radios and palette presets overlap the
   chrome column rects).
2. The "pushbuttons-first exception limited to the open config page" and the
   `cfg_swallowed_at` chrome exemption existed to keep chrome clickable
   under config - C says it is not.
3. Held feedback scanned chrome rects of screens that do not draw them.

## The port refactor (shipped 2026-12-15)

- `ft2-gui/src/stack.rs` owns the z-order: `Layer` (Sysreq / Top / TopLeft /
  BottomPanel / BottomEditor / Main), `order()` top-to-bottom, and the region
  predicates `chrome_live`, `scope_live`, `song_box_live`, `pattern_live`,
  `pos_sb_live`, each with the C show/hide line that sets the flag. `Ft2App
  ::stack_flags()` fills them from the screen state; every gate reads the
  stack.
- Deleted boolean pile: `dp_swallowed` / `cfg_swallowed_at` / `nib_swallowed`
  bands, `table_panels`, the pushbuttons-first chrome exception, and the
  chrome exemption inside the config swallow band. Screen handlers gate on
  `stack_flags().top() == Layer::…` (config_input, nibbles_input,
  diskop_input), the chrome column on `main_controls_live()` (dispatch, draw,
  held scan), the song box on `song_box_live()`, the scope band on
  `scopes_clickable()` -> `scope_live()`.
- The user-ordered rule lives in the predicates: while any Top/TopLeft layer
  is up the chrome, song box, scope and pattern take nothing; disk op and the
  bottom editors keep the chrome live as C does.
- Widget routing keeps C's order inside each layer: buttons, then
  checkboxes/radios (`held_scan` + `widget_release`), then drag regions.
- Regression matrix: `panel_up_kills_the_lower_layer_and_chrome`, the
  corrected `scopes_clickable_matrix_matches_c_scopes_shown` (SE/IE hide the
  band, ft2_sample_ed.c:3355 / ft2_inst_ed.c:2686) and stack.rs's own
  order/visibility tests.

Still open (next round): the per-layer widget registries - today each screen's
hit rects still live in its own input arm; the stack decides *which* layer
runs, the arms still enumerate *what* it hits.

## Zone tree (shipped 2026-12-15, user-ordered)

The flat stack was the projection of a structure that should exist explicitly:
a tree of rectangular zones, leaves being the independent panels, the way a
windowing system splits the screen. `stack.rs` now carries it: `Zone {
owner, rect, z }`, `build_zones()` per frame (top screens z=100 over the
whole strip, top-left panels z=90 over the scope band, disk op z=80 over the
chrome column it covers, editors z=70 over the pattern area, chrome column /
song box z=50/60 when live, scope z=20, pattern z=10, desktop fallback z=0),
and `zone_at()` returns the first leaf containing a point. The input entry
gates (config_input, nibbles_input, diskop_input) now ask the tree for the
owning leaf instead of comparing screen flags, so a handler can never see a
press outside its own rectangle - the same rule a window manager applies to
clicks. Draw keeps its own order; the tree only routes input.

## Deliberate deviations kept

- Commit timing: pushbutton and config-widget actions fire on press, C fires
  on release (ft2_pushbuttons.c funcOnUp, ft2_checkboxes.c:222-246). The
  pressed-frame animation is parity; the instant of the state change is not.
  Re-timing every press arm is its own round.
- eframe 0.38 cannot set `_NET_WM_ICON` on X11 (native/app_icon.rs is
  Windows/macOS-only), so the Linux window icon stays WM-default.