//! Zstandard (RFC 8878) decoder. Used for `.icy` files; decompression only, no dictionaries.

const LL_BASE: [u32; 36] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32, 40, 48, 64,
    128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536,
];
const LL_BITS: [u8; 36] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11,
    12, 13, 14, 15, 16,
];
const ML_BASE: [u32; 53] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
    28, 29, 30, 31, 32, 33, 34, 35, 37, 39, 41, 43, 47, 51, 59, 67, 83, 99, 131, 259, 515, 1027,
    2051, 4099, 8195, 16387, 32771, 65539,
];
const ML_BITS: [u8; 53] = [
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
];
const LL_DEFAULT: [i16; 36] = [
    4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1,
    -1, -1, -1, -1,
];
const ML_DEFAULT: [i16; 53] = [
    1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1,
];
const OF_DEFAULT: [i16; 29] = [
    1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1,
];

type R<T> = Result<T, String>;

fn err<T>(msg: &str) -> R<T> {
    Err(format!("zstd: {msg}"))
}

/// Bits `[start, start + n)` of `data` (bit 0 = LSB of byte 0) as a little-endian integer.
fn bits_at(data: &[u8], start: usize, n: usize) -> u64 {
    let mut v = 0u64;
    for i in 0..n {
        let p = start + i;
        if let Some(&b) = data.get(p / 8) {
            v |= u64::from((b >> (p % 8)) & 1) << i;
        }
    }
    v
}

/// Forward bit reader (FSE table descriptions).
struct Fwd<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Fwd<'_> {
    fn read(&mut self, n: usize) -> R<u32> {
        if self.pos + n > self.data.len() * 8 {
            return err("truncated table description");
        }
        let v = bits_at(self.data, self.pos, n) as u32;
        self.pos += n;
        Ok(v)
    }
    fn bytes_used(&self) -> usize {
        self.pos.div_ceil(8)
    }
}

/// Backward bit reader: starts below the sentinel bit of the last byte and reads towards bit 0.
struct Rev<'a> {
    data: &'a [u8],
    /// Number of unread bits (the next bit read is bit `remaining - 1`).
    remaining: usize,
    overflow: bool,
}

impl<'a> Rev<'a> {
    fn new(data: &'a [u8]) -> R<Rev<'a>> {
        let Some(&last) = data.last() else {
            return err("empty bitstream");
        };
        if last == 0 {
            return err("bitstream has no end marker");
        }
        let sentinel = 7 - last.leading_zeros() as usize;
        Ok(Rev {
            data,
            remaining: (data.len() - 1) * 8 + sentinel,
            overflow: false,
        })
    }
    /// Read `n` bits, the first one read being the most significant. Missing bits read as zero.
    fn read(&mut self, n: usize) -> u32 {
        if n == 0 {
            return 0;
        }
        if n > self.remaining {
            self.overflow = true;
            let have = self.remaining;
            let v = bits_at(self.data, 0, have) << (n - have);
            self.remaining = 0;
            return v as u32;
        }
        self.remaining -= n;
        bits_at(self.data, self.remaining, n) as u32
    }
}

#[derive(Clone, Copy, Default)]
struct FseEntry {
    symbol: u8,
    nb_bits: u8,
    baseline: u16,
}

#[derive(Clone)]
struct Fse {
    accuracy_log: usize,
    table: Vec<FseEntry>,
}

impl Fse {
    fn from_counts(counts: &[i16], accuracy_log: usize) -> R<Fse> {
        let size = 1usize << accuracy_log;
        let mut table = vec![FseEntry::default(); size];
        let mut high = size;
        for (s, &c) in counts.iter().enumerate() {
            if c == -1 {
                high -= 1;
                table[high].symbol = s as u8;
            }
        }
        let step = (size >> 1) + (size >> 3) + 3;
        let mut pos = 0usize;
        for (s, &c) in counts.iter().enumerate() {
            for _ in 0..c.max(0) {
                table[pos].symbol = s as u8;
                loop {
                    pos = (pos + step) & (size - 1);
                    if pos < high {
                        break;
                    }
                }
            }
        }
        if pos != 0 {
            return err("invalid FSE distribution");
        }
        let mut next: Vec<u32> = counts
            .iter()
            .map(|&c| if c == -1 { 1 } else { c.max(0) as u32 })
            .collect();
        for e in table.iter_mut() {
            let s = usize::from(e.symbol);
            let state = next[s];
            next[s] += 1;
            let nb = accuracy_log as u32 - (31 - state.leading_zeros());
            e.nb_bits = nb as u8;
            e.baseline = ((state << nb) - size as u32) as u16;
        }
        Ok(Fse {
            accuracy_log,
            table,
        })
    }

    fn rle(symbol: u8) -> Fse {
        Fse {
            accuracy_log: 0,
            table: vec![FseEntry {
                symbol,
                nb_bits: 0,
                baseline: 0,
            }],
        }
    }
}

/// Read an FSE table description; returns the table and the bytes consumed.
fn read_fse_table(data: &[u8], max_symbol: usize, max_log: usize) -> R<(Fse, usize)> {
    let mut r = Fwd { data, pos: 0 };
    let accuracy_log = 5 + r.read(4)? as usize;
    if accuracy_log > max_log {
        return err("FSE accuracy log too large");
    }
    let mut remaining = (1i32 << accuracy_log) + 1;
    let mut threshold = 1i32 << accuracy_log;
    let mut nb_bits = accuracy_log + 1;
    let mut counts: Vec<i16> = Vec::new();
    while remaining > 1 && counts.len() <= max_symbol {
        let max = (2 * threshold - 1) - remaining;
        let low = bits_at(r.data, r.pos, nb_bits - 1) as i32 & (threshold - 1);
        let mut count = if low < max {
            r.pos += nb_bits - 1;
            low
        } else {
            let v = r.read(nb_bits)? as i32 & (2 * threshold - 1);
            if v >= threshold {
                v - max
            } else {
                v
            }
        };
        if r.pos > r.data.len() * 8 {
            return err("truncated table description");
        }
        count -= 1;
        remaining -= count.abs();
        counts.push(count as i16);
        if count == 0 {
            loop {
                let rep = r.read(2)?;
                counts.extend(std::iter::repeat_n(0, rep as usize));
                if rep != 3 {
                    break;
                }
            }
        }
        while remaining < threshold {
            nb_bits -= 1;
            threshold >>= 1;
        }
        if counts.len() > max_symbol + 1 {
            return err("too many FSE symbols");
        }
    }
    if remaining != 1 {
        return err("bad FSE distribution");
    }
    let used = r.bytes_used();
    if used > data.len() {
        return err("truncated table description");
    }
    Ok((Fse::from_counts(&counts, accuracy_log)?, used))
}

struct Huff {
    max_bits: usize,
    /// Indexed by the next `max_bits` bits: (symbol, bits used).
    table: Vec<(u8, u8)>,
}

fn build_huffman(weights: &[u8]) -> R<Huff> {
    let total: u32 = weights
        .iter()
        .filter(|&&w| w > 0)
        .map(|&w| 1u32 << (w - 1))
        .sum();
    if total == 0 {
        return err("empty Huffman table");
    }
    let max_bits = 32 - total.leading_zeros() as usize; // floor(log2(total)) + 1
    let rest = (1u32 << max_bits) - total;
    if !rest.is_power_of_two() {
        return err("invalid Huffman weights");
    }
    let last_weight = rest.trailing_zeros() as u8 + 1;
    if max_bits > 11 {
        return err("Huffman table too large");
    }
    let mut all: Vec<u8> = weights.to_vec();
    all.push(last_weight);
    let mut table = vec![(0u8, 0u8); 1 << max_bits];
    let mut start = 0usize;
    for w in 1..=max_bits as u8 {
        for (s, &sw) in all.iter().enumerate() {
            if sw == w {
                let span = 1usize << (w - 1);
                if start + span > table.len() {
                    return err("invalid Huffman weights");
                }
                for e in &mut table[start..start + span] {
                    *e = (s as u8, (max_bits + 1 - usize::from(w)) as u8);
                }
                start += span;
            }
        }
    }
    Ok(Huff { max_bits, table })
}

fn read_huffman_table(data: &[u8]) -> R<(Huff, usize)> {
    let Some(&header) = data.first() else {
        return err("missing Huffman table");
    };
    let mut weights: Vec<u8> = Vec::new();
    let used = if header >= 128 {
        let n = usize::from(header) - 127;
        let bytes = n.div_ceil(2);
        let body = data
            .get(1..1 + bytes)
            .ok_or("zstd: truncated Huffman table")?;
        for i in 0..n {
            weights.push(if i % 2 == 0 {
                body[i / 2] >> 4
            } else {
                body[i / 2] & 15
            });
        }
        1 + bytes
    } else {
        let size = usize::from(header);
        let body = data
            .get(1..1 + size)
            .ok_or("zstd: truncated Huffman table")?;
        let (fse, hdr) = read_fse_table(body, 255, 6)?;
        let mut rev = Rev::new(&body[hdr..])?;
        let mut s1 = rev.read(fse.accuracy_log) as usize;
        let mut s2 = rev.read(fse.accuracy_log) as usize;
        loop {
            if weights.len() > 255 {
                return err("too many Huffman weights");
            }
            let e1 = fse.table[s1];
            weights.push(e1.symbol);
            s1 = usize::from(e1.baseline) + rev.read(usize::from(e1.nb_bits)) as usize;
            if rev.overflow {
                weights.push(fse.table[s2].symbol);
                break;
            }
            let e2 = fse.table[s2];
            weights.push(e2.symbol);
            s2 = usize::from(e2.baseline) + rev.read(usize::from(e2.nb_bits)) as usize;
            if rev.overflow {
                weights.push(fse.table[s1].symbol);
                break;
            }
        }
        1 + size
    };
    if weights.iter().any(|&w| w > 11) {
        return err("invalid Huffman weight");
    }
    Ok((build_huffman(&weights)?, used))
}

fn decode_huffman_stream(h: &Huff, data: &[u8], count: usize, out: &mut Vec<u8>) -> R<()> {
    let mut rev = Rev::new(data)?;
    for _ in 0..count {
        let before = rev.remaining;
        let idx = rev.read(h.max_bits) as usize;
        let (sym, nb) = h.table[idx];
        // Only consume what the code really uses (near the end the read was zero-padded).
        rev.remaining = before.saturating_sub(usize::from(nb));
        out.push(sym);
    }
    Ok(())
}

struct State {
    huff: Option<Huff>,
    ll: Option<Fse>,
    of: Option<Fse>,
    ml: Option<Fse>,
    offsets: [usize; 3],
}

fn read_literals(block: &[u8], st: &mut State) -> R<(Vec<u8>, usize)> {
    let b0 = *block.first().ok_or("zstd: empty block")?;
    let kind = b0 & 3;
    let sf = (b0 >> 2) & 3;
    match kind {
        0 | 1 => {
            let (size, hdr) = match sf {
                0 | 2 => (usize::from(b0 >> 3), 1),
                1 => {
                    let b = block.get(0..2).ok_or("zstd: truncated literals")?;
                    ((usize::from(b[0]) >> 4) + (usize::from(b[1]) << 4), 2)
                }
                _ => {
                    let b = block.get(0..3).ok_or("zstd: truncated literals")?;
                    (
                        (usize::from(b[0]) >> 4)
                            + (usize::from(b[1]) << 4)
                            + (usize::from(b[2]) << 12),
                        3,
                    )
                }
            };
            if kind == 0 {
                let lit = block
                    .get(hdr..hdr + size)
                    .ok_or("zstd: truncated literals")?;
                Ok((lit.to_vec(), hdr + size))
            } else {
                let b = *block.get(hdr).ok_or("zstd: truncated literals")?;
                Ok((vec![b; size], hdr + 1))
            }
        }
        _ => {
            let (hdr, regen, comp, streams) = match sf {
                0 | 1 => {
                    let b = block.get(0..3).ok_or("zstd: truncated literals")?;
                    let v = u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16);
                    (
                        3,
                        ((v >> 4) & 0x3ff) as usize,
                        ((v >> 14) & 0x3ff) as usize,
                        if sf == 0 { 1 } else { 4 },
                    )
                }
                2 => {
                    let b = block.get(0..4).ok_or("zstd: truncated literals")?;
                    let v = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                    (
                        4,
                        ((v >> 4) & 0x3fff) as usize,
                        ((v >> 18) & 0x3fff) as usize,
                        4,
                    )
                }
                _ => {
                    let b = block.get(0..5).ok_or("zstd: truncated literals")?;
                    let v = u64::from(b[0])
                        | (u64::from(b[1]) << 8)
                        | (u64::from(b[2]) << 16)
                        | (u64::from(b[3]) << 24)
                        | (u64::from(b[4]) << 32);
                    (
                        5,
                        ((v >> 4) & 0x3ffff) as usize,
                        ((v >> 22) & 0x3ffff) as usize,
                        4,
                    )
                }
            };
            let body = block
                .get(hdr..hdr + comp)
                .ok_or("zstd: truncated literals")?;
            let mut pos = 0;
            if kind == 2 {
                let (h, used) = read_huffman_table(body)?;
                st.huff = Some(h);
                pos = used;
            }
            let Some(h) = &st.huff else {
                return err("literals use a Huffman table that was never sent");
            };
            let streams_data = &body[pos..];
            let mut out = Vec::with_capacity(regen);
            if streams == 1 {
                decode_huffman_stream(h, streams_data, regen, &mut out)?;
            } else {
                let jump = streams_data.get(0..6).ok_or("zstd: truncated literals")?;
                let sizes = [
                    usize::from(u16::from_le_bytes([jump[0], jump[1]])),
                    usize::from(u16::from_le_bytes([jump[2], jump[3]])),
                    usize::from(u16::from_le_bytes([jump[4], jump[5]])),
                ];
                let mut p = 6;
                let seg = regen.div_ceil(4);
                for (i, &len) in sizes
                    .iter()
                    .chain(std::iter::once(
                        &(streams_data
                            .len()
                            .saturating_sub(6 + sizes.iter().sum::<usize>())),
                    ))
                    .enumerate()
                {
                    let part = streams_data
                        .get(p..p + len)
                        .ok_or("zstd: truncated literal stream")?;
                    let count = if i < 3 {
                        seg
                    } else {
                        regen.saturating_sub(3 * seg)
                    };
                    decode_huffman_stream(h, part, count, &mut out)?;
                    p += len;
                }
            }
            if out.len() != regen {
                return err("literal size mismatch");
            }
            Ok((out, hdr + comp))
        }
    }
}

fn read_table(
    mode: u8,
    data: &[u8],
    predefined: &[i16],
    log: usize,
    max_symbol: usize,
    prev: &Option<Fse>,
) -> R<(Fse, usize)> {
    match mode {
        0 => Ok((Fse::from_counts(predefined, log)?, 0)),
        1 => {
            let s = *data.first().ok_or("zstd: truncated sequence header")?;
            Ok((Fse::rle(s), 1))
        }
        2 => read_fse_table(data, max_symbol, 9.max(log)),
        _ => match prev {
            Some(t) => Ok((t.clone(), 0)),
            None => err("repeat mode without a previous table"),
        },
    }
}

fn decode_block(block: &[u8], st: &mut State, out: &mut Vec<u8>, limit: usize) -> R<()> {
    let (literals, used) = read_literals(block, st)?;
    let rest = &block[used..];
    let b0 = *rest.first().ok_or("zstd: missing sequences section")?;
    let (nseq, mut pos) = if b0 == 0 {
        (0usize, 1)
    } else if b0 < 128 {
        (usize::from(b0), 1)
    } else if b0 < 255 {
        let b1 = *rest.get(1).ok_or("zstd: truncated sequence header")?;
        (((usize::from(b0) - 128) << 8) + usize::from(b1), 2)
    } else {
        let b = rest.get(1..3).ok_or("zstd: truncated sequence header")?;
        (usize::from(b[0]) + (usize::from(b[1]) << 8) + 0x7f00, 3)
    };
    let mut lit_pos = 0usize;
    if nseq > 0 {
        let modes = *rest.get(pos).ok_or("zstd: truncated sequence header")?;
        pos += 1;
        let (ll, n) = read_table(modes >> 6, &rest[pos..], &LL_DEFAULT, 6, 35, &st.ll)?;
        pos += n;
        let (of, n) = read_table((modes >> 4) & 3, &rest[pos..], &OF_DEFAULT, 5, 31, &st.of)?;
        pos += n;
        let (ml, n) = read_table((modes >> 2) & 3, &rest[pos..], &ML_DEFAULT, 6, 52, &st.ml)?;
        pos += n;
        st.ll = Some(ll.clone());
        st.of = Some(of.clone());
        st.ml = Some(ml.clone());
        let mut rev = Rev::new(&rest[pos..])?;
        let mut sll = rev.read(ll.accuracy_log) as usize;
        let mut sof = rev.read(of.accuracy_log) as usize;
        let mut sml = rev.read(ml.accuracy_log) as usize;
        for i in 0..nseq {
            let (ell, eof, eml) = (ll.table[sll], of.table[sof], ml.table[sml]);
            let of_code = usize::from(eof.symbol);
            if of_code > 31
                || usize::from(eml.symbol) >= ML_BASE.len()
                || usize::from(ell.symbol) >= LL_BASE.len()
            {
                return err("invalid sequence code");
            }
            let offset_value = (1usize << of_code) + rev.read(of_code) as usize;
            let ml_len = ML_BASE[usize::from(eml.symbol)] as usize
                + rev.read(usize::from(ML_BITS[usize::from(eml.symbol)])) as usize;
            let ll_len = LL_BASE[usize::from(ell.symbol)] as usize
                + rev.read(usize::from(LL_BITS[usize::from(ell.symbol)])) as usize;
            if i + 1 < nseq {
                sll = usize::from(ell.baseline) + rev.read(usize::from(ell.nb_bits)) as usize;
                sml = usize::from(eml.baseline) + rev.read(usize::from(eml.nb_bits)) as usize;
                sof = usize::from(eof.baseline) + rev.read(usize::from(eof.nb_bits)) as usize;
            }
            if rev.overflow {
                return err("sequence bitstream overrun");
            }
            // Resolve the offset, updating the repeat-offset history.
            let offset = if offset_value > 3 {
                let o = offset_value - 3;
                st.offsets = [o, st.offsets[0], st.offsets[1]];
                o
            } else {
                let idx = offset_value + usize::from(ll_len == 0);
                let o = match idx {
                    1 => st.offsets[0],
                    2 => st.offsets[1],
                    3 => st.offsets[2],
                    _ => st.offsets[0].saturating_sub(1),
                };
                if idx == 2 {
                    st.offsets = [o, st.offsets[0], st.offsets[2]];
                } else if idx >= 3 {
                    st.offsets = [o, st.offsets[0], st.offsets[1]];
                }
                o
            };
            if offset == 0 {
                return err("zero offset");
            }
            let lits = literals
                .get(lit_pos..lit_pos + ll_len)
                .ok_or("zstd: literal overrun")?;
            out.extend_from_slice(lits);
            lit_pos += ll_len;
            if offset > out.len() {
                return err("match offset beyond the start of the data");
            }
            if out.len() + ml_len > limit {
                return err("decompressed data too large");
            }
            for _ in 0..ml_len {
                out.push(out[out.len() - offset]);
            }
        }
    }
    out.extend_from_slice(&literals[lit_pos..]);
    Ok(())
}

fn xxh64(data: &[u8]) -> u64 {
    const P1: u64 = 0x9E37_79B1_85EB_CA87;
    const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
    const P3: u64 = 0x1656_67B1_9E37_79F9;
    const P4: u64 = 0x85EB_CA77_C2B2_AE63;
    const P5: u64 = 0x27D4_EB2F_1656_67C5;
    let rd64 = |i: usize| u64::from_le_bytes(data[i..i + 8].try_into().unwrap());
    let rd32 = |i: usize| u64::from(u32::from_le_bytes(data[i..i + 4].try_into().unwrap()));
    let round = |acc: u64, input: u64| {
        acc.wrapping_add(input.wrapping_mul(P2))
            .rotate_left(31)
            .wrapping_mul(P1)
    };
    let merge = |acc: u64, v: u64| (acc ^ round(0, v)).wrapping_mul(P1).wrapping_add(P4);
    let len = data.len();
    let mut i = 0;
    let mut h = if len >= 32 {
        let mut v = [P1.wrapping_add(P2), P2, 0, 0u64.wrapping_sub(P1)];
        while i + 32 <= len {
            for (k, lane) in v.iter_mut().enumerate() {
                *lane = round(*lane, rd64(i + k * 8));
            }
            i += 32;
        }
        let mut h = v[0]
            .rotate_left(1)
            .wrapping_add(v[1].rotate_left(7))
            .wrapping_add(v[2].rotate_left(12))
            .wrapping_add(v[3].rotate_left(18));
        for lane in v {
            h = merge(h, lane);
        }
        h
    } else {
        P5
    };
    h = h.wrapping_add(len as u64);
    while i + 8 <= len {
        h = (h ^ round(0, rd64(i)))
            .rotate_left(27)
            .wrapping_mul(P1)
            .wrapping_add(P4);
        i += 8;
    }
    if i + 4 <= len {
        h = (h ^ rd32(i).wrapping_mul(P1))
            .rotate_left(23)
            .wrapping_mul(P2)
            .wrapping_add(P3);
        i += 4;
    }
    while i < len {
        h = (h ^ u64::from(data[i]).wrapping_mul(P5))
            .rotate_left(11)
            .wrapping_mul(P1);
        i += 1;
    }
    h ^= h >> 33;
    h = h.wrapping_mul(P2);
    h ^= h >> 29;
    h = h.wrapping_mul(P3);
    h ^ (h >> 32)
}

/// Decompress one or more concatenated frames. `limit` caps the output size.
pub fn decompress(data: &[u8], limit: usize) -> R<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut pos = 0;
    while pos < data.len() {
        let magic = data.get(pos..pos + 4).ok_or("zstd: truncated frame")?;
        let magic = u32::from_le_bytes([magic[0], magic[1], magic[2], magic[3]]);
        pos += 4;
        if magic & 0xFFFF_FFF0 == 0x184D_2A50 {
            let n = data
                .get(pos..pos + 4)
                .ok_or("zstd: truncated skippable frame")?;
            pos += 4 + u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize;
            continue;
        }
        if magic != 0xFD2F_B528 {
            return err("not a zstd frame");
        }
        let fhd = *data.get(pos).ok_or("zstd: truncated frame header")?;
        pos += 1;
        let (fcs_flag, single, checksum, dict) =
            (fhd >> 6, fhd >> 5 & 1 == 1, fhd >> 2 & 1 == 1, fhd & 3);
        if fhd & 8 != 0 {
            return err("reserved bit set");
        }
        if !single {
            pos += 1; // window descriptor
        }
        let dict_bytes = [0usize, 1, 2, 4][usize::from(dict)];
        if data
            .get(pos..pos + dict_bytes)
            .is_some_and(|d| d.iter().any(|&b| b != 0))
        {
            return err("dictionaries are not supported");
        }
        pos += dict_bytes;
        pos += match fcs_flag {
            0 => usize::from(single),
            1 => 2,
            2 => 4,
            _ => 8,
        };
        let frame_start = out.len();
        let mut st = State {
            huff: None,
            ll: None,
            of: None,
            ml: None,
            offsets: [1, 4, 8],
        };
        loop {
            let h = data
                .get(pos..pos + 3)
                .ok_or("zstd: truncated block header")?;
            let header = u32::from(h[0]) | (u32::from(h[1]) << 8) | (u32::from(h[2]) << 16);
            pos += 3;
            let (last, kind, size) = (header & 1 == 1, (header >> 1) & 3, (header >> 3) as usize);
            match kind {
                0 => {
                    out.extend_from_slice(
                        data.get(pos..pos + size).ok_or("zstd: truncated block")?,
                    );
                    pos += size;
                }
                1 => {
                    let b = *data.get(pos).ok_or("zstd: truncated block")?;
                    out.extend(std::iter::repeat_n(b, size));
                    pos += 1;
                }
                2 => {
                    let block = data.get(pos..pos + size).ok_or("zstd: truncated block")?;
                    decode_block(block, &mut st, &mut out, limit)?;
                    pos += size;
                }
                _ => return err("reserved block type"),
            }
            if out.len() > limit {
                return err("decompressed data too large");
            }
            if last {
                break;
            }
        }
        if checksum {
            let c = data.get(pos..pos + 4).ok_or("zstd: truncated checksum")?;
            let stored = u32::from_le_bytes([c[0], c[1], c[2], c[3]]);
            if stored != xxh64(&out[frame_start..]) as u32 {
                return err("content checksum mismatch");
            }
            pos += 4;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_distributions_add_up() {
        let sum = |c: &[i16]| {
            c.iter()
                .map(|&x| if x == -1 { 1 } else { i32::from(x) })
                .sum::<i32>()
        };
        assert_eq!(sum(&LL_DEFAULT), 64);
        assert_eq!(sum(&ML_DEFAULT), 64);
        assert_eq!(sum(&OF_DEFAULT), 32);
    }

    #[test]
    fn xxh64_known_values() {
        assert_eq!(xxh64(b""), 0xEF46_DB37_51D8_E999);
        assert_eq!(xxh64(b"a"), 0xD24E_C4F1_A98C_6E5B);
        assert_eq!(
            xxh64(b"Nobody inspects the spammish repetition"),
            0xFBCE_A83C_8A37_8BF1
        );
    }

    #[test]
    fn rejects_garbage_without_panicking() {
        for bad in [
            &b""[..],
            b"abcd",
            &[0x28, 0xb5, 0x2f, 0xfd],
            &[0x28, 0xb5, 0x2f, 0xfd, 0x20, 0x05, 0x00],
        ] {
            let r = decompress(bad, 1000);
            assert!(bad.is_empty() && r.is_ok() || r.is_err(), "{bad:?}");
        }
    }
}
