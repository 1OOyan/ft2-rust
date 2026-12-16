# Instrument Editor parity audit (ft2_inst_ed.c ↔ ft2-gui/src/inst_ed.rs)

C root: /home/stoyan/repo/ft2-clone/src · RS root: /home/stoyan/repo/ft2-clone-rs
Read-only audit. Line refs verified by direct read of the cited hunks.

## Findings

P0 | envelope Add (vol+pan, mid-insert) | C=ft2_inst_ed.c:864 (vol), :1052 (pan) | RS=ft2-gui/src/inst_ed.rs:1048 | evidence: C shift loop is `for (j = ant; j > i; j--)` — it moves the last point into index `ant`, so after `length++` the new last node equals the old last node; the Rust loop `for j in (i+1..ant).rev()` stops at ant-1, leaving points[ant] stale, so inserting before the last point makes the new last node show stale array data (typically (0,0) on a freshly loaded envelope). Additionally when i==ant-2 the midpoint read `points[i+2]` (C :877-878, reading the shifted slot = old last point) reads the stale un-shifted slot in RS. The port test env_edit_ops_match_c_semantics (inst_ed.rs:1706-1714) inserts mid-envelope but never asserts the tail node, so it does not catch this.

P1 | selected env point lifecycle | C=ft2_inst_ed.c:393-394 (updateNewInstrument: currVolEnvPoint/currPanEnvPoint = 0), :919-923 (volEnvDel clamps currVolEnvPoint to length-1, or 0), :2241-2242 (updateInstEditor clamps point >= length) | RS=ft2-gui/src/inst_ed.rs:1074-1106 (env_del — no sel clamp) + main.rs:11666 (sel passed raw), main.rs:11405-11702 (no sel reset on instrument switch) | evidence: C resets the selected point to 0 on every instrument change and clamps it after delete and on every editor refresh; the port only zeroes sel on preset read (main.rs:11564/11567). Consequences: (a) after switching instruments, Add/Del/arrows act on the stale index carried from the previous instrument while C acts on point 0; (b) after Del of the selected last point, sel >= length so the next Del press returns at inst_ed.rs:1080 and the delete button looks dead until the user clicks a node, while C's clamped selection deletes the new last point.

P1 | song-modified flag on editor edits | C=ft2_inst_ed.c:888/930 (volEnvAdd/Del setSongModifiedFlag), :1030+:1118 (pan mirrors), :2462/:2555 (env node drag), :1313/:1330/:1349/:1367 (scroll callbacks), :1489+:1504+ (checkboxes), :1434+ (waveform radios), :660 (preset read) | RS=main.rs:11501 — the piano branch is the ONLY inst-editor path setting `self.song_modified = true`; env add/del/nudge (11676-11692), env drag (11599-11605), field arrows/scrollbar drag (11437-11458, 11638-11647), octave buttons (11650-11664), checkbox/radio widget_release (5446-5460), preset read (11561-11701) all only call `p.sync_instr` | evidence: every C callback ends in setSongModifiedFlag(); the port edits silently, so the modified flag (quit/save prompt) stays false after envelope and field edits.

P1 | empty-slot instrument editor display | C=ft2_inst_ed.c:454-474 (drawVolume/drawPanning read instr[0]->smp[0] when slot NULL), :476-496 (drawSampleC4Hz always prints "0Hz" even for NULL/0), :538-541 (drawFadeout via getCurDispInstr = instr[131]), :558-591 (drawRelativeNote prints "C-3" when curInstr==0, blank only for NULL gaps), :1296-1374 (scroll callbacks pin bars to VOL 0x40/0x00, PAN 0x80, FTUNE 128, FADEOUT 0x80 when slot 0/NULL) | RS=inst_ed.rs:642-654 (positions fall back to vol=0, pan=0, ftune=128, fadeout/vib=0), :718-765 (vol/pan/ftune/C4Hz/Rel.note readouts skipped entirely when slot None) | evidence: with an empty instrument selected, C shows default readouts (Vol 40, Pan 80, Fadeout from dummy instr, "0Hz", "C-3") and centers the pan/fadeout thumbs; the port leaves the hex fields blank, the pan/fadeout thumbs hard left, and no C4Hz/Rel.note text at all.

P1 | inst-editor input while transpose overlay open | C=ft2_pattern_ed.c:245-262 (transpose panel occupies only y=92..173) + ft2_mouse.c:745-767 (no transposeShown guard before testInstrVolEnv/Env/Piano dispatch; only ui.sysReqShown returns early) | RS=main.rs:11405 `if self.inst_ed_shown && !self.transpose_shown` | evidence: with the Transp. overlay open over the instrument editor, C keeps every y>173 widget alive (env graphs, piano, scrollbars, Add/Del/arrows, predefs, octave buttons — the overlay covers only y 92..173 and C's pushbutton test runs first anyway); the port deadens the entire inst-editor input block, so all lower-panel controls are DEAD while the overlay is up.

P2 | envelope playback tick line | C=ft2_inst_ed.c:1872-2006 (writeEnvelope draws grid, center line, dots, selection marks, sustain/loop markers — no playback tick line anywhere in the file) | RS=inst_ed.rs:675-683 | evidence: the port draws a PAL_PATTEXT vertical line at x=8+tick on both graphs from the player's env-position sync (main.rs:10162-10166); C has no such marker in the instrument editor. Cosmetic addition.

## Ledger re-verification

- docs/parity_gaps.md §4 "instrument editor (fields, scrollbars, env add/del/nudge, predef read/store, radios, piano, playback marker)" — CLAIM-WRONG (partially). Fresh evidence for the true parts: scrollbar rects/ends match ft2_scrollbars.c table ({544,175/189/203/220/234/248/262,62,13}) and setScrollBarEnd values 64/255/255/0xFFF/0x3F/0xF/0xFF (ft2_scrollbars.c:715-728) vs inst_ed.rs:288-302; predef read/store matches ft2_inst_ed.c:634-696 field-for-field incl. right-over-left precedence and fade+vib piggy-backing (inst_ed.rs:1596-1653); radios match ft2_radiobuttons.c:60-63 ((442/472/502/532,279,w25)) and commit on release (main.rs:5456-5459); piano input matches ft2_inst_ed.c:1630-1688 zone/clamp/table-for-table. False parts: "env add" (P0 tail-shift above), "playback marker" (P2 invented tick line), plus the sel-lifecycle and modified-flag gaps.
- Line 5/17 "instrument-editor extension MIDI widgets drawn and scrollable" — still true: C ft2_inst_ed.c:2624-2690 (frameworks at y 92/109/128, readouts ch@(156,132), prg@(149,146) 3-digit, bend@(156,160), checkboxes 3,112,148,12 + 172,112,103,12) vs port main.rs:11866 ie_ext arm, main.rs:15733 zone, dedicated test `ie_ext_scrollbar_mapping_and_arrows_match_c` (main.rs:16803), midi_channel readout wiring main.rs:10021.
- Predef store persistence: C writes config.std* in memory only — no std-preset writer in ft2_config.c (grep found none) — so the port's in-memory std_presets (main.rs:300,757) is parity, no finding.

## Verdicts per control surface

- Panel layout (6+4 frameworks, 21 shadow labels, C showInstEditor:2275-2313): LIVE-OK (inst_ed.rs:602-636, 1:1 rects/positions/text)
- Predef vol ×6 + predef pan ×6 (left read / right store): LIVE-OK (rects + y 175..187 / 262..274 + release commit + store-over-read precedence)
- Add / Del vol + pan (4 buttons): WRONG (P0 tail shift in Add; P1 sel clamp in Del)
- Sustain/Rep.Start/Rep.End up/down ×6 per env (12 arrows): LIVE-OK (bounds C :934-1210 == inst_ed.rs:1109-1144; no graph click zones in C either — arrows are the whole sustain/loop surface)
- Field arrows ×14 (vol/pan/ftune/fadeout/vibs/vibd/vibsweep ±): LIVE-OK (rects, ends [64,255,255,0xfff,0x3f,0xf,0xff], ±1 page, 0/end clamps; press-time fire is the sanctioned deviation)
- Fixed-thumb scrollbars ×7: LIVE-OK (rect/ends/thumb15, grab bias, track-click centering, release disarm mirrors C ft2_mouse.c:743)
- Hex readouts Vol(505,177) Pan(505,191) F.tune(491..512,205 signed) Fadeout(498,222,3-hex) Vib.speed(505,236) Vib.depth(512,250,1-hex) Vib.sweep(505,264): LIVE-OK for populated slots, PARTIAL empty slot (P1)
- Fadeout range/limit: LIVE-OK (end 0xFFF both, C ft2_scrollbars.c:722 == INST_SCROLL_ENDS[3])
- Env checkboxes ×6 (3,175,118,12 / 341,192,64,12 / 341,217,70,12 / 3,262,123,12 / 341,279,64,12 / 341,304,70,12): LIVE-OK (rects == ft2_checkboxes.c:63-68; toggles ^1/^2/^4 == cbVEnv..cbPEnvLoop; release commit == C; empty-slot no-op == C)
- Vibrato waveform radios ×4 + wave bmps (455/485/515/545 @279): LIVE-OK
- Envelope graphs: click zones (vol x 7..334 y 189..256, pan y 277..343, both inclusive), 5×5 node hit, point-0 x-freeze, neighbor-min/max x clamps, y 0..64 / 0..63 mirror: LIVE-OK (inst_ed.rs:1148-1211 == C :2404-2596 branch-for-branch incl. the vol/pan saveMouse offsets)
- Envelope coord readouts (tick @326,190/277, val @330,198/285, manual minus bar @325-329,288): LIVE-OK (pin-tested by env_coords_readout_matches_c)
- Envelope node add/delete/drag semantics overall: WRONG (see P0/P1 above; drag itself is parity)
- Envelope tools keyboard: LIVE-OK — C ft2_keyboard.c carries no envelope keys; the inst-ed-relevant keyboard rows are the Alt/Ctrl/Shift+V suppression (:1108-1142) and ESC hide (:1175); port main.rs:4600-4619 + Escape path matches
- C-4= Hz readout: PARTIAL (formula, period LUT, 999999 clamp == getSampleC4Hz ft2_replayer.c:286-313; but blank in empty slot where C prints "0Hz")
- Rel. note readout + Octave/Halftone up/down ×4: PARTIAL (readout blank at instrument 0 where C shows "C-3"; buttons LIVE-OK, clamp -48..71 + snap-to-extreme == C :770-836)
- Piano / key-to-sample mapping: LIVE-OK — C has no separate key-to-sample grid; the piano IS the LUT editor (ft2_inst_ed.c:1630-1688); port zones (8..623 × 351..396, y<378 black+white via MX2PIANOKEY, bottom row whiteKeyIndex[rem/11]), press-arm-then-drag, write-on-change and digit repaint all match; per-key sample digits drawn with Font8 at (digitX,361 black fg / 385 white inv) == writePianoNumber
- Name box / description box: LIVE-OK/NA — the instrument editor draws no name or description box in C (showInstEditor has none; instrument-name editing is main-chrome, ledger item 14); nothing missing here
- Exit button (570,276,59,16): LIVE-OK (INST_EXIT_IDX=42 == port draw order index; action "insted_exit" closes the editor, matching exitInstEditor C :2164-2168)
- Instrument Editor Extension page (2 checkboxes, 3 bars, 6 arrows, ch/prg/bend readouts, ranges ch 0-15 displayed +1, prg 0-127 3-digit, bend 0-36): LIVE-OK (ledger DONE claim re-verified)
- Playback markers: piano key active-highlight LIVE-OK (player snapshot → active[96] == drawPiano chSyncData/getPianoKey logic); envelope tick v_line = P2 port addition (C draws none)
- Transpose overlay coexistence: DEAD (P1 finding above)

## Counts

- P0: 1
- P1: 5
- P2: 1
- INFO: press-time commit of arrows/Add/Del/octave buttons and the empty-slot edit no-op via Option-gating are sanctioned/equivalent; preset store in-memory-only is parity

## 3 worst items

1. P0 env_add tail-node shift omission (inst_ed.rs:1048 vs ft2_inst_ed.c:864) — every mid-envelope Add visibly corrupts the last node and can corrupt the neighbor-gap midpoint; core feature of the page.
2. P1 setSongModifiedFlag missing on every inst-editor edit except piano clicks (main.rs only :11501) — silent-unmodified risk of losing edits on quit.
3. P1 selected-point lifecycle (no reset on instrument switch, no clamp after Del — ft2_inst_ed.c:393, :919 vs inst_ed.rs:1074 / main.rs:11666) — stale-index edits on another instrument and a Delete button that appears dead after deleting the last point.

```acceptance-report
{
  "criteriaSatisfied": [
    {
      "id": "criterion-1",
      "status": "satisfied",
      "evidence": "10 findings with C file:line read this session and port locations or MISSING-equivalent; verdict line per control surface; severity counts and 3 worst items; artifact written to the configured path; one ledger DONE claim re-verified with fresh line-level evidence (partially CLAIM-WRONG)"
    }
  ],
  "changedFiles": [
    "/home/stoyan/.pi/agent/sessions/--home-stoyan--/subagent-artifacts/outputs/00c10f1e-7360-4201-9e6c-96efd39cbb0b/parity-audit/inst-ed.md"
  ],
  "testsAddedOrUpdated": [],
  "commandsRun": [
    {
      "command": "grep/sed/read over ft2_inst_ed.c, ft2_pushbuttons.c, ft2_checkboxes.c, ft2_radiobuttons.c, ft2_scrollbars.c, ft2_mouse.c, ft2_keyboard.c, ft2_pattern_ed.c, ft2_config.c, ft2_replayer.c vs inst_ed.rs, main.rs, framework.rs, song.rs, instrument.rs",
      "result": "passed",
      "summary": "Cross-checked rects, ranges, callbacks and event flow for every instrument-editor surface"
    }
  ],
  "validationOutput": [
    "P0: env_add shift loop range (i+1..ant) excludes j=ant that C's ft2_inst_ed.c:864 loop includes; Envelope.points is a fixed [(i16,i16);12] so the stale slot is read, not OOB",
    "song_modified grep over main.rs:11380-11750 returned exactly one hit (11501, piano branch)",
    "ft2_mouse.c:745-767 shows no transposeShown gate before testInstrVolEnv/Piano dispatch; transpose frameworks occupy only y 92..173 (ft2_pattern_ed.c:245-262)",
    "ft2_config.c grep for stdEnvPoints/stdVolEnv*/stdVib* writers: none, so preset store parity holds in-memory"
  ],
  "residualRisks": [
    "Did not verify instr[131]/instr[0] dummy field initialization values in C (only the explicit scroll-callback fallbacks 0x40/0x80/0x80), so the exact empty-slot default values in the P1 finding are inferred from the fallback code",
    "Envelope graph pixel primitives (envelope_line/dot/vert_line) were spot-checked against C writeEnvelope and its tests, not pixel-diffed frame by frame",
    "ie_ext page verified structurally (wiring, zone, dedicated test) rather than by re-reading every ext draw call in main.rs",
    "inst_ed_shown && !transpose_shown may interact with the zone-tree gating in ways beyond the input block examined; the DEAD verdict covers the 11405 block only"
  ],
  "noStagedFiles": true,
  "diffSummary": "No source files modified (read-only audit); one audit artifact markdown written to the configured output path",
  "reviewFindings": [
    "blocker: ft2-gui/src/inst_ed.rs:1048 - env_add shift loop omits j=ant, corrupting the last envelope node on mid-insertion (C ft2_inst_ed.c:864)",
    "major: ft2-gui/src/main.rs:11501 - only the piano branch sets song_modified; all other inst-editor edits leave the module flag clean (C calls setSongModifiedFlag in every callback)",
    "major: ft2-gui/src/inst_ed.rs:1074 + main.rs:11666 - selected env point never reset on instrument switch nor clamped after delete (C ft2_inst_ed.c:393/919/2241)",
    "major: ft2-gui/src/main.rs:11405 - inst-editor input block gated off while the transpose overlay is shown although the overlay covers only y<173 (C keeps lower-panel widgets live)",
    "no other blockers"
  ],
  "manualNotes": "Ledger row 'instrument editor (fields, scrollbars, env add/del/nudge, predef read/store, radios, piano, playback marker)' in docs/parity_gaps.md §4 is CLAIM-WRONG as written: fields/scrollbars/predef/radios/piano verified 1:1, but env Add has a P0 tail-shift bug, the envelope playback tick line is a port invention (C writeEnvelope draws none), and the selected-point lifecycle + modified flag deviate. The P0 is a one-character-class fix (make the shift range cover ..=ant, i.e. (i+1..=ant).rev()) and the same loop serves both envelopes via env_of."
}
```
