//! `primelayout-render` — one report, from standard input to standard
//! output, in the form the library's documentation gives.

use std::io::{Read, Write};

fn main() -> std::io::Result<()> {
    let mut message = Vec::new();
    std::io::stdin().lock().read_to_end(&mut message)?;
    let mut out = std::io::stdout().lock();
    out.write_all(&primelayout_engine::answer(&message))?;
    out.flush()
}
