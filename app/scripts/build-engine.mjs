// Builds the engine for WASM and exports module descriptors for the app:
//   public/confu_web.wasm   the engine the worklet runs
//   src/descriptors.json    params and ports, the source of every control
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';

const root = new URL('../..', import.meta.url).pathname;
const run = (args) => execFileSync('cargo', args, { cwd: root, stdio: ['ignore', 'pipe', 'inherit'] });

run(['build', '-q', '-p', 'confu-web', '--target', 'wasm32-unknown-unknown', '--release']);
// public/ holds only generated files, so a fresh checkout lacks it.
mkdirSync('public', { recursive: true });
copyFileSync(`${root}target/wasm32-unknown-unknown/release/confu_web.wasm`, 'public/confu_web.wasm');
writeFileSync('src/descriptors.json', run(['run', '-q', '-p', 'confu-cli', '--', 'descriptors']));
console.log('engine: public/confu_web.wasm, src/descriptors.json');
