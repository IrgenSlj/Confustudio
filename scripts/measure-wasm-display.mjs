// Isolates Rust-side metering and analyzers in a compiled project.
// Usage: node scripts/measure-wasm-display.mjs ENGINE.wasm PATCH.json
import { readFileSync } from 'node:fs';
import { performance } from 'node:perf_hooks';

const [enginePath, patchPath] = process.argv.slice(2);
if (!enginePath || !patchPath) {
  console.error('usage: node scripts/measure-wasm-display.mjs ENGINE.wasm PATCH.json');
  process.exit(2);
}

const module = new WebAssembly.Module(readFileSync(enginePath));
const patchBytes = readFileSync(patchPath);
const patch = JSON.parse(patchBytes);
const master = patch.modules.find(({ type }) => type === 'confu.limiter');
const meters = patch.modules.filter(({ type }) => [
  'confu.limiter', 'confu.echo', 'confu.distortion', 'confu.overdrive', 'confu.saturator', 'confu.fuzz', 'confu.delay', 'confu.reverb',
].includes(type));
const equalizers = patch.modules.filter(({ type, bypass }) => type === 'confu.eq' && !bypass);
const block = 128;
const rate = 48_000;

function measure(analyzers) {
  const { exports: x } = new WebAssembly.Instance(module, {});
  const engine = x.confu_create(rate, block);
  const write = (bytes) => {
    const ptr = x.confu_buffer(engine, bytes.length);
    new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
    return bytes.length;
  };
  try {
    if (x.confu_load_patch(engine, write(patchBytes)) !== 0) throw new Error('patch load failed');
    const taps = [...meters, ...analyzers];
    if (taps.length > 32) throw new Error('fixture exceeds the 32 signal taps');
    taps.forEach((tap, i) => {
      const flags = tap === master ? 2 : analyzers.includes(tap) ? 8 : 0;
      x.confu_display_tap(engine, i, tap.slot, tap.slot, flags);
    });
    if (x.confu_apply(engine, write([3, 0, 0, 0])) !== 1) throw new Error('transport did not start');
    for (let i = 0; i < 256; i++) x.confu_process(engine, block);
    const display = [];
    const all = [];
    const start = performance.now();
    for (let i = 0; i < 3000; i++) {
      const before = performance.now();
      x.confu_process(engine, block);
      const cost = performance.now() - before;
      all.push(cost);
      if (x.confu_display_due(engine)) display.push(cost);
    }
    const elapsed = performance.now() - start;
    display.sort((a, b) => a - b);
    all.sort((a, b) => a - b);
    return {
      analyzers: analyzers.length,
      blocks: 3000,
      renderMs: +elapsed.toFixed(1),
      allBlocksP95Ms: +all[Math.ceil(all.length * 0.95) - 1].toFixed(3),
      allBlocksP99Ms: +all[Math.ceil(all.length * 0.99) - 1].toFixed(3),
      displayBlockP95Ms: +display[Math.ceil(display.length * 0.95) - 1].toFixed(3),
    };
  } finally {
    x.confu_destroy(engine);
  }
}

for (const analyzers of [equalizers, equalizers.slice(0, 1), []]) console.log(JSON.stringify(measure(analyzers)));
