//! PrimeLayout Studio as a desktop app.
//!
//! The same workbench the browser version serves — same page, same API —
//! in a native window. The studio runs on a loopback port only this process
//! knows, and the window opens it. Nothing else changes: a template edited
//! here and one edited in `primelayout-studio` are the same files, written
//! the same way.
//!
//! ```text
//! primelayout-desktop [template.plyt data.json]
//! ```
//!
//! With no arguments the app opens `Documents/PrimeLayout/fattura.plyt` and
//! its data, creating both from the bundled example the first time.

// No console window behind the app in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};

use primelayout_studio::studio::Session;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

const EXAMPLE_TEMPLATE: &str = include_str!("../../../examples/invoice.plyt");
const EXAMPLE_DATA: &str = include_str!("../../../examples/invoice.json");

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();

    tauri::Builder::default()
        .setup(move |app| {
            let (template, data) = match args.as_slice() {
                [t, d, ..] => (t.clone(), d.clone()),
                [t] => (t.clone(), t.with_extension("json")),
                [] => {
                    let docs = app
                        .path()
                        .document_dir()
                        .unwrap_or_else(|_| PathBuf::from("."));
                    example_in(&docs.join("PrimeLayout"))?
                }
            };

            // Port 0: the OS picks a free one, so two windows (or a browser
            // studio already on 8787) never collide.
            let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
            let addr = listener.local_addr()?;
            let session = Session::new(template.clone(), data, true);
            session.read().map_err(std::io::Error::other)?;
            std::thread::spawn(move || {
                if let Err(e) = primelayout_studio::serve(listener, session) {
                    eprintln!("studio: {e}");
                }
            });

            let url = format!("http://{addr}/")
                .parse()
                .map_err(|e| std::io::Error::other(format!("{e}")))?;
            let name = template
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title(format!("PrimeLayout Studio — {name}"))
                .inner_size(1440.0, 900.0)
                .min_inner_size(900.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("PrimeLayout Studio failed to start");
}

/// The example template and data in `dir`, written there the first time.
/// Existing files are never overwritten: they are the user's work.
fn example_in(dir: &Path) -> std::io::Result<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(dir)?;
    let template = dir.join("fattura.plyt");
    let data = dir.join("fattura.json");
    if !template.exists() {
        std::fs::write(&template, EXAMPLE_TEMPLATE)?;
    }
    if !data.exists() {
        std::fs::write(&data, EXAMPLE_DATA)?;
    }
    Ok((template, data))
}
