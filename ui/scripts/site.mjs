// The web site: all of `ui/site`, which is the page that presents the project,
// the guide, the privacy page, fonts and examples; and the designer, which is
// the studio's page told to run the engine itself and to speak English.
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';

const at = (path) => new URL(`../../${path}`, import.meta.url);
const site = at('ui/dist/site/');
rmSync(site, { recursive: true, force: true });
mkdirSync(site, { recursive: true });
cpSync(at('ui/site/'), site, { recursive: true });

// What only who publishes it knows. What is missing shows on the page, marked;
// `visits` may be missing, and then nobody counts them.
const { visits, ...known } = JSON.parse(readFileSync(at('ui/site.json'), 'utf8'));
const missing = Object.keys(known).filter((k) => !known[k]);
const escape = (s) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);
const counted = (page) => {
  if (!visits) return page;
  const data = Object.entries(visits).map(([k, v]) => ` data-${k}="${escape(v)}"`).join('');
  return page.replace('</head>', () => `<script defer src="visit.js"${data}></script>\n</head>`);
};

let html = readFileSync(at('crates/primelayout-studio/assets/designer.html'), 'utf8');
const swap = (what, by) => {
  if (!html.includes(what)) throw new Error(`the page changed: ${what} is not in it`);
  html = html.replace(what, () => by);
};
swap('<html lang="it">', '<html lang="en">');
swap('<meta name="engine" content="studio">', '<meta name="engine" content="web">\n<meta name="languages" content="en">\n'
  + '<meta name="description" content="Design printable reports from JSON data in your browser: groups, totals, charts, crosstabs, PDF and HTML export.">');
swap('img-src data:', "img-src 'self' data:");
if (visits) {
  swap("script-src 'sha256-", "script-src 'self' 'sha256-");
  swap("connect-src 'self'", `connect-src 'self' ${visits.umami}/api/send`);
}
writeFileSync(new URL('designer.html', site), counted(html));
cpSync(at('target/wasm32-unknown-unknown/release/primelayout_wasm.wasm'), new URL('engine.wasm', site));
cpSync(at('crates/primelayout-studio/assets/designer-licenses.txt'), new URL('licenses.txt', site));

for (const name of ['index.html', 'guide.html', 'privacy.html']) {
  const file = new URL(name, site);
  const page = readFileSync(file, 'utf8').replace(/\{\{(\w+)\}\}/g, (_, k) => {
    if (!(k in known)) throw new Error(`${name} asks for ${k}, which ui/site.json does not have`);
    return known[k] ? escape(known[k]) : `<mark>[${k}: to be filled in]</mark>`;
  });
  writeFileSync(file, counted(page));
}
console.log('ui/dist/site is built');
if (missing.length) console.warn(`NOT ready to publish: fill in ${missing.join(', ')} in ui/site.json`);
