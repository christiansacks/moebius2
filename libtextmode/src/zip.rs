//! A small read-only ZIP reader (stored and deflated entries, no encryption, no ZIP64), used by
//! the file picker to browse `.zip` files and 16colo.rs packs.

use crate::zlib;

#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub size: usize,
    method: u16,
    compressed: usize,
    header_offset: usize,
}

pub struct Archive {
    bytes: Vec<u8>,
    pub entries: Vec<Entry>,
}

fn u16_at(b: &[u8], i: usize) -> Result<usize, String> {
    b.get(i..i + 2)
        .map(|s| usize::from(u16::from_le_bytes([s[0], s[1]])))
        .ok_or_else(|| "zip: truncated".to_string())
}

fn u32_at(b: &[u8], i: usize) -> Result<usize, String> {
    b.get(i..i + 4)
        .map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
        .ok_or_else(|| "zip: truncated".to_string())
}

impl Archive {
    pub fn new(bytes: Vec<u8>) -> Result<Archive, String> {
        // End of central directory record: signature 0x06054b50, within the last 64 KiB + 22.
        let start = bytes.len().saturating_sub(65_557);
        let eocd = (start..bytes.len().saturating_sub(21))
            .rev()
            .find(|&i| bytes[i..].starts_with(&[0x50, 0x4b, 0x05, 0x06]))
            .ok_or("zip: not a zip file")?;
        let count = u16_at(&bytes, eocd + 10)?;
        let mut pos = u32_at(&bytes, eocd + 16)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            if bytes.get(pos..pos + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
                return Err("zip: bad central directory".into());
            }
            let method = u16_at(&bytes, pos + 10)? as u16;
            let compressed = u32_at(&bytes, pos + 20)?;
            let size = u32_at(&bytes, pos + 24)?;
            let (n, m, c) = (
                u16_at(&bytes, pos + 28)?,
                u16_at(&bytes, pos + 30)?,
                u16_at(&bytes, pos + 32)?,
            );
            let header_offset = u32_at(&bytes, pos + 42)?;
            let raw = bytes.get(pos + 46..pos + 46 + n).ok_or("zip: truncated")?;
            // Names are CP437 or UTF-8; file names in art packs are plain ASCII in practice.
            let name = String::from_utf8_lossy(raw).to_string();
            entries.push(Entry {
                name,
                size,
                method,
                compressed,
                header_offset,
            });
            pos += 46 + n + m + c;
        }
        Ok(Archive { bytes, entries })
    }

    /// The uncompressed contents of the entry with this exact name.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, String> {
        let e = self
            .entries
            .iter()
            .find(|e| e.name == name)
            .ok_or_else(|| format!("zip: {name} not found"))?;
        let h = e.header_offset;
        if self.bytes.get(h..h + 4) != Some(&[0x50, 0x4b, 0x03, 0x04]) {
            return Err("zip: bad local header".into());
        }
        let data_start = h + 30 + u16_at(&self.bytes, h + 26)? + u16_at(&self.bytes, h + 28)?;
        let data = self
            .bytes
            .get(data_start..data_start + e.compressed)
            .ok_or("zip: truncated entry")?;
        match e.method {
            0 => Ok(data.to_vec()),
            8 => zlib::inflate_raw(data, e.size.max(1) + 1024),
            m => Err(format!("zip: unsupported compression method {m}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip made by Python's zipfile: `a.txt` stored, `dir/b.ans` deflated.
    const SAMPLE: &[u8] = include_bytes!("../tests/fixtures/sample.zip");

    #[test]
    fn reads_stored_and_deflated() {
        let z = Archive::new(SAMPLE.to_vec()).unwrap();
        let names: Vec<_> = z.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "dir/b.ans"]);
        assert_eq!(z.read("a.txt").unwrap(), b"hello stored\n");
        assert_eq!(z.read("dir/b.ans").unwrap(), "abc".repeat(500).as_bytes());
        assert!(z.read("nope").is_err());
    }

    #[test]
    fn rejects_garbage() {
        assert!(Archive::new(b"not a zip".to_vec()).is_err());
    }
}
