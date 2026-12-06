//! Colour palettes: the 16-colour EGA/VGA palette, the Commodore 64 palette and the
//! xterm-style 256-colour palette used for extended-colour ANSI.

pub use crate::palette_tables::{C64, EGA};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// Expand a 6-bit (0-63) VGA DAC value to 8 bits, replicating the top bits.
pub fn convert_6bits_to_8bits(value: u8) -> u8 {
    (value << 2) | ((value & 0x30) >> 4)
}

/// Convert an EGA palette entry (6-bit components) to 8-bit RGB.
pub fn convert_ega_to_vga(rgb: Rgb) -> Rgb {
    Rgb {
        r: convert_6bits_to_8bits(rgb.r),
        g: convert_6bits_to_8bits(rgb.g),
        b: convert_6bits_to_8bits(rgb.b),
    }
}

/// Whether `palette` is (a prefix of) the standard EGA palette.
pub fn has_ansi_palette(palette: &[Rgb]) -> bool {
    palette.len() <= EGA.len() && palette.iter().zip(EGA.iter()).all(|(a, b)| a == b)
}

/// Whether `palette` is (a prefix of) the Commodore 64 palette.
pub fn has_c64_palette(palette: &[Rgb]) -> bool {
    palette.len() <= C64.len() && palette.iter().zip(C64.iter()).all(|(a, b)| a == b)
}

/// IBM VGA order for the first 16 entries (matching [`EGA`] once expanded to 8 bits).
/// Note this differs from xterm's order for indices 1-6 and 9-14.
const IBM_VGA_16: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (0, 0, 170),
    (0, 170, 0),
    (0, 170, 170),
    (170, 0, 0),
    (170, 0, 170),
    (170, 85, 0),
    (170, 170, 170),
    (85, 85, 85),
    (85, 85, 255),
    (85, 255, 85),
    (85, 255, 255),
    (255, 85, 85),
    (255, 85, 255),
    (255, 255, 85),
    (255, 255, 255),
];

/// The 256-colour palette: 0-15 IBM VGA, 16-231 the 6x6x6 colour cube, 232-255 greys.
pub fn palette_256() -> [Rgb; 256] {
    let mut p = [Rgb { r: 0, g: 0, b: 0 }; 256];
    for (i, &(r, g, b)) in IBM_VGA_16.iter().enumerate() {
        p[i] = Rgb { r, g, b };
    }
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let mut i = 16;
    for r in LEVELS {
        for g in LEVELS {
            for b in LEVELS {
                p[i] = Rgb { r, g, b };
                i += 1;
            }
        }
    }
    for step in 0..24u8 {
        let v = step * 10 + 8;
        p[232 + usize::from(step)] = Rgb { r: v, g: v, b: v };
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse the `# section` blocks of `tests/fixtures/palettes.txt`.
    fn fixture(section: &str) -> Vec<Rgb> {
        let text = include_str!("../tests/fixtures/palettes.txt");
        let mut current = "";
        let mut out = Vec::new();
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("# ") {
                current = name;
            } else if current == section {
                let v: Vec<u8> = line.split(' ').map(|n| n.parse().unwrap()).collect();
                out.push(Rgb {
                    r: v[0],
                    g: v[1],
                    b: v[2],
                });
            }
        }
        out
    }

    #[test]
    fn ega_matches_legacy_javascript() {
        assert_eq!(EGA.to_vec(), fixture("ega"));
    }

    #[test]
    fn c64_matches_legacy_javascript() {
        assert_eq!(C64.to_vec(), fixture("c64"));
    }

    #[test]
    fn ega_to_vga_matches_legacy_javascript() {
        let expected = fixture("ega_to_vga");
        let actual: Vec<Rgb> = EGA.iter().map(|&c| convert_ega_to_vga(c)).collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn palette_256_matches_legacy_javascript() {
        assert_eq!(palette_256().to_vec(), fixture("palette_256"));
    }

    #[test]
    fn first_16_of_palette_256_equal_expanded_ega() {
        let p = palette_256();
        for (i, &c) in EGA.iter().enumerate() {
            assert_eq!(p[i], convert_ega_to_vga(c), "index {i}");
        }
    }

    #[test]
    fn six_to_eight_bit_extremes() {
        assert_eq!(convert_6bits_to_8bits(0), 0);
        assert_eq!(convert_6bits_to_8bits(63), 255);
    }

    #[test]
    fn palette_detection() {
        assert!(has_ansi_palette(&EGA));
        assert!(!has_ansi_palette(&C64));
        assert!(has_c64_palette(&C64));
        assert!(has_ansi_palette(&EGA[..8]));
        let too_long = [Rgb { r: 0, g: 0, b: 0 }; 17];
        assert!(!has_ansi_palette(&too_long));
    }
}
