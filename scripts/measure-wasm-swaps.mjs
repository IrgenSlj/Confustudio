// Measures live graph replacement, including parse, construction and
// reclamation in one call. The render immediately after each swap is timed
// separately. Run on a compiled stereo GB-1 stress patch.
import { readFileSync } from 'node:fs';
import { performance } from 'node:perf_hooks';

const [wasmPath, patchPath] = process.argv.slice(2);
if (!wasmPath || !patchPath) {
  console.error('usage: node scripts/measure-wasm-swaps.mjs ENGINE.wasm PATCH.json');
  process.exit(2);
}

const module = new WebAssembly.Module(readFileSync(wasmPath));
const bytes = readFileSync(patchPath);
const base = JSON.parse(bytes);
const [output, left, right] = base.output;
const input = base.cables.filter(({ to }) => to[0] === output);
if (input.length !== 2 || !input.some(({ to }) => to[1] === left) || !input.some(({ to }) => to[1] === right)) {
  throw new Error('Expected the two stereo inputs of the final limiter');
}
const carry = base.modules.map(({ slot }) => [slot, slot]);
const insert = 1 + Math.max(...base.modules.map(({ slot }) => slot));
const routing = { ...base, carry };
const reverb = {
  ...routing,
  modules: [...base.modules, { slot: insert, type: 'confu.reverb', params: { size: 1, decay: 12 } }],
  cables: base.cables.map((cable) => cable.to[0] === output ? { ...cable, to: [insert, cable.to[1]] } : cable),
};
reverb.cables.push({ from: [insert, left], to: [output, left] }, { from: [insert, right], to: [output, right] });

const rate = 48_000;
const block = 128;
const swaps = 160;

function percentile(values, at) {
  values.sort((a, b) => a - b);
  return Number(values[Math.ceil(values.length * at) - 1].toFixed(3));
}

function measure(phase, patches) {
  const { exports: x } = new WebAssembly.Instance(module, {});
  const engine = x.confu_create(rate, block);
  let memory = x.memory.buffer.byteLength;
  let growth = 0;
  const swap = [];
  const render = [];
  const combined = [];
  const put = (source) => {
    const ptr = x.confu_buffer(engine, source.length);
    new Uint8Array(x.memory.buffer, ptr, source.length).set(source);
    return source.length;
  };
  const load = (source) => {
    if (x.confu_load_patch(engine, put(source)) !== 0) {
      const error = new Uint8Array(x.memory.buffer, x.confu_error_ptr(engine), x.confu_error_len(engine));
      throw new Error(new TextDecoder().decode(error));
    }
  };

  try {
    load(bytes);
    memory = x.memory.buffer.byteLength;
    x.confu_apply(engine, put(Uint8Array.of(3, 0, 0, 0)));
    for (let i = 0; i < 128; i++) x.confu_process(engine, block);
    for (let i = 0; i < swaps; i++) {
      const before = x.confu_position(engine);
      const start = performance.now();
      load(patches[i % patches.length]);
      const loaded = performance.now();
      if (x.confu_position(engine) !== before || x.confu_playing(engine) !== 1) {
        throw new Error('live swap changed the transport');
      }
      const renderStart = performance.now();
      x.confu_process(engine, block);
      const renderMs = performance.now() - renderStart;
      const swapMs = loaded - start;
      swap.push(swapMs);
      render.push(renderMs);
      combined.push(swapMs + renderMs);
      for (let j = 0; j < 3; j++) x.confu_process(engine, block);
      if (x.memory.buffer.byteLength !== memory) {
        memory = x.memory.buffer.byteLength;
        growth++;
      }
    }
    return {
      phase, swaps, swapP95Ms: percentile(swap, .95), swapMaxMs: percentile(swap, 1),
      nextBlockP95Ms: percentile(render, .95), combinedP95Ms: percentile(combined, .95), growth,
    };
  } finally {
    x.confu_destroy(engine);
  }
}

const encode = (patch) => Buffer.from(JSON.stringify(patch));
console.log(JSON.stringify(measure('carry only', [encode(routing)])));
console.log(JSON.stringify(measure('insert and remove a long reverb', [encode(reverb), encode(routing)])));
