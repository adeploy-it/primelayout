// The licences of the crates inside our binaries, in one file to hand on with
// them. Stops at a licence that does not go with the AGPL and with a
// commercial licence both. After a change of dependencies:
//
//   node scripts/third-party.mjs
//
// The desktop app has many more, and its own file, to add to an installer:
//
//   node scripts/third-party.mjs primelayout-desktop out/third-party-desktop.txt
import { execFileSync } from 'node:child_process';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const [only, out = 'THIRD-PARTY.txt'] = process.argv.slice(2);
const ours = only ? [only] : ['primelayout-cli', 'primelayout-studio', 'primelayout-api', 'primelayout-wasm', 'primelayout-engine'];

// Permissive, all of them. MPL-2.0 asks only that its own files stay open.
const FINE = new Set([
  '0BSD', 'Apache-2.0', 'Apache-2.0 WITH LLVM-exception', 'BSD-2-Clause', 'BSD-3-Clause', 'BSL-1.0',
  'CC0-1.0', 'ISC', 'MIT', 'MIT-0', 'MPL-2.0', 'Unicode-3.0', 'Unlicense', 'Zlib',
]);
const fine = (spdx) => spdx.replace(/[()]/g, '').split(' AND ')
  .every((part) => part.split(/ OR |\s*\/\s*/).some((one) => FINE.has(one.trim())));

const meta = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked'],
  { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 }));
const packages = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));

const seen = new Set();
const todo = meta.packages.filter((p) => !p.source && ours.includes(p.name)).map((p) => p.id);
if (todo.length !== ours.length) throw new Error(`not in this workspace: ${ours.join(', ')}`);
while (todo.length) {
  const id = todo.pop();
  if (seen.has(id)) continue;
  seen.add(id);
  for (const dep of nodes.get(id).deps) {
    if (dep.dep_kinds.some((k) => k.kind === null)) todo.push(dep.pkg);
  }
}

const byName = (a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.version < b.version ? -1 : 1);
const crates = [...seen].map((id) => packages.get(id)).filter((p) => p.source).sort(byName);
const refused = crates.filter((p) => !p.license || !fine(p.license));
if (refused.length) {
  throw new Error(`look at these licences first: ${refused.map((p) => `${p.name} (${p.license})`).join(', ')}`);
}

// Most crates carry the same few texts: each is printed once.
const texts = new Map();
const bare = [];
for (const p of crates) {
  const dir = dirname(p.manifest_path);
  const files = readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[cs]e|copying|notice|copyright|unlicense)/i.test(f.name)).map((f) => f.name).sort();
  if (!files.length) bare.push(p);
  for (const file of files) {
    const text = readFileSync(join(dir, file), 'utf8').replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '').trim();
    texts.set(text, [...(texts.get(text) ?? []), `${p.name} ${p.version}`]);
  }
}

const line = '-'.repeat(80);
const file = [
  `Rust crates in ${ours.join(', ')}.\nWritten by scripts/third-party.mjs: do not edit.`,
  crates.map((p) => `${p.name} ${p.version}: ${p.license}\n  ${p.repository ?? `https://crates.io/crates/${p.name}`}`).join('\n'),
  ...(bare.length ? [`Without a licence file of their own, used under the text of the same name below:\n${bare
    .map((p) => `  ${p.name} ${p.version}: ${p.license}${p.authors.length ? `, by ${p.authors.map((a) => a.replace(/ <.*/, '')).join(', ')}` : ''}`).join('\n')}`] : []),
  ...[...texts].map(([text, who]) => `${line}\n${[...new Set(who)].join(', ')}\n\n${text}`),
].join('\n\n') + '\n';
const to = resolve(root, out);
mkdirSync(dirname(to), { recursive: true });
writeFileSync(to, file);
console.log(`${out}: ${crates.length} crates, ${texts.size} texts, ${(file.length / 1024).toFixed(0)} KB`);
if (bare.length) console.warn(`without a licence file of their own: ${bare.map((p) => `${p.name} (${p.license})`).join(', ')}`);
