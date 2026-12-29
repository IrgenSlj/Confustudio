// The host on the real engine, over a stand-in for Web Audio, for the tests
// that run it.

import { Audio } from '../host.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';
import { input, served, worklet } from './site.js';

globalThis.AudioWorkletNode = FakeAudioWorkletNode;
export const wasm = new Uint8Array(served('confu_web.wasm')).buffer;
export const module = new WebAssembly.Module(wasm);
export const patch = input('patch.json').toString('utf8');

export async function start(t, options = {}) {
  const context = new FakeAudioContext(options);
  await context.audioWorklet.addModule(worklet);
  const audio = new Audio(context, wasm, module, () => patch, context.devices);
  await audio.boot();
  t.after(() => audio.close());
  return { context, audio };
}

/** Renders `seconds` in steps of about one status report, letting the
 * messages between the threads through after each. */
export async function run(context, seconds) {
  const step = Math.ceil(context.sampleRate / 30 / context.renderQuantumSize);
  const quanta = Math.round((seconds * context.sampleRate) / context.renderQuantumSize);
  for (let done = 0; done < quanta; done += step) {
    context.render(Math.min(step, quanta - done));
    await settle();
  }
}

/** Renders a quantum at a time until `promise` settles, as the device
 * would. */
export async function until(context, promise) {
  let settled = false;
  const result = promise.finally(() => (settled = true));
  // Handled here, so a rejection is the caller's to see, not an unhandled one.
  result.catch(() => {});
  for (let i = 0; i < 4000 && !settled; i++) {
    context.render(1);
    await settle();
  }
  return result;
}

/** Makes the processor's next block trap, as a fault in the engine would. */
export function trap(audio) {
  const processor = audio.node.processor;
  processor.x = {
    ...processor.x,
    confu_process() {
      throw new Error('a trap');
    },
  };
}

export const rebuilt = (audio) => new Promise((resolve) => (audio.onrebuild = resolve));
