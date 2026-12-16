//! Disk Op screen (file browser) pixel port of ft2-clone's ft2_diskop.c
//! drawDiskOpScreen / diskOp_DrawDirectory / diskOp_DrawFilelist.
//!
//! Screen region: 632x173 (frameworks end at y=173, x=356); the rest of the
//! main screen stays visible underneath, exactly like C (showDiskOpScreen
//! only draws over its own area).

use crate::framework::{draw_framework, draw_push_button, draw_scrollbar_v, PushButton};
use crate::gfxdata::{CHECKBOX_GFX_H, CHECKBOX_GFX_PIXELS, CHECKBOX_GFX_W, RADIOBUTTON_GFX_H, RADIOBUTTON_GFX_PIXELS, RADIOBUTTON_GFX_W};
use crate::video::{text_width, Font, Video, PAL_BCKGRND, PAL_BLCKTXT, PAL_DESKTOP, PAL_FORGRND, PAL_PATTEXT};

pub const ENTRY_NUM: usize = 15; // C DISKOP_ENTRY_NUM
const ROW_H: usize = 11; // C FONT1_CHAR_H + 1
const FILENAME_TEXT_X: usize = 170;
const FILESIZE_TEXT_X: usize = 295;

pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub size: i64,
}

pub struct DiskOpState {
    pub cur_path: std::path::PathBuf,
    pub entries: Vec<Entry>,
    pub dir_pos: i32,
    pub selected: i32, // index into entries, -1 = none
    /// C FReq_Item: 0 module, 1 instr, 2 sample, 3 pattern, 4 track
    pub item: u8,
    /// C FReq_FileFormat per item: 0 mod/raw, 1 xm, 2 wav
    pub save_as: u8,
    /// C config.sortPriority: 0 = EXT.FILENAME, 1 = FILENAME
    pub sort: u8,
    pub show_all: bool,
    pub filename: String,
    /// rect of the held button (C pushbutton pressed state)
    pub held: Option<[u16; 4]>,
}

const B_SAVE: PushButton = PushButton {
    x: 70,
    y: 2,
    w: 58,
    h: 16,
    cap1: "Save",
    cap2: None,
};
const B_DELETE: PushButton = PushButton {
    x: 70,
    y: 19,
    w: 58,
    h: 16,
    cap1: "Delete",
    cap2: None,
};
const B_RENAME: PushButton = PushButton {
    x: 70,
    y: 36,
    w: 58,
    h: 16,
    cap1: "Rename",
    cap2: None,
};
const B_MAKEDIR: PushButton = PushButton {
    x: 70,
    y: 53,
    w: 58,
    h: 16,
    cap1: "Make dir.",
    cap2: None,
};
const B_REFRESH: PushButton = PushButton {
    x: 70,
    y: 70,
    w: 58,
    h: 16,
    cap1: "Refresh",
    cap2: None,
};
const B_SETPATH: PushButton = PushButton {
    x: 70,
    y: 87,
    w: 58,
    h: 16,
    cap1: "Set path",
    cap2: None,
};
const B_EXIT: PushButton = PushButton {
    x: 70,
    y: 121,
    w: 58,
    h: 19,
    cap1: "Exit",
    cap2: None,
};
const B_PARENT: PushButton = PushButton {
    x: 134,
    y: 2,
    w: 31,
    h: 13,
    cap1: "../",
    cap2: None,
};
const B_ROOT: PushButton = PushButton {
    x: 134,
    y: 16,
    w: 31,
    h: 12,
    cap1: "/",
    cap2: None,
};
const B_LIST_UP: PushButton = PushButton {
    x: 335,
    y: 2,
    w: 18,
    h: 13,
    cap1: "\x01",
    cap2: None,
};
const B_LIST_DOWN: PushButton = PushButton {
    x: 335,
    y: 158,
    w: 18,
    h: 13,
    cap1: "\x02",
    cap2: None,
};

impl DiskOpState {
    pub fn new(path: std::path::PathBuf) -> Self {
        let mut s = Self {
            cur_path: path,
            entries: Vec::new(),
            dir_pos: 0,
            selected: -1,
            item: 0,
            save_as: 1,
            sort: 0,
            show_all: false,
            filename: String::new(),
            held: None,
        };
        s.refresh();
        s
    }

    /// C diskOp_ReadDirectoryThread: the buffer always starts with a ".."
    /// entry, then the directory contents; filtered like C unless "All
    /// files" is checked.
    pub fn refresh(&mut self) {
        let mut list: Vec<Entry> = Vec::new();
        if self.cur_path.parent().is_some() {
            list.push(Entry {
                name: "..".into(),
                is_dir: true,
                size: 0,
            });
        }
        let mut dirs: Vec<String> = Vec::new();
        let mut files: Vec<(String, i64)> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.cur_path) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                // C's reader thread skips every dot entry
                if name.starts_with('.') {
                    continue;
                }
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                let size = if is_dir { 0 } else { e.metadata().map(|m| m.len() as i64).unwrap_or(0) };
                if is_dir {
                    dirs.push(name);
                } else if self.show_all || Self::keeps(&name, self.item, self.save_as) {
                    files.push((name, size));
                }
            }
        }
        // C diskOp sort: case-insensitive, dirs first; files key by
        // EXT.FILENAME unless sort priority is by filename (:1595-1669)
        let sort = self.sort;
        let fkey = |n: &str| -> String {
            let lower = n.to_lowercase();
            if sort == 0 {
                match n.rfind('.') {
                    Some(i) if i > 0 => format!("{}.{}", &lower[i + 1..], lower),
                    _ => format!(".{lower}"),
                }
            } else {
                lower
            }
        };
        dirs.sort_by_key(|n| n.to_lowercase());
        files.sort_by_key(|(n, _)| fkey(n));
        for d in dirs {
            list.push(Entry { name: d, is_dir: true, size: 0 });
        }
        for (name, size) in files {
            list.push(Entry { name, is_dir: false, size });
        }
        self.entries = list;
        self.selected = -1;
        // C FReq_DirPos = 0 at the top of every read
        self.dir_pos = 0;
    }

    /// C diskOpChangeFilenameExt
    pub fn change_filename_ext(name: &mut String, ext: &str) {
        if name.is_empty() {
            return;
        }
        if let Some(i) = name.rfind('.') {
            name.truncate(i);
        }
        name.push('.');
        name.push_str(ext);
    }

    /// The extension a save-as radio writes for (item, format)
    pub fn save_ext(item: u8, save_as: u8) -> &'static str {
        match (item, save_as) {
            (0, 1) => "xm",
            (0, 2) => "wav",
            (0, _) => "mod",
            (1, _) => "xi",
            (2, 0) => "raw",
            (2, 1) => "iff",
            (2, _) => "wav",
            (3, _) => "xp",
            _ => "xt",
        }
    }

    /// How many save-as radios an item shows (C drawSaveAsElements)
    pub fn saveas_count(item: u8) -> usize {
        [3usize, 1, 3, 1, 1][item as usize]
    }

    /// C per-item extension filter (module item: FT2 module formats).
    fn keeps(name: &str, item: u8, save_as: u8) -> bool {
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        // C supportedModExtensions / supportedSmpExtensions + the per-item
        // filters in ft2_diskop.c:1321-1360
        match item {
            0 => {
                matches!(
                    ext.as_str(),
                    "xm" | "ft" | "nst" | "stk" | "mod" | "s3m" | "stm" | "fst" | "digi" | "bem" | "it"
                ) || (save_as == 2 && ext == "wav")
            }
            1 => ext == "xi",
            2 => matches!(
                ext.as_str(),
                "iff" | "raw" | "wav" | "snd" | "smp" | "sam" | "aif" | "pat" | "aiff" | "flac" | "ogg"
                    | "mp3" | "brr"
            ),
            3 => ext == "xp",
            4 => ext == "xt",
            _ => true,
        }
    }

    pub fn ensure_visible(&mut self) {
        if self.selected < 0 {
            return;
        }
        let sel = self.selected as usize;
        if self.dir_pos as usize > sel {
            self.dir_pos = sel as i32;
        } else if sel + 1 >= self.dir_pos as usize + ENTRY_NUM {
            self.dir_pos = sel as i32 - (ENTRY_NUM as i32 - 1);
        }
    }
}

/// C drawDiskOpScreen + diskOp_DrawDirectory + diskOp_DrawFilelist.
pub fn draw_diskop(v: &mut Video, st: &DiskOpState, filename_offs: usize, filename_mark: Option<(usize, usize)>, cc: &mut Option<usize>) {
    draw_framework(v, 0, 0, 67, 86, true);
    draw_framework(v, 67, 0, 64, 142, true);
    draw_framework(v, 131, 0, 37, 142, true);
    draw_framework(v, 0, 86, 67, 56, true);
    draw_framework(v, 0, 142, 168, 31, true);
    draw_framework(v, 168, 0, 164, 3, true);
    draw_framework(v, 168, 170, 164, 3, true);
    draw_framework(v, 332, 0, 24, 173, true);
    draw_framework(v, 30, 157, 136, 14, false);

    v.fill_rect(168, 2, 164, 168, PAL_BCKGRND);

    let held = st.held;
    let hb = |r: Option<[u16; 4]>, b: &PushButton| -> bool {
        match r {
            Some([x, y, w, h]) => x == b.x && y == b.y && w == b.w && h == b.h,
            None => false,
        }
    };
    for b in [
        &B_SAVE,
        &B_DELETE,
        &B_RENAME,
        &B_MAKEDIR,
        &B_REFRESH,
        &B_SETPATH,
        &B_EXIT,
        &B_PARENT,
        &B_ROOT,
        &B_LIST_UP,
        &B_LIST_DOWN,
    ] {
        draw_push_button(v, b, hb(held, b));
    }

    // checkbox + label (C showCheckBox(CB_DISKOP_SHOW_ALL) + textOutShadow)
    blit_checkbox(v, st.show_all);
    v.text_out_shadow(Font::Font1, 85, 108, PAL_FORGRND, PAL_DESKTOP, "All files");

    // scrollbar (C SB_DISKOP_LIST at 335,15,18,143 dynamic)
    draw_scrollbar_v(v, 335, 15, 18, 143, ENTRY_NUM as u32, st.entries.len() as u32, st.dir_pos.max(0) as u32);

    // item selector
    v.text_out_shadow(Font::Font1, 5, 3, PAL_FORGRND, PAL_DESKTOP, "Item:");
    let items = ["Module", "Instr.", "Sample", "Pattern", "Track"];
    let iy = [16, 30, 44, 58, 72];
    for (i, label) in items.iter().enumerate() {
        blit_radio(v, 4, iy[i], st.item as usize == i);
        v.text_out_shadow(Font::Font1, 19, iy[i] + 1, PAL_FORGRND, PAL_DESKTOP, label);
    }

    // file format
    v.text_out_shadow(Font::Font1, 5, 89, PAL_FORGRND, PAL_DESKTOP, "Save as:");
    let fy = [100, 114, 128];
    let formats: &[&str] = match st.item {
        1 => &["XI", "", ""],
        2 => &["RAW", "IFF", "WAV"],
        3 => &["XP", "", ""],
        4 => &["XT", "", ""],
        _ => &["MOD", "XM", "WAV"],
    };
    for (i, label) in formats.iter().enumerate() {
        if label.is_empty() {
            continue;
        }
        blit_radio(v, 4, fy[i], st.save_as as usize == i);
        v.text_out_shadow(Font::Font1, 19, fy[i] + 1, PAL_FORGRND, PAL_DESKTOP, label);
    }

    // filename textbox + label
    v.text_out_shadow(Font::Font1, 4, 159, PAL_FORGRND, PAL_DESKTOP, "File:");
    let l = crate::box_text_scrolled(v, 33, 159, &st.filename, filename_offs, 130, PAL_FORGRND, 12, filename_mark);
    *cc = Some(l);

    // current path (C displayCurrPath)
    v.fill_rect(4, 145, 162, 10, PAL_DESKTOP);
    let path = st.cur_path.to_string_lossy().into_owned();
    if crate::video::text_width(Font::Font1, &path) <= 162 {
        v.text_out(Font::Font1, 4, 145, PAL_FORGRND, &path);
    } else {
        // tail: ".." + last segment (C's non-Windows fallback)
        let tail = format!("..{}", st.cur_path.file_name().map(|f| format!("/{}", f.to_string_lossy())).unwrap_or_default());
        v.text_out(Font::Font1, 4, 145, PAL_FORGRND, &tail);
    }

    // file list (C diskOp_DrawFilelist)
    v.fill_rect(169, 4, 162, 164, PAL_BCKGRND);
    if !st.entries.is_empty() {
        if st.selected >= 0 {
            let rel = st.selected - st.dir_pos;
            if rel >= 0 && rel < ENTRY_NUM as i32 {
                v.fill_rect(169, 4 + rel as usize * ROW_H, 162, 10, PAL_PATTEXT);
            }
        }
        for i in 0..ENTRY_NUM {
            let idx = st.dir_pos as usize + i;
            if idx >= st.entries.len() {
                break;
            }
            let e = &st.entries[idx];
            let y = 4 + i * ROW_H;
            let name = trim_entry_name(&e.name, e.is_dir);
            if e.is_dir {
                v.char_out(Font::Font1, FILENAME_TEXT_X, y, PAL_BLCKTXT, b'/');
                v.text_out(Font::Font1, FILENAME_TEXT_X + 8, y, PAL_BLCKTXT, &name);
            } else {
                v.text_out(Font::Font1, FILENAME_TEXT_X, y, PAL_BLCKTXT, &name);
                filesize_text(v, FILESIZE_TEXT_X, y, e.size);
            }
        }
    }
}

/// C trimEntryName (ft2_diskop.c:811): shrink a list-entry name until it
/// fits the list column, marking the cut with C's ".." ellipsis. Dirs cap
/// at 160-8 = 152 px; files cap at FILESIZE_TEXT_X-FILENAME_TEXT_X = 125 px,
/// and a file with a short extension keeps it behind a ".. " marker
/// ("testtestte... .xm"). Byte-wise like C's cp850 strings.
fn trim_entry_name(name: &str, is_dir: bool) -> String {
    let mut b: Vec<u8> = name.as_bytes().to_vec();
    let mut j = b.len() as i32 - 1;
    // C getExtOffset: last '.' at an index != 0
    let ext_offset: i32 = (1..b.len()).rev().find(|&i| b[i] == b'.').map(|i| i as i32).unwrap_or(-1);
    let tw = |s: &[u8]| {
        // C textWidth stops at the NUL
        let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
        text_width(Font::Font1, &String::from_utf8_lossy(&s[..end])) as i32
    };
    if is_dir {
        while tw(&b) > 152 && j >= 2 {
            b[j as usize - 2] = b'.';
            b[j as usize - 1] = b'.';
            b[j as usize] = 0;
            j -= 1;
        }
    } else if ext_offset != -1 && (b.len() - ext_offset as usize) as i32 <= 4 {
        let ext_buf = format!(".. {}", String::from_utf8_lossy(&b[ext_offset as usize..]));
        let eb = ext_buf.as_bytes();
        while tw(&b) >= 125 && j > eb.len() as i32 {
            let start = j as usize - eb.len();
            b[start..start + eb.len()].copy_from_slice(eb);
            b[j as usize] = 0; // C's memcpy includes the terminator
            j -= 1;
        }
    } else {
        while tw(&b) >= 125 && j >= 2 {
            b[j as usize - 2] = b'.';
            b[j as usize - 1] = b'.';
            b[j as usize] = 0;
            j -= 1;
        }
    }
    // the visible string ends at the first NUL, like C's strlen
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b.truncate(end);
    String::from_utf8_lossy(&b).into_owned()
}

fn blit_radio(v: &mut Video, x: usize, y: usize, checked: bool) {
    let fh = RADIOBUTTON_GFX_H / 3; // C RADIOBUTTON_H = 11
    let frame = if checked { 1 } else { 0 };
    for py in 0..fh {
        for px in 0..RADIOBUTTON_GFX_W {
            let idx = RADIOBUTTON_GFX_PIXELS[frame * RADIOBUTTON_GFX_W * fh + py * RADIOBUTTON_GFX_W + px];
            if idx != 127 {
                v.px(x + px, y + py, idx);
            }
        }
    }
}

fn blit_checkbox(v: &mut Video, checked: bool) {
    // C: unchecked = frame 0, checked = frame 2 (offsets in W*H units)
    let frame = if checked { 2 } else { 0 };
    for py in 0..CHECKBOX_GFX_H / 8 {
        for px in 0..CHECKBOX_GFX_W {
            let idx = CHECKBOX_GFX_PIXELS[frame * CHECKBOX_GFX_W * (CHECKBOX_GFX_H / 8) + py * CHECKBOX_GFX_W + px];
            if idx != 127 {
                v.px(70 + px, 106 + py, idx);
            }
        }
    }
}

/// C printFormattedFilesize: right-aligned digits with the unit suffix.
fn filesize_text(v: &mut Video, x: usize, y: usize, size: i64) {
    // C shows '>2GB' where its stat wrapper returns -1 (ft2_diskop.c:1706)
    if size >= 2 * 1024 * 1024 * 1024 {
        v.text_out(Font::Font1, x + 7, y, PAL_BLCKTXT, ">2GB");
        return;
    }
    // the k-branch overflow jumps to MB (C's forceMB goto)
    let kb = (size + 1023) / 1024;
    let (num, suffix, min_digits): (i64, &str, usize) = if size >= 10 * 1024 * 1024 || kb >= 10000 {
        ((size + 1024 * 1024 - 1) / (1024 * 1024), "M", 4)
    } else if size >= 10 * 1024 {
        ((size + 1023) / 1024, "k", 4)
    } else {
        (size, "", 5)
    };
    let s = format!("{num}{suffix}");
    let digits = num.to_string().len();
    let x = x + min_digits.saturating_sub(digits) * 7; // FONT1_CHAR_W - 1
    v.text_out(Font::Font1, x, y, PAL_BLCKTXT, &s);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// C trimEntryName: long names shrink to the list column with C's ".."
    /// ellipsis; a short extension survives behind a ".. " marker.
    #[test]
    fn diskop_entry_names_trim_to_panel_width_per_c() {
        let long: String = "a".repeat(60);
        let t = trim_entry_name(&long, false);
        assert!(text_width(Font::Font1, &t) < 125, "{t}");
        assert!(t.ends_with(".."), "{t}");

        let xd = format!("{}.xm", "b".repeat(60));
        let t2 = trim_entry_name(&xd, false);
        assert!(text_width(Font::Font1, &t2) < 125, "{t2}");
        assert!(t2.ends_with(".xm"), "{t2}");
        assert!(t2.contains(".."), "{t2}");

        let d = trim_entry_name(&"c".repeat(60), true);
        assert!(text_width(Font::Font1, &d) <= 152, "{d}");
        assert!(d.ends_with(".."), "{d}");

        // short names pass through untouched
        assert_eq!(trim_entry_name("rotten.xm", false), "rotten.xm");
        assert_eq!(trim_entry_name("Desktop", true), "Desktop");
    }
}
