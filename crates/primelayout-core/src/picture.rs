//! Pictures: reading what a template or its data carries as base64, and
//! making sure it is a picture before a page depends on it (SPEC §4.6, §6.7).

use std::cell::RefCell;
use std::collections::HashMap;

use base64::alphabet;
use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
use base64::Engine as _;

/// A picture may be small in bytes and enormous unpacked (SPEC §9).
pub const MAX_PIXELS: u64 = 50_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureKind {
    Png,
    Jpeg,
}

impl PictureKind {
    pub fn mime(self) -> &'static str {
        match self {
            PictureKind::Png => "image/png",
            PictureKind::Jpeg => "image/jpeg",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Picture {
    pub kind: PictureKind,
    pub bytes: Vec<u8>,
    /// Pixels.
    pub w: u32,
    pub h: u32,
}

/// The base64 of a text that is that or a `data:` URL, without the line
/// breaks mail and databases like to put in it, which are spaces by the time
/// an expression has gone through them.
pub fn packed(text: &str) -> String {
    let text = text.trim();
    let body = match text.strip_prefix("data:") {
        Some(url) => url.split_once(";base64,").map_or("", |(_, b)| b),
        None => text,
    };
    body.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Read base64, or a `data:` URL that holds it.
pub fn read(text: &str) -> Result<Picture, String> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    let bytes = LENIENT.decode(packed(text));
    let bytes = bytes.map_err(|_| "this is not a picture in base64")?;
    check(bytes)
}

fn check(bytes: Vec<u8>) -> Result<Picture, String> {
    let (kind, size) = match bytes.get(..3) {
        Some(b"\x89PN") => (PictureKind::Png, png(&bytes)),
        Some(b"\xff\xd8\xff") => (PictureKind::Jpeg, jpeg(&bytes)),
        _ => return Err("only PNG and JPEG pictures can be printed".to_string()),
    };
    let (w, h) = size.ok_or("the picture is damaged or incomplete")?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(format!("the picture is too large: {w} × {h} pixels"));
    }
    Ok(Picture { kind, bytes, w, h })
}

/// The size of a PNG, if every chunk is whole. A file cut short in transit is
/// common, and it has to be found here and not halfway through the PDF.
fn png(b: &[u8]) -> Option<(u32, u32)> {
    let mut at = b.strip_prefix(b"\x89PNG\r\n\x1a\n")?;
    let mut size = None;
    let mut pixels = false;
    let table = crc_table();
    loop {
        let len = u32::from_be_bytes(at.get(..4)?.try_into().ok()?) as usize;
        let body = at.get(4..len.checked_add(8)?)?;
        let crc = at.get(len + 8..len + 12)?;
        let sum = body
            .iter()
            .fold(u32::MAX, |c, b| table[usize::from(c as u8 ^ b)] ^ (c >> 8));
        if (!sum).to_be_bytes() != crc {
            return None;
        }
        let (kind, data) = body.split_at(4);
        match kind {
            b"IHDR" => {
                let side =
                    |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?));
                size = Some((side(0)?, side(4)?)).filter(|(w, h)| *w > 0 && *h > 0);
            }
            b"IDAT" => pixels = true,
            b"IEND" => return size.filter(|_| pixels),
            _ => {}
        }
        at = &at[len + 12..];
    }
}

fn crc_table() -> [u32; 256] {
    std::array::from_fn(|n| {
        (0..8).fold(n as u32, |c, _| match c & 1 {
            1 => 0xEDB8_8320 ^ (c >> 1),
            _ => c >> 1,
        })
    })
}

/// The size of a JPEG that has its pixels and its end.
fn jpeg(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2;
    let mut size = None;
    loop {
        // Markers may be padded with any number of 0xFF.
        while *b.get(i)? == 0xFF && *b.get(i + 1)? == 0xFF {
            i += 1;
        }
        let marker = (*b.get(i)? == 0xFF).then(|| b.get(i + 1))??;
        let len = usize::from(u16::from_be_bytes(b.get(i + 2..i + 4)?.try_into().ok()?));
        let body = b.get(i + 4..i + 2 + len)?;
        match marker {
            // Start of frame, of any sort but the tables that share the range.
            0xC0..=0xCF if ![0xC4, 0xC8, 0xCC].contains(marker) => {
                let side = |i: usize| {
                    Some(u32::from(u16::from_be_bytes([
                        *body.get(i)?,
                        *body.get(i + 1)?,
                    ])))
                };
                size = Some((side(3)?, side(1)?)).filter(|(w, h)| *w > 0 && *h > 0);
            }
            // The pixels follow, up to the end marker.
            0xDA => return size.filter(|_| b[i..].windows(2).any(|w| w == [0xFF, 0xD9])),
            _ => {}
        }
        i += 2 + len;
    }
}

/// The pictures of one report, each kept once however many rows show it.
#[derive(Default)]
pub(crate) struct Album {
    seen: RefCell<HashMap<String, Result<usize, String>>>,
    kept: RefCell<Vec<Picture>>,
}

impl Album {
    /// The picture some text holds, as an index into [`Album::into_kept`],
    /// with its size in pixels.
    pub fn get(&self, text: &str) -> Result<(usize, f64, f64), String> {
        let text = packed(text);
        let known = self.seen.borrow().get(&text).cloned();
        let found = known.unwrap_or_else(|| {
            let added = read(&text).map(|p| {
                let mut kept = self.kept.borrow_mut();
                kept.push(p);
                kept.len() - 1
            });
            let mut seen = self.seen.borrow_mut();
            seen.insert(text, added.clone());
            added
        });
        let i = found?;
        let kept = self.kept.borrow();
        Ok((i, f64::from(kept[i].w), f64::from(kept[i].h)))
    }

    pub fn into_kept(self) -> Vec<Picture> {
        self.kept.into_inner()
    }
}
