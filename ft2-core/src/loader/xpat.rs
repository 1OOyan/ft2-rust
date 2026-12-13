//! C loadPattern / loadTrack (ft2_pattern_ed.c:1301/1177): the .xp and .xt
//! editor dump files - a u16 version + u16 numRows header over raw 5-byte
//! note cells, with C's sanitize pass ("FT2 doesn't do this!").

use crate::data::PatternNote;

fn header(bytes: &[u8]) -> Result<usize, &'static str> {
    if bytes.len() < 4 {
        return Err("General I/O error during loading! Is the file in use?");
    }
    let version = u16::from_le_bytes([bytes[0], bytes[1]]);
    if version != 1 {
        return Err("Incompatible format version!");
    }
    let mut rows = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
    if rows > 256 {
        rows = 256;
    }
    Ok(rows)
}

/// C loadPattern: all 32 channels, numRows * TRACK_WIDTH bytes
pub fn load_pattern_file(bytes: &[u8]) -> Result<(usize, Vec<PatternNote>), &'static str> {
    let rows = header(bytes)?;
    if bytes.len() < 4 + rows * 160 {
        return Err("General I/O error during loading! Is the file in use?");
    }
    let mut notes = Vec::with_capacity(rows * 32);
    for i in 0..rows * 32 {
        let o = 4 + i * 5;
        let mut n = PatternNote {
            note: bytes[o],
            instr: bytes[o + 1],
            vol: bytes[o + 2],
            efx: bytes[o + 3],
            efx_data: bytes[o + 4],
        };
        if n.note > 97 {
            n.note = 0;
        }
        if n.instr > 128 {
            n.instr = 128;
        }
        if n.efx > 35 {
            n.efx = 0;
            n.efx_data = 0;
        }
        notes.push(n);
    }
    Ok((rows, notes))
}

/// C loadTrack: the cursor channel column only
pub fn load_track_file(bytes: &[u8]) -> Result<(usize, Vec<PatternNote>), &'static str> {
    let rows = header(bytes)?;
    if bytes.len() < 4 + rows * 5 {
        return Err("General I/O error during loading! Is the file in use?");
    }
    let mut notes = Vec::with_capacity(rows);
    for r in 0..rows {
        let o = 4 + r * 5;
        let mut n = PatternNote {
            note: bytes[o],
            instr: bytes[o + 1],
            vol: bytes[o + 2],
            efx: bytes[o + 3],
            efx_data: bytes[o + 4],
        };
        if n.note > 97 {
            n.note = 0;
        }
        if n.instr > 128 {
            n.instr = 0;
        }
        if n.efx > 35 {
            n.efx = 0;
            n.efx_data = 0;
        }
        notes.push(n);
    }
    Ok((rows, notes))
}
