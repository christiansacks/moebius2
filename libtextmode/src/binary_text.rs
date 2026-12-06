//! Binary Text (`.bin`): raw `character, attribute` pairs, no header.

use crate::document::{
    base_document, cells_from_pairs, split_sauce, Document, EncodeOptions, FormatError,
};
use crate::sauce::{self, RecordKind};

/// Read a `.bin` file. The width comes from SAUCE (half the width is stored); 160 columns otherwise.
pub fn parse(bytes: &[u8]) -> Result<Document, FormatError> {
    let (sauce, body) = split_sauce(bytes);
    let columns = sauce.as_ref().map_or(160, |s| s.columns() as usize);
    if columns == 0 || !body.len().is_multiple_of(columns * 2) {
        return Err(FormatError(
            "Error parsing BinaryText file: unexpected number of rows".into(),
        ));
    }
    let rows = body.len() / columns / 2;
    let data = cells_from_pairs(columns * rows, body);
    Ok(base_document(sauce, columns, rows, data))
}

pub(crate) fn encode_cells(doc: &Document) -> Result<Vec<u8>, FormatError> {
    if !doc.columns.is_multiple_of(2) {
        return Err(FormatError(
            "Cannot save in Binary Text format with an odd number of columns.".into(),
        ));
    }
    let mut out = Vec::with_capacity(doc.data.len() * 2);
    for b in &doc.data {
        out.push(b.code);
        out.push((doc.c64_background.unwrap_or(b.bg) << 4).wrapping_add(b.fg));
    }
    Ok(out)
}

pub fn encode(doc: &Document, options: &EncodeOptions) -> Result<Vec<u8>, FormatError> {
    let bytes = encode_cells(doc)?;
    if options.save_without_sauce {
        return Ok(bytes);
    }
    Ok(sauce::append_record(
        doc,
        bytes,
        RecordKind::Bin,
        &options.date,
    ))
}
