//! Text measurement: how wide is this string, in this face, at this size.
//!
//! Every wrong answer here becomes a line that overflows its box on the
//! page, so measuring and drawing share one routine: [`Faces::shape`] maps
//! characters to glyphs through the face's `cmap`, takes advances from
//! `hmtx` and pair kerning from `kern`, and both the layout engine (to break
//! lines) and the PDF writer (to place glyphs) read its answer. They cannot
//! disagree about a width because there is only one place a width comes from.

use std::collections::BTreeMap;

use ttf_parser::{Face, GlyphId};

use crate::error::{Error, Result};
use crate::model::{Mm, MM_PER_PT};

/// The faces a compile needs, owned and keyed by `@font` id.
///
/// Separate from [`Faces`] because `ttf_parser::Face` borrows the bytes it
/// parses: one struct holding both would be self-referential.
#[derive(Debug, Default)]
pub struct FontStore {
    fonts: BTreeMap<String, Stored>,
}

#[derive(Debug)]
struct Stored {
    bytes: Vec<u8>,
    /// The family the face actually turned out to be. A template that asks
    /// for `Inter, Arial` and gets Arial must say Arial in the document it
    /// produces — the `@font` header is a record of what is embedded, not of
    /// what was hoped for.
    family: String,
}

impl FontStore {
    pub fn new() -> FontStore {
        FontStore::default()
    }

    pub fn insert(&mut self, id: impl Into<String>, bytes: Vec<u8>, family: impl Into<String>) {
        self.fonts.insert(
            id.into(),
            Stored {
                bytes,
                family: family.into(),
            },
        );
    }

    pub fn get(&self, id: &str) -> Option<&[u8]> {
        self.fonts.get(id).map(|f| f.bytes.as_slice())
    }

    pub fn family(&self, id: &str) -> Option<&str> {
        self.fonts.get(id).map(|f| f.family.as_str())
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    /// Parse every face once, for the duration of a compile.
    pub fn faces(&self) -> Result<Faces<'_>> {
        let mut map = BTreeMap::new();
        for (id, font) in &self.fonts {
            let face = Face::parse(&font.bytes, 0)
                .map_err(|e| Error::new(format!("font `{id}` failed to parse: {e}")))?;
            let units_per_em = f64::from(face.units_per_em().max(1));
            map.insert(id.as_str(), LoadedFace { face, units_per_em });
        }
        Ok(Faces { map })
    }
}

pub struct Faces<'a> {
    map: BTreeMap<&'a str, LoadedFace<'a>>,
}

struct LoadedFace<'a> {
    face: Face<'a>,
    units_per_em: f64,
}

/// One glyph of a shaped run: which glyph, how far the pen moves after it
/// (kerning against the next glyph included), and which character it draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub glyph: u16,
    /// Pen advance in millimetres.
    pub advance: Mm,
    /// Index of the character, in the shaped string, this glyph draws.
    pub char_index: usize,
    /// Byte offset of that character in the shaped string, and its length.
    pub byte_start: usize,
    pub byte_len: usize,
}

/// Vertical metrics of a face at a size, in millimetres. `descent` is
/// negative, as it is in the face.
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub ascent: Mm,
    pub descent: Mm,
}

impl Metrics {
    pub fn height(&self) -> Mm {
        self.ascent - self.descent
    }
}

/// A half-open range of characters (Unicode scalars), which is what a run
/// addresses. Wrapping returns these rather than substrings so that
/// nothing downstream has to re-derive an offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn is_empty(&self) -> bool {
        self.start >= self.end
    }
}

impl<'a> Faces<'a> {
    fn face(&self, id: &str) -> Result<&LoadedFace<'a>> {
        self.map
            .get(id)
            .ok_or_else(|| Error::new(format!("no font `{id}` was loaded for this compile")))
    }

    /// Glyphs for `text`, one per character, with advances in millimetres.
    ///
    /// No shaping beyond the `cmap`: one character, one glyph, which is
    /// what keeps a character range and a glyph range the same thing. A
    /// character the face lacks maps to glyph 0 (`.notdef`) and still
    /// advances, so a missing glyph shows up as a box on the page and as a
    /// diagnostic, never as text that silently shifts. Kerning comes from
    /// the legacy `kern` table; GPOS kerning and ligatures need a shaper,
    /// which is SPEC §10 territory.
    pub fn shape(&self, font: &str, size_pt: f64, text: &str) -> Result<Vec<Placed>> {
        let loaded = self.face(font)?;
        let face = &loaded.face;
        let scale = size_pt * MM_PER_PT / loaded.units_per_em;
        let mut out: Vec<Placed> = Vec::with_capacity(text.len());
        for (i, (byte, c)) in text.char_indices().enumerate() {
            let gid = face.glyph_index(c).unwrap_or(GlyphId(0));
            let advance = f64::from(face.glyph_hor_advance(gid).unwrap_or(0)) * scale;
            if let Some(prev) = out.last_mut() {
                prev.advance += f64::from(kerning(face, GlyphId(prev.glyph), gid)) * scale;
            }
            out.push(Placed {
                glyph: gid.0,
                advance,
                char_index: i,
                byte_start: byte,
                byte_len: c.len_utf8(),
            });
        }
        Ok(out)
    }

    /// Width of `text` in millimetres.
    pub fn width(&self, font: &str, size_pt: f64, text: &str) -> Result<Mm> {
        Ok(self
            .shape(font, size_pt, text)?
            .iter()
            .map(|g| g.advance)
            .sum())
    }

    /// Characters of `text` the face has no glyph for. Spaces and other
    /// whitespace are not reported: a face without a glyph for U+0020 still
    /// advances by its `.notdef` width and draws nothing visible.
    pub fn missing(&self, font: &str, text: &str) -> Result<Vec<char>> {
        let face = &self.face(font)?.face;
        let mut out: Vec<char> = text
            .chars()
            .filter(|c| !c.is_whitespace() && face.glyph_index(*c).is_none())
            .collect();
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }

    pub fn metrics(&self, font: &str, size_pt: f64) -> Result<Metrics> {
        let loaded = self.face(font)?;
        let scale = size_pt * MM_PER_PT / loaded.units_per_em;
        Ok(Metrics {
            ascent: f64::from(loaded.face.ascender()) * scale,
            descent: f64::from(loaded.face.descender()) * scale,
        })
    }

    /// Greedy line breaking at spaces, returning one span per line.
    ///
    /// A word wider than the box on its own is split at the last character
    /// that fits: leaving it to overflow would produce a page whose geometry
    /// does not match what it draws.
    pub fn wrap(&self, font: &str, size_pt: f64, text: &str, max_w: Mm) -> Result<Vec<Span>> {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return Ok(vec![Span { start: 0, end: 0 }]);
        }

        let mut lines = Vec::new();
        let mut start = 0usize;
        let mut cursor = 0usize;

        while cursor < chars.len() {
            // The next word, plus the run of spaces before it.
            let word_start = cursor;
            while cursor < chars.len() && chars[cursor] == ' ' {
                cursor += 1;
            }
            while cursor < chars.len() && chars[cursor] != ' ' {
                cursor += 1;
            }
            let candidate = slice(&chars, start, cursor);
            let fits = self.width(font, size_pt, &candidate)? <= max_w;
            if fits {
                continue;
            }
            if word_start == start {
                // The first word of the line does not fit on its own: split
                // it at the last character that does.
                let end = self.hard_split(font, size_pt, &chars, start, cursor, max_w)?;
                lines.push(Span { start, end });
                start = end;
                cursor = end;
                continue;
            }
            // Break before this word; the space between lines belongs to
            // neither, and stays in the content uncovered by any run. The
            // cursor rewinds so the word is reconsidered as a line opener,
            // which is what gives it its own chance to be hard-split.
            let end = trim_end(&chars, start, word_start);
            lines.push(Span { start, end });
            start = skip_spaces(&chars, word_start);
            cursor = start;
        }

        let end = trim_end(&chars, start, chars.len());
        if end > start || lines.is_empty() {
            lines.push(Span { start, end });
        }
        Ok(lines)
    }

    /// Longest prefix of `chars[start..limit]` that fits, at least one char.
    fn hard_split(
        &self,
        font: &str,
        size_pt: f64,
        chars: &[char],
        start: usize,
        limit: usize,
        max_w: Mm,
    ) -> Result<usize> {
        let mut end = start + 1;
        while end < limit {
            let text = slice(chars, start, end + 1);
            if self.width(font, size_pt, &text)? > max_w {
                break;
            }
            end += 1;
        }
        Ok(end)
    }
}

/// Horizontal pair kerning from the `kern` table, in font units.
fn kerning(face: &Face, left: GlyphId, right: GlyphId) -> i16 {
    let Some(kern) = face.tables().kern else {
        return 0;
    };
    kern.subtables
        .into_iter()
        .filter(|st| st.horizontal && !st.variable && !st.has_cross_stream)
        .find_map(|st| st.glyphs_kerning(left, right))
        .unwrap_or(0)
}

fn slice(chars: &[char], start: usize, end: usize) -> String {
    chars[start..end.min(chars.len())].iter().collect()
}

fn trim_end(chars: &[char], start: usize, mut end: usize) -> usize {
    while end > start && chars[end - 1] == ' ' {
        end -= 1;
    }
    end
}

fn skip_spaces(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() && chars[i] == ' ' {
        i += 1;
    }
    i
}
