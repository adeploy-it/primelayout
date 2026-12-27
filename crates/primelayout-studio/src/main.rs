//! `primelayout-studio` — a local workbench for templates, in the browser.
//!
//! It serves one page on loopback: the template (as text or through the
//! designer), its data, the pages the two render to, and whatever went
//! wrong. Every edit re-runs the whole pipeline.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use primelayout_studio::studio::Session;

#[derive(Parser)]
#[command(
    name = "primelayout-studio",
    version,
    about = "Edit a template and its data, and watch the report it renders to"
)]
struct Cli {
    /// Template to open.
    #[arg(default_value = "examples/invoice.plyt")]
    template: PathBuf,
    /// JSON data to bind it against.
    #[arg(default_value = "examples/invoice.json")]
    data: PathBuf,
    /// Set `$PRIMELAYOUT_FONT` for this run — the variable the bundled
    /// examples name in their `@font … file:`.
    #[arg(long)]
    font: Option<PathBuf>,
    #[arg(short, long, default_value_t = 8787)]
    port: u16,
    /// Allow the page to save edits back over the two files it opened.
    #[arg(long)]
    write: bool,
    /// Serve the web site in this folder instead (`ui/dist/site`), and reload
    /// the page when it is rebuilt, keeping what is open: for working on it.
    #[arg(long, value_name = "FOLDER", conflicts_with_all = ["template", "data", "font", "write"])]
    site: Option<PathBuf>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(font) = &cli.font {
        std::env::set_var("PRIMELAYOUT_FONT", font);
    }
    let session = Session::new(cli.template, cli.data, cli.write);
    if cli.site.is_none() {
        if let Err(e) = session.read() {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    }

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, cli.port));
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: cannot listen on {addr}: {e}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(dir) = cli.site {
        println!("PrimeLayout web site  http://{addr}");
        println!("  folder:   {} (reloads by itself)", dir.display());
        return finish(primelayout_studio::site::serve(listener, dir));
    }

    println!("PrimeLayout Studio  http://{addr}");
    println!("  template: {}", session.template_path.display());
    println!("  data:     {}", session.data_path.display());
    if let Ok(font) = std::env::var("PRIMELAYOUT_FONT") {
        println!("  font:     $PRIMELAYOUT_FONT = {font}");
    }
    println!(
        "  saving:   {}",
        if session.writable {
            "enabled (--write)"
        } else {
            "disabled"
        }
    );

    finish(primelayout_studio::serve(listener, session))
}

fn finish(served: std::io::Result<()>) -> ExitCode {
    if let Err(e) = served {
        eprintln!("error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
