// One file out of the build: the studio embeds the page in its binary, so
// that `cargo build` needs neither Node nor files beside the executable.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';

const dir = new URL('../dist/browser/', import.meta.url);
const read = (name) => readFileSync(new URL(name, dir), 'utf8');

let html = read('index.html');
const swap = (what, by) => {
  if (!what.test(html)) throw new Error(`the build changed: ${what} is not in index.html`);
  html = html.replace(what, () => by);
};
swap(/<link rel="stylesheet"[^>]*>/, `<style>${read('styles.css')}</style>`);
const script = read('main.js').replace(/<\/script/gi, '<\\/script');
swap(/<script src="main\.js"[^>]*><\/script>/, `<script type="module">${script}</script>`);

// The page draws whatever a template and its data say; should an escape ever
// be missing, the only script that runs is still this one.
const hash = createHash('sha256').update(script).digest('base64');
const policy = [
  "default-src 'none'", `script-src 'sha256-${hash}' 'wasm-unsafe-eval'`, "style-src 'unsafe-inline'",
  "connect-src 'self'", 'font-src data:', 'img-src data:', "base-uri 'none'", "form-action 'none'",
].join('; ');
swap(/<meta charset="utf-8">/, `<meta charset="utf-8">\n<meta http-equiv="Content-Security-Policy" content="${policy}">`);
if (/<(?:script|link)[^>]+(?:src|href)="(?!data:)/.test(html)) throw new Error('something is still in a file of its own');

const assets = new URL('../../crates/primelayout-studio/assets/', import.meta.url);
writeFileSync(new URL('designer.html', assets), html);
// The page goes out with the engine, in the studio and on the web: so do the
// licences of both.
writeFileSync(new URL('designer-licenses.txt', assets), readFileSync(new URL('../3rdpartylicenses.txt', dir), 'utf8')
  + '\n' + readFileSync(new URL('../../THIRD-PARTY.txt', import.meta.url), 'utf8'));
console.log(`designer.html: ${(html.length / 1024).toFixed(0)} KB`);
