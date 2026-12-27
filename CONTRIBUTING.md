# Contributing

Bug reports and ideas are welcome as issues. For a change bigger than a fix,
open an issue before writing it.

## Before the first pull request

PrimeLayout is published under the AGPL and also sold under a commercial
licence ([LICENSING.md](LICENSING.md)). For that, its owner must be able to
license every line both ways, so a contribution is accepted only with the
[contributor licence agreement](CLA.md). You keep the copyright on what you
write. To agree, tick the box in the pull request.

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
