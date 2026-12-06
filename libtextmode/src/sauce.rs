//! SAUCE (Standard Architecture for Universal Comment Extensions) records.
//!
//! A SAUCE record is the final 128 bytes of a file, optionally preceded by a
//! comment block (`COMNT` + 64-byte lines) and a `SUB` (0x1A) end-of-file marker.
//! Spec: <http://www.acid.org/info/sauce/sauce.htm>

use crate::document::Document;

pub const RECORD_SIZE: usize = 128;
const COMMENT_ID: &[u8] = b"COMNT";
const COMMENT_LINE: usize = 64;
const SUB: u8 = 0x1A;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataType {
    None,
    Character,
    Bitmap,
    Vector,
    Audio,
    BinaryText,
    XBin,
    Archive,
    Executable,
    Other(u8),
}

impl DataType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::None,
            1 => Self::Character,
            2 => Self::Bitmap,
            3 => Self::Vector,
            4 => Self::Audio,
            5 => Self::BinaryText,
            6 => Self::XBin,
            7 => Self::Archive,
            8 => Self::Executable,
            n => Self::Other(n),
        }
    }

    pub fn to_u8(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Character => 1,
            Self::Bitmap => 2,
            Self::Vector => 3,
            Self::Audio => 4,
            Self::BinaryText => 5,
            Self::XBin => 6,
            Self::Archive => 7,
            Self::Executable => 8,
            Self::Other(n) => n,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sauce {
    pub title: String,
    pub author: String,
    pub group: String,
    /// `CCYYMMDD`
    pub date: String,
    /// Size of the file data excluding SUB, comments and the SAUCE record.
    pub file_size: u32,
    pub data_type: DataType,
    pub file_type: u8,
    pub t_info1: u16,
    pub t_info2: u16,
    pub t_info3: u16,
    pub t_info4: u16,
    pub flags: u8,
    pub font_name: String,
    pub comments: Vec<String>,
}

impl Sauce {
    /// Canvas width in cells. BinaryText stores half the width in the file type byte.
    pub fn columns(&self) -> u32 {
        match self.data_type {
            DataType::BinaryText => u32::from(self.file_type) * 2,
            _ => u32::from(self.t_info1),
        }
    }

    /// Canvas height in cells, when the record carries one.
    pub fn rows(&self) -> Option<u32> {
        match self.data_type {
            DataType::BinaryText => None, // derive from file size: size / columns / 2
            _ => Some(u32::from(self.t_info2)),
        }
    }

    pub fn ice_colors(&self) -> bool {
        self.flags & 0x01 != 0
    }

    /// ANSiFlags letter-spacing: bit 2 set means the 9 pixel font. (The spec has two bits,
    /// `01` = 8 px and `10` = 9 px; like the legacy JS reader this only looks at bit 2.)
    pub fn use_9px_font(&self) -> bool {
        self.flags & 0b100 != 0
    }
}

fn text_field(bytes: &[u8]) -> String {
    // Fields are space/NUL padded CP437; treat as lossy text and trim padding.
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end])
        .trim_end()
        .to_string()
}

fn u16_le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

/// Read a SAUCE record from the end of `data`. Returns `None` if there isn't a valid one.
/// Strict: the record must be exactly the last 128 bytes (per the spec).
pub fn read(data: &[u8]) -> Option<Sauce> {
    if data.len() < RECORD_SIZE {
        return None;
    }
    let rec = &data[data.len() - RECORD_SIZE..];
    if &rec[0..5] != b"SAUCE" || &rec[5..7] != b"00" {
        return None;
    }
    let mut file_size = u32::from_le_bytes([rec[90], rec[91], rec[92], rec[93]]);
    if file_size == 0 {
        // Spec: zero means "the whole file before the record"; the legacy JS code got this wrong.
        file_size = (data.len() - RECORD_SIZE) as u32;
    }
    let comment_lines = usize::from(rec[104]);
    let mut comments = Vec::new();
    if comment_lines > 0 {
        let block = comment_lines * COMMENT_LINE + COMMENT_ID.len();
        let before = data.len() - RECORD_SIZE;
        if before >= block && &data[before - block..before - block + 5] == COMMENT_ID {
            let lines = &data[before - block + 5..before];
            for line in lines.chunks(COMMENT_LINE) {
                comments.push(text_field(line).trim_start().to_string());
            }
        }
    }
    Some(Sauce {
        title: text_field(&rec[7..42]),
        author: text_field(&rec[42..62]),
        group: text_field(&rec[62..82]),
        date: text_field(&rec[82..90]),
        file_size,
        data_type: DataType::from_u8(rec[94]),
        file_type: rec[95],
        t_info1: u16_le(rec, 96),
        t_info2: u16_le(rec, 98),
        t_info3: u16_le(rec, 100),
        t_info4: u16_le(rec, 102),
        flags: rec[105],
        font_name: text_field(&rec[106..128]),
        comments,
    })
}

fn put_padded(out: &mut [u8], text: &str) {
    out.fill(b' ');
    let bytes = text.as_bytes();
    let n = bytes.len().min(out.len());
    out[..n].copy_from_slice(&bytes[..n]);
}

/// Build the trailing bytes for a file: `SUB`, optional comment block, then the 128-byte record.
/// Append the result to the file data.
pub fn write(s: &Sauce) -> Vec<u8> {
    let comments: Vec<&String> = s.comments.iter().filter(|c| !c.trim().is_empty()).collect();
    let mut out = Vec::with_capacity(1 + 5 + comments.len() * COMMENT_LINE + RECORD_SIZE);
    out.push(SUB);
    if !comments.is_empty() {
        out.extend_from_slice(COMMENT_ID);
        for c in &comments {
            let mut line = [b' '; COMMENT_LINE];
            put_padded(&mut line, c);
            out.extend_from_slice(&line);
        }
    }
    let mut rec = [0u8; RECORD_SIZE];
    rec[0..7].copy_from_slice(b"SAUCE00");
    put_padded(&mut rec[7..42], &s.title);
    put_padded(&mut rec[42..62], &s.author);
    put_padded(&mut rec[62..82], &s.group);
    put_padded(&mut rec[82..90], &s.date);
    rec[90..94].copy_from_slice(&s.file_size.to_le_bytes());
    rec[94] = s.data_type.to_u8();
    rec[95] = s.file_type;
    rec[96..98].copy_from_slice(&s.t_info1.to_le_bytes());
    rec[98..100].copy_from_slice(&s.t_info2.to_le_bytes());
    rec[100..102].copy_from_slice(&s.t_info3.to_le_bytes());
    rec[102..104].copy_from_slice(&s.t_info4.to_le_bytes());
    rec[104] = comments.len().min(255) as u8;
    rec[105] = s.flags;
    // Font name is NUL padded, not space padded.
    let font = s.font_name.as_bytes();
    let n = font.len().min(22);
    rec[106..106 + n].copy_from_slice(&font[..n]);
    out.extend_from_slice(&rec);
    out
}

/// Split free-text comments into SAUCE comment lines: each paragraph is cut into 64 character
/// chunks and every chunk is trimmed, as the legacy writer does.
pub(crate) fn comment_lines(comments: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in comments.split('\n') {
        let chars: Vec<char> = paragraph.chars().collect();
        let mut chunk_index = 0;
        loop {
            let chunk: String = chars.iter().skip(chunk_index * 64).take(64).collect();
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                break;
            }
            lines.push(trimmed.to_string());
            chunk_index += 1;
        }
    }
    lines
}

/// Which flavour of file a SAUCE record describes; each stores the canvas size differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RecordKind {
    Ansi,
    Bin,
    XBin,
}

/// Append the SUB / comment block / SAUCE record that the legacy writers produce.
pub(crate) fn append_record(
    doc: &Document,
    bytes: Vec<u8>,
    kind: RecordKind,
    date: &str,
) -> Vec<u8> {
    let mut flags = 0u8;
    if kind != RecordKind::XBin {
        if doc.ice_colors {
            flags |= 1;
        }
        flags += if doc.use_9px_font { 1 << 2 } else { 1 << 1 };
        flags += 1 << 4;
    }
    let (data_type, file_type, t_info1, t_info2) = match kind {
        RecordKind::Ansi => (DataType::Character, 1, doc.columns as u16, doc.rows as u16),
        RecordKind::Bin => (DataType::BinaryText, (doc.columns / 2) as u8, 0, 0),
        RecordKind::XBin => (DataType::XBin, 0, doc.columns as u16, doc.rows as u16),
    };
    let record = Sauce {
        title: doc.title.clone(),
        author: doc.author.clone(),
        group: doc.group.clone(),
        date: date.to_string(),
        file_size: bytes.len() as u32,
        data_type,
        file_type,
        t_info1,
        t_info2,
        t_info3: 0,
        t_info4: 0,
        flags,
        font_name: if kind == RecordKind::XBin {
            String::new()
        } else {
            doc.font_name.clone()
        },
        comments: comment_lines(&doc.comments),
    };
    let mut file = bytes;
    file.extend(write(&record));
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Sauce {
        Sauce {
            title: "Test Art".into(),
            author: "Someone".into(),
            group: "grAvY".into(),
            date: "20261206".into(),
            file_size: 11,
            data_type: DataType::Character,
            file_type: 1, // ANSi
            t_info1: 132,
            t_info2: 40,
            t_info3: 0,
            t_info4: 0,
            flags: 0b0001_0101, // ice + 9px + aspect
            font_name: "IBM VGA".into(),
            comments: vec![],
        }
    }

    #[test]
    fn round_trip_without_comments() {
        let mut file = b"hello world".to_vec();
        file.extend(write(&sample()));
        assert_eq!(file[11], SUB);
        assert_eq!(file.len(), 11 + 1 + RECORD_SIZE);
        assert_eq!(read(&file), Some(sample()));
    }

    #[test]
    fn round_trip_with_comments() {
        let mut s = sample();
        s.comments = vec!["first line".into(), "second line".into()];
        let mut file = b"hello world".to_vec();
        file.extend(write(&s));
        assert_eq!(read(&file), Some(s));
    }

    #[test]
    fn columns_and_rows() {
        let s = sample();
        assert_eq!(s.columns(), 132);
        assert_eq!(s.rows(), Some(40));
        assert!(s.ice_colors());
        assert!(s.use_9px_font());
    }

    #[test]
    fn binary_text_columns_come_from_file_type() {
        let mut s = sample();
        s.data_type = DataType::BinaryText;
        s.file_type = 40; // half width
        assert_eq!(s.columns(), 80);
        assert_eq!(s.rows(), None);
    }

    #[test]
    fn missing_or_short_record_is_none() {
        assert_eq!(read(b""), None);
        assert_eq!(read(&[0u8; 127]), None);
        assert_eq!(read(&[b'x'; 300]), None);
    }

    #[test]
    fn trailing_bytes_after_record_are_not_sauce() {
        // Spec: the record is the LAST 128 bytes. Two stray bytes (e.g. CRLF) hide it.
        let mut file = b"data".to_vec();
        file.extend(write(&sample()));
        file.extend_from_slice(b"\r\n");
        assert_eq!(read(&file), None);
    }

    #[test]
    fn zero_file_size_means_everything_before_the_record() {
        let mut s = sample();
        s.file_size = 0;
        let mut file = vec![b'x'; 50];
        file.extend(write(&s));
        // 50 data bytes + 1 SUB byte precede the 128-byte record.
        assert_eq!(read(&file).unwrap().file_size, 51);
    }

    #[test]
    fn long_text_is_truncated_not_overflowed() {
        let mut s = sample();
        s.title = "T".repeat(100);
        let mut file = Vec::new();
        file.extend(write(&s));
        assert_eq!(read(&file).unwrap().title.len(), 35);
    }
}
