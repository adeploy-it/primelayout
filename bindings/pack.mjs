// The packages, ready to install, into out/bindings/: for every system in
// bindings/native/. Needs npm, Python 3, .NET 8 and zip.
//
//   node bindings/pack.mjs [javascript] [python] [dotnet] [php]
import { execFileSync } from 'node:child_process';
import { chmodSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { here, root, systems } from './systems.mjs';

const out = join(root, 'out/bindings');
const stage = join(out, 'stage');
rmSync(out, { recursive: true, force: true });
mkdirSync(stage, { recursive: true });

const version = readFileSync(join(root, 'Cargo.toml'), 'utf8').match(/^version = "(.+)"/m)[1];
const ready = Object.entries(systems).filter(([name]) => existsSync(join(here, 'native', name)));
const run = (program, args, cwd) => execFileSync(program, args, { cwd, stdio: 'inherit', shell: process.platform === 'win32' });

const notice = [
  'PrimeLayout comes under the GNU AGPL, version 3, or under a commercial licence:',
  'https://github.com/adeploy-it/primelayout/blob/main/LICENSING.md',
  '',
  'This package contains the crates and the typeface below.',
  '',
  readFileSync(join(root, 'THIRD-PARTY.txt'), 'utf8'),
  '-'.repeat(80),
  'The Inter typeface',
  '',
  readFileSync(join(root, 'ui/site/fonts/LICENSE.txt'), 'utf8'),
].join('\n');

/** A copy of the package, with what all of them carry. */
function copy(language, manifest, name = language) {
  const to = join(stage, name);
  // Not what trying things out leaves behind.
  const source = (path) => !/[\\/](test|test\.\w+|bin|obj|build|vendor|node_modules|__pycache__|.*\.egg-info)$/.test(path);
  cpSync(join(here, language), to, { recursive: true, filter: source });
  cpSync(join(root, 'LICENSE'), join(to, 'LICENSE'));
  writeFileSync(join(to, 'NOTICE.txt'), notice);
  if (manifest && !readFileSync(join(to, manifest), 'utf8').includes(version)) {
    throw new Error(`${language}/${manifest} is not at version ${version}`);
  }
  return to;
}

const packages = {
  javascript() {
    const at = copy('javascript', 'package.json');
    cpSync(join(here, 'native/primelayout.wasm'), join(at, 'primelayout.wasm'));
    run('npm', ['pack', '--silent', '--pack-destination', out], at);
  },
  python() {
    for (const [name, { library, wheel }] of ready) {
      const at = copy('python', 'pyproject.toml', `python-${name}`);
      cpSync(join(here, 'native', name, library.file), join(at, 'src/primelayout', library.file));
      run('python3', ['-m', 'pip', 'wheel', '--quiet', '--no-deps', '--wheel-dir', out,
        `--config-settings=--build-option=--plat-name=${wheel}`, '.'], at);
    }
  },
  dotnet() {
    const at = copy('dotnet', 'PrimeLayout.csproj');
    for (const [name, { library }] of ready) {
      cpSync(join(here, 'native', name, library.file), join(at, 'runtimes', name, 'native', library.file));
    }
    run('dotnet', ['pack', '--nologo', '-v', 'quiet', '-o', out], at);
  },
  php() {
    const at = copy('php');
    for (const [name, { program }] of ready) {
      const to = join(at, 'engine', name, program.file);
      cpSync(join(here, 'native', name, program.file), to);
      chmodSync(to, 0o755);
    }
    const manifest = join(at, 'composer.json');
    writeFileSync(manifest, JSON.stringify({ ...JSON.parse(readFileSync(manifest, 'utf8')), version }, null, 2));
    run('zip', ['-qr', join(out, `primelayout-php-${version}.zip`), '.'], at);
  },
};

if (!ready.length) throw new Error('nothing in bindings/native: run build.mjs first');
const wanted = process.argv.slice(2);
for (const name of wanted.length ? wanted : Object.keys(packages)) packages[name]();
rmSync(stage, { recursive: true, force: true });
console.log(`out/bindings: ${version}, for ${ready.map(([name]) => name).join(', ')}`);
