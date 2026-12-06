//! WebAssembly interface for `libtextmode`, as plain C-ABI exports (no wasm-bindgen).
//!
//! Protocol: the host calls `m2_alloc`, copies bytes in, calls `m2_convert` or `m2_info`, then
//! reads the output through `m2_result_ptr`/`m2_result_len` (or the message through
//! `m2_error_ptr`/`m2_error_len` when the call returned non-zero) and releases buffers with
//! `m2_free`. Extensions are passed as text (`"ans"`, `"xb"`, `"mob"`, `"png"` ...) so the host
//! needs no format table, and the SAUCE date is passed in because wasm has no clock.

use libtextmode::document::{Document, EncodeOptions};
use libtextmode::formats::{self, Format};
use libtextmode::json::{self, Value};
use std::cell::RefCell;
use std::path::Path;

thread_local! {
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static ERROR: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn format_of(ext: &str) -> Format {
    Format::from_path(Path::new(&format!("x.{ext}")))
}

fn load(input: &[u8], in_ext: &str, columns: u32) -> Result<Document, String> {
    let columns = (columns != 0).then_some(columns as usize);
    formats::read(input, format_of(in_ext), columns).map_err(|e| e.to_string())
}

/// Convert `input` (format `in_ext`) to `out_ext`; `date` is the `CCYYMMDD` SAUCE stamp and
/// `columns` overrides the ANSI width (0 = detect). Safe-Rust core of [`m2_convert`].
pub fn convert(
    input: &[u8],
    in_ext: &str,
    out_ext: &str,
    date: &str,
    columns: u32,
) -> Result<Vec<u8>, String> {
    let doc = load(input, in_ext, columns)?;
    let options = EncodeOptions {
        date: date.to_string(),
        ..Default::default()
    };
    formats::write(&doc, format_of(out_ext), &options).map_err(|e| e.to_string())
}

/// Summary of a file as a JSON object.
pub fn info(input: &[u8], in_ext: &str, columns: u32) -> Result<String, String> {
    let d = load(input, in_ext, columns)?;
    let s = |t: &str| json::write(&Value::Str(t.to_string()));
    Ok(format!(
        "{{\"columns\":{},\"rows\":{},\"title\":{},\"author\":{},\"group\":{},\"font\":{},\"ice_colors\":{},\"layers\":{},\"frames\":{}}}",
        d.columns,
        d.rows,
        s(&d.title),
        s(&d.author),
        s(&d.group),
        s(&d.font_name),
        d.ice_colors,
        d.layers.len(),
        d.animation.as_ref().map_or(0, |a| a.frames.len()),
    ))
}

fn finish(r: Result<Vec<u8>, String>) -> i32 {
    match r {
        Ok(bytes) => {
            RESULT.with(|c| *c.borrow_mut() = bytes);
            0
        }
        Err(e) => {
            ERROR.with(|c| *c.borrow_mut() = e.into_bytes());
            1
        }
    }
}

/// # Safety
/// `ptr` must be valid for reads of `len` bytes (or `len` must be 0).
unsafe fn slice<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(ptr, len)
    }
}

unsafe fn text<'a>(ptr: *const u8, len: usize) -> &'a str {
    std::str::from_utf8(slice(ptr, len)).unwrap_or("")
}

#[no_mangle]
pub extern "C" fn m2_alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `ptr`/`len` must come from a matching `m2_alloc(len)` call, freed once.
#[no_mangle]
pub unsafe extern "C" fn m2_free(ptr: *mut u8, len: usize) {
    drop(Vec::from_raw_parts(ptr, len.max(1), len.max(1)));
}

/// Returns 0 on success (output via `m2_result_*`), 1 on failure (message via `m2_error_*`).
///
/// # Safety
/// Every pointer must be valid for reads of its length.
#[no_mangle]
pub unsafe extern "C" fn m2_convert(
    input: *const u8,
    input_len: usize,
    in_ext: *const u8,
    in_ext_len: usize,
    out_ext: *const u8,
    out_ext_len: usize,
    date: *const u8,
    date_len: usize,
    columns: u32,
) -> i32 {
    finish(convert(
        slice(input, input_len),
        text(in_ext, in_ext_len),
        text(out_ext, out_ext_len),
        text(date, date_len),
        columns,
    ))
}

/// Like `m2_convert` but the result is a JSON summary.
///
/// # Safety
/// Every pointer must be valid for reads of its length.
#[no_mangle]
pub unsafe extern "C" fn m2_info(
    input: *const u8,
    input_len: usize,
    in_ext: *const u8,
    in_ext_len: usize,
    columns: u32,
) -> i32 {
    finish(info(slice(input, input_len), text(in_ext, in_ext_len), columns).map(String::into_bytes))
}

#[no_mangle]
pub extern "C" fn m2_result_ptr() -> *const u8 {
    RESULT.with(|c| c.borrow().as_ptr())
}
#[no_mangle]
pub extern "C" fn m2_result_len() -> usize {
    RESULT.with(|c| c.borrow().len())
}
#[no_mangle]
pub extern "C" fn m2_error_ptr() -> *const u8 {
    ERROR.with(|c| c.borrow().as_ptr())
}
#[no_mangle]
pub extern "C" fn m2_error_len() -> usize {
    ERROR.with(|c| c.borrow().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANS: &[u8] = b"\x1b[1;31mHello\x1b[0m world\r\n";

    #[test]
    fn converts_ansi_to_png_and_xbin() {
        let png = convert(ANS, "ans", "png", "20260101", 0).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 13, 10, 26, 10]);
        let xb = convert(ANS, "ans", "xb", "20260101", 0).unwrap();
        assert_eq!(&xb[..4], b"XBIN");
        let back = convert(&xb, "xb", "ans", "20260101", 0).unwrap();
        assert!(back.windows(5).any(|w| w == b"Hello"));
    }

    #[test]
    fn info_is_json() {
        let j = info(ANS, "ans", 0).unwrap();
        assert!(json::parse(&j).is_ok(), "{j}");
        assert!(j.contains("\"columns\":80"), "{j}");
    }

    #[test]
    fn errors_surface_through_the_c_abi() {
        let junk = b"not a png";
        let status = unsafe { m2_info(junk.as_ptr(), junk.len(), b"icy".as_ptr(), 3, 0) };
        assert_eq!(status, 1);
        let msg = unsafe { std::slice::from_raw_parts(m2_error_ptr(), m2_error_len()) };
        assert!(!msg.is_empty());
    }

    #[test]
    fn c_abi_round_trip_with_alloc() {
        let p = m2_alloc(ANS.len());
        unsafe { std::ptr::copy_nonoverlapping(ANS.as_ptr(), p, ANS.len()) };
        let status = unsafe {
            m2_convert(
                p,
                ANS.len(),
                b"ans".as_ptr(),
                3,
                b"mob".as_ptr(),
                3,
                b"20260101".as_ptr(),
                8,
                0,
            )
        };
        assert_eq!(status, 0);
        assert!(m2_result_len() > 10);
        unsafe { m2_free(p, ANS.len()) };
    }
}
