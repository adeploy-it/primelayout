# The engine in other languages

What [docs/LIBRARIES.md](../docs/LIBRARIES.md) presents is made here. Each
language gets the engine in the form that asks the least of whoever installs it:

| Folder        | Package               | The engine as                                        |
|---------------|-----------------------|------------------------------------------------------|
| `javascript/` | npm `primelayout`     | WebAssembly: one file for Node and for browsers      |
| `python/`     | PyPI `primelayout`    | A library, called with `ctypes`; one wheel for each system |
| `dotnet/`     | NuGet `PrimeLayout`   | The same library, called with P/Invoke               |
| `php/`        | `adeploy/primelayout` | A program started for each report: the FFI extension is off on most web servers |

They all send and get the same bytes, described in
[`crates/primelayout-engine`](../crates/primelayout-engine/src/lib.rs), so
what a language adds is a page of code. What a request means, and the fonts,
are in `crates/primelayout-render`, which the HTTP API uses too.

```sh
node bindings/build.mjs    # the engine for this machine and the web, in bindings/native/
node bindings/pack.mjs     # the packages, in out/bindings/
node bindings/test.mjs     # installs them, and compares what they make
```

These need Rust, Node 22, Python 3.9, .NET 8, PHP 8.1 with Composer, and `zip`;
`pack.mjs` and `test.mjs` take the names of the languages to do, if not all. The
packages for every system come out of the *Bindings* workflow.

`test.mjs` asks for the same file, byte for byte, from every language. The
version is the one in `Cargo.toml`, repeated in each package: `pack.mjs` stops
when one is behind.

A library built on your own Linux runs on that version or newer, whatever the
name of the wheel says: the packages to hand out are those of the workflow.
