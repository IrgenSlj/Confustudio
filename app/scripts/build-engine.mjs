// Builds the engine for WASM and exports module descriptors for the app:
//   public/confu_web.wasm   the engine the worklet runs
//   public/confu_doc_web.wasm  document core for the main thread
//   src/descriptors.json    params and ports, the source of every control
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../..', import.meta.url));
const run = (args) => execFileSync('cargo', args, { cwd: root, stdio: ['ignore', 'pipe', 'inherit'] });

run(['build', '-q', '-p', 'confu-web', '-p', 'confu-doc-web', '--target', 'wasm32-unknown-unknown', '--release']);
// public/ holds only generated files, so a fresh checkout lacks it.
mkdirSync('public', { recursive: true });
for (const name of ['confu_web', 'confu_doc_web']) {
  copyFileSync(`${root}target/wasm32-unknown-unknown/release/${name}.wasm`, `public/${name}.wasm`);
}
writeFileSync('src/descriptors.json', run(['run', '-q', '-p', 'confu-cli', '--', 'descriptors']));
console.log('engine: public/confu_web.wasm, public/confu_doc_web.wasm, src/descriptors.json');
