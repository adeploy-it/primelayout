// The systems the packages run on, by the names .NET gives them.
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const here = fileURLToPath(new URL('.', import.meta.url));
export const root = join(here, '..');

const system = (library, program, target, wheel, programTarget = target) => ({
  library: { file: library, target },
  program: { file: program, target: programTarget },
  /** What pip calls it. */
  wheel,
});
const linux = (cpu) => system('libprimelayout_engine.so', 'primelayout-render',
  `${cpu}-unknown-linux-gnu`, `manylinux_2_28_${cpu}`,
  // Without a C library of the system's: it runs on any Linux.
  `${cpu}-unknown-linux-musl`);
const mac = (target, wheel) => system('libprimelayout_engine.dylib', 'primelayout-render', target, wheel);

export const systems = {
  'linux-x64': linux('x86_64'),
  'linux-arm64': linux('aarch64'),
  'win-x64': system('primelayout_engine.dll', 'primelayout-render.exe', 'x86_64-pc-windows-msvc', 'win_amd64'),
  'osx-x64': mac('x86_64-apple-darwin', 'macosx_10_12_x86_64'),
  'osx-arm64': mac('aarch64-apple-darwin', 'macosx_11_0_arm64'),
};
