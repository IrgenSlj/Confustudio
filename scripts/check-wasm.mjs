// Checks the engine's WASM build:
//   1. it has zero imports (no wasm-bindgen glue, no host functions), so it can
//      be instantiated inside an AudioWorkletGlobalScope;
//   2. given a stereo WAV rendered by the native CLI from a patch (default: the
//      one-oscillator tone), the WASM engine renders bit-identical samples.
//
// usage: node scripts/check-wasm.mjs <engine.wasm> [native.wav [patch.json [--prepared] [project.confu-project]]]

import { readFileSync } from 'node:fs';

const [wasmPath, wavPath, patchPath, mode, projectPath] = process.argv.slice(2);
if (!wasmPath) {
  console.error('usage: node scripts/check-wasm.mjs <engine.wasm> [native.wav [patch.json [--prepared] [project.confu-project]]]');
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

// The native render played `patchPath` from the start (or the default tone).
const TONE = '{"modules":[{"slot":0,"type":"confu.osc"}],"output":[0,"out"]}';
const patch = patchPath ? readFileSync(patchPath, 'utf8') : TONE;
const { sampleRate, channels, samples } = readFloatWav(readFileSync(wavPath));
if (channels !== 2) throw new Error(`expected a stereo WAV, got ${channels} channels`);
const frames = samples.length / 2;

const { exports: x } = new WebAssembly.Instance(module, {});
const block = 128;
const engine = x.confu_create(sampleRate, block);
const write = (bytes) => {
  const ptr = x.confu_buffer(engine, bytes.length);
  new Uint8Array(x.memory.buffer, ptr, bytes.length).set(bytes);
  return bytes.length;
};
const len = write(new TextEncoder().encode(patch));
const packed = mode === '--prepared' ? x.confu_compile_patch(engine, len) : undefined;
const loaded = packed === undefined ? x.confu_load_patch(engine, len) : packed ? x.confu_load_prepared(engine, packed) : 1;
if (loaded !== 0) {
  const msg = new Uint8Array(x.memory.buffer, x.confu_error_ptr(engine), x.confu_error_len(engine));
  throw new Error(`patch failed to load: ${new TextDecoder().decode(msg)}`);
}
if (projectPath) {
  const bundle = readFileSync(projectPath);
  if (bundle.toString('ascii', 0, 8) !== 'CFP-BND1') throw new Error('not a project bundle');
  const end = 12 + bundle.readUInt32LE(8);
  const { assets } = JSON.parse(bundle.toString('utf8', 12, end));
  let offset = end;
  for (const { hash, bytes } of assets) {
    const pcm = bundle.subarray(offset, offset + bytes);
    write(Buffer.concat([Buffer.from(hash, 'hex'), pcm.subarray(0, 16)]));
    if (x.confu_sample_begin(engine) !== 0) throw new Error('sample allocation failed');
    for (let at = 16; at < pcm.length; at += 32768) {
      if (x.confu_sample_append(engine, write(pcm.subarray(at, at + 32768))) !== 0) {
        throw new Error('sample page rejected');
      }
    }
    if (x.confu_sample_commit(engine) !== 0) throw new Error('sample commit failed');
    offset += bytes;
  }
}
// Control record: Play (type 3, empty payload).
if (x.confu_apply(engine, write(new Uint8Array([3, 0, 0, 0]))) !== 1) throw new Error('play failed');

const rendered = new Float32Array(samples.length);
for (let i = 0; i < frames; i += block) {
  const n = x.confu_process(engine, Math.min(block, frames - i));
  // Views are re-created each block: memory may have grown.
  const l = new Float32Array(x.memory.buffer, x.confu_output_ptr(engine, 0), n);
  const r = new Float32Array(x.memory.buffer, x.confu_output_ptr(engine, 1), n);
  for (let k = 0; k < n; k++) {
    rendered[2 * (i + k)] = l[k];
    rendered[2 * (i + k) + 1] = r[k];
  }
}
x.confu_destroy(engine);

const a = new Uint32Array(samples.buffer, samples.byteOffset, samples.length);
const b = new Uint32Array(rendered.buffer);
for (let i = 0; i < a.length; i++) {
  if (a[i] !== b[i]) {
    console.error(`FAIL: frame ${i >> 1} ch ${i & 1} differs: native ${samples[i]} vs wasm ${rendered[i]}`);
    process.exit(1);
  }
}
console.log(`ok: ${frames} stereo frames bit-identical between native and WASM`);

function readFloatWav(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (at) => String.fromCharCode(...bytes.subarray(at, at + 4));
  if (tag(0) !== 'RIFF' || tag(8) !== 'WAVE') throw new Error('not a WAV file');
  let rate = 0;
  let channels = 0;
  for (let pos = 12; pos + 8 <= bytes.length; ) {
    const size = view.getUint32(pos + 4, true);
    if (tag(pos) === 'fmt ') {
      channels = view.getUint16(pos + 10, true);
      rate = view.getUint32(pos + 12, true);
    }
    if (tag(pos) === 'data') {
      // Copy so the Float32Array is 4-byte aligned regardless of file layout.
      const data = new Uint8Array(bytes.subarray(pos + 8, pos + 8 + size));
      return { sampleRate: rate, channels, samples: new Float32Array(data.buffer) };
    }
    pos += 8 + size + (size & 1);
  }
  throw new Error('no data chunk');
}
