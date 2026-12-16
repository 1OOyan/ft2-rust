# Parity audit — AREA: MIDI (ft2_midi.c + config-page MIDI controls vs ft2-clone-rs)

Method: read all of C ft2_midi.c (521 lines), the MIDI branches of ft2_config.c, the IEE MIDI half of ft2_inst_ed.c, ft2_edit.c recordNote, ft2_replayer.c playTone/pitch, the checkbox/scrollbar/pushbutton tables; cross-checked the port's ft2-gui/src/main.rs MIDI chain (midi_open_sel/midi_poll/midi_key_action/midi_cc/midi_pitch_bend/record_note_v/record_midi_effect), config.rs MIDI page + misc-page MIDI block, config_io.rs, pattern.rs IEE, ft2-core playback.rs/replayer.

## Ledger re-verification

- parity_gaps.md row 5 ("MIDI input subsystem DONE: midir backend (ft2_midi.c semantics)… I.E.Ext. MIDI widgets drawn and scrollable per cdf0a71"):
  - **IE.E.Ext. widgets sub-claim: VERIFIED DONE.** Port pattern.rs:803-820 blits the two checkboxes and three fixed-thumb bars, labels at C's coords (C ft2_inst_ed.c:2632-2637); hit rects (3,112,148,12) and (172,112,103,12) match C ft2_checkboxes.c:72-73; bars (195,130/144/158,70,13) match C ft2_scrollbars.c:82-84; arrow pairs match C ft2_pushbuttons.c:319-324; readouts dec2(ch+1)@156,132 / dec3(prg)@149,146 / dec2(bend)@156,160 match ft2_inst_ed.c:271-286; clamps 0..15/0..127/0..36 match ft2_scrollbars.c:731-736; dispatch and drag at main.rs:11360-11435; XM/XI save/load round-trip of midi_on/channel/program/bend (saver.rs:240-243,716-719; loader/xm.rs:337-340; loader/xi.rs:150-153).
  - Row-click open, GUI-thread handlers, Command::MidiChans live sync, startup enumeration: VERIFIED (main.rs:2288, 8780, 8869, 13833).
  - **CLAIM-WRONG for "ft2_midi.c semantics" as a whole:** the port drops C's `midi.enable` gate (C ft2_midi.c:102,226), drops the recordNote note-off branch (C ft2_edit.c:490-536), and never applies pitch bend in the engine (C ft2_replayer.c:1787/1800; port replayer/mod.rs:586 "MIDI pitch bend omitted"). See findings below.

## Findings

P0 | Config Misc "Enable MIDI" | C=ft2_midi.c:102, ft2_midi.c:226 | RS=ft2-gui/src/main.rs:8780 (midi_poll) | evidence: C drops every inbound message when midi.enable is off (callback `if (!midi.enable …) return`) and gates recordMIDIEffect; the port toggles st.midi_enable (main.rs:3050) but midi_poll/midi_key_action/record_midi_effect never read it — unchecked MIDI still jams, records notes and writes E4Ax effects.
P0 | MIDI note-off (0x80 / note-on vel 0) | C=ft2_edit.c:490-536 (recordNote vol==0 branch) | RS=ft2-gui/src/main.rs:8640 record_note_v (no release path) | evidence: C releases keyOnTab, records keyOffNr, plays NOTE_OFF (silences the voice) and writes a note-off cell only under config.recRelease in record mode; the port funnels mv==0 into the note-ON path: key_on[c] stays set (voice never cut, next same-pitch press blocked by the kch guard), it re-triggers the tone, and it writes note=m with volume-column 0x10 unconditionally (recRelease/"Record key-off notes" ignored for MIDI).
P0 | Pitch bend audible effect | C=ft2_replayer.c:1787 (`tmpPeriod -= ch->midiPitch`) and :1800 | RS=ft2-core/src/replayer/mod.rs:586 (comment "MIDI pitch bend omitted (no MIDI in phase 1)"); midi_pitch stored at data/channel.rs:85 and synced via playback.rs:558-563 but never read | evidence: C bends the live voice period on every tick (under midi.enable); the port computes/pushes midi_pitch identically (main.rs:8855) yet the replayer ignores it — the bend wheel does nothing audible.
P1 | Misc "Record transpose" arrows | C=ft2_config.c:2213-2230 (configMIDITransUp/Down clamp at ±72) | RS=ft2-gui/src/main.rs:3114-3119 (`.min(12)` / `.max(-12)`) | evidence: C steps by 1 across -72..+72; the port stops at ±12.
P1 | Misc "Vel./A.t. senstvty." arrows | C=ft2_config.c:2232-2240 (scrollBarScrollLeft/Right(SB_MIDI_SENS, 1) — step 1; range 0..200 ft2_scrollbars.c:698-699) | RS=ft2-gui/src/main.rs:3120-3125 (step 10, saturate at 0/200) | evidence: port arrow clicks move sensitivity by 10, C by 1.
P1 | Misc "Record MIDI chn." up arrow wrap | C=ft2_config.c:2197-2202 (`recMIDIChn++; ((chn-1)&15)+1` → 15 steps to 16) | RS=ft2-gui/src/main.rs:3109 (`((midi_chn & 15) % 15) + 1`) | evidence: at channel 15 C shows 16; the port's `%15` collapses 15→01, making channel 16 unreachable by the up arrow (down arrow formula at :3112 matches C:2205-2209).
P1 | MIDI jam live voice (velocity + MIDI state seed) | C=ft2_edit.c:452 `playTone(c, curInstr, noteNum, vol, midi.currMIDIVibDepth, midi.currMIDIPitch)`; ft2_replayer.c:3056 | RS=ft2-gui/src/main.rs:8681 (`play_tone(c, cur_instr, note, -1)`; engine supports vol, see playback.rs Command::PlayTone and replayer real_vol/out_vol path) and replayer/mod.rs:370,394-398 clear_jam_midi | evidence: the port always jams at sample volume (MIDI velocity scales only the recorded volume column) and zeroes the channel's MIDI vibrato depth on every note start, while C seeds the new voice with the current wheel depth (and pitch) so a held wheel carries into the next note.
P1 | MIDI jamming channel choice in idle/play modes | C=ft2_edit.c:395-427 (idle branch selects via config.multiKeyJazz; k-guard scans all channels) | RS=ft2-gui/src/main.rs:8648-8672 (record_note_v selects via multi_rec else cursor_ch; kch requires `self.rec[i]`) | evidence: with "Multichannel key jazz" on, C spreads MIDI jam notes across channels (jam_channel at main.rs:8961 exists but the MIDI path never calls it); the port pins every MIDI jam note to the cursor channel and applies the record-arm filter C only uses in edit/record modes.
P1 | Selected MIDI device persistence | C=ft2_midi.c:261-291 saveMidiInputDeviceToConfig + :293-344 setMidiInputDeviceFromConfig (mididev.ini, re-applied on loadConfig ft2_config.c:293-298) | RS=MISSING | evidence: the port keeps midi_sel in RAM only (main.rs:320, initial 0 at :852; startup open at :13833 before any config read) — after restart it always opens device index 0, C re-opens the by-name saved device.
P2 | Config MIDI list selection feedback | C=ft2_midi.c:437 (fillRect PAL_BOXSLCT behind the active device), :455 textOutClipX width 479 | RS=ft2-gui/src/config.rs:1127-1141 (draw_midi_page) | evidence: the port draws rows as plain text — no selection highlight (user cannot see which device is open) and long device names are not clipped; clicking the already-open row re-closes/re-opens the port (main.rs:2288-2292) while C no-ops (ft2_midi.c:487-492).
P2 | Modified flag on MIDI effect write | C=ft2_midi.c:249,258 (setSongModifiedFlag in recordMIDIEffect) | RS=ft2-gui/src/main.rs:8877-8905 record_midi_effect (no song_modified) | evidence: recorded E4Ax vibrato effects never mark the module dirty in the port (song_modified is set only in record_note_v).
P2 | IEE MIDI edits dirty flag | C=ft2_inst_ed.c:339,356,373,2608,2621 (setSongModifiedFlag in sbMidiCh/Prg/BendPos and both checkbox callbacks) | RS=ft2-gui/src/main.rs:11366-11435 (no song_modified) | evidence: toggling instrument MIDI enable/mute or dragging ch/prg/bend bars edits the module without flagging it modified, so quit/save prompts miss these edits.
P2 | Sens readout format | C=ft2_config.c:777-781 (drawMIDISens `%03d`) | RS=ft2-gui/src/config.rs:1072 (`format!("{}", midi_sens)`) | evidence: values <100 render unpadded ("5" vs "005").
INFO | Message filtering, port name, threading | C=ft2_midi.c:100-121 (rtmidi_in_ignore_types sysex/MTIME/activesense, callback on RT thread) | RS=main.rs:8751-8766 (status nibble 128..240 filter covers the same set; port name "ft2-gui" vs "FT2 Clone MIDI Port"), queue drained per frame | sanctioned architecture deviation, behavior-equivalent; aftertouch checkbox is settings-only in both (C parses no 0xD0/0xE0 messages beyond pitch bend; port midi_at_on persists to FT2.CFG config_io.rs:165-171 exactly like C's recMIDIAftert).

## Surface verdicts

- Backend init/enumeration/startup open: PARTIAL (works; selection not persisted)
- Config "MIDI input" page draw (frameworks, label, logo, list, empty msg, scrollbar+arrows, wheel): LIVE-OK (geometry 483,2/15/158 & 114,4,365,165 vs ft2_midi.c:411-417,468-472, ft2_scrollbars.c:107; empty-state 3 lines match)
- Device row-click open: LIVE-OK (main.rs:2288 vs ft2_midi.c:468)
- Misc MIDI checkboxes (enable/all/transpose/velocity/aftertouch) + FT2.CFG save/load: LIVE-OK (config.rs:1046-1050 vs ft2_checkboxes.c:116-120; config_io.rs:165-171)
- MIDI chn arrows: WRONG; Transpose arrows: WRONG; Sens arrows: WRONG; Sens scrollbar drag: LIVE-OK; Sens readout: WRONG-cosmetic
- Note-on → jam/record mapping (-11 offset, 1..95 window, vol scaling ×sens/100, clamp 64, vel-0→1 bugfix, velocity-off -1, transpose, chn filter): LIVE-OK math (main.rs:8811-8831 == ft2_midi.c:39-57), but PARTIAL overall (Enable gate, velocity seed, idle channel select)
- Note-off: WRONG; CC1 vibrato (live depth + E4A0 record, multiRec paths): LIVE-OK except Enable gate/flags (main.rs:8835-8852 == ft2_midi.c:59-78)
- Pitch bend: DEAD (engine); recordMIDIEffect multiRec/single paths: LIVE-OK (main.rs:8877-8905 == ft2_midi.c:223-260)
- IEE MIDI widgets (checkboxes, bars, arrows, XM/XI fields): LIVE-OK
- Aftertouch checkbox: LIVE-OK (parity-dead in both)

## Counts

- P0: 3 | P1: 6 | P2: 4 | INFO: 1 (+1 CLAIM-WRONG annotation on ledger row 5's "ft2_midi.c semantics" scope)

## 3 worst

1. MIDI note-off never releases the voice (stuck notes, blocked retrigger, bogus vol-0 cells) — main.rs:8640 vs ft2_edit.c:490-536.
2. "Enable MIDI" checkbox changes nothing — main.rs:8780 vs ft2_midi.c:102/226.
3. Pitch bend wheel is silent — replayer/mod.rs:586 vs ft2_replayer.c:1787/1800.
