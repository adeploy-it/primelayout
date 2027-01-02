//! `primelayout-api` — the engine as a public HTTP service.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use axum::http::HeaderName;
use clap::{Parser, Subcommand};
use primelayout_api::umami::Umami;
use primelayout_api::usage::{self, Usage};
use primelayout_api::{router, worker, Config};

/// How often the counts are written: what a crash can lose.
const SAVE_EVERY: Duration = Duration::from_secs(60);

#[derive(Parser)]
#[command(
    name = "primelayout-api",
    version,
    about = "Answer POST /v1/render: a template and JSON data in, a PDF or HTML report out"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Address and port to listen on.
    #[arg(long, default_value = "127.0.0.1:8080")]
    listen: SocketAddr,
    /// Reports made at once [default: one for each processor].
    #[arg(long)]
    workers: Option<usize>,
    /// Seconds each report may take.
    #[arg(long, default_value_t = 20)]
    timeout: u64,
    /// Memory each report may use, in MiB (Linux only).
    #[arg(long, default_value_t = 512)]
    memory: u64,
    /// Largest request, in MiB.
    #[arg(long, default_value_t = 10)]
    max_body: usize,
    /// Reports each address may ask for in a minute.
    #[arg(long, default_value_t = 30)]
    per_minute: u32,
    /// And how many before the first is ready.
    #[arg(long, default_value_t = 2)]
    at_once: u32,
    /// The header where the proxy in front writes the caller's address, such
    /// as `X-Forwarded-For`. Only behind a proxy: otherwise callers write it.
    #[arg(long, value_name = "HEADER")]
    client_ip_header: Option<HeaderName>,
    /// Count the calls in this folder, without saying whose they are. The
    /// command `usage` shows them.
    #[arg(long, value_name = "FOLDER")]
    usage: Option<PathBuf>,
    /// Tell an Umami of each call too, without saying whose it is: its host
    /// and port, on this machine or network since this is not encrypted.
    #[arg(long, value_name = "HOST:PORT", requires = "umami_website")]
    umami: Option<String>,
    /// The id of the website in Umami that the calls are for.
    #[arg(long, value_name = "ID", requires = "umami")]
    umami_website: Option<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Make one report, from standard input to standard output; the server
    /// starts these.
    #[command(hide = true)]
    Worker { memory: u64 },
    /// How much the service is used, and how, up to a minute ago.
    Usage {
        /// The one the server was started with.
        folder: PathBuf,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let done = match cli.command {
        Some(Command::Worker { memory }) => return worker::main(memory),
        Some(Command::Usage { folder }) => usage::table(&folder).map(|t| print!("{t}")),
        None => serve(cli),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[tokio::main]
async fn serve(cli: Cli) -> std::io::Result<()> {
    let mut config = Config::new(std::env::current_exe()?);
    if let Some(n) = cli.workers {
        config.workers = n.max(1);
        config.queue = config.workers * 8;
    }
    config.timeout = Duration::from_secs(cli.timeout);
    config.memory = cli.memory << 20;
    config.max_body = cli.max_body << 20;
    config.per_minute = cli.per_minute;
    config.at_once = cli.at_once;
    config.client_ip_header = cli.client_ip_header;
    let usage = match &cli.usage {
        Some(folder) => Some(Arc::new(Usage::open(folder)?)),
        None => None,
    };
    config.usage = usage.clone();
    if let (Some(address), Some(website)) = (cli.umami, cli.umami_website) {
        config.umami = Some(Umami::start(address, website));
    }

    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    println!("PrimeLayout API  http://{}", listener.local_addr()?);
    let app = router(config).into_make_service_with_connect_info::<SocketAddr>();
    if let Some(usage) = usage.clone() {
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(SAVE_EVERY).await;
                // Tried again in a minute, with nothing lost meanwhile.
                if let Err(e) = usage.save() {
                    eprintln!("usage: {e}");
                }
            }
        });
    }
    axum::serve(listener, app)
        .with_graceful_shutdown(stopped())
        .await?;
    usage.map_or(Ok(()), |usage| usage.save())
}

/// Ctrl-C, or what a container is stopped with.
async fn stopped() {
    let interrupted = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminated) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = interrupted => {}
                _ = terminated.recv() => {}
            }
            return;
        }
    }
    let _ = interrupted.await;
}
