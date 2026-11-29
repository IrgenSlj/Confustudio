// Checks the engine's WASM build:
//   1. it has zero imports (no wasm-bindgen glue, no host functions), so it can
//      be instantiated inside an AudioWorkletGlobalScope;
//   2. given a WAV rendered by the native CLI at default params, the WASM
//      engine renders bit-identical samples.
//
// usage: node scripts/check-wasm.mjs <engine.wasm> [native.wav]

import { readFileSync } from 'node:fs';

const [wasmPath, wavPath] = process.argv.slice(2);
if (!wasmPath) {
  console.error('usage: node scripts/check-wasm.mjs <engine.wasm> [native.wav]');
  process.exit(2);
}

const module = new WebAssembly.Module(readFileSync(wasmPath));
const imports = WebAssembly.Module.imports(module);
if (imports.length > 0) {
  console.error('FAIL: the engine WASM has imports:', imports);
  process.exit(1);
}
const exportNames = WebAssembly.Module.exports(module).map((e) => e.name);
console.log(`ok: zero imports; exports ${exportNames.join(', ')}`);

if (!wavPath) process.exit(0);

const { sampleRate, samples } = readFloatWav(readFileSync(wavPath));
const { exports } = new WebAssembly.Instance(module, {});
const block = 128;
const engine = exports.confu_create(sampleRate, block);
exports.confu_reset(engine);

const rendered = new Float32Array(samples.length);
for (let i = 0; i < samples.length; i += block) {
  const n = exports.confu_process(engine, Math.min(block, samples.length - i));
  rendered.set(new Float32Array(exports.memory.buffer, exports.confu_output_ptr(engine), n), i);
}
exports.confu_destroy(engine);

const a = new Uint32Array(samples.buffer, samples.byteOffset, samples.length);
const b = new Uint32Array(rendered.buffer);
for (let i = 0; i < a.length; i++) {
  if (a[i] !== b[i]) {
    console.error(`FAIL: sample ${i} differs: native ${samples[i]} vs wasm ${rendered[i]}`);
    process.exit(1);
  }
}
console.log(`ok: ${samples.length} samples bit-identical between native and WASM`);

function readFloatWav(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (at) => String.fromCharCode(...bytes.subarray(at, at + 4));
  if (tag(0) !== 'RIFF' || tag(8) !== 'WAVE') throw new Error('not a WAV file');
  let rate = 0;
  for (let pos = 12; pos + 8 <= bytes.length; ) {
    const size = view.getUint32(pos + 4, true);
    if (tag(pos) === 'fmt ') rate = view.getUint32(pos + 12, true);
    if (tag(pos) === 'data') {
      // Copy so the Float32Array is 4-byte aligned regardless of file layout.
      const data = new Uint8Array(bytes.subarray(pos + 8, pos + 8 + size));
      return { sampleRate: rate, samples: new Float32Array(data.buffer) };
    }
    pos += 8 + size + (size & 1);
  }
  throw new Error('no data chunk');
}
