//! The expression language inside `{{ … }}`.
//!
//! Deliberately small: paths into the data, literals, arithmetic,
//! comparisons, `if(…)`, aggregates over the rows a band iterates, and
//! filters. There are no user-defined functions, no assignment and no loops
//! — repetition is what bands are for. A template that needs a loop needs
//! another band, and keeping it that way is what lets the layout engine know
//! the shape of the document before it evaluates a single value.

use std::cmp::Ordering;
use std::fmt;

use serde_json::Value;

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::error::{Error, Result};
use crate::format::{self, Locale};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    Path {
        root: Root,
        steps: Vec<Step>,
    },
    /// `sum(row.amount)`, `count()`, … over the current band's row set, or
    /// over the array `over` comes to.
    Agg {
        name: String,
        arg: Option<Box<Expr>>,
        over: Option<Box<Expr>>,
    },
    Pipe {
        value: Box<Expr>,
        filters: Vec<Filter>,
    },
    Unary {
        op: Unary,
        value: Box<Expr>,
    },
    Binary {
        op: Op,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `if(…)`, `round(…)`, … — a fixed set, like the aggregates.
    Call {
        func: Func,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unary {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Join,
    Add,
    Sub,
    Mul,
    Div,
}

/// Binding strength, loosest first (SPEC §5.5). A filter's `|` binds looser
/// than every operator, and so has the level below them all.
mod prec {
    pub const PIPE: u8 = 0;
    pub const OR: u8 = 1;
    pub const AND: u8 = 2;
    pub const NOT: u8 = 3;
    pub const CMP: u8 = 4;
    pub const JOIN: u8 = 5;
    pub const ADD: u8 = 6;
    pub const MUL: u8 = 7;
    pub const NEG: u8 = 8;
    pub const VALUE: u8 = 9;
}

impl Op {
    fn symbol(self) -> &'static str {
        match self {
            Op::Or => "or",
            Op::And => "and",
            Op::Eq => "=",
            Op::Ne => "!=",
            Op::Lt => "<",
            Op::Le => "<=",
            Op::Gt => ">",
            Op::Ge => ">=",
            Op::Join => "&",
            Op::Add => "+",
            Op::Sub => "-",
            Op::Mul => "*",
            Op::Div => "/",
        }
    }

    fn prec(self) -> u8 {
        match self {
            Op::Or => prec::OR,
            Op::And => prec::AND,
            Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => prec::CMP,
            Op::Join => prec::JOIN,
            Op::Add | Op::Sub => prec::ADD,
            Op::Mul | Op::Div => prec::MUL,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    If,
    Round,
    Abs,
}

impl Func {
    const ALL: [Func; 3] = [Func::If, Func::Round, Func::Abs];

    fn name(self) -> &'static str {
        match self {
            Func::If => "if",
            Func::Round => "round",
            Func::Abs => "abs",
        }
    }

    /// How many arguments it takes, and that count in words.
    fn arity(self) -> (std::ops::RangeInclusive<usize>, &'static str) {
        match self {
            Func::If => (3..=3, "three arguments: condition, then, else"),
            Func::Round => (1..=2, "a number and, optionally, its decimals"),
            Func::Abs => (1..=1, "one argument"),
        }
    }
}

/// Where a path starts. There are exactly six roots, so a reader never has
/// to work out whether an identifier is data or a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    /// The whole JSON document handed to the compiler.
    Doc,
    /// The record the current detail band is on.
    Row,
    /// `page.number`, `page.total`.
    Page,
    /// A value given when the report is run.
    Param,
    /// A `@data`: the records it keeps, in its order.
    Data,
    /// The records of a group being printed.
    Group,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Key(String),
    Index(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Filter {
    pub name: String,
    pub args: Vec<Expr>,
}

const AGGREGATES: [&str; 6] = ["sum", "count", "avg", "min", "max", RUNNING];
/// The one that stops at the current record.
const RUNNING: &str = "running";

/// Bounds on the shape of one expression (SPEC §9). Parsing, evaluating and
/// even dropping a tree recurse into it, so its depth has to be limited by
/// something other than the size of the stack: nesting by `MAX_NESTING`, and
/// a chain like `a + b + c`, which leans left one level per operator, by
/// `MAX_OPERATORS`.
pub const MAX_NESTING: usize = 32;
pub const MAX_OPERATORS: usize = 256;

// ---------------------------------------------------------------- unparsing

impl Root {
    const ALL: [Root; 6] = [
        Root::Doc,
        Root::Row,
        Root::Page,
        Root::Param,
        Root::Data,
        Root::Group,
    ];

    pub fn keyword(self) -> &'static str {
        match self {
            Root::Doc => "doc",
            Root::Row => "row",
            Root::Page => "page",
            Root::Param => "param",
            Root::Data => "data",
            Root::Group => "group",
        }
    }
}

/// Back to the source it was parsed from — the half of the round trip a
/// template writer needs, and the reason it lives beside the parser rather
/// than in `write.rs`: one module owns both directions of this grammar, so a
/// new node cannot be added to one without the other refusing to compile.
///
/// Canonical rather than faithful, like the template writer above it: one
/// space either side of a `|`, single quotes on strings, no parentheses on a
/// filter that takes no arguments.
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Str(s) => f.write_str(&quoted(s)),
            Expr::Num(n) => write!(f, "{n}"),
            Expr::Bool(b) => write!(f, "{b}"),
            Expr::Null => f.write_str("null"),
            Expr::Path { root, steps } => {
                f.write_str(root.keyword())?;
                for step in steps {
                    match step {
                        Step::Key(k) if is_plain_key(k) => write!(f, ".{k}")?,
                        Step::Key(k) => write!(f, "[{}]", quoted(k))?,
                        Step::Index(i) => write!(f, "[{i}]")?,
                    }
                }
                Ok(())
            }
            Expr::Agg { name, arg, over } => match (arg, over) {
                (Some(arg), Some(over)) => write!(f, "{name}({arg}, {over})"),
                (Some(arg), None) => write!(f, "{name}({arg})"),
                (None, _) => write!(f, "{name}()"),
            },
            Expr::Call { func, args } => write!(f, "{}({})", func.name(), list(args)),
            Expr::Unary { op, value } => match op {
                Unary::Neg => write!(f, "-{}", Within(prec::NEG, value)),
                Unary::Not => write!(f, "not {}", Within(prec::NOT, value)),
            },
            // Operators group to the left, so a right operand of the same
            // strength needs its parentheses back. Comparisons do not group
            // at all, so there both sides do.
            Expr::Binary { op, left, right } => {
                let p = op.prec();
                let l = if p == prec::CMP { p + 1 } else { p };
                let (left, right) = (Within(l, left), Within(p + 1, right));
                write!(f, "{left} {} {right}", op.symbol())
            }
            Expr::Pipe { value, filters } => {
                write!(f, "{}", Within(prec::OR, value))?;
                for Filter { name, args } in filters {
                    write!(f, " | {name}")?;
                    if !args.is_empty() {
                        write!(f, "({})", list(args))?;
                    }
                }
                Ok(())
            }
        }
    }
}

/// An operand, in parentheses when it binds looser than its place needs.
struct Within<'a>(u8, &'a Expr);

impl fmt::Display for Within<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Within(needed, e) = self;
        if e.prec() < *needed {
            write!(f, "({e})")
        } else {
            write!(f, "{e}")
        }
    }
}

impl Expr {
    /// Whether this uses anything format 0.1 did not have.
    pub fn is_newer(&self) -> bool {
        match self {
            Expr::Str(_) | Expr::Num(_) => false,
            Expr::Path { root, steps } => {
                matches!(root, Root::Param | Root::Data | Root::Group)
                    || steps
                        .iter()
                        .any(|s| matches!(s, Step::Key(k) if !is_plain_key(k)))
            }
            Expr::Agg { name, arg, over } => {
                name == RUNNING || over.is_some() || arg.as_ref().is_some_and(|a| a.is_newer())
            }
            Expr::Pipe { value, filters } => {
                value.is_newer() || filters.iter().flat_map(|f| &f.args).any(Expr::is_newer)
            }
            _ => true,
        }
    }

    /// The data set this is, when it is a whole one: `data.sales`.
    pub fn data_set(&self) -> Option<&str> {
        match self {
            Expr::Path {
                root: Root::Data,
                steps,
            } => match steps.as_slice() {
                [Step::Key(k)] => Some(k),
                _ => None,
            },
            _ => None,
        }
    }

    /// Visit this expression and everything inside it.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        f(self);
        match self {
            Expr::Str(_) | Expr::Num(_) | Expr::Bool(_) | Expr::Null | Expr::Path { .. } => {}
            Expr::Agg { arg, over, .. } => {
                for e in [arg, over].into_iter().flatten() {
                    e.walk(f);
                }
            }
            Expr::Pipe { value, filters } => {
                value.walk(f);
                for a in filters.iter().flat_map(|x| &x.args) {
                    a.walk(f);
                }
            }
            Expr::Unary { value, .. } => value.walk(f),
            Expr::Binary { left, right, .. } => {
                left.walk(f);
                right.walk(f);
            }
            Expr::Call { args, .. } => args.iter().for_each(|a| a.walk(f)),
        }
    }

    /// Whether a running total is anywhere in this.
    pub fn is_running(&self) -> bool {
        let mut found = false;
        self.walk(&mut |e| found |= matches!(e, Expr::Agg { name, .. } if name == RUNNING));
        found
    }

    /// The names of parameters, data sets and groups this refers to; `None`
    /// where a root has no name after it.
    pub fn each_name(&self, f: &mut dyn FnMut(Root, Option<&str>)) {
        self.walk(&mut |e| {
            if let Expr::Path { root, steps } = e {
                if matches!(root, Root::Param | Root::Data | Root::Group) {
                    f(*root, name_of(steps));
                }
            }
        });
    }

    fn prec(&self) -> u8 {
        match self {
            Expr::Pipe { .. } => prec::PIPE,
            Expr::Binary { op, .. } => op.prec(),
            Expr::Unary { op: Unary::Not, .. } => prec::NOT,
            Expr::Unary { op: Unary::Neg, .. } => prec::NEG,
            _ => prec::VALUE,
        }
    }
}

fn name_of(steps: &[Step]) -> Option<&str> {
    match steps.first() {
        Some(Step::Key(k)) => Some(k),
        _ => None,
    }
}

fn list(args: &[Expr]) -> String {
    let args: Vec<String> = args.iter().map(ToString::to_string).collect();
    args.join(", ")
}

/// The lexer takes either quote and one escape, a backslash before any
/// character. Writing single quotes means escaping exactly two things and
/// never having to pick.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        if c == '\'' || c == '\\' {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Whether a key can be written after a dot, or needs `['…']`.
pub(crate) fn is_plain_key(k: &str) -> bool {
    k.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && k.chars().all(is_name_char)
        && !ends_in_root(k)
}

fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// `price-row`, as in `row.price-row.qty`: a subtraction written without
/// spaces, which would otherwise read as a key nobody has.
fn ends_in_root(k: &str) -> bool {
    // Not the roots 0.2 added: `doc.meta-data.title` was a path in 0.1.
    ["-doc", "-row", "-page"].iter().any(|r| k.ends_with(r))
}

// ------------------------------------------------------------------ parsing

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Num(f64),
    Str(String),
    Dot,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Comma,
    Bar,
    Op(Op),
}

pub fn parse(src: &str, line: usize) -> Result<Expr> {
    let toks = lex(src, line)?;
    let mut p = Parser {
        toks,
        pos: 0,
        line,
        src,
        depth: 0,
        operators: 0,
    };
    let e = p.pipeline()?;
    if p.pos != p.toks.len() {
        return Err(Error::at(
            line,
            format!("trailing input in expression `{src}`"),
        ));
    }
    Ok(e)
}

fn lex(src: &str, line: usize) -> Result<Vec<Tok>> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if let Some(tok) = punct(c) {
            out.push(tok);
            i += 1;
        } else if c == '\'' || c == '"' {
            let (tok, next) = string(&chars, i, line)?;
            out.push(tok);
            i = next;
        } else if let Some((op, len)) = operator(c, chars.get(i + 1).copied()) {
            out.push(Tok::Op(op));
            i += len;
        } else if c.is_ascii_digit() {
            let start = i;
            i += 1;
            while chars
                .get(i)
                .is_some_and(|c| c.is_ascii_digit() || *c == '.')
            {
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            let n = text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| Error::at(line, format!("bad number `{text}`")))?;
            out.push(Tok::Num(n));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while chars.get(i).is_some_and(|c| is_name_char(*c)) {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
        } else {
            return Err(Error::at(
                line,
                format!("unexpected character `{c}` in expression"),
            ));
        }
    }
    Ok(out)
}

fn punct(c: char) -> Option<Tok> {
    Some(match c {
        '.' => Tok::Dot,
        '[' => Tok::LBracket,
        ']' => Tok::RBracket,
        '(' => Tok::LParen,
        ')' => Tok::RParen,
        ',' => Tok::Comma,
        '|' => Tok::Bar,
        _ => return None,
    })
}

/// The operator starting at `c`, and how many characters it takes. `==` and
/// `<>` are accepted because people's fingers write them; `=` and `!=` are
/// what is written back.
fn operator(c: char, next: Option<char>) -> Option<(Op, usize)> {
    Some(match (c, next) {
        ('=', Some('=')) => (Op::Eq, 2),
        ('=', _) => (Op::Eq, 1),
        ('!', Some('=')) | ('<', Some('>')) => (Op::Ne, 2),
        ('<', Some('=')) => (Op::Le, 2),
        ('<', _) => (Op::Lt, 1),
        ('>', Some('=')) => (Op::Ge, 2),
        ('>', _) => (Op::Gt, 1),
        ('&', _) => (Op::Join, 1),
        ('+', _) => (Op::Add, 1),
        ('-', _) => (Op::Sub, 1),
        ('*', _) => (Op::Mul, 1),
        ('/', _) => (Op::Div, 1),
        _ => return None,
    })
}

/// Scan a quoted string starting at `start`; returns the token and the index
/// just past the closing quote. The only escape is a backslash before any
/// character, which is enough for a quote inside a quote and nothing else.
fn string(chars: &[char], start: usize, line: usize) -> Result<(Tok, usize)> {
    let quote = chars[start];
    let mut i = start + 1;
    let mut s = String::new();
    loop {
        let Some(&ch) = chars.get(i) else {
            return Err(Error::at(line, "unterminated string in expression"));
        };
        i += 1;
        if ch == quote {
            return Ok((Tok::Str(s), i));
        }
        if ch == '\\' {
            if let Some(&next) = chars.get(i) {
                s.push(next);
                i += 1;
                continue;
            }
        }
        s.push(ch);
    }
}

struct Parser<'a> {
    toks: Vec<Tok>,
    pos: usize,
    line: usize,
    src: &'a str,
    /// Nested constructs open right now, and operators seen so far.
    depth: usize,
    operators: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T> {
        let msg = msg.into();
        Err(Error::at(self.line, format!("{msg} in `{}`", self.src)))
    }

    /// Run `parse` one level further in, refusing to go past the limit.
    fn nested<T>(&mut self, parse: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        if self.depth >= MAX_NESTING {
            return self.too_big(format!("nested more than {MAX_NESTING} deep"));
        }
        self.depth += 1;
        let out = parse(self);
        self.depth -= 1;
        out
    }

    /// These do not quote the expression back: it is thousands of characters.
    fn too_big<T>(&self, what: String) -> Result<T> {
        Err(Error::at(self.line, format!("expression {what}")))
    }

    fn pipeline(&mut self) -> Result<Expr> {
        self.nested(Self::pipeline_here)
    }

    fn pipeline_here(&mut self) -> Result<Expr> {
        let value = self.binary(prec::OR)?;
        let mut filters = Vec::new();
        while self.eat(&Tok::Bar) {
            let Some(Tok::Ident(name)) = self.peek().cloned() else {
                return self.err("expected a filter name after `|`");
            };
            self.pos += 1;
            let args = if self.eat(&Tok::LParen) {
                self.args()?
            } else {
                Vec::new()
            };
            filters.push(Filter { name, args });
        }
        Ok(if filters.is_empty() {
            value
        } else {
            Expr::Pipe {
                value: Box::new(value),
                filters,
            }
        })
    }

    /// Operands at `level` or tighter, by precedence climbing.
    fn binary(&mut self, level: u8) -> Result<Expr> {
        let mut left = self.unary()?;
        while let Some(op) = self.peek_op().filter(|op| op.prec() >= level) {
            self.pos += 1;
            self.operators += 1;
            if self.operators > MAX_OPERATORS {
                return self.too_big(format!("has more than {MAX_OPERATORS} operators"));
            }
            let right = self.binary(op.prec() + 1)?;
            left = Expr::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            };
            let again = self.peek_op().is_some_and(|op| op.prec() == prec::CMP);
            if op.prec() == prec::CMP && again {
                return self.err("comparisons do not chain; join two of them with `and`");
            }
        }
        Ok(left)
    }

    fn peek_op(&self) -> Option<Op> {
        match self.peek()? {
            Tok::Op(op) => Some(*op),
            Tok::Ident(w) if w == "and" => Some(Op::And),
            Tok::Ident(w) if w == "or" => Some(Op::Or),
            _ => None,
        }
    }

    fn unary(&mut self) -> Result<Expr> {
        let (op, level) = match self.peek() {
            Some(Tok::Op(Op::Sub)) => (Unary::Neg, prec::NEG),
            Some(Tok::Ident(w)) if w == "not" => (Unary::Not, prec::CMP),
            _ => return self.value(),
        };
        self.pos += 1;
        // `-5` is a number, not the negation of one.
        if let (Unary::Neg, Some(Tok::Num(n))) = (op, self.peek()) {
            let n = -*n;
            self.pos += 1;
            return Ok(Expr::Num(n));
        }
        let value = self.nested(|p| p.binary(level))?;
        Ok(Expr::Unary {
            op,
            value: Box::new(value),
        })
    }

    /// Arguments after an already-consumed `(`, up to and including `)`.
    fn args(&mut self) -> Result<Vec<Expr>> {
        let mut args = Vec::new();
        if self.eat(&Tok::RParen) {
            return Ok(args);
        }
        loop {
            args.push(self.pipeline()?);
            if self.eat(&Tok::Comma) {
                continue;
            }
            if self.eat(&Tok::RParen) {
                return Ok(args);
            }
            return self.err("expected `,` or `)`");
        }
    }

    fn value(&mut self) -> Result<Expr> {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Str(s)) => {
                self.pos += 1;
                Ok(Expr::Str(s))
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let e = self.pipeline()?;
                if !self.eat(&Tok::RParen) {
                    return self.err("expected `)`");
                }
                Ok(e)
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                if self.eat(&Tok::LParen) {
                    let mut args = self.args()?;
                    if let Some(func) = Func::ALL.into_iter().find(|f| f.name() == name) {
                        let (arity, words) = func.arity();
                        if !arity.contains(&args.len()) {
                            return self.err(format!("`{name}` takes {words}"));
                        }
                        return Ok(Expr::Call { func, args });
                    }
                    if !AGGREGATES.contains(&name.as_str()) {
                        return self.err(format!(
                            "unknown function `{name}` (have: {}, {})",
                            AGGREGATES.join(", "),
                            Func::ALL.map(Func::name).join(", ")
                        ));
                    }
                    if args.len() > 2 {
                        return self.err(format!(
                            "`{name}` takes a value and, optionally, the rows to go through"
                        ));
                    }
                    if name == RUNNING && args.is_empty() {
                        return self.err("`running` needs an argument, e.g. `running(row.amount)`");
                    }
                    let mut args = args.drain(..).map(Box::new);
                    return Ok(Expr::Agg {
                        name,
                        arg: args.next(),
                        over: args.next(),
                    });
                }
                match name.as_str() {
                    "true" => return Ok(Expr::Bool(true)),
                    "false" => return Ok(Expr::Bool(false)),
                    "null" => return Ok(Expr::Null),
                    _ => {}
                }
                let Some(root) = Root::ALL.into_iter().find(|r| r.keyword() == name) else {
                    return self.err(format!(
                        "unknown root `{name}`: a path starts at `doc`, `row`, `page`, \
                         `param`, `data` or `group`"
                    ));
                };
                let steps = self.steps()?;
                Ok(Expr::Path { root, steps })
            }
            _ => self.err("expected a value"),
        }
    }

    fn steps(&mut self) -> Result<Vec<Step>> {
        let mut steps = Vec::new();
        loop {
            if self.eat(&Tok::Dot) {
                let Some(Tok::Ident(key)) = self.peek().cloned() else {
                    return self.err("expected a key after `.`");
                };
                self.pos += 1;
                if ends_in_root(&key) && matches!(self.peek(), Some(Tok::Dot | Tok::LBracket)) {
                    return self.err(format!(
                        "`{key}` reads as one name: put a space on both sides of `-` to \
                         subtract, or write `['{key}']` if that is the key"
                    ));
                }
                steps.push(Step::Key(key));
            } else if self.eat(&Tok::LBracket) {
                let step = match self.peek().cloned() {
                    Some(Tok::Num(n)) => Step::Index(n as usize),
                    Some(Tok::Str(key)) => Step::Key(key),
                    _ => return self.err("expected an index or a quoted key after `[`"),
                };
                self.pos += 1;
                if !self.eat(&Tok::RBracket) {
                    return self.err("expected `]`");
                }
                steps.push(step);
            } else {
                return Ok(steps);
            }
        }
    }
}

// --------------------------------------------------------------- evaluation

/// What an expression can see. `rows` is the row set of the enclosing band,
/// which is what makes `sum(row.amount)` mean "this band's rows" and not
/// "every row in the file".
#[derive(Debug, Clone, Copy)]
pub struct Scope<'a> {
    pub doc: &'a Value,
    pub row: Option<&'a Value>,
    pub rows: &'a [Value],
    pub page: PageVars,
    pub locale: Locale,
    /// Parameters and data sets, as objects with a key for each.
    pub params: &'a Value,
    pub data: &'a Value,
    /// The groups being printed, outermost first.
    pub groups: &'a [(&'a str, &'a [Value])],
    /// The last record printed of each list so far. It is where a running
    /// total has got to in a band that has no record of its own.
    pub reached: &'a [&'a Value],
    /// Totals already worked out. Only for a scope whose `rows` and
    /// `groups` outlive the cache, because it knows rows by their address.
    pub totals: Option<&'a Totals>,
}

/// Totals by what is totalled and over which rows. A share of the whole asks
/// for the same total on every record; going through every record each time
/// would make a long report quadratic.
pub type Totals = RefCell<HashMap<(usize, usize, usize), Known>>;

#[derive(Debug, Clone)]
pub enum Known {
    One(Value),
    /// A running total, at every record.
    Each(Rc<[f64]>),
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PageVars {
    pub number: usize,
    pub total: usize,
}

impl<'a> Scope<'a> {
    /// A document and nothing else.
    pub fn new(doc: &'a Value) -> Scope<'a> {
        Scope {
            doc,
            row: None,
            rows: &[],
            page: PageVars::default(),
            locale: Locale::default(),
            params: &Value::Null,
            data: &Value::Null,
            groups: &[],
            reached: &[],
            totals: None,
        }
    }

    pub fn with_row(&self, row: &'a Value) -> Scope<'a> {
        Scope {
            row: Some(row),
            ..*self
        }
    }
}

/// Follow a path without copying what it leads to. `page` is not there to be
/// pointed at, and has its own way.
///
/// A missing key is null, not an error: reports run over data that is allowed
/// to have holes, and a hole must leave a gap on the page rather than stop
/// the run.
fn follow<'a>(root: Root, steps: &[Step], s: &Scope<'a>, line: usize) -> Result<&'a Value> {
    let missing = |what: &str| {
        let name = name_of(steps).unwrap_or("…");
        Err(Error::at(line, format!("there is no {what} `{name}` here")))
    };
    let (mut cur, mut steps) = (&Value::Null, steps);
    match root {
        Root::Doc => cur = s.doc,
        Root::Row => match s.row {
            Some(r) => cur = r,
            None => {
                return Err(Error::at(
                    line,
                    "`row.…` outside a band with a `source:` — there is no current record",
                ))
            }
        },
        Root::Page => {}
        Root::Param | Root::Data => {
            let (all, what) = match root {
                Root::Param => (s.params, "parameter"),
                _ => (s.data, "data set"),
            };
            match name_of(steps).and_then(|n| all.get(n)) {
                Some(v) => cur = v,
                None => return missing(what),
            }
            steps = &steps[1..];
        }
        // A whole group is a slice, which `rows_at` hands out; what is left
        // here is one of its records.
        Root::Group => {
            let Some(rows) = group_rows(steps, s) else {
                return missing("group");
            };
            if let Some(Step::Index(i)) = steps.get(1) {
                cur = rows.get(*i).unwrap_or(&Value::Null);
            }
            steps = steps.get(2..).unwrap_or(&[]);
        }
    }
    for step in steps {
        cur = match step {
            Step::Key(k) => cur.get(k).unwrap_or(&Value::Null),
            Step::Index(i) => cur.get(*i).unwrap_or(&Value::Null),
        };
    }
    Ok(cur)
}

fn group_rows<'a>(steps: &[Step], s: &Scope<'a>) -> Option<&'a [Value]> {
    let name = name_of(steps)?;
    s.groups
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, rows)| *rows)
}

/// The rows an expression comes to: those of `source:`, `over:` and an
/// aggregate's second argument. Borrowed when it just names some.
pub fn rows_at<'a>(e: &Expr, s: &Scope<'a>, line: usize) -> Result<Cow<'a, [Value]>> {
    let kind = match e {
        Expr::Path {
            root: Root::Group,
            steps,
        } if steps.len() == 1 => {
            if let Some(rows) = group_rows(steps, s) {
                return Ok(Cow::Borrowed(rows));
            }
            // Says which group is not there.
            kind_of(follow(Root::Group, steps, s, line)?)
        }
        Expr::Path { root, steps } if *root != Root::Page => match follow(*root, steps, s, line)? {
            Value::Array(a) => return Ok(Cow::Borrowed(a)),
            // Rows that are not there yet are an empty report, not a crash:
            // data arrives with holes, and §5.2 says a hole is a gap.
            Value::Null => return Ok(Cow::Borrowed(&[])),
            other => kind_of(other),
        },
        e => match eval(e, s, line)? {
            Value::Array(a) => return Ok(Cow::Owned(a)),
            Value::Null => return Ok(Cow::Borrowed(&[])),
            other => kind_of(&other),
        },
    };
    Err(Error::at(
        line,
        format!("rows must come from an array, found {kind}"),
    ))
}

fn kind_of(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "an array",
        Value::Object(_) => "an object",
    }
}

pub fn eval(e: &Expr, s: &Scope, line: usize) -> Result<Value> {
    match e {
        Expr::Str(v) => Ok(Value::String(v.clone())),
        Expr::Num(v) => Ok(json_num(*v)),
        Expr::Bool(v) => Ok(Value::Bool(*v)),
        Expr::Null => Ok(Value::Null),
        Expr::Unary { op, value } => {
            let v = eval(value, s, line)?;
            match op {
                Unary::Not => Ok(Value::Bool(!truthy(&v))),
                Unary::Neg => Ok(operand(&v, "-", line)?.map_or(Value::Null, |n| json_num(-n))),
            }
        }
        Expr::Binary { op, left, right } => binary(*op, left, right, s, line),
        Expr::Call { func, args } => call(*func, args, s, line),
        Expr::Path {
            root: Root::Page,
            steps,
        } => page_var(steps, s, line),
        Expr::Path {
            root: Root::Group,
            steps,
        } if steps.len() == 1 => Ok(Value::Array(rows_at(e, s, line)?.into_owned())),
        Expr::Path { root, steps } => follow(*root, steps, s, line).cloned(),
        Expr::Agg { name, arg, over } => aggregate(name, arg.as_deref(), over.as_deref(), s, line),
        Expr::Pipe { value, filters } => {
            let mut v = eval(value, s, line)?;
            for f in filters {
                let args = f
                    .args
                    .iter()
                    .map(|a| eval(a, s, line))
                    .collect::<Result<Vec<_>>>()?;
                v = format::apply(&f.name, &args, v, s.locale, line)?;
            }
            Ok(v)
        }
    }
}

/// Evaluate an expression and render it the way a document shows it.
pub fn eval_to_string(e: &Expr, s: &Scope, line: usize) -> Result<String> {
    Ok(format::plain(&eval(e, s, line)?, s.locale))
}

/// Whether an expression holds — what `when:` and `if(…)` ask.
pub fn eval_condition(e: &Expr, s: &Scope, line: usize) -> Result<bool> {
    Ok(truthy(&eval(e, s, line)?))
}

/// Null, `false`, zero and empty are no; anything else is yes. It lets a
/// condition name a field to mean "there is one".
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(_) => true,
    }
}

fn binary(op: Op, left: &Expr, right: &Expr, s: &Scope, line: usize) -> Result<Value> {
    let l = eval(left, s, line)?;
    // `and`/`or` stop as soon as they know, so the left side can guard the
    // right one.
    match op {
        Op::And if !truthy(&l) => return Ok(Value::Bool(false)),
        Op::Or if truthy(&l) => return Ok(Value::Bool(true)),
        _ => {}
    }
    let r = eval(right, s, line)?;
    let ordered = |want: fn(Ordering) -> bool| Value::Bool(order(&l, &r).is_some_and(want));
    Ok(match op {
        Op::And | Op::Or => Value::Bool(truthy(&r)),
        Op::Eq => Value::Bool(same(&l, &r)),
        Op::Ne => Value::Bool(!same(&l, &r)),
        Op::Lt => ordered(Ordering::is_lt),
        Op::Le => ordered(Ordering::is_le),
        Op::Gt => ordered(Ordering::is_gt),
        Op::Ge => ordered(Ordering::is_ge),
        Op::Join => Value::String(format::plain(&l, s.locale) + &format::plain(&r, s.locale)),
        Op::Add | Op::Sub | Op::Mul | Op::Div => {
            let l = operand(&l, op.symbol(), line)?;
            let r = operand(&r, op.symbol(), line)?;
            let (Some(l), Some(r)) = (l, r) else {
                return Ok(Value::Null);
            };
            // Dividing by zero is not finite, which `json_num` makes null: a
            // margin on nothing sold is a gap, not a reason to stop.
            json_num(match op {
                Op::Add => l + r,
                Op::Sub => l - r,
                Op::Mul => l * r,
                _ => l / r,
            })
        }
    })
}

/// A value about to be computed with: `None` when it is missing, which makes
/// the result missing too, and an error when it is there but not a number.
fn operand(v: &Value, symbol: &str, line: usize) -> Result<Option<f64>> {
    if is_missing(v) {
        return Ok(None);
    }
    match num_of(v) {
        Some(n) => Ok(Some(n)),
        None => Err(Error::at(
            line,
            format!(
                "`{symbol}` needs numbers, found `{}`",
                format::plain(v, Locale::En)
                    .chars()
                    .take(40)
                    .collect::<String>()
            ),
        )),
    }
}

pub(crate) fn is_missing(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        _ => false,
    }
}

/// Equality. Two texts are compared as text, because `007` and `7` are two
/// different codes; a number against a text compares as numbers, because the
/// text may be a decimal a database driver would not round.
pub(crate) fn same(l: &Value, r: &Value) -> bool {
    if is_missing(l) || is_missing(r) {
        return is_missing(l) && is_missing(r);
    }
    match (l, r) {
        (Value::Number(_), _) | (_, Value::Number(_)) => match (num_of(l), num_of(r)) {
            (Some(a), Some(b)) => compare(a, b).is_eq(),
            _ => false,
        },
        _ => l == r,
    }
}

/// Which of two values comes first: as numbers when both are, as text when
/// both are text (which orders ISO dates correctly), and not at all
/// otherwise.
fn order(l: &Value, r: &Value) -> Option<Ordering> {
    if is_missing(l) || is_missing(r) {
        return None;
    }
    if let (Some(a), Some(b)) = (num_of(l), num_of(r)) {
        return Some(compare(a, b));
    }
    match (l, r) {
        (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
        _ => None,
    }
}

/// Compare what the numbers mean in decimal: 0.1 + 0.2 is 0.3 to anyone
/// reading the report, whatever the last binary digit says.
fn compare(a: f64, b: f64) -> Ordering {
    // Whole numbers are exact, and may be codes: no slack for those.
    let whole = a.fract() == 0.0 && b.fract() == 0.0;
    let slack = (1e-12 * a.abs().max(b.abs())).max(1e-9);
    if a == b || (!whole && (a - b).abs() <= slack) {
        Ordering::Equal
    } else {
        a.total_cmp(&b)
    }
}

fn call(func: Func, args: &[Expr], s: &Scope, line: usize) -> Result<Value> {
    if let (Func::If, [cond, then, other]) = (func, args) {
        let branch = if eval_condition(cond, s, line)? {
            then
        } else {
            other
        };
        return eval(branch, s, line);
    }
    let mut nums = Vec::with_capacity(args.len());
    for a in args {
        nums.push(operand(&eval(a, s, line)?, func.name(), line)?);
    }
    Ok(match (func, nums.as_slice()) {
        (Func::Abs, [Some(n)]) => json_num(n.abs()),
        (Func::Round, [Some(n)]) => json_num(format::round(*n, 0.0)),
        (Func::Round, [Some(n), Some(decimals)]) => json_num(format::round(*n, *decimals)),
        _ => Value::Null,
    })
}

fn page_var(steps: &[Step], s: &Scope, line: usize) -> Result<Value> {
    match steps {
        [Step::Key(k)] if k == "number" => Ok(json_num(s.page.number as f64)),
        [Step::Key(k)] if k == "total" => Ok(json_num(s.page.total as f64)),
        _ => Err(Error::at(
            line,
            "`page` has exactly two fields: `number` and `total`",
        )),
    }
}

fn aggregate(
    name: &str,
    arg: Option<&Expr>,
    over: Option<&Expr>,
    s: &Scope,
    line: usize,
) -> Result<Value> {
    // `count` looks at no value, so its one argument may be the rows.
    let named = |e: &&Expr| matches!(e, Expr::Path { root: Root::Data | Root::Group, steps } if steps.len() == 1);
    let over = match name {
        "count" => over.or(arg.filter(named)),
        _ => over,
    };
    let rows = match over {
        Some(e) => rows_at(e, s, line)?,
        None => Cow::Borrowed(s.rows),
    };
    if name == "count" {
        return Ok(json_num(rows.len() as f64));
    }
    let Some(arg) = arg else {
        return Err(Error::at(
            line,
            format!("`{name}` needs an argument, e.g. `{name}(row.amount)`"),
        ));
    };
    let key = (
        std::ptr::from_ref(arg) as usize,
        rows.as_ptr() as usize,
        rows.len(),
    );
    let totals = s.totals.filter(|_| matches!(rows, Cow::Borrowed(_)));
    let at = match (name, &rows) {
        (RUNNING, Cow::Borrowed(rows)) => match reached(rows, s) {
            Some(i) => i,
            None => return Ok(json_num(0.0)),
        },
        (RUNNING, Cow::Owned(_)) => {
            let message = "`running` goes through rows the report prints: a list of the data, \
                           a `data.…` or a `group.…`";
            return Err(Error::at(line, message));
        }
        _ => 0,
    };
    let answer = |known: &Known| match known {
        Known::One(v) => v.clone(),
        Known::Each(sums) => json_num(sums.get(at).copied().unwrap_or(0.0)),
    };
    if let Some(v) = totals.and_then(|t| t.borrow().get(&key).map(answer)) {
        return Ok(v);
    }
    let known = match name {
        RUNNING => Known::Each(sums(arg, &rows, s, line)?),
        _ => Known::One(total(name, arg, &rows, s, line)?),
    };
    let v = answer(&known);
    if let Some(t) = totals {
        // The same rows give another total when the value also depends on
        // the page or on which group is being printed.
        let mut settled = true;
        arg.walk(&mut |e| {
            settled &= !matches!(
                e,
                Expr::Path {
                    root: Root::Page | Root::Group,
                    ..
                }
            )
        });
        if settled {
            t.borrow_mut().insert(key, known);
        }
    }
    Ok(v)
}

/// Where in these rows the report has got to: at the current record, or at
/// the last one printed. Rows are known by their address.
fn reached(rows: &[Value], s: &Scope) -> Option<usize> {
    let start = rows.as_ptr() as usize;
    let find = |row: &Value| {
        let past = (std::ptr::from_ref(row) as usize).checked_sub(start)?;
        let i = past / size_of::<Value>();
        rows.get(i).filter(|r| std::ptr::eq(*r, row)).map(|_| i)
    };
    s.row
        .and_then(find)
        .or_else(|| s.reached.iter().rev().find_map(|r| find(r)))
}

/// The total up to each row, that one included.
fn sums(arg: &Expr, rows: &[Value], s: &Scope, line: usize) -> Result<Rc<[f64]>> {
    let s = Scope { rows, ..*s };
    let mut sum = 0.0;
    rows.iter()
        .map(|row| {
            let v = num_of(&eval(arg, &s.with_row(row), line)?).unwrap_or(0.0);
            // A total too large to be a number is not one to add to.
            if (sum + v).is_finite() {
                sum += v;
            }
            Ok(sum)
        })
        .collect()
}

fn total(name: &str, arg: &Expr, rows: &[Value], s: &Scope, line: usize) -> Result<Value> {
    let s = Scope { rows, ..*s };
    let mut values = Vec::with_capacity(rows.len());
    for row in rows {
        let scoped = s.with_row(row);
        // Rows that carry nothing at this path do not contribute: a null in a
        // sum is an absent amount, not a zero, and it must not drag an
        // average down.
        if let Some(f) = num_of(&eval(arg, &scoped, line)?) {
            values.push(f);
        }
    }
    let out = match name {
        "sum" => values.iter().sum::<f64>(),
        "avg" if values.is_empty() => 0.0,
        "avg" => values.iter().sum::<f64>() / values.len() as f64,
        "min" => values.iter().copied().fold(f64::INFINITY, f64::min),
        "max" => values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        _ => return Err(Error::at(line, format!("unknown aggregate `{name}`"))),
    };
    Ok(json_num(if out.is_finite() { out } else { 0.0 }))
}

pub(crate) fn num_of(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        // "NaN" and "inf" parse as floats and are words all the same.
        Value::String(s) => s.trim().parse().ok().filter(|f: &f64| f.is_finite()),
        _ => None,
    }
}

fn json_num(f: f64) -> Value {
    serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number)
}
