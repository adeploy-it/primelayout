# The designer's page

One Angular page with two homes: the studio and the desktop app, where the
engine answers over loopback HTTP, and a static web site, where it runs in the
page as WebAssembly. `src/app/engine.ts` is the only file that knows which.

The studio embeds the built page (`crates/primelayout-studio/assets/designer.html`),
which is kept in the repository so that `cargo build` needs no Node. **After a
change here, run `npm run build` and commit that file too.**

```sh
npm install        # once; Node 22.22 or newer
npm test           # the editing rules (src/app/ops.ts and its neighbours), no browser needed
npm run build      # rebuilds the page the studio embeds
```

## Languages

The designer speaks Italian and English. It starts in the browser's language,
the menu in the header changes it at once, and a cookie remembers the choice.
What the designer writes into a report (a new report, the word for a total, a
chart's title) comes in the same language; a report already written keeps its
own. The engine's messages are in English in every language.

A text is written in Italian where it is used, `t('Aperto {name}.', { name })`,
and `src/app/en.ts` has the English for each. To add a language, copy that file
to one with its code, translate the right-hand side, and list it in `LANGUAGES`
in `src/app/i18n.ts`. `npm test` fails for a text missing from a catalogue, or
one that nothing uses any more.

Call `t` when a text is shown, not in a constant the page works out once: it
would stay in the first language. The tests look for that too.

## The web site

```sh
rustup target add wasm32-unknown-unknown    # once
cargo build --release -p primelayout-wasm --target wasm32-unknown-unknown
npm run site       # everything to publish, in ui/dist/site
```

`dist/site` is plain files: any static host serves it. On Cloudflare Pages,
either upload the folder from the dashboard (*Workers & Pages → Create →
Pages → Upload assets*) or run

```sh
npx wrangler pages deploy dist/site --project-name primelayout --branch main
```

`_headers` in it is read by Cloudflare Pages; other hosts ignore it.

To try it locally, serve the folder over HTTP: opened as a file it cannot load
the engine. The studio does it, and is the way to work on the designer:

```sh
cargo run --release -p primelayout-studio -- --site ui/dist/site
# → http://127.0.0.1:8787
```

The designer is at `/designer`. After each `npm run site` its open page reloads by itself, when nobody is
typing or dragging, and goes on from where it was: the report with its unsaved
changes, undo, the selection, the tab. The server marks the page with its
version for this (`src/app/reload.ts`); a published site has no mark and never
asks.

What is only on the site is in `ui/site`: the page that presents the project
(`index.html`, `home.css` and the pictures in `home/`), the guide, the privacy
page, and the examples, in English, with the pictures the first window shows. The site
speaks English alone; the languages it offers are named in the page's head by
`scripts/site.mjs`, and without that name the page offers them all.

Before publishing, fill in `site.json` (who owns the site, their address and
VAT number, a contact, the date of the privacy page). What is empty shows
highlighted on the pages, and the build says so. `visits` is the
[Umami](https://umami.is) that counts the visits to `host`, through
`site/visit.js`: take it out of a copy of your own, or put yours.

A subreport is edited through a view of the template (`enter` and `leave` in
`src/app/ops.ts`): `Store.model` is what is open, `Store.root` all of it.

`site/fonts` has the Inter faces every report uses on the web, under the SIL
Open Font License (`site/fonts/LICENZA.txt`).
