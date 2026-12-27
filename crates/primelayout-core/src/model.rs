//! The template model: what a `.plyt` file says, before any data is bound.
//!
//! Everything here is static. A template describes *bands* — page furniture,
//! a header, a repeating detail, a footer — and the engine decides how many
//! instances of each exist once it sees the data. That split is the reason
//! pagination is possible at all: the shape is known up front, only the
//! extent is not.

use std::collections::BTreeMap;
use std::sync::Arc;

/// An sRGB colour, as `#rrggbb` writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Color {
    pub const BLACK: Color = Color { r: 0, g: 0, b: 0 };

    /// `#rrggbb`, lowercase.
    pub fn to_hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

use crate::expr::Expr;

/// Millimetres. Templates are authored in mm and pt; layout works in mm and
/// the writers convert once, at the edge (PDF wants points, HTML keeps mm).
pub type Mm = f64;

pub const MM_PER_PT: f64 = 25.4 / 72.0;

/// Whole-line `//` comments standing immediately above something, kept
/// verbatim — `//` included — so writing them back is copying, not guessing
/// at the spacing someone chose after the slashes.
///
/// A comment belongs to the node that follows it, which is what makes it
/// survive an editor: move the band and its commentary moves with it. Where
/// what follows is a key rather than a node — between `size:` and `color:`
/// inside a `@style` — it belongs to the section instead, and is written back
/// above the header rather than where it sat. Content is never dropped;
/// placement inside a section body is the one thing not preserved.
pub type Comments = Vec<String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    pub fn parse(s: &str) -> Option<Align> {
        Some(match s {
            "left" => Align::Left,
            "center" | "centre" => Align::Center,
            "right" => Align::Right,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

impl VAlign {
    pub fn parse(s: &str) -> Option<VAlign> {
        Some(match s {
            "top" => VAlign::Top,
            "middle" => VAlign::Middle,
            "bottom" => VAlign::Bottom,
            _ => return None,
        })
    }

    pub fn keyword(self) -> &'static str {
        match self {
            VAlign::Top => "top",
            VAlign::Middle => "middle",
            VAlign::Bottom => "bottom",
        }
    }
}

/// The format a template says it is written in, on its first line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Version {
    V0_1,
    /// Adds free placement, `when:`, operators in expressions, parameters,
    /// data sets, groups, images and barcodes.
    V0_2,
}

impl Version {
    pub fn parse(magic: &str) -> Option<Version> {
        [Version::V0_1, Version::V0_2]
            .into_iter()
            .find(|v| v.magic() == magic)
    }

    pub fn magic(self) -> &'static str {
        match self {
            Version::V0_1 => "#primelayout 0.1",
            Version::V0_2 => "#primelayout 0.2",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Template {
    /// What the file declares. The writer raises it when the template has
    /// come to use something newer; see [`Template::newer_feature`].
    pub version: Version,
    /// Comments above the `#primelayout` line. Legal, rare, and the only
    /// ones with no section under them to belong to.
    pub leading: Comments,
    /// `@meta` keys, in the order written; values may interpolate data.
    pub meta: Vec<(String, Vec<Segment>)>,
    /// Comments above `@meta`, which in a file that has one is where the
    /// header block explaining the whole template ends up.
    pub meta_comments: Comments,
    pub fonts: Vec<FontDecl>,
    pub styles: BTreeMap<String, Style>,
    pub page: PageSetup,
    /// Comments above `@page`. They live here rather than on [`PageSetup`]
    /// because that is a small `Copy` geometry struct and should stay one.
    pub page_comments: Comments,
    pub images: Vec<ImageDecl>,
    pub params: Vec<Param>,
    pub data: Vec<DataSet>,
    pub reports: Vec<Report>,
    pub bands: Vec<Band>,
    /// Comments with nothing after them to belong to.
    pub trailing: Comments,
}

impl Template {
    pub fn style(&self, name: &str) -> Option<&Style> {
        self.styles.get(name)
    }

    /// The style a name means; without one, or with one that is not there,
    /// `body`, and failing that the first declared.
    pub fn style_or_default(&self, name: Option<&str>) -> Style {
        name.and_then(|n| self.styles.get(n))
            .or_else(|| self.styles.get("body"))
            .or_else(|| self.styles.values().next())
            .cloned()
            .unwrap_or_default()
    }

    pub fn image(&self, name: &str) -> Option<&ImageDecl> {
        self.images.iter().find(|i| i.name == name)
    }

    pub fn report(&self, name: &str) -> Option<&Report> {
        self.reports.iter().find(|r| r.name == name)
    }

    /// A subreport as a template of its own: what it declares, with the
    /// fonts, styles and images of this one, on a page of nothing but its
    /// width.
    pub fn inside(&self, r: &Report, w: Mm) -> Template {
        Template {
            version: self.version,
            leading: Comments::new(),
            meta: Vec::new(),
            meta_comments: Comments::new(),
            fonts: self.fonts.clone(),
            styles: self.styles.clone(),
            page: PageSetup {
                w,
                size_keyword: None,
                margin: Margin::uniform(0.0),
                ..self.page
            },
            page_comments: Comments::new(),
            images: self.images.clone(),
            params: r.params.clone(),
            data: r.data.clone(),
            reports: Vec::new(),
            bands: r.bands.clone(),
            trailing: Comments::new(),
        }
    }

    pub fn data_set(&self, name: &str) -> Option<&DataSet> {
        self.data.iter().find(|d| d.name == name)
    }

    /// The data set a group belongs to, and how deep it nests there.
    pub fn group(&self, name: &str) -> Option<(&DataSet, usize)> {
        self.data.iter().find_map(|d| {
            let level = d.groups.iter().position(|g| g.name == name)?;
            Some((d, level))
        })
    }

    /// The data set a band prints with: a group band's, or that of a detail
    /// whose `source:` is exactly `data.<name>` (SPEC §6.6).
    pub fn set_of(&self, b: &Band) -> Option<&DataSet> {
        match (&b.group, &b.source) {
            (Some(g), _) => self.group(g).map(|(d, _)| d),
            (None, Some(e)) if b.kind == BandKind::Detail => self.data_set(e.data_set()?),
            _ => None,
        }
    }

    /// Every expression outside `@meta`, with its line.
    pub fn each_expr<'a>(&'a self, f: &mut dyn FnMut(usize, &'a Expr)) {
        for d in &self.data {
            f(d.line, &d.source);
            d.filter.iter().for_each(|e| f(d.line, e));
            for g in &d.groups {
                let all = [Some(&g.by), g.order_by.as_ref(), g.first.as_ref()];
                all.into_iter().flatten().for_each(|e| f(g.line, e));
            }
            d.sort.iter().for_each(|k| f(k.line, &k.by));
        }
        self.bands.iter().for_each(|b| b.each_expr(f));
    }

    /// The first thing in here that format 0.1 did not have, and its line —
    /// what makes `0.1` on the first line untrue. `meta` has no lines of its
    /// own, so a feature used there reports line 0.
    pub fn newer_feature(&self) -> Option<(usize, &'static str)> {
        const OPERATORS: &str = "operators and functions in expressions";
        let in_text = |segs: &[Segment]| {
            segs.iter()
                .any(|s| matches!(s, Segment::Expr(e) if e.is_newer()))
        };
        if self.meta.iter().any(|(_, segs)| in_text(segs)) {
            return Some((0, OPERATORS));
        }
        if let Some(i) = self.images.first() {
            return Some((i.line, "images"));
        }
        if let Some(p) = self.params.first() {
            return Some((p.line, "parameters"));
        }
        if let Some(d) = self.data.first() {
            return Some((d.line, "data sets"));
        }
        if let Some(r) = self.reports.first() {
            return Some((r.line, "subreports"));
        }
        for b in &self.bands {
            if b.h.is_some() {
                return Some((b.line, "a band with `h:`"));
            }
            if b.when.is_some() {
                return Some((b.line, "`when:`"));
            }
            if [&b.source, &b.over]
                .into_iter()
                .flatten()
                .any(Expr::is_newer)
            {
                return Some((b.line, OPERATORS));
            }
            for it in &b.items {
                if it.when().is_some() {
                    return Some((it.line(), "`when:`"));
                }
                let used = match it {
                    Item::Object(_) => return Some((it.line(), "free placement")),
                    Item::Text { content, line, .. } => in_text(content).then_some(*line),
                    Item::Row { cells, .. } => {
                        cells.iter().find(|c| in_text(&c.content)).map(|c| c.line)
                    }
                    Item::Rule { .. } | Item::Space { .. } => None,
                };
                if let Some(line) = used {
                    return Some((line, OPERATORS));
                }
            }
        }
        None
    }
}

/// A face the finished document will carry.
///
/// Which file that is gets decided by the caller, never by the parser:
/// reading the filesystem is not a parsing step, and a template that is only
/// being checked must not need the fonts installed.
#[derive(Debug, Clone)]
pub struct FontDecl {
    pub id: String,
    /// `family:` — candidates in order of preference, like a CSS font stack.
    /// Naming families rather than paths is how a template is normally
    /// written; the resolved face is embedded in the output either way.
    pub families: Vec<String>,
    pub style: String,
    /// `file:` — an explicit path, which pins the face and skips resolution.
    pub file: Option<String>,
    pub line: usize,
    pub comments: Comments,
}

/// A picture the template carries (SPEC §4.6).
#[derive(Debug, Clone)]
pub struct ImageDecl {
    pub name: String,
    /// Base64 of a PNG or JPEG file, checked to be one.
    pub data: Arc<str>,
    pub line: usize,
    pub comments: Comments,
}

#[derive(Debug, Clone)]
pub struct Style {
    /// Id of a `@font` in this template.
    pub font: String,
    pub size_pt: f64,
    pub color: Color,
    /// Line advance as a multiple of the font size.
    pub leading: f64,
    pub align: Align,
    /// How text in this style lands in `@content` — as a paragraph, or as a
    /// heading of some level. This is the only place a template says
    /// something about *meaning* rather than appearance, and it is what makes
    /// the output's semantic layer worth having.
    pub role: Role,
    pub comments: Comments,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            font: String::new(),
            size_pt: 10.0,
            color: Color::BLACK,
            leading: 1.25,
            align: Align::Left,
            role: Role::Paragraph,
            comments: Comments::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Paragraph,
    Heading(u8),
}

impl Role {
    /// The `@content` block keyword this role writes.
    pub fn tag(self) -> String {
        match self {
            Role::Paragraph => "p".to_string(),
            Role::Heading(l) => format!("h{l}"),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PageSetup {
    pub w: Mm,
    pub h: Mm,
    /// The keyword the size was written with, kept so the output can say
    /// `size: A4` rather than two numbers that happen to be A4.
    pub size_keyword: Option<&'static str>,
    pub margin: Margin,
}

impl Default for PageSetup {
    fn default() -> Self {
        PageSetup {
            w: 210.0,
            h: 297.0,
            size_keyword: Some("A4"),
            margin: Margin::uniform(20.0),
        }
    }
}

impl PageSetup {
    pub fn content_width(&self) -> Mm {
        self.w - self.margin.left - self.margin.right
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Margin {
    pub top: Mm,
    pub right: Mm,
    pub bottom: Mm,
    pub left: Mm,
}

impl Margin {
    pub fn uniform(v: Mm) -> Margin {
        Margin {
            top: v,
            right: v,
            bottom: v,
            left: v,
        }
    }
}

/// A value the report asks for when it is run (SPEC §4.4).
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub kind: ParamKind,
    /// What to call it when asking a person; its name when absent.
    pub label: Option<String>,
    /// Already of its kind: a number for `number`, a boolean for `yesno`,
    /// text for the others.
    pub default: Option<serde_json::Value>,
    pub line: usize,
    pub comments: Comments,
}

impl Param {
    /// The default as a template writes it.
    pub fn default_text(&self) -> Option<String> {
        self.default
            .as_ref()
            .map(|v| match (v.as_str(), v.as_f64()) {
                (Some(text), _) => text.to_string(),
                // The shortest number that reads back the same: `10`, not `10.0`.
                (_, Some(n)) => n.to_string(),
                _ => v.to_string(),
            })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParamKind {
    #[default]
    Text,
    Number,
    Date,
    YesNo,
}

impl ParamKind {
    pub const ALL: [ParamKind; 4] = [
        ParamKind::Text,
        ParamKind::Number,
        ParamKind::Date,
        ParamKind::YesNo,
    ];

    pub fn parse(s: &str) -> Option<ParamKind> {
        ParamKind::ALL.into_iter().find(|k| k.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            ParamKind::Text => "text",
            ParamKind::Number => "number",
            ParamKind::Date => "date",
            ParamKind::YesNo => "yesno",
        }
    }
}

/// A report other reports have inside them (SPEC §4.7). Fonts, styles and
/// images are the template's.
#[derive(Debug, Clone)]
pub struct Report {
    pub name: String,
    pub params: Vec<Param>,
    pub data: Vec<DataSet>,
    /// None is a page's: those are the template's too.
    pub bands: Vec<Band>,
    pub line: usize,
    pub comments: Comments,
}

/// An array of the document, filtered, sorted and grouped (SPEC §4.5).
#[derive(Debug, Clone)]
pub struct DataSet {
    pub name: String,
    pub source: Expr,
    /// `where:` — the records that count.
    pub filter: Option<Expr>,
    /// Outermost first.
    pub groups: Vec<Group>,
    /// The order inside the innermost group.
    pub sort: Vec<SortKey>,
    pub line: usize,
    pub comments: Comments,
}

#[derive(Debug, Clone)]
pub struct Group {
    /// Unique in the template: a band names the group and nothing else.
    pub name: String,
    pub by: Expr,
    /// What puts the groups in order, worked out over the records of each;
    /// their key when there is none.
    pub order_by: Option<Expr>,
    pub order: Order,
    /// How many groups to keep: the rest is left out of the data set.
    pub first: Option<Expr>,
    /// Move to the next page rather than be cut in two, if it fits there.
    pub together: bool,
    /// Print the headers again on every page the group continues on.
    pub repeat: bool,
    /// Every group but the first starts a page.
    pub new_page: bool,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    #[default]
    Asc,
    Desc,
    /// As the records come: neighbours with the same key are a group.
    Unsorted,
}

impl Order {
    pub fn parse(s: &str) -> Option<Order> {
        [Order::Asc, Order::Desc, Order::Unsorted]
            .into_iter()
            .find(|o| o.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Order::Asc => "asc",
            Order::Desc => "desc",
            Order::Unsorted => "unsorted",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SortKey {
    pub by: Expr,
    pub desc: bool,
    pub line: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BandKind {
    ReportHeader,
    PageHeader,
    GroupHeader,
    Detail,
    GroupFooter,
    PageFooter,
    ReportFooter,
}

impl BandKind {
    pub fn parse(s: &str) -> Option<BandKind> {
        Some(match s {
            "report-header" => BandKind::ReportHeader,
            "page-header" => BandKind::PageHeader,
            "group-header" => BandKind::GroupHeader,
            "detail" => BandKind::Detail,
            "group-footer" => BandKind::GroupFooter,
            "page-footer" => BandKind::PageFooter,
            "report-footer" => BandKind::ReportFooter,
            _ => return None,
        })
    }

    pub fn keyword(self) -> &'static str {
        match self {
            BandKind::ReportHeader => "report-header",
            BandKind::PageHeader => "page-header",
            BandKind::GroupHeader => "group-header",
            BandKind::Detail => "detail",
            BandKind::GroupFooter => "group-footer",
            BandKind::PageFooter => "page-footer",
            BandKind::ReportFooter => "report-footer",
        }
    }

    /// Page furniture is laid out like anything else but marked as an
    /// artifact (SPEC §7.1), so extraction and screen readers skip it. A running head is on the page; it is not the document.
    pub fn is_furniture(self) -> bool {
        matches!(self, BandKind::PageHeader | BandKind::PageFooter)
    }

    /// Whether the band prints around the records of a group, which it names.
    pub fn is_group(self) -> bool {
        matches!(self, BandKind::GroupHeader | BandKind::GroupFooter)
    }
}

#[derive(Debug, Clone)]
pub struct Band {
    pub kind: BandKind,
    /// The group a group band is for, and `None` on every other kind.
    pub group: Option<String>,
    /// `source:` — the array this band iterates. Absent means one instance.
    pub source: Option<Expr>,
    /// `over:` — the row set aggregates in this band see. A `detail` band's
    /// `source:` implies it; a footer that totals someone else's rows says
    /// so out loud.
    pub over: Option<Expr>,
    /// `h:` — the band has a height of its own and its items are
    /// [`Item::Object`]s placed inside it. Absent, its items flow one under
    /// the other. A band is one or the other, never a mix.
    pub h: Option<Mm>,
    /// `fill:` — a background, on a band that has a height to fill.
    pub fill: Option<Color>,
    /// `when:` — printed only if this holds; takes no room otherwise.
    pub when: Option<Expr>,
    pub items: Vec<Item>,
    pub line: usize,
    pub comments: Comments,
}

impl Band {
    /// Every expression in this band, with its line.
    pub fn each_expr<'a>(&'a self, f: &mut dyn FnMut(usize, &'a Expr)) {
        fn texts<'a>(line: usize, segs: &'a [Segment], f: &mut dyn FnMut(usize, &'a Expr)) {
            for s in segs {
                if let Segment::Expr(e) = s {
                    f(line, e);
                }
            }
        }
        for e in [&self.source, &self.over, &self.when].into_iter().flatten() {
            f(self.line, e);
        }
        for it in &self.items {
            it.when().into_iter().for_each(|e| f(it.line(), e));
            match it {
                Item::Text { content, line, .. } => texts(*line, content, f),
                Item::Row { cells, .. } => cells.iter().for_each(|c| texts(c.line, &c.content, f)),
                Item::Object(o) => match &o.shape {
                    Shape::Text(t) => texts(o.line, &t.content, f),
                    Shape::Image(i) => {
                        texts(o.line, &i.content, f);
                        i.alt.iter().for_each(|e| f(o.line, e));
                    }
                    Shape::Barcode(b) => texts(o.line, &b.content, f),
                    Shape::Chart(c) => {
                        let own = [&c.source, &c.series, &c.first, &c.others];
                        f(o.line, &c.by);
                        own.into_iter().flatten().for_each(|e| f(o.line, e));
                        for v in &c.values {
                            f(v.line, &v.of);
                            texts(v.line, &v.name, f);
                        }
                        texts(o.line, &c.title, f);
                    }
                    Shape::Crosstab(c) => {
                        c.source.iter().for_each(|e| f(o.line, e));
                        for a in c.rows.iter().chain(&c.columns) {
                            let own = [&a.order_by, &a.first, &a.others, &a.total];
                            f(a.line, &a.by);
                            own.into_iter().flatten().for_each(|e| f(a.line, e));
                            texts(a.line, &a.name, f);
                        }
                        for v in &c.values {
                            f(v.line, &v.of);
                            texts(v.line, &v.name, f);
                        }
                    }
                    Shape::Subreport(r) => {
                        r.data.iter().for_each(|e| f(o.line, e));
                        r.params.iter().for_each(|p| f(p.line, &p.of));
                    }
                    Shape::Line { .. } | Shape::Rect { .. } => {}
                },
                Item::Rule { .. } | Item::Space { .. } => {}
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum Item {
    Text {
        style: Option<String>,
        align: Option<Align>,
        content: Vec<Segment>,
        when: Option<Expr>,
        line: usize,
        comments: Comments,
    },
    Row {
        style: Option<String>,
        /// `header` — this row labels the columns beneath it.
        header: bool,
        cells: Vec<CellDef>,
        when: Option<Expr>,
        line: usize,
        comments: Comments,
    },
    Rule {
        stroke_pt: f64,
        color: Color,
        when: Option<Expr>,
        line: usize,
        comments: Comments,
    },
    Space {
        h: Mm,
        when: Option<Expr>,
        line: usize,
        comments: Comments,
    },
    /// Something placed by coordinates, in a band with `h:`.
    Object(Object),
}

/// An object on a free-placement band. Coordinates are from the band's top
/// left corner, which horizontally is the page's left margin.
#[derive(Debug, Clone)]
pub struct Object {
    pub x: Mm,
    pub y: Mm,
    pub shape: Shape,
    /// Text: get taller to fit. Line and rectangle: reach further down when
    /// something above their lower end got taller.
    pub grow: bool,
    pub when: Option<Expr>,
    pub line: usize,
    pub comments: Comments,
}

#[derive(Debug, Clone)]
pub enum Shape {
    Text(TextBox),
    Line {
        /// The far end, in the band's coordinates like `x` and `y`.
        x2: Mm,
        y2: Mm,
        stroke_pt: f64,
        color: Color,
    },
    Rect {
        w: Mm,
        h: Mm,
        /// Zero draws no border.
        stroke_pt: f64,
        color: Color,
        fill: Option<Color>,
    },
    Image(ImageBox),
    Barcode(BarcodeBox),
    Chart(Box<ChartBox>),
    Crosstab(Box<CrosstabBox>),
    Subreport(SubreportBox),
}

/// Where a subreport prints, and over what (SPEC §6.11).
#[derive(Debug, Clone)]
pub struct SubreportBox {
    /// How wide it is laid out.
    pub w: Mm,
    /// The least it takes down.
    pub h: Mm,
    /// An `@report` of the template.
    pub report: String,
    /// The document it sees. Without one, it is the report's.
    pub data: Option<Expr>,
    pub params: Vec<GivenParam>,
}

/// What a subreport's parameter comes to, seen from where it prints.
#[derive(Debug, Clone)]
pub struct GivenParam {
    pub name: String,
    pub of: Expr,
    pub line: usize,
    pub comments: Comments,
}

/// A picture in a box (SPEC §6.7).
#[derive(Debug, Clone, Default)]
pub struct ImageBox {
    pub w: Mm,
    pub h: Mm,
    /// An `@image` of the template. Without one, `content` is the picture.
    pub src: Option<String>,
    pub content: Vec<Segment>,
    /// Fill the box, whatever that does to the proportions.
    pub stretch: bool,
    /// Where a picture that keeps its proportions sits in the box.
    pub align: Align,
    pub valign: VAlign,
    /// What the picture shows, for who cannot see it. One without is
    /// decoration.
    pub alt: Option<Expr>,
}

/// A barcode in a box (SPEC §6.8).
#[derive(Debug, Clone)]
pub struct BarcodeBox {
    pub w: Mm,
    pub h: Mm,
    pub symbology: Symbology,
    pub color: Color,
    pub fill: Option<Color>,
    /// Print the value under the code, in `style`.
    pub caption: bool,
    pub style: Option<String>,
    pub content: Vec<Segment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Symbology {
    #[default]
    Code128,
    Code39,
    Ean13,
    Ean8,
    Qr,
}

impl Symbology {
    pub const ALL: [Symbology; 5] = [
        Symbology::Code128,
        Symbology::Code39,
        Symbology::Ean13,
        Symbology::Ean8,
        Symbology::Qr,
    ];

    pub fn parse(s: &str) -> Option<Symbology> {
        Symbology::ALL.into_iter().find(|k| k.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Symbology::Code128 => "code128",
            Symbology::Code39 => "code39",
            Symbology::Ean13 => "ean13",
            Symbology::Ean8 => "ean8",
            Symbology::Qr => "qr",
        }
    }
}

/// A chart in a box (SPEC §6.9).
#[derive(Debug, Clone)]
pub struct ChartBox {
    pub w: Mm,
    pub h: Mm,
    pub kind: ChartKind,
    /// The records it is of. Without one, those the band's totals see.
    pub source: Option<Expr>,
    /// What makes a column, a point or a slice: records it comes out the
    /// same for go together.
    pub by: Expr,
    /// One series for each thing this comes to.
    pub series: Option<Expr>,
    /// What is measured. More than one is a series each.
    pub values: Vec<ChartValue>,
    /// Largest or smallest first, by the first value. `None` leaves them in
    /// the order the records come.
    pub order: Option<Order>,
    /// How many of `by` to show, the first in that order.
    pub first: Option<Expr>,
    /// What to call the ones past `first`, put together. Without a name they
    /// are left out.
    pub others: Option<Expr>,
    pub stacked: bool,
    /// Stacked, each stack as shares of a hundred.
    pub percent: bool,
    /// Print the values on the chart.
    pub labels: bool,
    /// `None` is where it suits the kind, and nowhere for a single series.
    pub legend: Option<Legend>,
    /// In place of the first of the standard ones.
    pub colors: Vec<Color>,
    pub fill: Option<Color>,
    pub style: Option<String>,
    pub title: Vec<Segment>,
}

#[derive(Debug, Clone)]
pub struct ChartValue {
    /// Its number is what is drawn; filters at its end are how it prints.
    pub of: Expr,
    pub name: Vec<Segment>,
    pub line: usize,
    pub comments: Comments,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartKind {
    #[default]
    Column,
    Bar,
    Line,
    Area,
    Pie,
    Donut,
}

impl ChartKind {
    pub const ALL: [ChartKind; 6] = [
        ChartKind::Column,
        ChartKind::Bar,
        ChartKind::Line,
        ChartKind::Area,
        ChartKind::Pie,
        ChartKind::Donut,
    ];

    pub fn parse(s: &str) -> Option<ChartKind> {
        ChartKind::ALL.into_iter().find(|k| k.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            ChartKind::Column => "column",
            ChartKind::Bar => "bar",
            ChartKind::Line => "line",
            ChartKind::Area => "area",
            ChartKind::Pie => "pie",
            ChartKind::Donut => "donut",
        }
    }

    /// Parts of one whole, rather than values against an axis.
    pub fn is_round(self) -> bool {
        matches!(self, ChartKind::Pie | ChartKind::Donut)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Legend {
    None,
    Top,
    Right,
    Bottom,
}

impl Legend {
    pub const ALL: [Legend; 4] = [Legend::None, Legend::Top, Legend::Right, Legend::Bottom];

    pub fn parse(s: &str) -> Option<Legend> {
        Legend::ALL.into_iter().find(|k| k.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Legend::None => "none",
            Legend::Top => "top",
            Legend::Right => "right",
            Legend::Bottom => "bottom",
        }
    }
}

/// A table whose rows and columns come from the data (SPEC §6.10).
#[derive(Debug, Clone)]
pub struct CrosstabBox {
    /// The most it takes across: columns past it go on below.
    pub w: Mm,
    /// The least it takes down.
    pub h: Mm,
    /// The records it is of. Without one, those the band's totals see.
    pub source: Option<Expr>,
    /// Outermost first, and at least one.
    pub rows: Vec<Axis>,
    /// Outermost first. Without any there is one column for each value.
    pub columns: Vec<Axis>,
    pub values: Vec<CrossValue>,
    /// The least a column of values is wide.
    pub cell: Option<Mm>,
    /// Widen the columns to fill the box.
    pub stretch: bool,
    pub style: Option<String>,
    /// The styles of the headers and of the totals; `style` when absent.
    pub head: Option<String>,
    pub totals: Option<String>,
    pub grid: Grid,
    /// Of the lines.
    pub color: Color,
    pub fill: Option<Color>,
    pub head_fill: Option<Color>,
    pub total_fill: Option<Color>,
}

/// What makes the rows of a crosstab, or its columns, at one level.
#[derive(Debug, Clone)]
pub struct Axis {
    pub by: Expr,
    /// What puts them in order, worked out over the records of each; what
    /// they go by when there is none.
    pub order_by: Option<Expr>,
    pub order: Order,
    pub first: Option<Expr>,
    /// What to call the ones past `first`, put together. Without a name they
    /// are left out.
    pub others: Option<Expr>,
    /// What to call a line after them that totals them all. Without a name
    /// there is none.
    pub total: Option<Expr>,
    /// The heading over them; only rows have one.
    pub name: Vec<Segment>,
    pub line: usize,
    pub comments: Comments,
}

#[derive(Debug, Clone)]
pub struct CrossValue {
    /// Its number is what counts; filters at its end are how it prints.
    pub of: Expr,
    /// Print it as a percentage of a total.
    pub share: Option<Share>,
    pub name: Vec<Segment>,
    pub line: usize,
    pub comments: Comments,
}

/// The total a percentage is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    Row,
    Column,
    All,
}

impl Share {
    pub const ALL: [Share; 3] = [Share::Row, Share::Column, Share::All];

    pub fn parse(s: &str) -> Option<Share> {
        Share::ALL.into_iter().find(|k| k.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Share::Row => "row",
            Share::Column => "column",
            Share::All => "all",
        }
    }
}

/// The lines of a crosstab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grid {
    None,
    #[default]
    Rows,
    All,
}

impl Grid {
    pub const ALL: [Grid; 3] = [Grid::None, Grid::Rows, Grid::All];

    pub fn parse(s: &str) -> Option<Grid> {
        Grid::ALL.into_iter().find(|k| k.keyword() == s)
    }

    pub fn keyword(self) -> &'static str {
        match self {
            Grid::None => "none",
            Grid::Rows => "rows",
            Grid::All => "all",
        }
    }
}

/// Text in a box. What is `None` comes from the style.
#[derive(Debug, Clone, Default)]
pub struct TextBox {
    pub w: Mm,
    pub h: Mm,
    pub style: Option<String>,
    pub font: Option<String>,
    pub size_pt: Option<f64>,
    pub color: Option<Color>,
    pub align: Option<Align>,
    pub valign: VAlign,
    pub fill: Option<Color>,
    pub content: Vec<Segment>,
}

impl Object {
    /// The highest and lowest points it reaches as designed.
    pub fn extent(&self) -> (Mm, Mm) {
        match &self.shape {
            Shape::Text(TextBox { h, .. })
            | Shape::Rect { h, .. }
            | Shape::Image(ImageBox { h, .. })
            | Shape::Barcode(BarcodeBox { h, .. }) => (self.y, self.y + h),
            Shape::Chart(c) => (self.y, self.y + c.h),
            Shape::Crosstab(c) => (self.y, self.y + c.h),
            Shape::Subreport(r) => (self.y, self.y + r.h),
            Shape::Line { y2, .. } => (self.y.min(*y2), self.y.max(*y2)),
        }
    }
}

impl Item {
    pub fn line(&self) -> usize {
        match self {
            Item::Text { line, .. }
            | Item::Row { line, .. }
            | Item::Rule { line, .. }
            | Item::Space { line, .. }
            | Item::Object(Object { line, .. }) => *line,
        }
    }

    pub fn comments(&self) -> &Comments {
        match self {
            Item::Text { comments, .. }
            | Item::Row { comments, .. }
            | Item::Rule { comments, .. }
            | Item::Space { comments, .. }
            | Item::Object(Object { comments, .. }) => comments,
        }
    }

    pub fn when(&self) -> Option<&Expr> {
        match self {
            Item::Text { when, .. }
            | Item::Row { when, .. }
            | Item::Rule { when, .. }
            | Item::Space { when, .. }
            | Item::Object(Object { when, .. }) => when.as_ref(),
        }
    }

    pub fn when_mut(&mut self) -> &mut Option<Expr> {
        match self {
            Item::Text { when, .. }
            | Item::Row { when, .. }
            | Item::Rule { when, .. }
            | Item::Space { when, .. }
            | Item::Object(Object { when, .. }) => when,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CellDef {
    pub w: Mm,
    pub style: Option<String>,
    pub align: Option<Align>,
    pub content: Vec<Segment>,
    pub line: usize,
    pub comments: Comments,
}

/// A piece of a text line: literal characters, or an expression to evaluate.
#[derive(Debug, Clone)]
pub enum Segment {
    Lit(String),
    Expr(Expr),
}
