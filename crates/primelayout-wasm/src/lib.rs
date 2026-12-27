//! The engine as a WebAssembly module, for the designer as a static site.
//!
//! No binding generator: the page writes bytes in, calls, and reads bytes
//! out. Everything that means something is in `primelayout-design`.
//!
//! - `alloc(len) -> ptr`: a buffer for the page to fill. The next call that
//!   takes it also frees it.
//! - `put_font(style, ptr, len)`: a face the site ships. `style` is 0
//!   regular, 1 bold, 2 italic, 3 bold-italic.
//! - `call(op_len, ptr, len) -> ptr`: the buffer is the operation's name,
//!   `op_len` bytes of it, then its JSON body.
//! - `font(ptr, len) -> ptr`: a face of the last render, by id.
//!
//! An answer is `[u32 length][u8 kind][length bytes]`, little-endian, valid
//! until the next call. Kinds: 0 JSON, 1 PDF, 2 HTML, 3 font, 4 nothing.

// Handing bytes across the wasm boundary is the one thing that cannot be
// written without `unsafe`, and this crate is only that.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use primelayout_core::model::Template;
use primelayout_core::{Error, FontStore};
use primelayout_design::{Engine, Reply};
use serde_json::Value;

const STYLES: [&str; 4] = ["regular", "bold", "italic", "bold-italic"];

/// The family the site ships, whatever family a template asks for: a page
/// in a browser cannot read the fonts of the machine it runs on.
const FAMILY: &str = "Inter";

type Faces = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

struct State {
    faces: Faces,
    engine: Engine,
    answer: Vec<u8>,
}

impl State {
    fn new() -> State {
        let faces = Faces::default();
        let shipped = Arc::clone(&faces);
        State {
            faces,
            engine: Engine::new(move |t| load(t, &shipped)),
            answer: Vec::new(),
        }
    }

    fn reply(&mut self, kind: u8, bytes: &[u8]) -> *const u8 {
        self.answer.clear();
        let len = bytes.len() as u32;
        self.answer.extend_from_slice(&len.to_le_bytes());
        self.answer.push(kind);
        self.answer.extend_from_slice(bytes);
        self.answer.as_ptr()
    }
}

fn load(t: &Template, shipped: &Faces) -> primelayout_core::Result<FontStore> {
    let shipped = shipped.lock().unwrap_or_else(|e| e.into_inner());
    let mut store = FontStore::new();
    for f in &t.fonts {
        let bytes = shipped.get(&f.style).ok_or_else(|| {
            Error::at(f.line, format!("the `{}` face is not loaded yet", f.style))
        })?;
        store.insert(&f.id, bytes.clone(), FAMILY);
    }
    Ok(store)
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::new());
}

#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let buffer = vec![0u8; len].into_boxed_slice();
    Box::into_raw(buffer).cast()
}

/// Take back a buffer the page filled.
///
/// # Safety
/// `ptr` and `len` must be those of one `alloc`, not taken back before.
unsafe fn take(ptr: *mut u8, len: usize) -> Vec<u8> {
    // SAFETY: `alloc` made it as a boxed slice of exactly this length.
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) }.into_vec()
}

/// # Safety
/// `ptr` and `len` must come from `alloc`; the buffer is freed.
#[no_mangle]
pub unsafe extern "C" fn put_font(style: usize, ptr: *mut u8, len: usize) {
    // SAFETY: the caller's contract is `take`'s.
    let bytes = unsafe { take(ptr, len) };
    let Some(style) = STYLES.get(style) else {
        return;
    };
    STATE.with_borrow(|s| {
        let mut faces = s.faces.lock().unwrap_or_else(|e| e.into_inner());
        faces.insert((*style).to_string(), bytes);
    });
}

/// # Safety
/// `ptr` and `len` must come from `alloc`; the buffer is freed.
#[no_mangle]
pub unsafe extern "C" fn call(op_len: usize, ptr: *mut u8, len: usize) -> *const u8 {
    // SAFETY: the caller's contract is `take`'s.
    let bytes = unsafe { take(ptr, len) };
    let (op, body) = bytes.split_at(op_len.min(bytes.len()));
    let op = String::from_utf8_lossy(op).into_owned();
    let body: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    STATE.with_borrow_mut(|s| match s.engine.call(&op, &body) {
        Reply::Json(v) => s.reply(0, v.to_string().as_bytes()),
        Reply::File { mime, bytes } => s.reply(if mime.contains("pdf") { 1 } else { 2 }, &bytes),
    })
}

/// # Safety
/// `ptr` and `len` must come from `alloc`; the buffer is freed.
#[no_mangle]
pub unsafe extern "C" fn font(ptr: *mut u8, len: usize) -> *const u8 {
    // SAFETY: the caller's contract is `take`'s.
    let id = unsafe { take(ptr, len) };
    let id = String::from_utf8_lossy(&id).into_owned();
    STATE.with_borrow_mut(|s| match s.engine.font(&id).map(<[u8]>::to_vec) {
        Some(bytes) => s.reply(3, &bytes),
        None => s.reply(4, &[]),
    })
}
