//! Code page 437 <-> Unicode, matching how Moebius draws and exports text.
//!
//! The mapping follows the legacy JavaScript implementation exactly, which differs from
//! a plain CP437 decoder in two deliberate ways: control codes 1-31 and 127 are drawn as
//! their glyph symbols (smiley, hearts, arrows...), and codes 0 and 255 both map to a
//! non-breaking space.

use crate::cp437_reverse::UNICODE_TO_CP437;
use crate::cp437_table::CP437_TO_UNICODE;

/// The Unicode character used to display a CP437 code.
pub fn cp437_to_unicode(code: u8) -> char {
    CP437_TO_UNICODE[usize::from(code)]
}

/// The CP437 code for a Unicode code point, or `0` when there is no mapping.
///
/// ASCII maps to itself, apart from the glyph symbols listed in the table (for example
/// U+263A maps to 1). U+00A0 maps to 255.
pub fn unicode_to_cp437(unicode: u32) -> u8 {
    if let Ok(i) = UNICODE_TO_CP437.binary_search_by_key(&unicode, |&(u, _)| u) {
        return UNICODE_TO_CP437[i].1;
    }
    if unicode <= 127 {
        return unicode as u8;
    }
    0
}

/// Convert CP437 bytes to a `String` for display or text export.
pub fn cp437_to_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| cp437_to_unicode(b)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_legacy_javascript_forward_table() {
        let fixture = include_str!("../tests/fixtures/cp437_to_unicode.txt");
        let mut count = 0;
        for line in fixture.lines() {
            let (code, cp) = line.split_once(' ').unwrap();
            let code: u8 = code.parse().unwrap();
            let expected = char::from_u32(u32::from_str_radix(cp, 16).unwrap()).unwrap();
            assert_eq!(cp437_to_unicode(code), expected, "code {code}");
            count += 1;
        }
        assert_eq!(count, 256);
    }

    #[test]
    fn matches_legacy_javascript_reverse_table() {
        let fixture = include_str!("../tests/fixtures/unicode_to_cp437.txt");
        let mut expected = std::collections::HashMap::new();
        for line in fixture.lines() {
            let (u, c) = line.split_once(' ').unwrap();
            expected.insert(
                u32::from_str_radix(u, 16).unwrap(),
                c.parse::<u8>().unwrap(),
            );
        }
        // The fixture lists every non-zero result over 0..=0xFFFF, so sweep the whole range.
        for u in 0..=0xFFFFu32 {
            assert_eq!(
                unicode_to_cp437(u),
                expected.get(&u).copied().unwrap_or(0),
                "U+{u:04X}"
            );
        }
    }

    #[test]
    fn spot_checks() {
        assert_eq!(cp437_to_unicode(b'A'), 'A');
        assert_eq!(cp437_to_unicode(1), '\u{263A}');
        assert_eq!(cp437_to_unicode(176), '\u{2591}'); // light shade
        assert_eq!(cp437_to_unicode(219), '\u{2588}'); // full block
        assert_eq!(cp437_to_unicode(0), '\u{00A0}');
        assert_eq!(cp437_to_unicode(255), '\u{00A0}');
        assert_eq!(unicode_to_cp437(0x00A0), 255); // NBSP round-trips to 255, not 0
        assert_eq!(unicode_to_cp437(0x2588), 219);
        assert_eq!(unicode_to_cp437(0x20AC), 0); // euro sign: no CP437 equivalent
    }

    #[test]
    fn printable_round_trip() {
        for code in 32u8..=126 {
            assert_eq!(unicode_to_cp437(cp437_to_unicode(code) as u32), code);
        }
        for code in 128u8..=254 {
            assert_eq!(
                unicode_to_cp437(cp437_to_unicode(code) as u32),
                code,
                "code {code}"
            );
        }
    }

    #[test]
    fn string_conversion() {
        assert_eq!(cp437_to_string(&[72, 105, 219]), "Hi\u{2588}");
    }
}
