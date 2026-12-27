//! `primelayout` — a template and a JSON file in, a PDF or HTML report out.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(
    name = "primelayout",
    version,
    about = "Compile a report template and JSON data into a PDF or HTML report"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compile a template against a data file.
    Render {
        template: PathBuf,
        data: PathBuf,
        /// Output file; writes to stdout when absent.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Output format. Defaults to the extension of `--out` (`.html` or
        /// `.htm` for HTML), and to PDF otherwise.
        #[arg(short, long, value_enum)]
        format: Option<Format>,
        /// Fail, writing nothing, when the finished report has problems a
        /// reader would see (missing glyphs, text off the page).
        #[arg(long)]
        strict: bool,
        /// The value of a `@param`, as `name=value`; once for each.
        #[arg(short, long = "param", value_name = "NAME=VALUE")]
        params: Vec<String>,
        /// Set `$PRIMELAYOUT_FONT` for this run — the variable the bundled
        /// examples name in their `@font … file:`.
        #[arg(long)]
        font: Option<PathBuf>,
    },
    /// Parse a template and report problems. Reads no fonts and no data.
    Check { template: PathBuf },
    /// Print what a template declares: fonts, styles, bands.
    Info { template: PathBuf },
    /// List the font families installed on this machine, which is what a
    /// template's `family:` can name.
    Fonts {
        /// Only families containing this text, case-insensitively.
        filter: Option<String>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Pdf,
    Html,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Command::Render {
            template,
            data,
            out,
            format,
            strict,
            params,
            font,
        } => {
            let params = params_of(&params)?;
            if let Some(font) = &font {
                std::env::set_var("PRIMELAYOUT_FONT", font);
            }
            let format = format.unwrap_or_else(|| format_of(out.as_deref()));
            render(&template, &data, &params, out.as_deref(), format, strict)
        }
        Command::Check { template } => check(&template),
        Command::Info { template } => info(&template),
        Command::Fonts { filter } => fonts(filter.as_deref()),
    }
}

fn fonts(filter: Option<&str>) -> Result<ExitCode, String> {
    let db = primelayout_core::fontdb::system();
    let needle = filter.unwrap_or_default().to_ascii_lowercase();
    let mut shown = 0;
    for family in db.families() {
        if needle.is_empty() || family.to_ascii_lowercase().contains(&needle) {
            println!("{family}");
            shown += 1;
        }
    }
    eprintln!("{shown} families ({} faces scanned)", db.len());
    Ok(ExitCode::SUCCESS)
}

fn read_template(path: &Path) -> Result<(String, primelayout_core::Template), String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let t = primelayout_core::parse(&src).map_err(|e| format!("{}:{e}", path.display()))?;
    Ok((src, t))
}

fn params_of(pairs: &[String]) -> Result<serde_json::Value, String> {
    let mut all = serde_json::Map::new();
    for pair in pairs {
        let (name, value) = pair
            .split_once('=')
            .ok_or_else(|| format!("`--param {pair}`: expected `name=value`"))?;
        if all.insert(name.to_string(), value.into()).is_some() {
            return Err(format!("`--param {name}` is there twice"));
        }
    }
    Ok(all.into())
}

fn format_of(out: Option<&Path>) -> Format {
    let ext = out
        .and_then(Path::extension)
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html" | "htm") => Format::Html,
        _ => Format::Pdf,
    }
}

fn render(
    template: &Path,
    data: &Path,
    params: &serde_json::Value,
    out: Option<&Path>,
    format: Format,
    strict: bool,
) -> Result<ExitCode, String> {
    let (_, t) = read_template(template)?;
    // Font paths in a template are relative to the template itself, so a
    // report moves between machines as a directory.
    let base = template.parent().unwrap_or(Path::new("."));
    let fonts = primelayout_core::load_fonts(&t, base)
        .map_err(|e| format!("{}:{e}", template.display()))?;

    let json = std::fs::read_to_string(data).map_err(|e| format!("{}: {e}", data.display()))?;
    let value: serde_json::Value =
        serde_json::from_str(&json).map_err(|e| format!("{}: {e}", data.display()))?;

    let report = primelayout_core::compile_with(&t, &value, params, &fonts)
        .map_err(|e| format!("{}:{e}", template.display()))?;

    let issues = primelayout_core::check(&report).map_err(|e| e.to_string())?;
    for issue in &issues {
        match issue.page {
            Some(p) => eprintln!("warning: page {p}: {}", issue.message),
            None => eprintln!("warning: {}", issue.message),
        }
    }
    if strict && !issues.is_empty() {
        return Err(format!(
            "{} problem(s) in the finished report",
            issues.len()
        ));
    }

    let pages = report.pages.len();
    let bytes = match format {
        Format::Pdf => primelayout_core::to_pdf(&report).map_err(|e| e.to_string())?,
        Format::Html => primelayout_core::to_html(&report)
            .map_err(|e| e.to_string())?
            .into_bytes(),
    };

    match out {
        Some(path) => {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            eprintln!("{} ({pages} pages, {} bytes)", path.display(), bytes.len());
        }
        None => {
            use std::io::Write as _;
            std::io::stdout()
                .write_all(&bytes)
                .map_err(|e| format!("stdout: {e}"))?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn check(template: &Path) -> Result<ExitCode, String> {
    let (_, t) = read_template(template)?;
    eprintln!(
        "{}: ok ({} fonts, {} styles, {} bands)",
        template.display(),
        t.fonts.len(),
        t.styles.len(),
        t.bands.len()
    );
    Ok(ExitCode::SUCCESS)
}

fn info(template: &Path) -> Result<ExitCode, String> {
    let (_, t) = read_template(template)?;
    println!("page: {}mm x {}mm", t.page.w, t.page.h);
    println!(
        "margins: {} {} {} {}",
        t.page.margin.top, t.page.margin.right, t.page.margin.bottom, t.page.margin.left
    );
    println!("fonts:");
    for f in &t.fonts {
        let source = match &f.file {
            Some(path) => format!("file {path}"),
            None => format!("family {}", f.families.join(", ")),
        };
        println!("  {} ({}) — {source}", f.id, f.style);
    }
    println!("styles:");
    for (name, s) in &t.styles {
        println!(
            "  {name}: font {} {}pt leading {} — {}",
            s.font,
            s.size_pt,
            s.leading,
            s.role.tag()
        );
    }
    if !t.params.is_empty() {
        println!("parameters:");
    }
    for p in &t.params {
        let default = p.default_text().map(|d| format!(", default {d}"));
        println!(
            "  {} ({}){}",
            p.name,
            p.kind.keyword(),
            default.unwrap_or_default()
        );
    }
    if !t.data.is_empty() {
        println!("data sets:");
    }
    for d in &t.data {
        let groups: Vec<&str> = d.groups.iter().map(|g| g.name.as_str()).collect();
        let by = match groups.is_empty() {
            true => String::new(),
            false => format!(", grouped by {}", groups.join(", ")),
        };
        println!("  {} from {}{by}", d.name, d.source);
    }
    if !t.reports.is_empty() {
        println!("subreports:");
    }
    for r in &t.reports {
        println!("  {} ({} bands)", r.name, r.bands.len());
    }
    println!("bands:");
    for b in &t.bands {
        println!(
            "  {}{} ({} items){}",
            b.kind.keyword(),
            b.group
                .as_ref()
                .map(|g| format!(" {g}"))
                .unwrap_or_default(),
            b.items.len(),
            if b.source.is_some() { ", iterates" } else { "" }
        );
    }
    Ok(ExitCode::SUCCESS)
}
