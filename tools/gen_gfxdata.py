#!/usr/bin/env python3
"""Generate ft2-gui/src/gfxdata.rs from ft2-clone's gfx data.

Decodes the 4-bit RLE BMP fonts (ft2-clone src/gfxdata/ft2_bmp_fonts.c,
mirroring ft2-clone's loadBMPTo1Bit in src/ft2_bmp.c) into plain pixel
arrays, and transcribes the font advance-width tables and the default
FT2 palette (palTable[0]) from src/ft2_tables.c.

Run: python3 tools/gen_gfxdata.py <ft2-clone-src-dir>
"""
import os
import re
import sys

def parse_array(src: str, name: str) -> bytes:
    m = re.search(r"const uint8_t " + name + r"\[\d+\]\s*=[^{]*\{(.*?)\};", src, re.S)
    if not m:
        raise SystemExit(f"array {name} not found")
    body = m.group(1)
    body = re.sub(r"//[^\n]*", "", body)
    return bytes(int(x, 16) for x in re.findall(r"0x[0-9A-Fa-f]{2}", body))

def decode_rle4(data: bytes):
    """Mirror of ft2-clone loadBMPTo1Bit (4-bit RLE only)."""
    bf_off_bits = int.from_bytes(data[10:14], "little")
    w = int.from_bytes(data[18:22], "little", signed=True)
    h = int.from_bytes(data[22:26], "little", signed=True)
    bitcount = int.from_bytes(data[28:30], "little")
    comp = int.from_bytes(data[30:34], "little")
    clr_used = int.from_bytes(data[46:50], "little")
    assert comp == 2, "expected RLE4"  // COMP_RLE4 == 2 in ft2_bmp.c
    pal_entries = clr_used if clr_used else (1 << bitcount)
    assert pal_entries <= 16
    pal = []
    p = 0x36
    for _ in range(pal_entries):
        b = data[p]; g = data[p + 1]; r = data[p + 2]
        p += 4
        pal.append(1 if (r + g + b) != 0 else 0)

    out = [pal[0]] * (w * h)
    src = bf_off_bits
    x = 0
    y = h - 1
    while True:
        byte = data[src]; src += 1
        if byte == 0:
            byte = data[src]; src += 1
            if byte == 0:          # end of line
                x = 0; y -= 1
            elif byte == 1:        # end of bitmap
                break
            elif byte == 2:        # delta
                dx = data[src]; src += 1
                dy = data[src]; src += 1
                x += dx; y -= dy
            else:                  # absolute mode
                ln = byte >> 1
                base = y * w
                for _ in range(ln):
                    pi = data[src]; src += 1
                    out[base + x] = pal[pi >> 4]; x += 1
                    if x < w:
                        out[base + x] = pal[pi & 0xF]; x += 1
                if ((byte + 1) >> 1) & 1:
                    src += 1
        else:                      # delta mode
            pi = data[src]; src += 1
            c1 = pal[pi >> 4]
            c2 = pal[pi & 0xF]
            ln = byte >> 1
            base = y * w
            for _ in range(ln):
                out[base + x] = c1; x += 1
                if x < w:
                    out[base + x] = c2; x += 1
    return w, h, out

# bmpCustomPalette LUT from ft2-clone src/ft2_bmp.c (getFT2PalNrFromPixel)
BMP_CUSTOM_PALETTE = [
    0x000000, 0x5397FF, 0x000067, 0x4BFFFF, 0xAB7787,
    0xFFFFFF, 0x7F7F7F, 0xABCDEF, 0x733747, 0xF7CBDB,
    0x434343, 0xD3D3D3, 0xFFFF00, 0xC0FFEE, 0xC0FFEE,
    0xC0FFEE, 0xFF0000,
]

def decode_rle8_32(src: bytes):
    """Mirror of ft2-clone loadBMPTo32Bit for 8-bit RLE8 BMPs: palette from
    0x36 as BGRA, pre-fill with pal[0], runs/absolute writes are linear
    (no line wrap) with delta = (x += dx, y -= dy)."""
    bf_off_bits = int.from_bytes(src[10:14], "little")
    w = int.from_bytes(src[18:22], "little", signed=True)
    h = int.from_bytes(src[22:26], "little", signed=True)
    comp = int.from_bytes(src[30:34], "little")
    clr_used = int.from_bytes(src[46:50], "little")
    assert comp in (0, 1)
    pal_entries = clr_used if clr_used else 256
    pal = []
    p = 0x36
    for _ in range(pal_entries):
        b = src[p]; g = src[p + 1]; r = src[p + 2]
        p += 4
        pal.append((r << 16) | (g << 8) | b)
    while len(pal) < 256:
        pal.append(0)
    out = [pal[0]] * (w * h)
    src_i = bf_off_bits
    x = 0
    y = h - 1
    while True:
        byte = src[src_i]; src_i += 1
        if byte == 0:
            byte = src[src_i]; src_i += 1
            if byte == 0:
                x = 0; y -= 1
            elif byte == 1:
                break
            elif byte == 2:
                x += src[src_i]; src_i += 1
                y -= src[src_i]; src_i += 1
            else:
                pos = y * w + x
                for _ in range(byte):
                    if 0 <= pos < w * h:
                        out[pos] = pal[src[src_i]]
                    src_i += 1
                    pos += 1
                if byte & 1:
                    src_i += 1
                x += byte
        else:
            idx = src[src_i]; src_i += 1
            color = pal[idx]
            pos = y * w + x
            for _ in range(byte):
                if 0 <= pos < w * h:
                    out[pos] = color
                pos += 1
            x += byte
    return w, h, out


def decode_rle4_pal(src: bytes):
    """Mirror of ft2-clone loadBMPTo4BitPal: pixels become FT2 palette
    indices via the bmpCustomPalette LUT (PAL_TRANSPR=127 on no match)."""
    bf_off_bits = int.from_bytes(src[10:14], "little")
    w = int.from_bytes(src[18:22], "little", signed=True)
    h = int.from_bytes(src[22:26], "little", signed=True)
    bitcount = int.from_bytes(src[28:30], "little")
    comp = int.from_bytes(src[30:34], "little")
    clr_used = int.from_bytes(src[46:50], "little")
    assert comp == 2
    pal_entries = clr_used if clr_used else (1 << bitcount)
    assert pal_entries <= 16
    pal = []
    p = 0x36
    for _ in range(pal_entries):
        b = src[p]; g = src[p + 1]; r = src[p + 2]
        p += 4
        pal.append((r << 16) | (g << 8) | b)
    while len(pal) < 16:
        pal.append(0)  # C leaves these uninitialized; valid files never use them
    lut = {c: i for i, c in enumerate(BMP_CUSTOM_PALETTE)}
    out = [lut.get(pal[0], 127)] * (w * h)
    src_i = bf_off_bits
    x = 0
    y = h - 1
    while True:
        byte = src[src_i]; src_i += 1
        if byte == 0:
            byte = src[src_i]; src_i += 1
            if byte == 0:
                x = 0; y -= 1
            elif byte == 1:
                break
            elif byte == 2:
                dx = src[src_i]; src_i += 1
                dy = src[src_i]; src_i += 1
                x += dx; y -= dy
            else:
                ln = byte >> 1
                base = y * w
                for _ in range(ln):
                    pi = src[src_i]; src_i += 1
                    out[base + x] = lut.get(pal[pi >> 4], 127); x += 1
                    if x < w:
                        out[base + x] = lut.get(pal[pi & 0xF], 127); x += 1
                if ((byte + 1) >> 1) & 1:
                    src_i += 1
        else:
            pi = src[src_i]; src_i += 1
            c1 = lut.get(pal[pi >> 4], 127)
            c2 = lut.get(pal[pi & 0xF], 127)
            ln = byte >> 1
            base = y * w
            for _ in range(ln):
                out[base + x] = c1; x += 1
                if x < w:
                    out[base + x] = c2; x += 1
    return w, h, out

def parse_widths(src: str, name: str):
    m = re.search(r"const uint8_t " + name + r"\[\d+\]\s*=[^{]*\{(.*?)\};", src, re.S)
    body = re.sub(r"//[^\n]*", "", m.group(1))
    vals = [int(x) for x in re.findall(r"\d+", body)]
    assert len(vals) == 128, (name, len(vals))
    return vals

def parse_pals(src: str):
    """All 12 palettes of palTable[12][16], brace-depth split."""
    start = src.index("pal16 palTable[12][16]")
    blocks = []
    depth = 0
    cur = None
    j = start
    while j < len(src) and len(blocks) < 12:
        c = src[j]
        if c == "{":
            if depth == 1:
                cur = j + 1
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 1:
                blocks.append(src[cur:j])
        j += 1
    out = []
    for b in blocks:
        b = re.sub(r"//[^\n]*", "", b)
        triples = re.findall(r"\{(\d+),\s*(\d+),\s*(\d+)\}", b.replace("\n", " "))
        assert len(triples) == 16, len(triples)
        out.append([(int(a), int(bb), int(c)) for a, bb, c in triples])
    return out

def main():
    repo_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    src_dir = sys.argv[1] if len(sys.argv) > 1 else "../ft2-clone/src"
    fonts_src = open(f"{src_dir}/gfxdata/ft2_bmp_fonts.c").read()
    tables_src = open(f"{src_dir}/ft2_tables.c").read()

    fonts = ["font1", "font2", "font3", "font4", "font6", "font7", "font8"]
    # button sprite sheet (arrow glyphs etc.), 8px tall sprites, 90px wide
    bw, bh, bpx = decode_rle4(parse_array(fonts_src, "buttonGfxBMP"))
    lines_bg = [
        f"pub const BUTTONGFX_W: usize = {bw};",
        f"pub const BUTTONGFX_H: usize = {bh};",
        f"pub const BUTTONGFX_PIXELS: [u8; {bw * bh}] = [",
    ]
    for i in range(0, len(bpx), 32):
        lines_bg.append("    " + ",".join(str(v) for v in bpx[i:i + 32]) + ",")
    lines_bg.append("];")
    lines_bg.append("")
    dims = {}
    lines = [
        "#![allow(dead_code)] // not every font is used by every screen yet",
        "// Generated by tools/gen_gfxdata.py - do not edit by hand.",
        "// FT2 bitmap fonts decoded from ft2-clone's RLE4 BMP data",
        "// (mirrors ft2-clone's loadBMPTo1Bit), plus font advance-width",
        "// tables and the default FT2 palette (palTable[0], 6-bit VGA).",
        "",
    ]
    for f in fonts:
        w, h, px = decode_rle4(parse_array(fonts_src, f + "BMP"))
        dims[f] = (w, h)
        up = f.upper()
        lines.append(f"pub const {up}_W: usize = {w};")
        lines.append(f"pub const {up}_H: usize = {h};")
        lines.append(f"pub const {up}_PIXELS: [u8; {w * h}] = [")
        for i in range(0, len(px), 32):
            lines.append("    " + ",".join(str(v) for v in px[i:i + 32]) + ",")
        lines.append("];")
        lines.append("")

    f1w = parse_widths(tables_src, "font1Widths")
    f2w = parse_widths(tables_src, "font2Widths")
    lines.append("pub const FONT1_WIDTHS: [u8; 128] = [" + ",".join(map(str, f1w)) + "];")
    lines.append("pub const FONT2_WIDTHS: [u8; 128] = [" + ",".join(map(str, f2w)) + "];")
    lines.append("")

    # logo + badge + scope-rec sprite sheets (4-bit palette BMPs -> palette indices)
    logo_src = open(f"{src_dir}/gfxdata/ft2_bmp_logo.c").read()
    scopes_src = open(f"{src_dir}/gfxdata/ft2_bmp_scopes.c").read()
    sw, sh, spx = decode_rle4_pal(parse_array(scopes_src, "scopeRecBMP"))
    lines.append(f"pub const SCOPE_REC_W: usize = {sw};")
    lines.append(f"pub const SCOPE_REC_H: usize = {sh};")
    lines.append(f"pub const SCOPE_REC_PIXELS: [u8; {sw * sh}] = [")
    for i in range(0, len(spx), 32):
        lines.append("    " + ",".join(str(v) for v in spx[i:i + 32]) + ",")
    lines.append("];")
    lines.append("")
    mute_src = open(f"{src_dir}/gfxdata/ft2_bmp_scopes.c").read()
    mw, mh, mpx = decode_rle4_pal(parse_array(mute_src, "scopeMuteBMP"))
    lines.append(f"pub const SCOPE_MUTE_W: usize = {mw};")
    lines.append(f"pub const SCOPE_MUTE_H: usize = {mh};")
    lines.append(f"pub const SCOPE_MUTE_PIXELS: [u8; {mw * mh}] = [")
    for i in range(0, len(mpx), 32):
        lines.append("    " + ",".join(str(v) for v in mpx[i:i + 32]) + ",")
    lines.append("];")
    lines.append("/// C scopeMuteBMP_Widths/Heights/Offs (ft2_tables.c:744-761).")
    lines.append("pub const SCOPE_MUTE_WIDTHS: [u16; 16] = [")
    lines.append("    162, 111, 76, 56, 42, 35, 28, 24, 21, 21, 17, 17, 12, 12, 9, 9,")
    lines.append("];")
    lines.append("pub const SCOPE_MUTE_HEIGHTS: [u16; 16] = [")
    lines.append("    27, 27, 26, 25, 25, 25, 24, 24, 24, 24, 24, 24, 24, 24, 24, 24,")
    lines.append("];")
    lines.append("pub const SCOPE_MUTE_OFFS: [usize; 16] = [")
    offs = [0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 9, 9, 10, 10, 11, 11]
    lines.append("    " + ", ".join("0" if k == 0 else f"{k} * SCOPE_MUTE_W * 27" for k in offs) + ",")
    lines.append("];")
    lines.append("")
    # software mouse cursors (ft2_bmp_mouse.c): 13 idle blocks (3 mouse
    # modes x 4 idle shapes + text-edit), busy clock (5 frames) and busy
    # hourglass (22 frames), all 26x23 palette-indexed
    mouse_src = open(f"{src_dir}/gfxdata/ft2_bmp_mouse.c").read()
    mw, mh, mpx = decode_rle4_pal(parse_array(mouse_src, "mouseCursorsBMP"))
    lines.append(f"pub const MOUSE_CURSOR_W: usize = {mw};")
    lines.append(f"pub const MOUSE_CURSOR_H: usize = {mh // 13};")
    lines.append(f"/// 26x299 sheet: thirteen 26x23 cursor blocks.")
    lines.append(f"pub const MOUSE_CURSORS: [u8; {mw * mh}] = [")
    for i in range(0, len(mpx), 32):
        lines.append("    " + ",".join(str(v) for v in mpx[i:i + 32]) + ",")
    lines.append("];")
    kw, kh, kpx = decode_rle4_pal(parse_array(mouse_src, "mouseCursorBusyClockBMP"))
    lines.append(f"pub const MOUSE_BUSY_CLOCK: [u8; {kw * kh}] = [")
    for i in range(0, len(kpx), 32):
        lines.append("    " + ",".join(str(v) for v in kpx[i:i + 32]) + ",")
    lines.append("];")
    gw, gh, gpx = decode_rle4_pal(parse_array(mouse_src, "mouseCursorBusyGlassBMP"))
    lines.append(f"pub const MOUSE_BUSY_GLASS: [u8; {gw * gh}] = [")
    for i in range(0, len(gpx), 32):
        lines.append("    " + ",".join(str(v) for v in gpx[i:i + 32]) + ",")
    lines.append("];")
    lines.append("")
    pins_src = open(f"{src_dir}/gfxdata/ft2_bmp_looppins.c").read()
    pw, ph, ppx = decode_rle4_pal(parse_array(pins_src, "loopPinsBMP"))
    lines.append(f"pub const LOOP_PINS_W: usize = {pw};")
    lines.append(f"pub const LOOP_PINS_H: usize = {ph};")
    lines.append(f"/// 16x616 sheet: four 16x154 frames (left normal/clicked, right normal/clicked).")
    lines.append(f"pub const LOOP_PINS_PIXELS: [u8; {pw * ph}] = [")
    for i in range(0, len(ppx), 32):
        lines.append("    " + ",".join(str(v) for v in ppx[i:i + 32]) + ",")
    lines.append("];")
    lines.append("")
    for name, rust in [("ft2LogoBadgesBMP", "LOGO_BADGES"), ("ft2ByBadgesBMP", "BY_BADGES"),
                       ("nibblesStagesBMP", "NIBBLES_STAGES"),
                       ("checkboxGfxBMP", "CHECKBOX_GFX"), ("radiobuttonGfxBMP", "RADIOBUTTON_GFX"),
                       ("midiLogoBMP", "MIDI_LOGO"), ("nibblesLogoBMP", "NIBBLES_LOGO")]:
        gui_src = open(f"{src_dir}/gfxdata/ft2_bmp_gui.c").read() if "GfxBMP" in name else (
            open(f"{src_dir}/gfxdata/ft2_bmp_midi.c").read() if "midiLogo" in name else (
                open(f"{src_dir}/gfxdata/ft2_bmp_nibbles.c").read() if "nibbles" in name else logo_src))
        lw, lh, lpx = decode_rle4_pal(parse_array(gui_src, name))
        lines.append(f"pub const {rust}_W: usize = {lw};")
        lines.append(f"pub const {rust}_H: usize = {lh};")
        lines.append(f"pub const {rust}_PIXELS: [u8; {lw * lh}] = [")
        for i in range(0, len(lpx), 32):
            lines.append("    " + ",".join(str(v) for v in lpx[i:i + 32]) + ",")
        lines.append("];")
        lines.append("")
    # about-screen logo: 8-bit RLE8 BMP -> RGB888 rows (loadBMPTo32Bit mirror)
    logo32_src = open(f"{src_dir}/gfxdata/ft2_bmp_logo.c").read()
    lw32, lh32, lpix = decode_rle8_32(parse_array(logo32_src, "ft2AboutLogoBMP"))
    about_lines = [
        "// FT2 about-screen logo (541x78 RGB888), decoded from ft2-clone's",
        "// gfxdata/ft2_bmp_logo.c ft2AboutLogoBMP (8-bit RLE8 + palette, mirroring",
        "// loadBMPTo32Bit). Generated by tools/gen_gfxdata.py - do not edit.",
        "",
        f"pub const ABOUT_LOGO_W: usize = {lw32};",
        f"pub const ABOUT_LOGO_H: usize = {lh32};",
        f"pub const ABOUT_LOGO_RGB: [u8; {lw32 * lh32 * 3}] = [",
    ]
    vals = []
    for c in lpix:
        vals.append(str((c >> 16) & 0xFF))
        vals.append(str((c >> 8) & 0xFF))
        vals.append(str(c & 0xFF))
    for i in range(0, len(vals), 32):
        about_lines.append("    " + ", ".join(vals[i:i + 32]) + ",")
    about_lines.append("];")
    about_lines.append("")
    open(f"{repo_root}/ft2-gui/src/about_logo.rs", "w").write("\n".join(about_lines))
    lines.extend(lines_bg)
    for n, pal in enumerate(parse_pals(tables_src)):
        lines.append(f"/// FT2 palette {n} (palTable[{n}]), 6-bit VGA values.")
        lines.append(f"pub const PAL_TABLE{n}: [[u8; 3]; 16] = [")
        for r, g, b in pal:
            lines.append(f"    [{r}, {g}, {b}],")
        lines.append("];")
        lines.append("")
    lines.append("/// Palette index of the reference ft2-clone run (default cfg_StdPalNum).")
    lines.append("pub const DEFAULT_PAL_NUM: usize = 8;")
    lines.append("")

    out = "repo/ft2-clone-rs/ft2-gui/src/gfxdata.rs" if __name__ == "__main__" and not sys.argv[1:] else "ft2-gui/src/gfxdata.rs"
    with open(out, "w") as fh:
        fh.write("\n".join(lines) + "\n")
    print(f"wrote {out}: " + ", ".join(f"{f}={dims[f]}" for f in fonts))

if __name__ == "__main__":
    main()