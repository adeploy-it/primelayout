//! `primelayout-api` — the engine as a public HTTP service.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::time::Duration;

use axum::http::HeaderName;
use clap::{Parser, Subcommand};
use primelayout_api::{router, worker, Config};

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
}

#[derive(Subcommand)]
enum Command {
    /// Make one report, from standard input to standard output; the server
    /// starts these.
    #[command(hide = true)]
    Worker { memory: u64 },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Some(Command::Worker { memory }) = cli.command {
        return worker::main(memory);
    }
    match serve(cli) {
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

    let listener = tokio::net::TcpListener::bind(cli.listen).await?;
    println!("PrimeLayout API  http://{}", listener.local_addr()?);
    let app = router(config).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, app)
        .with_graceful_shutdown(stopped())
        .await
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
