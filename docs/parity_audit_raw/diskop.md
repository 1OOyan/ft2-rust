# Parity audit — AREA: DISK OP (C ft2_diskop.c/ft2_mouse.c/ft2_keyboard.c vs RS ft2-gui diskop.rs + main.rs)

All C line refs read fresh this pass. Port refs are file:line in ft2-gui/src.

## Verdicts per control surface

- Screen frame + 11 pushbuttons (Save/Delete/Rename/MakeDir/Refresh/SetPath/Exit/..// //ListUp/ListDown): LIVE-OK (all rects/colors match C tables; press-commit sanctioned)
- Path bar (displayCurrPath): WRONG (fallback text differs, no clip/ellipsis; raw `..` shown after cd)
- File list rendering (dirs first, `/` prefix, single BLCKTXT color, right-aligned size): LIVE-OK core, WRONG list contents (dotfiles, per-item filters)
- Sort modes: WRONG (ext-priority missing, case-sensitive, cfg ignored)
- List click/select/release-open: PARTIAL
- List held-drag (selection follow, edge auto-scroll): MISSING
- List scrollbar (drag, half-thumb jump, clamp ≤15): LIVE-OK
- List up/down arrows: PARTIAL (no hold auto-repeat)
- Mouse wheel over diskop: WRONG (x-gates)
- Item radios (Module/Instr./Sample/Pattern/Track): PARTIAL (no per-item path/filename memory)
- Save-as radios: WRONG (labels fixed MOD/XM/WAV for every item; no filename-ext follow; no per-item mode)
- All files checkbox: LIVE-OK (geometry 70,106,58,12 + toggle+refresh)
- File: textbox: LIVE-OK geometry; deviation: cleared on every cd
- Save flow per item: PARTIAL (module/sample ext not forced, sample RAW/IFF missing, overwrite cfg ignored, no list refresh after save)
- Delete / Rename / MakeDir flows: LIVE-OK (messages verified verbatim), minor P2 edges
- Set path button: WRONG (stub; ledger DONE claim CLAIM-WRONG)
- Delete/Rename mouse modes (cursor + click action): PARTIAL (key-press revert missing)
- Ctrl+D open / badge open / Alt+X close: P0 on first Ctrl+D
- Backspace → parent (ledger DONE claim): LIVE-OK — re-verified: C ft2_keyboard.c:582-584 `case SDLK_BACKSPACE: if (ui.diskOpShown) diskOpGoParent();` vs port main.rs:10961-10964 (gate bug filed separately below)
- Enter "activate": PORT-EXTRA (C has no disk-op Enter handler; ft2_keyboard.c has no SDLK_RETURN case in handleKeys)
- Drives row: INFO (Linux has none, matches)
- Per-item loaders (mod/xi/sample/xp/xt, 2GB + 128MB boxes, error texts): LIVE-OK (C :724-760 vs main.rs:3697-3720; messages verbatim)

## Findings

P0 | diskop open via Ctrl+D | C=ft2_keyboard.c:873 (showDiskOpScreen → read dir) | RS=main.rs:5103-5108 | evidence: C opens + reads dir; port sets `disk_op_shown=true` but never creates `disk_op_state` (state only created by badge click 12478, env FT2_DISKOP 730, test hook 9961). Draw (`if let Some(st)` 10545) skips → first Ctrl+D shows stale top-left pixels under a dead, click-swallowing disk-op zone with busy cursor; only Exit/Alt+X recovers.

P1 | file list contents | C=ft2_diskop.c:1285-1287 (skip `.name` files+dirs always), :1323-1361 (per-item ext filter: module list ft/nst/stk/xm/mod/s3m/stm/fst/digi/bem/it + .wav in WAV-save mode; instr .xi; sample iff/raw/wav/snd/smp/sam/aif/aiff/flac/ogg/mp3/brr; xp; xt) | RS=diskop.rs:158-167,186-192 | evidence: port shows dotfiles/dot-dirs (home dir fills with .cache…), module item shows only mod/xm/s3m/it (8 C extensions + .wav missing), items 1-4 apply NO filter (every file listed).

P1 | list sort | C=ft2_diskop.c:1595-1636 (dir keys 0x01/0x02, file key `EXT.FILENAME` unless cfg_SortPriority==1), :1669 `_stricmp` case-insensitive; default cfg_SortPriority=0=FILESORT_EXT (template bytes at offset 1730 = 0,0 — verified in port's own cfg_default DEFAULT_CFG) | RS=diskop.rs:170-171 (`dirs.sort(); files.sort()` byte order) | evidence: port always name-sorts, case-sensitively (all-caps entries first); extension-priority mode unreachable; the config-screen "sorting priority" radios (config.rs:1032-1033) never reach diskop (diskop.rs has no config read) and config_io.rs has no offset for it — dead control.

P1 | Set path button | C=ft2_diskop.c:2434-2449 (`inputBox(1,"Enter new directory path:")`, "Name can't be empty!", chdir fail → "Couldn't set directory path!") | RS=main.rs:3663-3671 | evidence: port reads the save-File textbox as path, no prompt, no error box, silent no-op on failure (relative names resolved against process cwd since port never chdirs). Ledger parity_gaps.md lists setpath under the wired DONE claim — CLAIM-WRONG: wired but behaviorally not C.

P1 | Save: filename extension + post-save list | C=ft2_diskop.c:670-674,689-693,940,963-967 (diskOpChangeFilenameExt(".mod/.xm/.wav/.xi/.raw/.iff/.wav/.xp/.xt") before overwrite check; list re-read after every save via diskOpReadDir) | RS=main.rs:3460 (path=cur_path.join(name) verbatim for items 0/2), 3482 (item 2 always WAV regardless of save-as), 3525/3546 (items 1/3/4 force ext — OK), 3471-3568 (no refresh after success) | evidence: typing "song" saves "song" not "song.xm"; overwrite prompt checks the wrong name; RAW/IFF sample save modes produce WAV; after a successful save the new file is absent from the list until manual Refresh (C re-reads).

P1 | Save-as group | C=ft2_diskop.c:1999-2033 (labels per item: MOD/XM/WAV, XI, RAW/IFF/WAV, XP, XT) | RS=diskop.rs:262,3223-3231 | evidence: port always draws/accepts "MOD XM WAV" for every item; single shared save_as field (C keeps moduleSaveMode and sampleSaveMode separate); switching radios does not update the File: box extension (C does via diskOpChangeFilenameExt).

P1 | cd via `..` entry / path bar | C=openDirectory chdir (:586) + getcwd into display (:1758, :1766-1810 textOutClipX 165 px, non-fits fallback "/.." + lastdir with ".." shortening loop) | RS=main.rs:3684,3691 (`st.cur_path = cur_path.join(name)` unnormalized), diskop.rs:276 (draws raw cur_path string) | evidence: clicking `..` leaves path bar showing "/a/b/.."; the Parent button then uses lexical `Path::parent` → "/a/b" (wrong dir; C would land on the parent of /a); no 162px fit check (C clips/ellipses).

P1 | mouse wheel with disk-op open | C=ft2_mouse.c:513-516 (diskop scroll only when mouse.x<=355) + :547-552 (ins/smp column scroll at x>=421 still live with diskop shown) | RS=main.rs:8040-8043 (`else if disk_op_shown` 3× list scroll for any lx), 12779-12790 (top_band_visible()==false when disk_op_shown) | evidence: port scrolls the disk list over the whole window width and blocks instrument/sample-column wheeling that C keeps alive over the visible chrome strip.

P1 | Backspace → parent gating | C=ft2_keyboard.c:118-126 (sysReqShown early-return) and :139-143 (editTextFlag early-return) | RS=main.rs:10961-10964 | evidence: port fires diskop_parent() unconditionally: Backspace with the delete-confirm okBox open, or while typing in the File:/rename boxes, pops a directory in the port; C does nothing there.

P2 | size column | C=ft2_diskop.c:1706-1725 (filesize==-1 → ">2GB"; k-branch overflow jumps to forceMB) | RS=diskop.rs:385-397 | evidence: files >2GiB print e.g. "3072M" instead of ">2GB"; 9999k<size<10MiB prints 5-digit "10000k"…"10240k" where C switches to "10M".

P2 | list press/release | C=ft2_diskop.c:1175 (press x 169..331), :1228-1231 (release requires FReq_EntrySelected!=-1 and x 169..329), :1060/:1233 (selection cleared on click — no lasting highlight) | RS=main.rs:3261,3277,3373 | evidence: port release-opens with x up to 331 and without requiring the press to have selected inside the list (press scrollbar/empty area → release over list opens the entry); highlight stays on the clicked row after sample/instr load (C clears it).

P2 | list held drag | C=ft2_diskop.c:1192-1222 (held branch: y<4 / y>168 auto-scroll 1 row; selection follows pointer) | RS=main.rs:3260-3272 (press-only) | evidence: port does neither auto-scroll nor drag-selection while the button is held over the list.

P2 | list up/down repeat | C=ft2_pushbuttons.c:403-404 (preDelay 1, delay 3 → continuous scroll while held) | RS=main.rs:3652-3662 (single step per press) | evidence: holding the arrow scrolls one row in the port.

P2 | rename ".." | C=ft2_diskop.c:1121 (`isDir || strcmp(name,"..")` → ".." dir passes and is renamable) | RS=main.rs:3341-3342 (`if !is_parent` blocks both delete AND rename of "..") | evidence: port silently ignores rename clicks on ".."; C opens the inputBox.

P2 | delete/overwrite prompts | C=ft2_diskop.c:1090 trimEntryName on the name inside "Delete directory/file ...?" and createFileOverwriteText (same trim) | RS=main.rs:3346-3348,3463 | evidence: port embeds the full untrimmed name — long names render differently in the box.

P2 | overwrite warning setting | C=ft2_diskop.c:1041 `diskOpSave(config.cfg_OverwriteWarning ...)` | RS=main.rs:3462 (unconditional `path.exists()` prompt; file_warn toggle never consulted in save path) | evidence: user who unchecked "Dir. overwrite warning" still gets prompted.

P2 | delete/rename mouse-mode revert | C=ft2_keyboard.c:112-115 (ANY keydown reverts mouse.mode to NORMAL) | RS=main.rs:3377 (reset only on list click), 3601 (zeroed only when screen closed) | evidence: arm Delete, press a key, click a file: C opens it, port deletes it.

P2 | File: box on cd | C=openDirectory keeps FReq_FileName | RS=main.rs:3693 (`st.filename.clear()`) | evidence: port erases a typed save-name whenever you enter a directory.

P2 | unreadable directory open | C=ft2_diskop.c:583/588 okBox "Couldn't open directory! No permission or in use?" on chdir failure (stays in current dir) | RS=main.rs:3689-3694 | evidence: port navigates in anyway (no error box), list shows only "..".

P2 | per-item remembered paths/names | C=ft2_diskop.c:82,2074-2130 (separate cur path + filename per item, chdir on switch) | RS=main.rs:3212-3222 (item switch = refresh only, one shared path/filename) | evidence: switching Module↔Sample keeps one shared dir/name instead of each item's remembered one.

P2 | Refresh scroll | C=ft2_diskop.c:1906 (`FReq_DirPos = 0` at top of every read) | RS=diskop.rs:180-182 (dir_pos kept, only clamped) | evidence: after Refresh/Parent/item switch C jumps to the list top, port preserves scroll.

P2 | Enter key | C: no disk-op Enter handler (ft2_keyboard.c:711-723 plain RETURN → nothing) | RS=main.rs:3309-3311 (`Enter → diskop_activate`) | evidence: port re-activates the stale highlighted entry on Enter, firing a second load; also runs while egui still routes the key (can double-fire with box commit).

INFO | single-click open (press-select/release-open model), press-commit buttons, no drive buttons, `..`-entry manual insert, cp850 `?`-stripping on rename prefill — sanctioned/permanent.

## Counts

P0: 1 · P1: 8 · P2: 12 · INFO: 4 surfaces noted

Worst 3:
1. P0 Ctrl+D opens a dead disk-op panel on first use (no state created).
2. P1 Save cluster — filename ext never forced for module/sample items, RAW/IFF modes ignored, overwrite prompt ignores cfg, list not refreshed after save.
3. P1 List content/sort — dotfiles listed, per-item extension filters missing beyond item 0, extension-priority default sort absent (config radio dead).

Ledger contact: parity_gaps.md "Backspace on disk-op list to parent" DONE claim re-verified TRUE (C ft2_keyboard.c:582-584 ↔ main.rs:10961); "wired: … setpath" DONE claim CLAIM-WRONG (see P1 above).
