// The engine compiled for the machine this runs on, and for the web, into
// bindings/native/. `pack.mjs` makes the packages out of what it finds there.
//
//   node bindings/build.mjs            this machine and the web
//   node bindings/build.mjs osx-x64    one system, or `web`
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { here, root, systems } from './systems.mjs';

const WEB = 'wasm32-unknown-unknown';
const own = `${{ win32: 'win', darwin: 'osx' }[process.platform] ?? 'linux'}-${process.arch}`;
const wanted = process.argv.length > 2 ? process.argv.slice(2) : [own, 'web'];

const copies = []; // [target, file, where it goes]
for (const name of wanted) {
  if (name === 'web') {
    copies.push([WEB, 'primelayout_engine.wasm', 'primelayout.wasm']);
    continue;
  }
  const system = systems[name];
  if (!system) throw new Error(`no ${name}: there are web, ${Object.keys(systems).join(', ')}`);
  copies.push([system.library.target, system.library.file, join(name, system.library.file)]);
  copies.push([system.program.target, system.program.file, join(name, system.program.file)]);
}

const targets = [...new Set(copies.map(([target]) => target))];
execFileSync('rustup', ['target', 'add', ...targets], { stdio: 'inherit' });
execFileSync('cargo', ['build', '--locked', '--profile', 'bindings', '-p', 'primelayout-engine',
  ...targets.flatMap((t) => ['--target', t])], { cwd: root, stdio: 'inherit' });

for (const [target, file, to] of copies) {
  const out = join(here, 'native', to);
  mkdirSync(dirname(out), { recursive: true });
  copyFileSync(join(root, 'target', target, 'bindings', file), out);
  console.log(`bindings/native/${to}`);
}
