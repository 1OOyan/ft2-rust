# Keyboard bindings: 1:1 audit table (2026-12-15)

C: ft2-clone/src/ft2_keyboard.c - keyDown chain :100-171, handleKeys :173-702 (switch :367),
checkModifiedKeys :703+ (switch :728-1440); ft2_edit.c testEditKeys :93 (note scancodes),
handleEditKeys :569 (fr-keyb hack + note entry). Port: ft2-gui/src/main.rs key chain ~11300-11460
plus keys_letters/keys_letters2/check_modified_key/keys_fn_*/keys_arrows/jump_key.

Totals: 92 bindings, 64 implemented, 6 partial, 22 missing (16 numpad exclusion + 6 macro-slot rows),
permanent exclusion), 2 n/a (Apple-only).

| binding | mods | C fn | C lines | C actions | status | port |
|---|---|---|---|---|---|---|
| KP_ENTER | mods= | handleKeys | ft2_keyboard.c:188-189 | pbSwapInstrBank | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| NUMLOCKCLEAR | mods= | handleKeys | ft2_keyboard.c:190-208 | pbSetInstrBank1,pbSetInstrBank13,pbSetInstrBank5,pbSetIn | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_DIVIDE | mods= | handleKeys | ft2_keyboard.c:209-227 | pbSetInstrBank10,pbSetInstrBank14,pbSetInstrBank2,pbSetI | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_MULTIPLY | mods= | handleKeys | ft2_keyboard.c:228-246 | pbSetInstrBank11,pbSetInstrBank15,pbSetInstrBank3,pbSetI | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_MINUS | mods=C | handleKeys | ft2_keyboard.c:247-279 | pbSetInstrBank12,pbSetInstrBank16,pbSetInstrBank4,pbSetI | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_PLUS | mods=C | handleKeys | ft2_keyboard.c:280-295 | setAudioAmp,showConfigScreen | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_PERIOD | mods=S | handleKeys | ft2_keyboard.c:296-320 | clearSample,freeInstr,memset,okBox,setSongModifiedFlag,s | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_0 | mods= | handleKeys | ft2_keyboard.c:321-321 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_1 | mods= | handleKeys | ft2_keyboard.c:322-322 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_2 | mods= | handleKeys | ft2_keyboard.c:323-323 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_3 | mods= | handleKeys | ft2_keyboard.c:324-324 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_4 | mods= | handleKeys | ft2_keyboard.c:325-325 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_5 | mods= | handleKeys | ft2_keyboard.c:326-326 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_6 | mods= | handleKeys | ft2_keyboard.c:327-327 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_7 | mods= | handleKeys | ft2_keyboard.c:328-328 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| KP_8 | mods= | handleKeys | ft2_keyboard.c:329-330 | setNewInstr | MISSING (permanent exclusion: egui 0.38 collapses numpad keys; ledger row 13) |  |
| GRAVE | mods=S | handleKeys | ft2_keyboard.c:331-370 | drawIDAdd,key,keys,pressed,switch | implemented | ft2-gui/src/main.rs:11409 |
| DELETE | mods= | handleKeys | ft2_keyboard.c:371-383 | sampCut,togglePatternEditorExtended | implemented | ft2-gui/src/main.rs:5434 |
| RSHIFT | mods= | handleKeys | ft2_keyboard.c:384-387 | startPlaying | implemented | ft2-gui/src/main.rs:11365 |
| RGUI | mods= | handleKeys | ft2_keyboard.c:388-389 |  | n/a (Apple-only ifdef in C) |  |
| RCTRL | mods= | handleKeys | ft2_keyboard.c:390-394 | startPlaying | implemented | ft2-gui/src/main.rs:11359 |
| MODE | mods= | handleKeys | ft2_keyboard.c:395-395 |  | n/a (Apple-only ifdef in C) |  |
| RALT | mods=C | handleKeys | ft2_keyboard.c:396-402 | startPlaying | implemented | ft2-gui/src/main.rs:11365 |
| SPACE | mods= | handleKeys | ft2_keyboard.c:403-419 | lockMixerCallback,memset,sizeof,stopPlaying,unlockMixerC | implemented | ft2-gui/src/main.rs:9416 |
| TAB | mods=S | handleKeys | ft2_keyboard.c:420-428 | cursorTabLeft,cursorTabRight | implemented | ft2-gui/src/main.rs:9352 |
| LEFT | mods= | handleKeys | ft2_keyboard.c:429-429 | cursorLeft | implemented | ft2-gui/src/main.rs:4172 |
| RIGHT | mods= | handleKeys | ft2_keyboard.c:430-433 | cursorRight | implemented | ft2-gui/src/main.rs:4172 |
| F1 | mods=SCA | handleKeys | ft2_keyboard.c:434-442 | blockTranspAllInsDn,pattTranspAllInsDn,trackTranspAllIns | implemented | ft2-gui/src/main.rs:4137 |
| F2 | mods=SCA | handleKeys | ft2_keyboard.c:443-451 | blockTranspAllInsUp,pattTranspAllInsUp,trackTranspAllIns | implemented | ft2-gui/src/main.rs:4170 |
| F3 | mods=SCA | handleKeys | ft2_keyboard.c:452-460 | cutBlock,cutPattern,cutTrack | implemented | ft2-gui/src/main.rs:4171 |
| F4 | mods=SCA | handleKeys | ft2_keyboard.c:461-469 | copyBlock,copyPattern,copyTrack | implemented | ft2-gui/src/main.rs:4171 |
| F5 | mods=SCA | handleKeys | ft2_keyboard.c:470-478 | pasteBlock,pastePattern,pasteTrack | implemented | ft2-gui/src/main.rs:4171 |
| F6 | mods= | handleKeys | ft2_keyboard.c:479-480 |  | implemented | ft2-gui/src/main.rs:4144 |
| F7 | mods=SCA | handleKeys | ft2_keyboard.c:481-489 | blockTranspCurInsDn,pattTranspCurInsDn,trackTranspCurIns | implemented | ft2-gui/src/main.rs:4137 |
| F8 | mods=SCA | handleKeys | ft2_keyboard.c:490-498 | blockTranspCurInsUp,pattTranspCurInsUp,trackTranspCurIns | implemented | ft2-gui/src/main.rs:4137 |
| F9 | mods= | handleKeys | ft2_keyboard.c:499-516 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:3643 |
| F10 | mods= | handleKeys | ft2_keyboard.c:517-534 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:3643 |
| F11 | mods= | handleKeys | ft2_keyboard.c:535-552 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:3643 |
| F12 | mods= | handleKeys | ft2_keyboard.c:553-572 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:3643 |
| INSERT | mods=S | handleKeys | ft2_keyboard.c:573-581 | insertPatternLine,insertPatternNote | implemented | ft2-gui/src/main.rs:1522 |
| BACKSPACE | mods=S | handleKeys | ft2_keyboard.c:582-589 | deletePatternLine,deletePatternNote,diskOpGoParent | implemented | ft2-gui/src/main.rs:955 |
| UP | mods=SA | handleKeys | ft2_keyboard.c:590-606 | decCurIns,keybPattMarkUp,rowOneUpWrap | implemented | ft2-gui/src/main.rs:3427 |
| DOWN | mods=SA | handleKeys | ft2_keyboard.c:607-622 | incCurIns,keybPattMarkDown,rowOneDownWrap | implemented | ft2-gui/src/main.rs:3427 |
| PAGEUP | mods= | handleKeys | ft2_keyboard.c:623-643 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:6795 |
| PAGEDOWN | mods= | handleKeys | ft2_keyboard.c:644-664 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:6795 |
| HOME | mods= | handleKeys | ft2_keyboard.c:665-682 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:5447 |
| END | mods= | handleKeys | ft2_keyboard.c:683-702 | lockAudio,unlockAudio | implemented | ft2-gui/src/main.rs:5452 |
| KP_ENTER | mods= | checkMod | ft2_keyboard.c:710-710 |  | implemented | ft2-gui/src/main.rs:4151 |
| RETURN | mods=SCA | checkMod | ft2_keyboard.c:711-727 | insertPatternLine,insertPatternNote,toggleFullscreen | implemented | ft2-gui/src/main.rs:4151 |
| F9 | mods=SC | checkMod | ft2_keyboard.c:728-742 | startPlaying | implemented | ft2-gui/src/main.rs:4162 |
| F10 | mods=SC | checkMod | ft2_keyboard.c:743-757 | startPlaying | implemented | ft2-gui/src/main.rs:4165 |
| F11 | mods=SC | checkMod | ft2_keyboard.c:758-772 | startPlaying | implemented | ft2-gui/src/main.rs:4166 |
| F12 | mods=SC | checkMod | ft2_keyboard.c:773-787 | startPlaying | implemented | ft2-gui/src/main.rs:4167 |
| a | mods=CA | checkMod | ft2_keyboard.c:788-814 | jumpToChannel,rangeAll,showAdvEdit | implemented | ft2-gui/src/main.rs:4173 |
| b | mods=C | checkMod | ft2_keyboard.c:815-826 | showAboutScreen | implemented | ft2-gui/src/main.rs:4174 |
| c | mods=CA | checkMod | ft2_keyboard.c:827-863 | sampCopy,showConfigScreen,track | implemented | ft2-gui/src/main.rs:4175 |
| d | mods=CA | checkMod | ft2_keyboard.c:864-880 | jumpToChannel,showDiskOpScreen | implemented | ft2-gui/src/main.rs:4176 |
| e | mods=CA | checkMod | ft2_keyboard.c:881-900 | hideAboutScreen,hideConfigScreen,hideHelpScreen,hideNibb | implemented | ft2-gui/src/main.rs:4177 |
| f | mods=SCA | checkMod | ft2_keyboard.c:901-930 | exitPatternEditorExtended,jumpToChannel,resetFPSCounter, | implemented | ft2-gui/src/main.rs:4178 |
| g | mods=A | checkMod | ft2_keyboard.c:931-940 | jumpToChannel | implemented | ft2-gui/src/main.rs:4179 |
| h | mods=CA | checkMod | ft2_keyboard.c:941-955 | jumpToChannel,showHelpScreen | implemented | ft2-gui/src/main.rs:4180 |
| i | mods=CA | checkMod | ft2_keyboard.c:956-970 | jumpToChannel,showInstEditor | implemented | ft2-gui/src/main.rs:4181 |
| j | mods=A | checkMod | ft2_keyboard.c:971-980 | jumpToChannel | implemented | ft2-gui/src/main.rs:4182 |
| k | mods=A | checkMod | ft2_keyboard.c:981-990 | jumpToChannel | implemented | ft2-gui/src/main.rs:4183 |
| m | mods=C | checkMod | ft2_keyboard.c:991-1006 | hideAboutScreen,hideConfigScreen,hideHelpScreen,hideNibb | implemented | ft2-gui/src/main.rs:4185 |
| n | mods=C | checkMod | ft2_keyboard.c:1007-1016 | showNibblesScreen | implemented | ft2-gui/src/main.rs:4186 |
| p | mods=C | checkMod | ft2_keyboard.c:1017-1034 | hideInstEditor,hideSampleEditor,hideSampleEditorExt,show | implemented | ft2-gui/src/main.rs:4187 |
| q | mods=A | checkMod | ft2_keyboard.c:1035-1044 | jumpToChannel | implemented | ft2-gui/src/main.rs:4188 |
| r | mods=CA | checkMod | ft2_keyboard.c:1045-1063 | jumpToChannel,sampCrop,showTrimScreen | implemented | ft2-gui/src/main.rs:4189 |
| s | mods=CA | checkMod | ft2_keyboard.c:1064-1082 | jumpToChannel,showRange,showSampleEditor | PARTIAL: ctrl opens SE implemented; showRange under SE missing | ft2-gui/src/main.rs:4190 |
| t | mods=CA | checkMod | ft2_keyboard.c:1083-1097 | jumpToChannel,showTranspose | implemented | ft2-gui/src/main.rs:4191 |
| u | mods=A | checkMod | ft2_keyboard.c:1098-1107 | jumpToChannel | implemented | ft2-gui/src/main.rs:4192 |
| v | mods=SCA | checkMod | ft2_keyboard.c:1108-1144 | sampPaste,scaleFadeVolumeBlock,scaleFadeVolumePattern,sc | PARTIAL: SE paste fn exists (main.rs:1014) but not wired to V; scale-fade-volume family missing |
| w | mods=A | checkMod | ft2_keyboard.c:1145-1154 | jumpToChannel | implemented | ft2-gui/src/main.rs:4193 |
| x | mods=CA | checkMod | ft2_keyboard.c:1155-1196 | exitPatternEditorExtended,hideAboutScreen,hideAdvEdit,hi | implemented | ft2-gui/src/main.rs:4194 |
| y | mods=A | checkMod | ft2_keyboard.c:1197-1206 | jumpToChannel | implemented | ft2-gui/src/main.rs:4195 |
| z | mods=CA | checkMod | ft2_keyboard.c:1207-1223 | togglePatternEditorExtended,zoomOut | implemented | ft2-gui/src/main.rs:4184 |
| 1 | mods=SCA | checkMod | ft2_keyboard.c:1224-1245 | checkRadioButton,showConfigScreen,writeFromMacroSlot,wri | PARTIAL: ctrl config-page jump implemented (main.rs:4196); macro-slot read/write missing (no counterpart) | ft2-gui/src/main.rs:4196 |
| 2 | mods=SCA | checkMod | ft2_keyboard.c:1246-1267 | checkRadioButton,showConfigScreen,writeFromMacroSlot,wri | PARTIAL: ctrl config-page jump implemented (main.rs:4196); macro-slot read/write missing (no counterpart) | ft2-gui/src/main.rs:4196 |
| 3 | mods=SCA | checkMod | ft2_keyboard.c:1268-1289 | checkRadioButton,showConfigScreen,writeFromMacroSlot,wri | PARTIAL: ctrl config-page jump implemented (main.rs:4196); macro-slot read/write missing (no counterpart) | ft2-gui/src/main.rs:4196 |
| 4 | mods=SCA | checkMod | ft2_keyboard.c:1290-1312 | checkRadioButton,showConfigScreen,writeFromMacroSlot,wri | PARTIAL: ctrl config-page jump implemented (main.rs:4196); macro-slot read/write missing (no counterpart) | ft2-gui/src/main.rs:4196 |
| 5 | mods=SA | checkMod | ft2_keyboard.c:1313-1326 | writeFromMacroSlot,writeToMacroSlot | MISSING (macro slots: no counterpart in port) | ft2-gui/src/main.rs:4196 |
| 6 | mods=SA | checkMod | ft2_keyboard.c:1327-1340 | writeFromMacroSlot,writeToMacroSlot | MISSING (macro slots: no counterpart in port) | ft2-gui/src/main.rs:4196 |
| 7 | mods=SA | checkMod | ft2_keyboard.c:1341-1354 | writeFromMacroSlot,writeToMacroSlot | MISSING (macro slots: no counterpart in port) | ft2-gui/src/main.rs:4196 |
| 8 | mods=SA | checkMod | ft2_keyboard.c:1355-1368 | writeFromMacroSlot,writeToMacroSlot | MISSING (macro slots: no counterpart in port) | ft2-gui/src/main.rs:4196 |
| 9 | mods=SA | checkMod | ft2_keyboard.c:1369-1382 | writeFromMacroSlot,writeToMacroSlot | MISSING (macro slots: no counterpart in port) | ft2-gui/src/main.rs:4196 |
| 0 | mods=SA | checkMod | ft2_keyboard.c:1383-1396 | writeFromMacroSlot,writeToMacroSlot | MISSING (macro slots: no counterpart in port) | ft2-gui/src/main.rs:4196 |
| LEFT | mods=SCA | checkMod | ft2_keyboard.c:1397-1416 | decSongPos,keybPattMarkLeft,pbEditPattDown | implemented | ft2-gui/src/main.rs:4172 |
| RIGHT | mods=SCA | checkMod | ft2_keyboard.c:1417-1440 | incSongPos,keybPattMarkRight,pbEditPattUp | implemented | ft2-gui/src/main.rs:4172 |
| note keys (B..slash, caps lock, non-US backslash) | | testEdit | ft2_keyboard.c:32-59 + ft2_edit.c:93-160 | scancodeKeyToNote, testNoteKeys | implemented | ft2-gui/src/main.rs:12519 |
| key release (note-off) | | keyUpHandler | ft2_keyboard.c:80-110 | testNoteKeysRelease, numPadPlusPressed | implemented | ft2-gui/src/main.rs:11251 |
| text-edit keys (home/end/arrows inside boxes) | | handleEdit | ft2_edit.c:569-642 | handleTextEditControl, frKeybHack | implemented | ft2-gui/src/main.rs:11328 |
