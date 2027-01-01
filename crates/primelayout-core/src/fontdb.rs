//! Finding a face on this machine by family name.
//!
//! A template says `family: Inter` and means "the Inter this machine has".
//! Pointing at a path is the exception — for pinning an exact file — not the
//! way a person writes a report.
//!
//! What the *document* carries is unaffected: the resolved face is embedded
//! in the output (a subset in the PDF), so the report stays self-contained
//! and renders the same everywhere. Resolution is a design-time convenience; the bytes are
//! the deliverable (SPEC §4.1).
//!
//! Scanning reads a few kilobytes per font, not the fonts. A face's family
//! lives in its `name` table, and this module walks the sfnt table directory
//! to read that table and nothing else — the alternative, handing every file
//! on the system to a font parser, means reading a gigabyte of CJK outlines
//! to answer "is this Arial".

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// How deep to walk a font directory. Font trees are shallow (`…/truetype/
/// dejavu/DejaVuSans.ttf` is typical); a bound keeps a symlink loop or a
/// surprising mount from turning a compile into a filesystem crawl.
const MAX_DEPTH: usize = 4;

/// One face: a file, and which face inside it when the file is a collection.
/// The file is a path, or whatever tells apart those someone handed over.
#[derive(Debug, Clone)]
pub struct FaceEntry<P = PathBuf> {
    pub path: P,
    /// Index within a `.ttc` collection; 0 for a plain font file.
    pub index: u32,
    /// Typographic family (name id 16) when present, else the legacy family
    /// (name id 1) — "Inter", not "Inter SemiBold".
    pub family: String,
    /// Typographic subfamily (17) when present, else the legacy one (2):
    /// "Regular", "Bold Italic", "SemiBold", …
    pub subfamily: String,
}

impl<P> FaceEntry<P> {
    /// How well this face answers a request for `style`, higher is better;
    /// `None` when it is the wrong style altogether.
    fn style_score(&self, style: &str) -> Option<u32> {
        let sub = self.subfamily.to_ascii_lowercase();
        let has_bold = sub.contains("bold");
        let has_italic = sub.contains("italic") || sub.contains("oblique");
        // A face whose subfamily carries any other qualifier (Condensed,
        // SemiBold, Display, …) is a worse answer than the plain one, but
        // still an answer — a machine that only has "Arial Narrow" should
        // produce a document, not a diagnostic.
        let plain = matches!(sub.as_str(), "regular" | "book" | "normal" | "roman" | "")
            || sub == "bold"
            || sub == "italic"
            || sub == "oblique"
            || sub == "bold italic"
            || sub == "bold oblique";
        let exact = if plain { 2 } else { 1 };
        let wanted = match style {
            "bold" => (true, false),
            "italic" => (false, true),
            "bold-italic" | "bold italic" => (true, true),
            // Anything unknown is treated as regular; the parser has already
            // rejected the typos it can catch.
            _ => (false, false),
        };
        (wanted == (has_bold, has_italic)).then_some(exact)
    }
}

/// Best face for the first family that has one, in the order given.
///
/// The list is tried in order like a CSS font stack, because a template
/// that names `Inter, Arial, DejaVu Sans` is describing a preference, not
/// a requirement, and a report should still print on the machine that
/// only has the last one.
pub fn find<'a, P>(
    faces: &'a [FaceEntry<P>],
    families: &[String],
    style: &str,
) -> Option<&'a FaceEntry<P>> {
    for wanted in families {
        let wanted = wanted.trim().to_ascii_lowercase();
        if wanted.is_empty() {
            continue;
        }
        let best = faces
            .iter()
            // Only the first face of a file is a candidate: the report
            // carries the file's bytes, and the writers read face 0 of
            // them. Picking face 3 of a collection would measure one
            // typeface and render another. Extracting a face from a
            // collection is SPEC §10 work.
            .filter(|f| f.index == 0)
            .filter(|f| f.family.to_ascii_lowercase() == wanted)
            .filter_map(|f| f.style_score(style).map(|s| (s, f)))
            .max_by_key(|(s, f)| (*s, std::cmp::Reverse(f.subfamily.len())));
        if let Some((_, face)) = best {
            return Some(face);
        }
    }
    None
}

pub struct SystemFonts {
    faces: Vec<FaceEntry>,
}

impl SystemFonts {
    /// [`find`] among the faces of this machine.
    pub fn find(&self, families: &[String], style: &str) -> Option<&FaceEntry> {
        find(&self.faces, families, style)
    }

    /// Every family name known, sorted — what a diagnostic offers when a
    /// template names something this machine does not have.
    pub fn families(&self) -> Vec<String> {
        let set: BTreeSet<&str> = self.faces.iter().map(|f| f.family.as_str()).collect();
        set.into_iter().map(str::to_string).collect()
    }

    pub fn len(&self) -> usize {
        self.faces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }
}

/// The machine's fonts, scanned once per process.
pub fn system() -> &'static SystemFonts {
    static FONTS: OnceLock<SystemFonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut faces = Vec::new();
        for dir in font_dirs() {
            walk(&dir, 0, &mut faces);
        }
        // Stable order regardless of how the filesystem enumerates, so two
        // machines with the same fonts resolve the same face.
        faces.sort_by(|a, b| {
            (&a.family, &a.subfamily, &a.path, a.index).cmp(&(
                &b.family,
                &b.subfamily,
                &b.path,
                b.index,
            ))
        });
        SystemFonts { faces }
    })
}

fn font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |p: Option<PathBuf>| {
        if let Some(p) = p {
            if p.is_dir() {
                dirs.push(p);
            }
        }
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);

    if cfg!(windows) {
        let win = std::env::var_os("SystemRoot")
            .map_or_else(|| PathBuf::from("C:/Windows"), PathBuf::from);
        push(Some(win.join("Fonts")));
        // Per-user installs, which is where anything installed without
        // administrator rights lands.
        push(
            std::env::var_os("LOCALAPPDATA")
                .map(|p| PathBuf::from(p).join("Microsoft/Windows/Fonts")),
        );
    } else if cfg!(target_os = "macos") {
        push(Some(PathBuf::from("/System/Library/Fonts")));
        push(Some(PathBuf::from("/Library/Fonts")));
        push(home.clone().map(|h| h.join("Library/Fonts")));
    } else {
        push(Some(PathBuf::from("/usr/share/fonts")));
        push(Some(PathBuf::from("/usr/local/share/fonts")));
        push(home.clone().map(|h| h.join(".fonts")));
        push(home.map(|h| h.join(".local/share/fonts")));
    }
    dirs
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<FaceEntry>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            walk(&path, depth + 1, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if matches!(ext.as_str(), "ttf" | "otf" | "ttc" | "otc") {
            read_faces(&path, out);
        }
    }
}

// ------------------------------------------------------- sfnt `name` reader

/// Append every face `path` describes. Unreadable or unrecognised files are
/// skipped in silence: a font directory is allowed to contain junk, and a
/// report engine is not a font validator.
fn read_faces(path: &Path, out: &mut Vec<FaceEntry>) {
    if let Ok(mut file) = File::open(path) {
        out.extend(faces_in(&mut file, path.to_path_buf()).unwrap_or_default());
    }
}

/// The faces of a font file already in memory, each marked with `path`; none
/// when it is not a font.
pub fn faces_of<P: Clone>(bytes: &[u8], path: P) -> Vec<FaceEntry<P>> {
    faces_in(&mut Cursor::new(bytes), path).unwrap_or_default()
}

fn faces_in<P: Clone>(file: &mut (impl Read + Seek), path: P) -> Option<Vec<FaceEntry<P>>> {
    let mut tag = [0u8; 4];
    file.read_exact(&mut tag).ok()?;
    let offsets = if &tag == b"ttcf" {
        let mut head = [0u8; 8];
        file.read_exact(&mut head).ok()?;
        let count = u32::from_be_bytes([head[4], head[5], head[6], head[7]]).min(64) as usize;
        let mut buf = vec![0u8; count * 4];
        file.read_exact(&mut buf).ok()?;
        buf.as_chunks()
            .0
            .iter()
            .map(|c| u32::from_be_bytes(*c))
            .collect()
    } else {
        vec![0u32]
    };

    let mut faces = Vec::new();
    for (index, offset) in offsets.into_iter().enumerate() {
        if let Some((family, subfamily)) = read_names(file, u64::from(offset)) {
            faces.push(FaceEntry {
                path: path.clone(),
                index: index as u32,
                family,
                subfamily,
            });
        }
    }
    Some(faces)
}

/// Family and subfamily of the face whose sfnt header starts at `base`.
fn read_names(file: &mut (impl Read + Seek), base: u64) -> Option<(String, String)> {
    // Offset table: sfntVersion(4) numTables(2) …
    let mut header = [0u8; 12];
    file.seek(SeekFrom::Start(base)).ok()?;
    file.read_exact(&mut header).ok()?;
    let num_tables = u16::from_be_bytes([header[4], header[5]]) as usize;
    if num_tables == 0 || num_tables > 512 {
        return None;
    }

    let mut dir = vec![0u8; num_tables * 16];
    file.read_exact(&mut dir).ok()?;
    let (mut name_off, mut name_len) = (0u64, 0usize);
    for entry in dir.as_chunks::<16>().0 {
        if &entry[0..4] == b"name" {
            name_off = u64::from(u32::from_be_bytes([
                entry[8], entry[9], entry[10], entry[11],
            ]));
            name_len = u32::from_be_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
            break;
        }
    }
    // 1 MiB is far past any real name table; the cap keeps a corrupt length
    // from becoming an allocation.
    if name_len == 0 || name_len > (1 << 20) {
        return None;
    }

    let mut table = vec![0u8; name_len];
    file.seek(SeekFrom::Start(name_off)).ok()?;
    file.read_exact(&mut table).ok()?;

    let count = u16::from_be_bytes([*table.get(2)?, *table.get(3)?]) as usize;
    let strings = u16::from_be_bytes([*table.get(4)?, *table.get(5)?]) as usize;

    // Prefer the typographic names (16/17) over the legacy ones (1/2): the
    // legacy pair splits "Inter SemiBold" into a family of its own, which is
    // exactly the family a template does *not* name.
    let mut best: [Option<(u32, String)>; 4] = [None, None, None, None];
    for i in 0..count {
        let rec = table.get(6 + i * 12..6 + i * 12 + 12)?;
        let platform = u16::from_be_bytes([rec[0], rec[1]]);
        let encoding = u16::from_be_bytes([rec[2], rec[3]]);
        let language = u16::from_be_bytes([rec[4], rec[5]]);
        let name_id = u16::from_be_bytes([rec[6], rec[7]]);
        let len = u16::from_be_bytes([rec[8], rec[9]]) as usize;
        let off = u16::from_be_bytes([rec[10], rec[11]]) as usize;

        let slot = match name_id {
            1 => 0,
            2 => 1,
            16 => 2,
            17 => 3,
            _ => continue,
        };
        let bytes = table.get(strings + off..strings + off + len)?;
        let text = decode(platform, encoding, bytes)?;
        if text.trim().is_empty() {
            continue;
        }
        // English first, then anything: a face labelled only in Japanese is
        // still a face, and naming it is better than dropping it.
        let score = match (platform, language) {
            (3, 0x0409) => 3,
            (1, 0) => 2,
            _ => 1,
        };
        if best[slot].as_ref().is_none_or(|(s, _)| *s < score) {
            best[slot] = Some((score, text));
        }
    }

    let family = best[2].take().or_else(|| best[0].take())?.1;
    let subfamily = best[3]
        .take()
        .or_else(|| best[1].take())
        .map_or_else(|| "Regular".to_string(), |(_, t)| t);
    Some((family.trim().to_string(), subfamily.trim().to_string()))
}

/// Decode a name record. Windows records are UTF-16BE; Macintosh Roman is
/// close enough to Latin-1 for the ASCII family names this needs.
fn decode(platform: u16, encoding: u16, bytes: &[u8]) -> Option<String> {
    match platform {
        3 | 0 => {
            if !bytes.len().is_multiple_of(2) {
                return None;
            }
            let units: Vec<u16> = bytes
                .as_chunks()
                .0
                .iter()
                .map(|c| u16::from_be_bytes(*c))
                .collect();
            String::from_utf16(&units).ok()
        }
        1 if encoding == 0 => Some(bytes.iter().map(|b| char::from(*b)).collect()),
        _ => None,
    }
}
