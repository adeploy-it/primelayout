# Contributing

Bug reports and ideas are welcome as issues. For a change bigger than a fix,
open an issue before writing it.

## Before the first pull request

PrimeLayout is published under the AGPL and also offered under a commercial
licence, free or paid ([LICENSING.md](LICENSING.md)). For that, its owner must
be able to license every line both ways, so a contribution is accepted only
with the [contributor licence agreement](CLA.md). You keep the copyright on
what you write. To agree, tick the box in the pull request.

Do not send code that is not yours, or that your employer has rights to,
without their permission.

## The change

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test
```

For the designer, in `ui/`: `npm test` and `npm run build`, which rewrites the
page the studio embeds. Commit that too.

A new dependency needs a licence that goes with both of ours: permissive ones
do, the GPL and the AGPL of others do not. `node scripts/third-party.mjs`
checks the Rust ones and rewrites `THIRD-PARTY.txt`; run it before
`npm run build`, which copies it.

For the client libraries, `clients/test.sh` builds the API and runs the tests
of all four against it; `clients/test.sh python` runs those of one. The
libraries do the same things under the same names: change them together.

Plain `cargo build` and `cargo test` cover the engine, the CLI and the studio.
The desktop app needs a system webview (always present on Windows 10 and 11;
`libwebkit2gtk-4.1-dev` on Linux) and is built with `-p primelayout-desktop`.

## What is where

| Path                        | What                                          |
|-----------------------------|-----------------------------------------------|
| `SPEC.md`                   | The template language, normative              |
| `docs/ENGINE.md`            | How layout and pagination actually work       |
| `crates/primelayout-core`   | Parser, expressions, layout, PDF and HTML     |
| `crates/primelayout-cli`    | The `primelayout` command                     |
| `crates/primelayout-design` | What the designer asks the engine             |
| `crates/primelayout-studio` | The designer over loopback HTTP, and its files|
| `crates/primelayout-api`    | The engine as a public HTTP service           |
| `crates/primelayout-wasm`   | The engine for the designer as a web site     |
| `ui/`                       | The designer's page (Angular)                 |
| `clients/`                  | Libraries that call the API from other languages |
| `crates/primelayout-desktop`| The designer as a desktop app (Tauri)         |
| `examples/`                 | A first template, two invoices, sales by group, in charts and in crosstabs, a catalogue, customers with subreports |
