# MIDI output pane + tracker-channel → MIDI-channel map — design

Status: PLAN (no code yet). Supersedes nothing; the MIDI *input* path stays exactly as ported.

## 1. Ground truth

- **C has no MIDI output.** `midiOn / midiChannel / midiProgram / midiBend` exist in
  `instr_t` (ft2_replayer.h:178), in the .xi saver and in the I.E.Ext. pane, but no C code
  ever transmits. The request is therefore a feature beyond C; the binding constraint is
  *"the design should match the current tracker design"* — C's widget vocabulary
  (frameworks, 12 px checkboxes, 11 px list rows, fixed-thumb scrollbars, 18x13 arrows,
  dec2/dec3 readouts, palette indices), not C's MIDI behaviour.
- **Port today:** input side only — `midir::MidiInputConnection` in main.rs (`midi_scan`,
  `midi_open_sel`), events queued into `midi_queue` drained on the GUI thread; ConfigState
  carries the record settings (`midi_enable … midi_sens`) and the config MIDI page draws C's
  input list (`draw_midi_page`, config.rs:903).
- **Note-event hook points in ft2-core:** `replayer::play_tone(ch, ins, note, vol)`
  (every pattern trigger, keyboard jam and MIDI-in record note), the key-off path
  (`ch.key_off`, note-off cells, sustain release), and the instrument-change point inside
  `tick_replayer` where a channel's instrument is updated from a pattern cell.

## 2. Scope

1. MIDI **out**: midir output connection to a user-selected ALSA sequencer port.
2. **Tracker channel → MIDI channel map** (32 rows), with **aggregation**: several tracker
   rows may point at the same MIDI channel; their note streams merge (the polyphony case:
   one instrument spread over several tracker channels, all mapped to one MIDI channel).
3. Redesign of the Config **MIDI pane** into three panes (input / output / map) in C's
   widget vocabulary.
4. Per-instrument program source reuses the existing I.E.Ext. fields (`midiOn`,
   `midiProgram`); pitch bend / CC / aftertouch output is **out of scope** for v1.

## 3. Architecture

### 3.1 Event production (ft2-core, audio thread)

- New lock-free SPSC ring `MidiEventQueue` (fixed 512 slots, overflow drops oldest) owned by
  `Engine`, mirrored as `Arc` like the scope/piano mirrors. Events:
  - `NoteOn  { ch, ins, note, vel }` — emitted in `play_tone` when the voice triggers
    (`vol != -1` keeps the jam semantics: `vel` from the caller, else from `ch.out_vol`).
  - `NoteOff { ch, note }` — emitted wherever the engine keys a channel off (note-off cell,
    key-off path); a retrigger of the same channel sends `NoteOff(old)` before `NoteOn(new)`
    so legato never leaves a stuck note.
  - `InstrSet  { ch, ins }` — emitted at the instrument-change point in `tick_replayer`;
    the drain side turns it into a program change (see 3.3).
- Raw tracker-channel numbers only: the engine never sees the map (mapping is a GUI concern,
  like every other config-driven behaviour).

### 3.2 Drain + transmit (GUI thread)

- The GUI already drains `midi_queue` per frame; the same frame step drains the engine ring.
- `midir::MidiConnection<MidiQueue>`-style output handle (`MidiOutputConnection`), opened by
  the selected output port; scan list mirrors the input scan (`enumerate_output_ports`).
- Each drained event is translated through the map (3.3) and sent as raw bytes on the GUI
  thread — midir sends are async ALSA-Seq writes, safe off the audio thread.

### 3.3 Mapping + aggregation semantics

- `midi_map: [u8; 32]` — row i = tracker channel i+1; value 0xFF = channel disabled,
  1..=16 = MIDI channel. Default = identity (`map[i] = i+1`).
- **Aggregation** is emergent, not a special mode: two rows holding the same MIDI channel
  value merge their streams. Notes from different tracker channels on one MIDI channel are
  simply consecutive events; the external synth provides polyphony.
- **Program changes:** on `InstrSet{ch, ins}` the drain remembers the last program sent per
  MIDI channel; if the instrument's `midiOn` flag is set and its `midiProgram` differs from
  the last program sent on that MIDI channel, a PC is emitted. With aggregated rows the last
  triggering channel wins (documented consequence of merging).
- **Velocity:** mirrored from C's input sensitivity idea: `vel = clamp(round(out_vol * 127 /
  64), 1, 127)` from the channel's current volume; when the config's velocity flag is off,
  constant 100.
- **Note-off on stop:** stopping (space / Stop button) sends `AllNotesOff`-equivalent:
  a `NoteOff` per sounding channel before the wire fades, so external synths don't hold notes.

### 3.4 Persistence

- ConfigState additions: `midi_out_enable: bool`, `midi_out_dev: usize`,
  `midi_map: [u8; 32]`.
- FT2.CFG stays byte-identical to C's 1736-byte struct for C's offsets; the new fields go in
  a trailing extension block (`"FT2MMAP1"` magic + payload) after C's region. C ignores
  trailing bytes on load but truncates them on save — documented deviation: a config saved
  by C loses the map.

## 4. UI: the redesigned MIDI pane (Config → MIDI)

Same page slot (config screen tab 3), three frameworks across the 632x173 page:

- **Input pane** (unchanged behaviour, narrowed): framework (4,2,206,169); list window
  (10,4,194,150) = 13 rows of 11 px; up/down arrows (10,156)/(184,156) 18x13 C-style;
  click selects + opens like C's input list.
- **Output pane** (new): framework (214,2,206,169); label "MIDI out" (218,5); enable
  checkbox (218,18,120,12) C checkbox rect pattern; device list window (220,34,194,110)
  10 rows; arrows (220,146)/(394,146); empty-list message reuses the input pane's wording
  with "output".
- **Map pane** (new): framework (424,2,204,169); label "Chan map" (428,5); scroll window
  (430,18,166,143) = 13 rows of 11 px over the 32 channels; fixed-thumb scrollbar
  (598,18,15,143) with C's I.E.Ext. drag model; up/down arrows (430,163)/(460,163).
  Row layout (x offsets from 432): `ch NN` label, 12 px enable checkbox, MIDI channel dec2
  readout + two 18x13 arrows (step with C's `configMIDIChn` wrap `((v-1)&15)+1`), program
  dec3 readout + two arrows (0..127, disabled row shows `--` and skips arrows).
- C's MIDI logo blit moves under the output pane header; the old "Input Devices" caption is
  dropped (the pane labels carry the meaning).
- Held-button feedback, palette indices, Font1 shadow labels: all as today.
- **Clock controls (see §9):** the output pane gains two checkboxes under the enable one,
  "MIDI clock out" and "MIDI clock in (slave)" (12 px checkbox rects like the rest of the
  pane); next to the pane labels, two single-pixel-pair activity LEDs drawn in palette
  indices (green-ish for input traffic, red-ish for output traffic, Renoise idea rendered in
  FT2 colours) blink on any MIDI byte in/out and on clock pulses.

## 5. Tests (pin before behaviour changes)

1. `midi_map_default_is_identity` + aggregation: two rows → same MIDI channel yield merged
   event order with PC last-wins.
2. velocity formula bounds (out_vol 0/64/mid).
3. stop path emits NoteOff per sounding channel.
4. config round-trip carries `midi_map` through the extension block and leaves C's 1736
   bytes untouched.
5. map pane row geometry constants + checkbox/arrow rect hit tests (C-rect style).
6. output scan with no devices renders the "No MIDI output devices found!" message path.
7. clock master: pulse interval math at speed 6 / BPM 125 (4 ticks per pulse) and at speed 24
   (1 tick per pulse); FA on play, FC on stop, silence while stopped.
8. clock slave: synthetic F8 stream at known interval derives the right BPM with smoothing;
   FA/FC drive transport.

## 6. Implementation units (order)

1. ft2-core: `MidiEventQueue` + emit hooks in `play_tone` / key-off / instrument change.
2. GUI: output scan + connection + per-frame drain + map/velocity/PC translation.
3. ConfigState fields + config_io extension block + defaults.
4. Config MIDI pane redesign (three panes) + interactions (list select, arrows, map rows,
   scrollbar drag).
5. Tests + docs/parity_gaps.md row for the beyond-C feature.
6. ft2-core: clock master generator (sample-accurate F8 spacing from the tick table) +
   FA/FC transport bytes into the same event ring.
7. ft2-core/GUI: clock slave (F8 interval averaging with smoothing → song.bpm clamp,
   FA/FC transport) fed from the existing MIDI-in queue.

## 7. Open decisions (answer before unit 1)

- Default map identity (tracker ch n → MIDI n)? Or tracker ch n → MIDI n+1, or all-disabled?
- Velocity source: channel `out_vol` as above, or C's input-sensitivity mirror?
- Program source: instrument `midiOn`+`midiProgram` (proposed), or a per-map-row program?
- `AllNotesOff`-per-channel on stop (proposed) vs silent voice kill?
- Logo placement: under the output pane (proposed) vs dropped entirely?
- Clock: sent only while playing (Renoise behaviour, proposed) vs always once enabled?
- Clock slave smoothing default (proposed: exponential average over 8 pulses); BPM clamp
  32..250 like C's config.
- Clock offset slider (Renoise has one for phase correction): deferred to v2 — v1 ships no
  offset control.

## 8. Renoise reference (IDEAS ONLY — not the design)

Consulted for ideas per the user's instruction; the pane layout, widget vocabulary and map
model stay the FT2 ones from §3/§4.

- **Clock master/slave semantics** (Renoise manual): 24 ppqn beat clock; Start/Stop/Continue
  transport bytes; clock sent **only while playing**; a slave Offset slider for phase
  correction and a Smoothing slider for how fast Renoise reacts to master tempo changes;
  live detach/re-attach without losing sync (stop the slave, swap songs, start again →
  resync). §9 adopts the semantics, drops the sliders for v1.
- **Activity LEDs**: Renoise shows green (in) / red (out) LEDs plus clock LEDs by the BPM;
  §4 adopts the idea as FT2-palette pixel LEDs in the pane.
- **Per-message-type send selection** ("send only MIDI clock messages"): deferred — v1 clock
  out rides the same output port as notes.
- **Input-side aggregation** ("Allow mapping the same Note/CC more than once"): confirms the
  aggregation direction the user asked for; our §3.3 map already expresses it on the output.
- **Renoise is not multitimbral on MIDI in** (forum confirmation): our input path stays
  single-instrument like C's; the tracker→MIDI map is an output-side feature only.

## 9. MIDI clock (new scope)

- **Master:** standard 24 ppqn. Quarter note = `speed` ticks in FT2, so the pulse interval in
  samples is `samples_per_tick * speed / 24` — at speed 6 / any BPM that is every 4th tick,
  at speed 24 every tick. The audio thread emits `Clock` events at those sample boundaries
  while `song_playing`; the play command enqueues `FA` (Start), stop enqueues `FC` (Stop).
  Clock bytes are system realtime: they bypass the channel map and the output-enable gate
  stays on the port connection only. No clock bytes while stopped (Renoise behaviour).
- **Slave:** the existing MIDI-in queue already delivers realtime bytes. With
  `midi_clock_in` enabled: F8 arrivals are interval-averaged (exponential smoothing over 8
  pulses, Renoise idea) into `song.bpm`, clamped 32..250 like C's config; FA starts playback,
  FC stops. While enabled, slave BPM overrides manual BPM edits (documented consequence).
- **Persistence:** `midi_clock_out`, `midi_clock_in` bools and the smoothing byte live in the
  same FT2MMAP1 extension block as the map.
- **Out of scope for v1:** Song Position Pointer (F6) reception, offset slider, clock
  merge/thru to other ports, slave-side transport LED on the main chrome.