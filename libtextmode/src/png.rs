//! Minimal PNG support: RGBA writer and an 8-bit reader (used for export and in tests).

use crate::zlib;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// `width * height * 4` bytes, RGBA.
    pub rgba: Vec<u8>,
}

impl Image {
    pub fn new(width: usize, height: usize) -> Image {
        Image {
            width,
            height,
            rgba: vec![0; width * height * 4],
        }
    }
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let i = (y * self.width + x) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&zlib::crc32(&body).to_be_bytes());
}

fn filtered(img: &Image) -> Vec<u8> {
    let stride = img.width * 4;
    let mut raw = Vec::with_capacity((stride + 1) * img.height);
    for y in 0..img.height {
        raw.push(1);
        let row = &img.rgba[y * stride..(y + 1) * stride];
        for (i, &b) in row.iter().enumerate() {
            raw.push(b.wrapping_sub(if i >= 4 { row[i - 4] } else { 0 }));
        }
    }
    raw
}

fn header(out: &mut Vec<u8>, img: &Image) {
    out.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&(img.width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(img.height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(out, b"IHDR", &ihdr);
}

/// Encode as an 8-bit RGBA PNG (Sub filter on every row).
pub fn encode(img: &Image) -> Vec<u8> {
    let mut out = Vec::new();
    header(&mut out, img);
    chunk(&mut out, b"IDAT", &zlib::compress(&filtered(img)));
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Encode an animated PNG: the first frame is also the default image. `delays_ms` pairs with
/// `frames`; all frames must share the first frame's size. Loops forever.
pub fn encode_apng(frames: &[Image], delays_ms: &[u16]) -> Vec<u8> {
    let first = &frames[0];
    let mut out = Vec::new();
    header(&mut out, first);
    let mut actl = Vec::new();
    actl.extend_from_slice(&(frames.len() as u32).to_be_bytes());
    actl.extend_from_slice(&0u32.to_be_bytes());
    chunk(&mut out, b"acTL", &actl);
    let mut seq = 0u32;
    for (i, img) in frames.iter().enumerate() {
        let mut fctl = Vec::new();
        fctl.extend_from_slice(&seq.to_be_bytes());
        seq += 1;
        fctl.extend_from_slice(&(first.width as u32).to_be_bytes());
        fctl.extend_from_slice(&(first.height as u32).to_be_bytes());
        fctl.extend_from_slice(&[0; 8]); // x and y offset
        fctl.extend_from_slice(&delays_ms.get(i).copied().unwrap_or(100).to_be_bytes());
        fctl.extend_from_slice(&1000u16.to_be_bytes());
        fctl.extend_from_slice(&[0, 0]); // dispose none, blend source
        chunk(&mut out, b"fcTL", &fctl);
        let z = zlib::compress(&filtered(img));
        if i == 0 {
            chunk(&mut out, b"IDAT", &z);
        } else {
            let mut d = seq.to_be_bytes().to_vec();
            seq += 1;
            d.extend_from_slice(&z);
            chunk(&mut out, b"fdAT", &d);
        }
    }
    chunk(&mut out, b"IEND", &[]);
    out
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i32::from(a), i32::from(b), i32::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Decode a non-interlaced 8-bit PNG (greyscale, RGB, RGBA, grey+alpha or palette).
pub fn decode(bytes: &[u8]) -> Result<Image, String> {
    if bytes.len() < 8 || bytes[..8] != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("not a PNG".into());
    }
    let (mut pos, mut header, mut idat, mut plte) = (8, None, Vec::new(), Vec::new());
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let body = bytes.get(pos + 8..pos + 8 + len).ok_or("truncated chunk")?;
        match kind {
            b"IHDR" if len >= 13 => {
                header = Some((
                    u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize,
                    u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize,
                    body[8],
                    body[9],
                    body[12],
                ))
            }
            b"PLTE" => plte = body.to_vec(),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        pos += 12 + len;
    }
    let (width, height, depth, color, interlace) = header.ok_or("missing IHDR")?;
    if depth != 8 || interlace != 0 {
        return Err("only 8-bit non-interlaced PNGs are supported".into());
    }
    let channels = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err("unsupported colour type".into()),
    };
    if width.checked_mul(height).is_none_or(|n| n > 1 << 28) {
        return Err("image too large".into());
    }
    let stride = width * channels;
    let raw = zlib::decompress(&idat, (stride + 1) * height + 16)?;
    if raw.len() < (stride + 1) * height {
        return Err("not enough image data".into());
    }
    let mut rows = vec![0u8; stride * height];
    for y in 0..height {
        let ft = raw[y * (stride + 1)];
        for i in 0..stride {
            let x = raw[y * (stride + 1) + 1 + i];
            let a = if i >= channels {
                rows[y * stride + i - channels]
            } else {
                0
            };
            let b = if y > 0 { rows[(y - 1) * stride + i] } else { 0 };
            let c = if y > 0 && i >= channels {
                rows[(y - 1) * stride + i - channels]
            } else {
                0
            };
            rows[y * stride + i] = x.wrapping_add(match ft {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => return Err("bad filter type".into()),
            });
        }
    }
    let mut img = Image::new(width, height);
    for p in 0..width * height {
        let s = &rows[p * channels..(p + 1) * channels];
        let px = match color {
            0 => [s[0], s[0], s[0], 255],
            2 => [s[0], s[1], s[2], 255],
            3 => {
                let i = usize::from(s[0]) * 3;
                let c = plte.get(i..i + 3).ok_or("bad palette index")?;
                [c[0], c[1], c[2], 255]
            }
            4 => [s[0], s[0], s[0], s[1]],
            _ => [s[0], s[1], s[2], s[3]],
        };
        img.rgba[p * 4..p * 4 + 4].copy_from_slice(&px);
    }
    Ok(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_an_image() {
        let mut img = Image::new(17, 5);
        for (i, b) in img.rgba.iter_mut().enumerate() {
            *b = (i * 7 % 256) as u8;
        }
        assert_eq!(decode(&encode(&img)).unwrap(), img);
    }

    #[test]
    fn decodes_a_png_made_by_python() {
        // 2x2 RGB PNG written by Python's zlib+struct: red, green / blue, white
        let png = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/rgb_2x2.png"),
        )
        .unwrap();
        let img = decode(&png).unwrap();
        assert_eq!((img.width, img.height), (2, 2));
        assert_eq!(img.pixel(0, 0), [255, 0, 0, 255]);
        assert_eq!(img.pixel(1, 0), [0, 255, 0, 255]);
        assert_eq!(img.pixel(0, 1), [0, 0, 255, 255]);
        assert_eq!(img.pixel(1, 1), [255, 255, 255, 255]);
    }
}
