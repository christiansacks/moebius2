//! Picking a reader or writer from a file name, and today's date for SAUCE records.

use crate::document::{Document, EncodeOptions, FormatError};
use crate::{ansi, ansi_encode, ansimation, binary_text, ctrla, icy, mob, render, xbin};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Ansi,
    Bin,
    XBin,
    CtrlA,
    Mob,
    Icy,
    Png,
    Apng,
}

impl Format {
    /// Same mapping as the legacy `read_bytes` / `write_file`: unknown extensions mean ANSI.
    pub fn from_path(path: &Path) -> Format {
        match path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .as_deref()
        {
            Some("mob") => Format::Mob,
            Some("icy") => Format::Icy,
            Some("bin") => Format::Bin,
            Some("xb") => Format::XBin,
            Some("msg") => Format::CtrlA,
            Some("png") => Format::Png,
            Some("apng") => Format::Apng,
            _ => Format::Ansi,
        }
    }
}

/// Today's date as `CCYYMMDD` (UTC), the form SAUCE records use.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    date_from_unix(secs)
}

/// Civil date for a Unix timestamp (days-from-civil algorithm).
pub fn date_from_unix(secs: u64) -> String {
    let z = (secs / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}")
}

pub fn read(bytes: &[u8], format: Format, columns: Option<usize>) -> Result<Document, FormatError> {
    let mut doc = match format {
        Format::Mob => mob::parse(bytes)?,
        Format::Bin => binary_text::parse(bytes)?,
        Format::XBin => xbin::parse(bytes)?,
        Format::CtrlA => ctrla::parse(bytes),
        Format::Ansi => match ansimation::detect(bytes) {
            Some(animated) => animated,
            None => ansi::parse(bytes, &ansi::ParseOptions { columns }),
        },
        Format::Icy => icy::parse(bytes)?,
        Format::Png | Format::Apng => {
            return Err(FormatError("PNG images cannot be opened as artwork".into()))
        }
    };
    if doc.extended_colors.is_none() {
        doc.extended_colors = Some(doc.has_extended_colors());
    }
    Ok(doc)
}

pub fn write(
    doc: &Document,
    format: Format,
    options: &EncodeOptions,
) -> Result<Vec<u8>, FormatError> {
    match format {
        Format::Mob => {
            let mut doc = doc.clone();
            if doc.date.is_empty() {
                doc.date = options.date.clone();
            }
            Ok(mob::encode(&doc))
        }
        Format::Bin => binary_text::encode(doc, options),
        Format::XBin => xbin::encode(doc, options),
        Format::CtrlA => Ok(ctrla::encode(doc, options)),
        Format::Ansi => Ok(ansi_encode::encode(doc, options)),
        Format::Png => Ok(render::export_png(doc)),
        Format::Apng => Ok(render::export_apng(doc)),
        Format::Icy => Err(FormatError(
            ".icy files can be read but not written yet".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(date_from_unix(0), "19700101");
        assert_eq!(date_from_unix(951_782_400), "20000229");
        assert_eq!(date_from_unix(1_798_675_200), "20261231");
        assert_eq!(date_from_unix(1_798_675_200 + 86400), "20270101");
    }

    #[test]
    fn extension_mapping_matches_the_legacy_code() {
        let f = |p: &str| Format::from_path(Path::new(p));
        assert_eq!(f("a.ANS"), Format::Ansi);
        assert_eq!(f("a.nfo"), Format::Ansi);
        assert_eq!(f("a"), Format::Ansi);
        assert_eq!(f("a.Msg"), Format::CtrlA);
        assert_eq!(f("a.xb"), Format::XBin);
        assert_eq!(f("a.mob"), Format::Mob);
    }
}
