# Parity audit — TRANSPORT AND REPLAYER-GUI
Scope: ft2_replayer.c (startPlaying/stopPlaying/setSongPos/setNewSongPos/getNextPos/pos-editor callbacks/editKeys), ft2_audio.c scope data, mode text/clock, scope-window clicks, loop bar (RepSt + sample loop pins). READ-ONLY; no files modified.

## Findings

P1 | BPM readout + live stomp | C=ft2_replayer.c:3475 (setSyncedReplayerVars: `editor.BPM = pattSyncEntry->BPM`) + ft2_replayer.c:807 (setSpeed Fxy≥32 sets song.BPM) | RS=ft2-gui/src/main.rs:9565-9585 (poll_player mirrors speed only) + ft2-core/src/playback.rs:326 (live_speed exists, no bpm getter), ft2-core/src/playback.rs:603-608 (cmd_song_edits writes e.module.song.bpm + set_mixer_bpm from the GUI push) | evidence: C syncs the live replayer BPM into the editor display and pbBPMUp/Down step the LIVE BPM; the port never pulls BPM back, so the readout freezes at the loaded value when a song changes BPM via Fxy while playing, and ANY pos-editor nudge during playback pushes the stale mirror bpm and audibly resets the effect-set tempo (C's pbPosEd* touch no BPM at all).

P1 | playback clock reset | C=ft2_replayer.c:2997 (startPlaying calls resetPlaybackTime) + ft2_pattern_ed.c:2629 (zapSong calls resetPlaybackTime) | RS=ft2-core/src/engine.rs:365-384 (start_playing, no playback_seconds=0) + ft2-core/src/engine.rs:425-439 (cmd_zap_song, no clock reset) | evidence: C shows 0:00:00 on every play start and on Zap; the port accumulates playback_seconds across stop/play cycles and Zap for the whole session (increment+99:59:59 wrap itself matches: C ft2_replayer.c:2386-2398 vs RS ft2-core/src/replayer/mod.rs:979-987).

P1 | Len. down clamps | C=ft2_pattern_ed.c:1662-1671 (pbPosEdLenDown: clamps songLoopStart and songPos to songLength-1 and calls setSongPos) | RS=ft2-gui/src/main.rs:8265-8273 (nudge_len: decrements song_length only) | evidence: with RepSt. on the last order, clicking Len. down leaves RepSt.=09 with len=09 in the port; the song then wraps to an order past the editable end (C clamps RepSt and position and re-seeks). nudge_del clamps correctly (main.rs:8228-8237), so only the Len. path deviates.

P1 | seek-while-playing tail (pos arrows / scrollbar / wheel) | C=ft2_replayer.c:3271-3280 (setNewSongPos: resetReplayerState + setSongPos(pos, ROW 0) + `if speed==0 speed=initialSpeed`) + ft2_replayer.c:82-99 (resetReplayerState clears pattDelTime, pBreakFlag, patternLoopCounter, restores globalVolume when playing) | RS=ft2-gui/src/main.rs:7756-7794 (pos_ed_seek passes the polled row, seek_song_pos) + ft2-core/src/playback.rs:467-470 (Command::Seek -> set_song_pos only) | evidence: jumping order mid-playback in the port leaves a pending E00 pattern-delay / E60 pattern-loop counters running, keeps the effect-set global volume, leaves a F00-stalled song stalled (C recovers initialSpeed), and starts the new order at the old row where C starts at row 0.

P1 | Play sng./Play ptn./Rec buttons start row | C=ft2_replayer.c:3382-3400 (pbPlaySong/pbPlayPtn/pbRecSng/pbRecPtn all call startPlaying(mode, 0) -> setSongPos(..., row 0)) | RS=ft2-gui/src/main.rs:12252-12268 (`let row = self.position.map_or(0, |(_, _, r)| r); p.play_mode(mode, row)`) | evidence: stop mid-song at row 37 and click a transport button: C restarts at row 0 (and moves the editor cursor there via the !songPlaying setSongPos branch), the port resumes the same row it stopped on.

P1 | stop cleanup (kill-notes + keyOnTab) | C=ft2_replayer.c:3018-3027 (stopPlaying: config.killNotesOnStopPlay -> lock/unlock mixer kills voices; else NOTE_OFF each channel so envelope tails keep ringing) + ft2_replayer.c:3039 (memset editor.keyOnTab) + ft2_keyboard.c:407 (SPACE IDLE->EDIT also clears keyOnTab) | RS=ft2-core/src/engine.rs:386-394 (stop_playing always arms the same stop_fade; ft2-core has no kill_voices at all — grep "kill" in engine/playback finds none), ft2-gui/src/config.rs:1037 (checkbox drawn) + ft2-gui/src/main.rs:7715-7740 (stop: no key_on clear), ft2-gui/src/main.rs:7702-7713 (space_key: no key_on clear) | evidence: the port's "Kill notes at stop/play" config checkbox is DEAD (engine always fades ~4800 samples: hard-killed notes in C-on become a ~110ms fade; released-with-tail notes in C-off are cut by the fade), and the port keeps stale keyOnTab entries after stop/SPACE so the next jam note picks channels differently than C's cleared table.

P1 | pos-editor arrows skip modified flag | C=ft2_pattern_ed.c:1599,1629,1647,1673 and RepSUp/Down (every pbPosEdIns/Del/PattUp/PattDown/LenUp/LenDown/RepSUp/RepSDown ends in setSongModifiedFlag; BPM/speed/EditPatt do NOT) | RS=ft2-gui/src/main.rs:8178-8192 (song_nudge match: only the ptn_len arm sets song_modified) + main.rs:12491 (caller adds nothing) | evidence: Ins/Del/Ptn/Len/Rep arrow clicks never mark the song modified in the port, so the modified-state (title/save-prompt) diverges from C; BPM/Speed/Edit-patt correctly stay unflagged in both.

P2 | Speed readout on F00 | C=ft2_replayer.c:816 (setSpeed: `song.tick = song.speed = param` writes 0) + ft2_replayer.c:3475+ (pattSync copies editor.speed, showing 00) | RS=ft2-gui/src/main.rs:9577 (`let live = p.live_speed(); if live != 0 { ... }`) | evidence: with an F00 in the pattern the C Speed. box reads 00 during playback; the port's `live != 0` gate keeps the last nonzero value on screen (and the next push would carry that stale nonzero back).

## Verdicts per control surface

- Play sng. / Play ptn. / Rec. sng. / Rec. ptn. buttons: WRONG (fire-on-press, mode set, REC->edit-mode off all OK; start-row deviates, see finding)
- Stop button: PARTIAL (playMode->IDLE, songPos/row/pattNum writeback, tick=1, globalVolume=64 OK — C ft2_replayer.c:3012-3050 vs main.rs:7715-7740 + engine.rs:386+; kill-notes config dead, keyOnTab not cleared)
- Mode text ("> Play ptn. <" / "> Editing <" / "> Rec. sng. <" / "> Rec. ptn. <", both layouts): LIVE-OK (C ft2_video.c:1049-1066 vs RS framework.rs:783-795 and 962-978, same rects/colors/centering)
- Playback clock render + 99:59:59 wrap: LIVE-OK (C ft2_replayer.c:2386-2398, ft2_pattern_ed.c:2175 vs RS replayer/mod.rs:979-987, engine.rs:574 publish, framework time readouts); reset on play/zap: WRONG (finding above)
- Pos arrows (pos_up/pos_down, wheel x<=111 y<=76/52; up=dec): LIVE-OK stopped (main.rs pos_ed_seek/keys_arrows/wheel_dispatch vs C ft2_replayer.c:3282/3298 + ft2_mouse.c:548; direction per sanctioned deviation); playing: WRONG (setNewSongPos tail)
- Position scrollbar (drag/press/jump, thumb end = len+4, pos freezes when stopped): LIVE-OK (C sbPosEdPos + ft2_video.c:1045 vs main.rs pos_sb_seek/pos_sb_move 7798-7819)
- Order list: LIVE-OK (inert both sides — C has no click handling, permanent exclusion in parity_gaps §5)
- Ins. / Del.: LIVE-OK semantics (nudge_ins/nudge_del 8206-8241 == pbPosEdIns/Del incl. RepSt+pos clamp on Del); PARTIAL for modified flag
- Ptn. arrows + editor follow: LIVE-OK (nudge_patt + patt_follow 7824-7834 == pbPosEdPattUp/Down incl. !songPlaying editor.editPattern/row follow); PARTIAL modified flag
- Len. arrows: PARTIAL (up OK; down missing clamps, finding above); modified flag
- RepSt. arrows: LIVE-OK (nudge_rep 8275-8289 == pbPosEdRepSUp/Down clamps at 0 / songLength-1); modified flag
- BPM arrows: WRONG (32..255 floor/ceiling match ft2_pattern_ed.c:1731-1760, but live mirror missing — finding 1)
- Speed arrows: LIVE-OK (0 floor / 31 ceiling match ft2_pattern_ed.c:1772-1792; live mirror present; F00 readout P2 above)
- RCTRL / RALT(+left-ctrl guard) / RSHIFT transport keys: LIVE-OK (C ft2_keyboard.c:385-402 vs RS main.rs:12619-12624 + side_transport_key 13293-13302; F9-F12 pattern-jump slots pass ptn_jump_pos like C ft2_keyboard.c:732)
- SPACE (IDLE->EDIT else stop->IDLE): LIVE-OK (main.rs:7702-7713 vs ft2_keyboard.c:404-415), except the keyOnTab clear folded into the stop finding
- Channel scope click region (y 95..169, x 3..288, row-2 offset 134, gap swallow): LIVE-OK (port gates with scopes_clickable/scope_rects; framework gaps fall through — no control behind, no impact)
- Scope mute/solo(left+right)/rec(right) click semantics incl. unmute-others solo and muted+arm quirk: LIVE-OK — re-verified fresh: scopes/ft2_scopes.c:190-283 channelMode vs RS main.rs:8913+ scope_click
- Scope data (ft2_audio.c:356 scopeVolume=(fFinalVol*32768)+0.5, trigger rules instr 130 / lastChInstr=255, volume>0 gate, 48-col scroll, position line): LIVE-OK (mixer voice_scope_state_mirror + scope_trigger checked against ft2_audio.c:354-357/ft2_scopedraw trigger block)
- Loop bar — RepSt.: LIVE-OK (above); sample loop pins drag/clear + unstick: LIVE-OK (C ft2_gui.c:44-60 unstuckLastUsedGUIControls + sample-ed pin math vs port loop-pin drag with the parity tests loop_pin_drag_moves_one_end_like_c / left_pin_drag_past_right_end_collapses_loop)
- VU meters: INFO — this ft2-clone build has no VU meter widget (grep "meter" in C finds none); ft2_audio.c feeds scope data only, which is covered LIVE-OK above
- Song order follow (advance at row end, wrap to RepSt, PATT/RECPATT keep the order, editor follows the playing pattern): LIVE-OK (C ft2_replayer.c:2295/2337/2441 vs RS replayer/mod.rs:1086-1088 + get_next_pos PATT skip; editor follow via polled position with editor_pattern cleared on play arm main.rs:12247)
- setSongPos semantics (pos clamp to len-1, row clamp to numRows-1, pattNum from orders, tick reset, editor writeback when stopped): LIVE-OK (C ft2_replayer.c:2465-2513 vs RS engine.rs:449-460 + seek_song_pos stopped writeback main.rs:7779-7793)
- Zap song: PARTIAL (orders/patterns/position/globalVol == C ft2_pattern_ed.c:2596-2632; resetPlaybackTime missing — clock finding above)

## Ledger re-verification

- parity_gaps.md §4 "Verified done: Main chrome (transport ... BPM/speed ...) ... clock" — CLAIM-WRONG for the BPM half and the clock: no live-BPM mirror exists (playback.rs:326 publishes speed only) and no resetPlaybackTime counterpart (engine.rs:365-384); fresh evidence in findings 1-2. Speed half is genuinely DONE (mirror + clamps verified).
- parity_gaps.md §4 "scopes (mute/solo/rec clicks)" — CLAIM CORRECT: re-verified against scopes/ft2_scopes.c:190-283 with fresh read this session.

## Counts

P0: 0 | P1: 7 | P2: 1 | INFO: 1 (VU meters absent in this C build — nothing to port)

## 3 worst

1. BPM live mirror missing (finding 1) — readout frozen during playback and pos-editor pushes audibly reset effect-set tempo.
2. Seek-while-playing missing the setNewSongPos tail (finding 4) — pattern-delay/loop counters and global volume carry across a position jump, F00 stalls stay stuck, new order starts at the wrong row.
3. Transport buttons start at the last row instead of row 0 (finding 5) — visible on every stop→play cycle.
