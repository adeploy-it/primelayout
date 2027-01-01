// Installs the packages of out/bindings/ as anyone would, each in a folder of
// its own, and runs its test there. Then the reports must be the same bytes
// in every language.
//
//   node bindings/test.mjs [javascript] [python] [dotnet] [php]
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { here, root } from './systems.mjs';

const packages = join(root, 'out/bindings');
const work = join(root, 'out/bindings-test');
rmSync(work, { recursive: true, force: true });

const windows = process.platform === 'win32';
const find = (end) => join(packages, readdirSync(packages).find((f) => f.endsWith(end)) ?? `no ${end}`);

const languages = {
  javascript(at, run) {
    writeFileSync(join(at, 'package.json'), '{ "private": true, "type": "module" }');
    run('npm', ['install', '--silent', '--no-audit', '--no-fund', find('.tgz'), 'typescript@5', '@types/node@22']);
    for (const file of ['test.mjs', 'test.types.ts']) cpSync(join(here, 'javascript', file), join(at, file));
    run('npx', ['tsc', '--noEmit', '--strict', '--module', 'nodenext', '--target', 'es2022', 'test.types.ts']);
    run('node', ['test.mjs', root, at]);
  },
  python(at, run) {
    run(windows ? 'python' : 'python3', ['-m', 'venv', 'venv']);
    const python = join(at, windows ? 'venv/Scripts/python.exe' : 'venv/bin/python');
    run(python, ['-m', 'pip', 'install', '--quiet', '--no-index', '--find-links', packages, 'primelayout']);
    run(python, [join(here, 'python/test.py'), root, at]);
  },
  dotnet(at, run) {
    cpSync(join(here, 'dotnet/test'), at, { recursive: true });
    // Its own cache: the version is the same after every change.
    run('dotnet', ['restore', '--source', packages, '--packages', join(at, 'packages')]);
    run('dotnet', ['run', '--no-restore', '--', root, at]);
  },
  php(at, run) {
    writeFileSync(join(at, 'composer.json'), JSON.stringify({
      repositories: [{ type: 'artifact', url: packages }, { packagist: false }],
      require: { 'adeploy/primelayout': '*' },
    }));
    run('composer', ['install', '--quiet', '--no-interaction', '--no-cache']);
    run('php', [join(here, 'php/test.php'), root, at]);
  },
};

const wanted = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(languages);
for (const name of wanted) {
  const at = join(work, name);
  mkdirSync(join(at, 'reports'), { recursive: true });
  languages[name](at, (program, args) => {
    // npm, npx and composer are scripts there.
    const shell = windows && ['npm', 'npx', 'composer'].includes(program);
    execFileSync(program, args, { cwd: at, stdio: 'inherit', shell });
  });
  console.log(`${name}: ok`);
}

const reports = (name) => join(work, name, 'reports');
const [first, ...others] = wanted;
const made = readdirSync(reports(first)).sort();
if (made.length < 12) throw new Error(`only ${made.length} reports`);
for (const other of others) {
  for (const file of made) {
    const same = readFileSync(join(reports(first), file)).equals(readFileSync(join(reports(other), file)));
    if (!same) throw new Error(`${file} is not the same from ${first} and from ${other}`);
  }
}
console.log(`${made.length} reports, the same bytes from ${wanted.join(', ')}`);
