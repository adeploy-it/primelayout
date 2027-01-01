//! The engine for programs in other languages. `bindings/` has the packages
//! made with it: each picks the way in that suits its language.
//!
//! - a **C library**, for Python and C#: [`primelayout_call`] and
//!   [`primelayout_free`];
//! - the same built for **WebAssembly**, for JavaScript, which also needs
//!   [`primelayout_alloc`];
//! - a **program**, `primelayout-render`, for PHP: a message on standard
//!   input, its answer on standard output.
//!
//! All three carry the same bytes ([`answer`]). A message is a list of
//! parts, each `[u32 length, little-endian][bytes]`: first the request, the
//! JSON of `docs/API.md`, then any number of font files. An answer is one
//! byte that says what follows: `P` a PDF, `H` an HTML page, `E` an error,
//! the JSON of `docs/API.md` again.

// Bytes cross a C boundary here, and nothing else happens in this crate.
#![allow(unsafe_code)]

use primelayout_render::{error, make, Made, Refused};

const PDF: u8 = b'P';
const HTML: u8 = b'H';
const ERROR: u8 = b'E';

/// Room for the deepest template the parser lets through: threads of the
/// calling program can be much smaller than its first.
#[cfg(not(target_family = "wasm"))]
const STACK: usize = 16 << 20;

/// The whole conversation: a message in, its answer out.
pub fn answer(message: &[u8]) -> Vec<u8> {
    let (kind, bytes) = match guarded(message) {
        Ok(Made::Pdf(bytes)) => (PDF, bytes),
        Ok(Made::Html(bytes)) => (HTML, bytes),
        Err(Refused::Request(e) | Refused::Report(e)) => (ERROR, e.to_string().into_bytes()),
    };
    let mut out = Vec::with_capacity(bytes.len() + 1);
    out.push(kind);
    out.extend_from_slice(&bytes);
    out
}

/// A defect of ours must not take the calling program down.
#[cfg(not(target_family = "wasm"))]
fn guarded(message: &[u8]) -> Result<Made, Refused> {
    let internal = |why: &str| Refused::Report(error("internal", why, 0));
    std::thread::scope(|scope| {
        let report = std::thread::Builder::new()
            .name("primelayout".into())
            .stack_size(STACK)
            .spawn_scoped(scope, || render(message))
            .map_err(|e| internal(&format!("no thread for the report: {e}")))?;
        report.join().unwrap_or_else(|panic| {
            let why = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("no reason given");
            Err(internal(&format!("a defect of PrimeLayout: {why}")))
        })
    })
}

/// Here a panic is a trap, which the page catches.
#[cfg(target_family = "wasm")]
fn guarded(message: &[u8]) -> Result<Made, Refused> {
    render(message)
}

fn render(message: &[u8]) -> Result<Made, Refused> {
    let parts = parts(message).filter(|p| !p.is_empty());
    let Some(parts) = parts else {
        let message = "the message is cut short";
        return Err(Refused::Request(error("request", message, 0)));
    };
    make(parts[0], &parts[1..])
}

fn parts(mut message: &[u8]) -> Option<Vec<&[u8]>> {
    let mut parts = Vec::new();
    while !message.is_empty() {
        let (len, rest) = message.split_first_chunk::<4>()?;
        let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*len) as usize)?;
        parts.push(part);
        message = rest;
    }
    Some(parts)
}

/// Answer the message of `len` bytes at `message`. The answer is as long as
/// `answer_len` then says, and goes back to [`primelayout_free`].
///
/// # Safety
/// `message` must point to `len` bytes, and `answer_len` to room for a
/// number.
#[no_mangle]
pub unsafe extern "C" fn primelayout_call(
    message: *const u8,
    len: usize,
    answer_len: *mut usize,
) -> *mut u8 {
    // SAFETY: the caller's contract; an empty message may come as null.
    let message = match len {
        0 => &[],
        _ => unsafe { std::slice::from_raw_parts(message, len) },
    };
    let answer = answer(message).into_boxed_slice();
    // SAFETY: the caller's contract.
    unsafe { answer_len.write(answer.len()) };
    Box::into_raw(answer).cast()
}

/// # Safety
/// `bytes` and `len` must be those of one answer, or of one
/// [`primelayout_alloc`], not given back before.
#[no_mangle]
pub unsafe extern "C" fn primelayout_free(bytes: *mut u8, len: usize) {
    // SAFETY: both were made as boxed slices of exactly this length.
    drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes, len)) });
}

/// Room for a message, where the caller has no memory of its own to point
/// to: WebAssembly.
#[no_mangle]
pub extern "C" fn primelayout_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}
