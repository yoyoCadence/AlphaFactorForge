// Formats the Rust code, apart from the files that src-tauri/rustfmt-exempt.txt
// lists. `cargo fmt` has no such list in stable Rust and would change them too.
//   npm run format:rust         format
//   npm run format:rust:check   change nothing; fail when a file is not formatted,
//                               or is listed although it is
import { spawnSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..', 'src-tauri');
const exempt = readFileSync(join(root, 'rustfmt-exempt.txt'), 'utf8')
  .split(/\r?\n/)
  .filter((line) => line && !line.startsWith('#'));

function cargoFmt(...options) {
  const run = spawnSync('cargo', ['fmt', '--all', ...options], { cwd: root, encoding: 'utf8' });
  if (run.error) throw run.error;
  if (run.stderr) console.error(run.stderr);
  return run;
}

if (process.argv.includes('--check')) {
  const { stdout, stderr } = cargoFmt('--', '--check', '-l');
  if (stderr) process.exit(1);
  const unformatted = new Set(
    stdout
      .split(/\r?\n/)
      .filter(Boolean)
      .map((path) => path.replaceAll('\\', '/').split('/src-tauri/').at(-1)),
  );
  for (const path of unformatted) {
    if (exempt.includes(path)) continue;
    console.error(`${path} is not formatted. Run: npm run format:rust`);
    process.exitCode = 1;
  }
  for (const path of exempt) {
    if (unformatted.has(path)) continue;
    console.error(`${path} is formatted or gone. Undo that if a test compares its text; otherwise take it off rustfmt-exempt.txt.`);
    process.exitCode = 1;
  }
} else {
  const before = exempt.map((path) => [join(root, path), readFileSync(join(root, path))]);
  try {
    process.exitCode = cargoFmt().status ?? 1;
  } finally {
    for (const [path, content] of before) {
      if (!readFileSync(path).equals(content)) writeFileSync(path, content);
    }
  }
}
