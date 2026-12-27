//! Drawing [`Out`] as PDF.
//!
//! This module makes no layout decisions. Every position it writes was
//! decided in `compile.rs`; what it adds is the PDF side of the bargain:
//!
//! - **Glyphs, not strings.** Each run is shaped with [`Faces::shape`], the
//!   same routine that broke the lines, and drawn glyph by glyph with the
//!   advances it measured. The page and the layout cannot disagree about a
//!   width.
//! - **Subset fonts.** krilla embeds only the glyphs a document uses, so a
//!   one-page invoice carries a few kilobytes of font, not the whole face.
//! - **A structure tree.** The engine knows which text is a heading, which
//!   row is a table header and which text is page furniture, because it
//!   wrote the content layer itself. That becomes a tagged PDF: headings,
//!   paragraphs and tables for screen readers and text extraction, headers
//!   and footers marked as artifacts so they are skipped.

use std::collections::HashMap;
use std::num::NonZeroU16;

use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{Path, PathBuilder, Point, Rect, Size, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::num::NormalizedF32;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::PageSettings;
use krilla::paint::{Fill, LineJoin, Stroke};
use krilla::surface::Surface;
use krilla::tagging::{
    Artifact, ArtifactType, ContentTag, Identifier, SpanTag, TableHeaderScope, Tag, TagGroup,
    TagTree,
};
use krilla::text::{Font, GlyphId, KrillaGlyph};
use krilla::{Document, SerializeSettings};

use crate::chart::{Cmd, Mark};
use crate::error::{Error, Result};
use crate::measure::{Faces, FontStore, Placed};
use crate::model::{Color, Mm, MM_PER_PT};
use crate::out::{El, Index, Mark as Bookmark, Out, PageOut, Prim, RunOut, Target};
use crate::picture::{Picture, PictureKind};

/// Points per millimetre: PDF user space is in points.
const PT_PER_MM: f32 = (1.0 / MM_PER_PT) as f32;

/// Draw a compiled report as a PDF file.
pub fn to_pdf(out: &Out) -> Result<Vec<u8>> {
    let store = store_of(out);
    let faces = store.faces()?;
    let mut pdf_fonts: HashMap<&str, Font> = HashMap::new();
    for f in &out.fonts {
        let font = Font::new(f.bytes.clone().into(), 0)
            .ok_or_else(|| Error::new(format!("font `{}` cannot be embedded in a PDF", f.id)))?;
        pdf_fonts.insert(f.id.as_str(), font);
    }

    let pictures: Vec<Image> = out.pictures.iter().map(image).collect::<Result<_>>()?;

    let settings = SerializeSettings {
        enable_tagging: true,
        ..SerializeSettings::default()
    };
    let mut doc = Document::new_with(settings);
    let mut tags = Tags::default();
    let index = Index::new(out);

    for page in &out.pages {
        draw_page(
            &mut doc,
            page,
            &index,
            (&faces, &pdf_fonts),
            &pictures,
            &mut tags,
        )?;
    }

    if !out.marks.is_empty() {
        let mut outline = Outline::new();
        let mut marks = out.marks.iter().peekable();
        for node in bookmarks(&mut marks, 0) {
            outline.push_child(node);
        }
        doc.set_outline(outline);
    }
    doc.set_metadata(metadata(out));
    doc.set_tag_tree(tags.tree(out));
    doc.finish()
        .map_err(|e| Error::new(format!("PDF could not be written: {e:?}")))
}

/// Drawn many times, a picture is still in the file once.
fn image(p: &Picture) -> Result<Image> {
    let bytes = p.bytes.clone().into();
    let made = match p.kind {
        PictureKind::Png => Image::from_png(bytes, false),
        PictureKind::Jpeg => Image::from_jpeg(bytes, false),
    };
    made.map_err(|e| Error::new(format!("a picture cannot go in a PDF: {e}")))
}

/// The bookmarks at one level, each with those inside it. Goes as deep as
/// groups nest.
fn bookmarks(
    marks: &mut std::iter::Peekable<std::slice::Iter<'_, Bookmark>>,
    level: usize,
) -> Vec<OutlineNode> {
    let mut nodes = Vec::new();
    while let Some(m) = marks.next_if(|m| m.level >= level) {
        let at = Point::from_xy(0.0, pt(m.y));
        let to = XyzDestination::new(m.page.saturating_sub(1), at);
        let mut node = OutlineNode::new(m.label.clone(), to);
        for inner in bookmarks(marks, level + 1) {
            node.push_child(inner);
        }
        nodes.push(node);
    }
    nodes
}

/// The faces `out` carries, re-parsed: a PDF is drawn from the report
/// alone, with the bytes it embedded rather than whatever is installed now.
pub(crate) fn store_of(out: &Out) -> FontStore {
    let mut store = FontStore::new();
    for f in &out.fonts {
        store.insert(&f.id, f.bytes.clone(), &f.family);
    }
    store
}

fn draw_page(
    doc: &mut Document,
    page: &PageOut,
    index: &Index,
    (faces, fonts): (&Faces, &HashMap<&str, Font>),
    pictures: &[Image],
    tags: &mut Tags,
) -> Result<()> {
    let settings = PageSettings::from_wh(pt(page.w), pt(page.h))
        .ok_or_else(|| Error::new("page size must be positive"))?;
    let mut pdf_page = doc.start_page_with(settings);
    let mut surface = pdf_page.surface();

    for item in &page.items {
        match item {
            Prim::Rule {
                x,
                y,
                w,
                stroke_pt,
                color,
            } => {
                // A rule's `y` is its top edge, and it occupies its own
                // stroke width (compile.rs advances the cursor by it), so
                // the line is drawn through the middle of that band.
                let mid = *y + stroke_pt * MM_PER_PT / 2.0;
                let line = segment(*x, mid, *x + *w, mid);
                shape(&mut surface, line, Some((*stroke_pt, *color)), None);
            }
            Prim::Line {
                x1,
                y1,
                x2,
                y2,
                stroke_pt,
                color,
            } => {
                let line = segment(*x1, *y1, *x2, *y2);
                shape(&mut surface, line, Some((*stroke_pt, *color)), None);
            }
            Prim::Rect {
                x,
                y,
                w,
                h,
                stroke,
                fill,
            } => {
                let mut pb = PathBuilder::new();
                if let Some(r) = Rect::from_xywh(pt(*x), pt(*y), pt(*w), pt(*h)) {
                    pb.push_rect(r);
                }
                shape(&mut surface, pb.finish(), *stroke, *fill);
            }
            Prim::Image {
                target,
                picture,
                x,
                y,
                w,
                h,
            } => {
                let image = pictures.get(*picture).cloned();
                let size = Size::from_wh(pt(*w), pt(*h));
                if let (Some(image), Some(size)) = (image, size) {
                    let id = surface.start_tagged(figure_tag(index, target.as_deref())?);
                    surface.push_transform(&Transform::from_translate(pt(*x), pt(*y)));
                    surface.draw_image(image, size);
                    surface.pop();
                    surface.end_tagged();
                    tags.figure(index, target.as_deref(), id);
                }
            }
            Prim::Bars {
                target,
                x,
                y,
                module: (across, down),
                symbol,
                color,
            } => {
                let mut pb = PathBuilder::new();
                for [mx, my, mw, mh] in &symbol.dark {
                    let left = x + across * *mx as f64;
                    let top = y + down * *my as f64;
                    let (w, h) = (across * *mw as f64, down * *mh as f64);
                    if let Some(r) = Rect::from_xywh(pt(left), pt(top), pt(w), pt(h)) {
                        pb.push_rect(r);
                    }
                }
                if let Some(path) = pb.finish() {
                    let id = surface.start_tagged(figure_tag(index, target.as_deref())?);
                    surface.set_stroke(None);
                    surface.set_fill(Some(Fill {
                        paint: rgb_of(*color).into(),
                        ..Fill::default()
                    }));
                    surface.draw_path(&path);
                    surface.end_tagged();
                    tags.figure(index, target.as_deref(), id);
                }
            }
            Prim::Chart {
                target,
                x,
                y,
                drawn,
                ..
            } => {
                // One figure, labels and all: what it says is its alternate
                // text, not its scattered numbers.
                let id = surface.start_tagged(figure_tag(index, target.as_deref())?);
                surface.push_transform(&Transform::from_translate(pt(*x), pt(*y)));
                for m in &drawn.shapes {
                    trace(&mut surface, m);
                }
                surface.set_stroke(None);
                for l in &drawn.labels {
                    let glyphs =
                        krilla_glyphs(&faces.shape(&l.font, l.size_pt, &l.text)?, l.size_pt);
                    let font = font_of(fonts, &l.font)?;
                    surface.set_fill(Some(fill_of(l.color, 1.0)));
                    let turn = if l.up { -90.0 } else { 0.0 };
                    let (x, y) = (pt(l.x), pt(l.y));
                    surface.push_transform(&Transform::from_rotate_at(turn, x, y));
                    let at = Point::from_xy(x, y);
                    surface.draw_glyphs(at, &glyphs, font, &l.text, l.size_pt as f32, false);
                    surface.pop();
                }
                surface.pop();
                surface.end_tagged();
                tags.figure(index, target.as_deref(), id);
            }
            Prim::Frame {
                target,
                x,
                y,
                lines,
                ..
            } => {
                let content = index.get(target)?;
                let chars = content.chars();
                let furniture = content.is_artifact();
                for line in lines {
                    let mut pen: Mm = 0.0;
                    for run in &line.runs {
                        let start_x = run.x.unwrap_or(pen);
                        let slice: String = chars
                            [run.start.min(chars.len())..run.end.min(chars.len())]
                            .iter()
                            .collect();
                        let shaped = faces.shape(&run.font, run.size_pt, &slice)?;
                        pen = start_x + shaped.iter().map(|g| g.advance).sum::<Mm>();
                        if slice.is_empty() {
                            continue;
                        }
                        let font = font_of(fonts, &run.font)?;
                        let glyphs = krilla_glyphs(&shaped, run.size_pt);

                        let tag = if furniture {
                            let kind = if *y < page.h / 2.0 {
                                ArtifactType::Header
                            } else {
                                ArtifactType::Footer
                            };
                            ContentTag::Artifact(Artifact::new(kind, None))
                        } else {
                            ContentTag::Span(SpanTag::empty())
                        };
                        let id = surface.start_tagged(tag);
                        surface.set_stroke(None);
                        surface.set_fill(Some(Fill {
                            paint: rgb_of(run.color).into(),
                            ..Fill::default()
                        }));
                        surface.draw_glyphs(
                            Point::from_xy(pt(*x + start_x), pt(*y + line.y)),
                            &glyphs,
                            font,
                            &slice,
                            run.size_pt as f32,
                            false,
                        );
                        surface.end_tagged();
                        if !furniture {
                            tags.add(content, run, id);
                        }
                    }
                }
            }
        }
    }

    surface.finish();
    pdf_page.finish();
    Ok(())
}

fn font_of(fonts: &HashMap<&str, Font>, id: &str) -> Result<Font> {
    let font = fonts.get(id).cloned();
    font.ok_or_else(|| Error::new(format!("internal: no font `{id}`")))
}

fn krilla_glyphs(shaped: &[Placed], size_pt: f64) -> Vec<KrillaGlyph> {
    let em = size_pt * MM_PER_PT;
    shaped
        .iter()
        .map(|g| {
            KrillaGlyph::new(
                GlyphId::new(u32::from(g.glyph)),
                (g.advance / em) as f32,
                0.0,
                0.0,
                0.0,
                g.byte_start..g.byte_start + g.byte_len,
                None,
            )
        })
        .collect()
}

fn fill_of(color: Color, opacity: f64) -> Fill {
    Fill {
        paint: rgb_of(color).into(),
        opacity: NormalizedF32::new(opacity as f32).unwrap_or(NormalizedF32::ONE),
        ..Fill::default()
    }
}

/// One mark of a chart.
fn trace(surface: &mut Surface, m: &Mark) {
    let mut pb = PathBuilder::new();
    for c in &m.path {
        match *c {
            Cmd::Move(x, y) => pb.move_to(pt(x), pt(y)),
            Cmd::Line(x, y) => pb.line_to(pt(x), pt(y)),
            Cmd::Cubic(a, b, c, d, x, y) => pb.cubic_to(pt(a), pt(b), pt(c), pt(d), pt(x), pt(y)),
            Cmd::Close => pb.close(),
        }
    }
    let Some(path) = pb.finish() else { return };
    surface.set_fill(m.fill.map(|(c, opacity)| fill_of(c, opacity)));
    surface.set_stroke(m.stroke.map(|(c, w)| Stroke {
        paint: rgb_of(c).into(),
        width: pt(w),
        line_join: LineJoin::Round,
        ..Stroke::default()
    }));
    surface.draw_path(&path);
}

/// A figure of the document, or decoration when it is not in the content or
/// is on a page's furniture.
fn figure_tag(index: &Index, target: Option<&str>) -> Result<ContentTag<'static>> {
    Ok(match target.map(|t| index.get(t)).transpose()? {
        Some(content) if !content.is_artifact() => ContentTag::Other,
        _ => ContentTag::Artifact(Artifact::new(ArtifactType::Layout, None)),
    })
}

fn segment(x1: Mm, y1: Mm, x2: Mm, y2: Mm) -> Option<Path> {
    let mut pb = PathBuilder::new();
    pb.move_to(pt(x1), pt(y1));
    pb.line_to(pt(x2), pt(y2));
    pb.finish()
}

/// Draw a path as layout decoration: it is on the page, it is not content.
/// `None` is a path with no extent, which draws nothing.
fn shape(
    surface: &mut Surface,
    path: Option<Path>,
    stroke: Option<(f64, Color)>,
    fill: Option<Color>,
) {
    let Some(path) = path else { return };
    if stroke.is_none() && fill.is_none() {
        return;
    }
    surface.start_tagged(ContentTag::Artifact(Artifact::new(
        ArtifactType::Layout,
        None,
    )));
    surface.set_fill(fill.map(|c| Fill {
        paint: rgb_of(c).into(),
        ..Fill::default()
    }));
    surface.set_stroke(stroke.map(|(width, c)| Stroke {
        paint: rgb_of(c).into(),
        width: width as f32,
        ..Stroke::default()
    }));
    surface.draw_path(&path);
    surface.set_stroke(None);
    surface.end_tagged();
}

/// Leaf identifiers collected while drawing, keyed by what they belong to:
/// a block id, or a row id plus the cell a run falls in.
#[derive(Default)]
struct Tags {
    leaves: HashMap<(String, usize), Vec<Identifier>>,
}

impl Tags {
    fn add(&mut self, content: Target, run: &RunOut, id: Identifier) {
        let cell = cell_of(content, run.start);
        self.leaves
            .entry((run.target.clone(), cell))
            .or_default()
            .push(id);
    }

    fn figure(&mut self, index: &Index, target: Option<&str>, id: Identifier) {
        if let Some(t) = target.filter(|t| index.get(t).is_ok_and(|c| !c.is_artifact())) {
            self.leaves.entry((t.to_string(), 0)).or_default().push(id);
        }
    }

    fn take(&mut self, target: &str, cell: usize) -> Vec<Identifier> {
        self.leaves
            .remove(&(target.to_string(), cell))
            .unwrap_or_default()
    }

    /// The structure tree, in content order — which is reading order.
    fn tree(mut self, out: &Out) -> TagTree {
        let mut tree = TagTree::new().with_lang(out.meta("lang").map(str::to_string));
        for el in &out.content {
            match el {
                El::Block {
                    id,
                    tag,
                    text,
                    artifact,
                } => {
                    if *artifact {
                        continue;
                    }
                    let leaves = self.take(id, 0);
                    if leaves.is_empty() {
                        continue;
                    }
                    let mut group = match heading_level(tag) {
                        Some(level) => TagGroup::new(Tag::Hn(level, None)),
                        None if tag == "figure" => TagGroup::new(Tag::Figure(Some(text.clone()))),
                        None => TagGroup::new(Tag::P),
                    };
                    for leaf in leaves {
                        group.push(leaf);
                    }
                    tree.push(group);
                }
                El::Table { rows, .. } => {
                    let mut table = TagGroup::new(Tag::Table);
                    for row in rows {
                        let mut tr = TagGroup::new(Tag::TR);
                        for i in 0..row.cells.len() {
                            let mut cell = if row.header {
                                TagGroup::new(Tag::TH(TableHeaderScope::Column))
                            } else {
                                TagGroup::new(Tag::TD)
                            };
                            for leaf in self.take(&row.id, i) {
                                cell.push(leaf);
                            }
                            tr.push(cell);
                        }
                        table.push(tr);
                    }
                    tree.push(table);
                }
            }
        }
        // Every identifier needs exactly one parent. Anything left over (a
        // run into content the loop above did not visit) still gets one,
        // rather than failing the export.
        let mut rest: Vec<_> = self.leaves.into_iter().collect();
        rest.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, leaves) in rest {
            let mut group = TagGroup::new(Tag::P);
            for leaf in leaves {
                group.push(leaf);
            }
            tree.push(group);
        }
        tree
    }
}

/// Which cell of a row a character offset falls in; 0 for blocks.
fn cell_of(content: Target, start: usize) -> usize {
    let Target::Row(row) = content else { return 0 };
    let mut at = 0usize;
    for (i, c) in row.cells.iter().enumerate() {
        let end = at + c.chars().count();
        if start <= end {
            return i;
        }
        at = end + 1;
    }
    row.cells.len().saturating_sub(1)
}

fn heading_level(tag: &str) -> Option<NonZeroU16> {
    tag.strip_prefix('h')
        .and_then(|n| n.parse::<u16>().ok())
        .and_then(NonZeroU16::new)
}

fn metadata(out: &Out) -> Metadata {
    let mut m = Metadata::new().creator(format!("PrimeLayout {}", env!("CARGO_PKG_VERSION")));
    if let Some(t) = out.meta("title") {
        m = m.title(t.to_string());
    }
    if let Some(l) = out.meta("lang") {
        m = m.language(l.to_string());
    }
    if let Some(a) = out.meta("author") {
        m = m.authors(vec![a.to_string()]);
    }
    if let Some(s) = out.meta("subject") {
        m = m.description(s.to_string());
    }
    if let Some(p) = out.meta("producer") {
        m = m.producer(p.to_string());
    }
    m
}

fn rgb_of(c: Color) -> rgb::Color {
    rgb::Color::new(c.r, c.g, c.b)
}

fn pt(mm: Mm) -> f32 {
    mm as f32 * PT_PER_MM
}
