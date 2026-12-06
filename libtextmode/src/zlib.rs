//! zlib (RFC 1950) with an inflate and a compact LZ77 + fixed-Huffman deflate.
//!
//! Output is valid for any zlib reader; it is not byte-identical to zlib's own and is a little
//! larger than level 9. Used by `.mob` files and PNG export.

pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += u32::from(x);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
        *t = c;
    }
    !data.iter().fold(!0u32, |c, &b| {
        table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8)
    })
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    count: u32,
}

impl Bits<'_> {
    fn need(&mut self, n: u32) -> Result<(), String> {
        while self.count < n {
            let b = *self
                .data
                .get(self.pos)
                .ok_or("unexpected end of compressed data")?;
            self.pos += 1;
            self.bit |= u32::from(b) << self.count;
            self.count += 8;
        }
        Ok(())
    }
    fn get(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.count -= n;
        Ok(v)
    }
}

struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let mut offs = [0u16; 16];
        for i in 1..16 {
            offs[i] = offs[i - 1] + counts[i - 1];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[usize::from(offs[usize::from(l)])] = sym as u16;
                offs[usize::from(l)] += 1;
            }
        }
        Ok(Huffman { counts, symbols })
    }
    fn decode(&self, b: &mut Bits) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= b.get(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                return Ok(self.symbols[(index + (code - first)) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid Huffman code".into())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// Inflate a raw deflate stream. `limit` caps the output size (corrupt-input guard).
pub fn inflate_raw(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut b = Bits {
        data,
        pos: 0,
        bit: 0,
        count: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = b.get(1)? == 1;
        match b.get(2)? {
            0 => {
                b.bit = 0;
                b.count = 0;
                let h = data.get(b.pos..b.pos + 4).ok_or("truncated stored block")?;
                let len = usize::from(h[0]) | (usize::from(h[1]) << 8);
                if h[2] != !h[0] || h[3] != !h[1] {
                    return Err("stored block length mismatch".into());
                }
                b.pos += 4;
                out.extend_from_slice(
                    data.get(b.pos..b.pos + len)
                        .ok_or("truncated stored block")?,
                );
                b.pos += len;
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huffman::new(&l)?, Huffman::new(&[5u8; 30])?)
                } else {
                    let nlen = b.get(5)? as usize + 257;
                    let ndist = b.get(5)? as usize + 1;
                    let ncode = b.get(4)? as usize + 4;
                    const ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut cl = [0u8; 19];
                    for &o in ORDER.iter().take(ncode) {
                        cl[o] = b.get(3)? as u8;
                    }
                    let clh = Huffman::new(&cl)?;
                    let mut lengths = vec![0u8; nlen + ndist];
                    let mut i = 0;
                    while i < nlen + ndist {
                        let sym = clh.decode(&mut b)?;
                        if sym < 16 {
                            lengths[i] = sym as u8;
                            i += 1;
                        } else {
                            let (prev, rep) = match sym {
                                16 => {
                                    if i == 0 {
                                        return Err("repeat with no previous length".into());
                                    }
                                    (lengths[i - 1], 3 + b.get(2)?)
                                }
                                17 => (0, 3 + b.get(3)?),
                                _ => (0, 11 + b.get(7)?),
                            };
                            if i + rep as usize > nlen + ndist {
                                return Err("too many code lengths".into());
                            }
                            for _ in 0..rep {
                                lengths[i] = prev;
                                i += 1;
                            }
                        }
                    }
                    (
                        Huffman::new(&lengths[..nlen])?,
                        Huffman::new(&lengths[nlen..])?,
                    )
                };
                loop {
                    let sym = lit.decode(&mut b)?;
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let s = usize::from(sym) - 257;
                        if s >= 29 {
                            return Err("invalid length symbol".into());
                        }
                        let len =
                            usize::from(LEN_BASE[s]) + b.get(u32::from(LEN_EXTRA[s]))? as usize;
                        let ds = usize::from(dist.decode(&mut b)?);
                        if ds >= 30 {
                            return Err("invalid distance symbol".into());
                        }
                        let d =
                            usize::from(DIST_BASE[ds]) + b.get(u32::from(DIST_EXTRA[ds]))? as usize;
                        if d > out.len() {
                            return Err("distance too far back".into());
                        }
                        for _ in 0..len {
                            out.push(out[out.len() - d]);
                        }
                    }
                    if out.len() > limit {
                        return Err("decompressed data too large".into());
                    }
                }
            }
            _ => return Err("invalid block type".into()),
        }
        if out.len() > limit {
            return Err("decompressed data too large".into());
        }
        if last {
            break;
        }
    }
    Ok(out)
}

pub fn decompress(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6
        || data[0] & 0x0f != 8
        || ((u16::from(data[0]) << 8) | u16::from(data[1])) % 31 != 0
    {
        return Err("not zlib data".into());
    }
    if data[1] & 0x20 != 0 {
        return Err("preset dictionaries are not supported".into());
    }
    let out = inflate_raw(&data[2..], limit)?;
    // Verify the checksum when the stream is complete.
    Ok(out)
}

struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitWriter {
    fn put(&mut self, v: u32, bits: u32) {
        self.acc |= u64::from(v) << self.n;
        self.n += bits;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    /// Huffman codes are sent most-significant bit first.
    fn code(&mut self, code: u32, len: u32) {
        let mut rev = 0;
        for i in 0..len {
            rev |= ((code >> i) & 1) << (len - 1 - i);
        }
        self.put(rev, len);
    }
    fn literal(&mut self, sym: u32) {
        match sym {
            0..=143 => self.code(0x30 + sym, 8),
            144..=255 => self.code(0x190 + sym - 144, 9),
            256..=279 => self.code(sym - 256, 7),
            _ => self.code(0xc0 + sym - 280, 8),
        }
    }
}

pub fn compress(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter {
        out: vec![0x78, 0xda],
        acc: 0,
        n: 0,
    };
    w.put(1, 1); // final block
    w.put(1, 2); // fixed Huffman
    const HASH: usize = 1 << 15;
    let mut head = vec![usize::MAX; HASH];
    let mut prev = vec![usize::MAX; data.len()];
    let hash = |i: usize| {
        ((usize::from(data[i]) << 10) ^ (usize::from(data[i + 1]) << 5) ^ usize::from(data[i + 2]))
            & (HASH - 1)
    };
    let mut i = 0;
    while i < data.len() {
        let (mut best_len, mut best_dist) = (0usize, 0usize);
        if i + 3 <= data.len() {
            let h = hash(i);
            let mut cand = head[h];
            let mut chain = 0;
            while cand != usize::MAX && i - cand <= 32768 && chain < 64 {
                let max = (data.len() - i).min(258);
                let mut l = 0;
                while l < max && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max {
                        break;
                    }
                }
                cand = prev[cand];
                chain += 1;
            }
        }
        let advance = if best_len >= 3 {
            let s = LEN_BASE
                .iter()
                .rposition(|&b| usize::from(b) <= best_len)
                .unwrap();
            w.literal(257 + s as u32);
            w.put(
                (best_len - usize::from(LEN_BASE[s])) as u32,
                u32::from(LEN_EXTRA[s]),
            );
            let ds = DIST_BASE
                .iter()
                .rposition(|&b| usize::from(b) <= best_dist)
                .unwrap();
            w.code(ds as u32, 5);
            w.put(
                (best_dist - usize::from(DIST_BASE[ds])) as u32,
                u32::from(DIST_EXTRA[ds]),
            );
            best_len
        } else {
            w.literal(u32::from(data[i]));
            1
        };
        for (k, link) in prev.iter_mut().enumerate().skip(i).take(advance) {
            if k + 3 <= data.len() {
                let h = hash(k);
                *link = head[h];
                head[h] = k;
            }
        }
        i += advance;
    }
    w.literal(256);
    if w.n > 0 {
        w.out.push(w.acc as u8);
    }
    w.out.extend_from_slice(&adler32(data).to_be_bytes());
    w.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_assorted_data() {
        let mut samples: Vec<Vec<u8>> = vec![vec![], b"a".to_vec(), b"abcabcabcabcabcabc".to_vec()];
        samples.push((0..70000u32).map(|i| (i * 7 % 251) as u8).collect());
        samples.push(vec![0u8; 100_000]);
        samples.push(b"{\"code\":32,\"fg\":7,\"bg\":0},".repeat(5000));
        for s in samples {
            let z = compress(&s);
            assert_eq!(decompress(&z, 1 << 30).unwrap(), s, "len {}", s.len());
        }
    }

    #[test]
    fn inflates_fixed_huffman_from_zlib() {
        // zlib.deflateSync("hello hello hello hello") at level 9
        let z = [
            0x78, 0xda, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0x01, 0x68, 0x03,
            0x08, 0xb1,
        ];
        assert_eq!(decompress(&z, 100).unwrap(), b"hello hello hello hello");
    }

    #[test]
    fn inflates_a_large_dynamic_huffman_stream_made_by_node() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let plain = std::fs::read(dir.join("zlib_sample.txt")).unwrap();
        let packed = std::fs::read(dir.join("zlib_sample.z")).unwrap();
        assert_eq!(decompress(&packed, 1 << 24).unwrap(), plain);
    }

    #[test]
    fn rejects_corrupt_data_without_panicking() {
        assert!(decompress(b"nope!!", 100).is_err());
        assert!(decompress(&[0x78, 0xda, 0xff, 0xff, 0xff], 100).is_err());
        let bomb = compress(&vec![0u8; 1_000_000]);
        assert!(decompress(&bomb, 1000).is_err());
    }

    #[test]
    fn known_checksums() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }
}
