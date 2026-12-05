import { readFile } from 'node:fs/promises';
import { expect, test, vi } from 'vitest';
import type { FromWorklet, ToWorklet } from './messages';
import { Encoder } from './protocol';

type Processor = AudioWorkletProcessor & {
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
};

test('fills variable render quanta and clocks telemetry and Keep across engine blocks', async () => {
  const rate = 48_000;
  const messages: FromWorklet[] = [];
  let Processor: (new (options: AudioWorkletNodeOptions) => Processor) | undefined;
  vi.stubGlobal('sampleRate', rate);
  vi.stubGlobal('currentFrame', 0);
  vi.stubGlobal('AudioWorkletProcessor', class {
    port = {
      onmessage: (_event: { data: ToWorklet }) => {},
      postMessage: (message: FromWorklet) => messages.push(structuredClone(message)),
    };
  });
  vi.stubGlobal('registerProcessor', (_name: string, ctor: typeof Processor) => { Processor = ctor; });

  try {
    await import('./worklet');
    const Worklet = Processor;
    if (!Worklet) throw new Error('worklet did not register a processor');
    const bytes = await readFile(new URL('../public/confu_web.wasm', import.meta.url));
    const patch = new TextEncoder().encode(JSON.stringify({
      modules: [
        { slot: 0, type: 'confu.osc', params: { freq: 330 } },
        { slot: 1, type: 'confu.osc', params: { freq: 440 } },
        { slot: 2, type: 'confu.limiter' },
      ],
      cables: [
        { from: [0, 'out'], to: [2, 'l'] },
        { from: [1, 'out'], to: [2, 'r'] },
      ],
      output: [2, 'l', 'r'],
    }));

    function render(quanta: number[], drainBlocks = 0) {
      const processor = new Worklet({ processorOptions: { bytes } });
      const receive = (data: ToWorklet) => processor.port.onmessage!(new MessageEvent('message', { data }));
      receive({ type: 'load', id: 1, patch, live: false, taps: [], records: new Encoder().play().take() });
      const left: number[] = [];
      const right: number[] = [];
      for (const frames of quanta) {
        vi.stubGlobal('currentFrame', left.length);
        const l = new Float32Array(frames).fill(NaN);
        const r = new Float32Array(frames).fill(NaN);
        processor.process([], [[l, r]]);
        left.push(...l);
        right.push(...r);
      }
      let keep: Float32Array | undefined;
      const reply = {
        postMessage(samples: Float32Array) { keep = samples; },
        close() {},
      } as MessagePort;
      receive({ type: 'keep', samples: new Float32Array(2 * left.length), reply });
      const completedImmediately = keep !== undefined;
      for (let i = 0; i < drainBlocks; i++) {
        vi.stubGlobal('currentFrame', left.length + i * 128);
        processor.process([], [[new Float32Array(128), new Float32Array(128)]]);
      }
      return { left, right, keep, completedImmediately };
    }

    const reference = render([128, 128, 128, 128]);
    messages.length = 0;
    const actual = render([257, 15, 240]);
    expect(actual.left.every(Number.isFinite)).toBe(true);
    expect(actual.right.every(Number.isFinite)).toBe(true);
    expect(actual.left).not.toEqual(actual.right);
    expect(actual).toEqual(reference);
    expect(actual.keep).toHaveLength(2 * 512);

    const frames = messages.flatMap((message) => message.type === 'telemetry' ? [message.renderTime * rate] : []);
    expect(frames[0]).toBe(128);
    expect(frames).toEqual([...frames].sort((a, b) => a - b));
    expect(frames.every((frame) => frame <= 512)).toBe(true);

    const long = render(Array<number>(96).fill(128), 2);
    expect(long.completedImmediately).toBe(false);
    expect(long.keep).toHaveLength(2 * long.left.length);
    expect(Array.from(long.keep ?? [])).toEqual(long.left.flatMap((sample, i) => [sample, long.right[i]]));

    // A small ring wraps quickly and is overwritten as playback continues.
    vi.stubGlobal('sampleRate', 400);
    const wrapped = render(Array<number>(80).fill(128), 2);
    const expected = wrapped.left.flatMap((sample, i) => [sample, wrapped.right[i]]);
    expect(Array.from(wrapped.keep ?? [])).toEqual(expected.slice(-2 * 24 * 400));
  } finally {
    vi.unstubAllGlobals();
  }
});
