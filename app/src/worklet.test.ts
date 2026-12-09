import { readFile } from 'node:fs/promises';
import { expect, test, vi } from 'vitest';
import type { FromWorklet, Telemetry, TelemetryPacket, ToWorklet } from './messages';
import type { TakeMessage } from './take';
import { unpackTelemetry } from './telemetry-packet';
import { Encoder } from './protocol';

type Processor = AudioWorkletProcessor & {
  process(inputs: Float32Array[][], outputs: Float32Array[][]): boolean;
};

/** A take port that returns every chunk at once, as the page does. */
function takePort(chunkFrames = 100) {
  const samples: number[] = [];
  const messages: TakeMessage[] = [];
  const port = {
    onmessage: null as ((event: MessageEvent) => void) | null,
    postMessage(m: TakeMessage) {
      messages.push(m);
      if (m.type === 'chunk') {
        samples.push(...m.samples.subarray(0, 2 * m.frames));
        port.onmessage?.({ data: m.samples } as MessageEvent);
      }
    },
    close() {},
  };
  const buffers = [0, 1].map(() => new Float32Array(2 * chunkFrames));
  return { port: port as unknown as MessagePort, buffers, samples, messages };
}

async function harness(recycle = true) {
  const rate = 48_000;
  const messages: (Exclude<FromWorklet, TelemetryPacket> | ({ type: 'telemetry' } & Telemetry))[] = [];
  const packets: TelemetryPacket[] = [];
  let Processor: (new (options: AudioWorkletNodeOptions) => Processor) | undefined;
  vi.stubGlobal('sampleRate', rate);
  vi.stubGlobal('currentFrame', 0);
  vi.stubGlobal('AudioWorkletProcessor', class {
    port = {
      onmessage: (_event: { data: ToWorklet }) => {},
      postMessage: (message: FromWorklet, transfer: ArrayBuffer[] = []) => {
        const m = structuredClone(message, { transfer });
        if (m.type === 'telemetry') {
          messages.push({ type: 'telemetry', ...unpackTelemetry(m) });
          if (recycle) this.port.onmessage({ data: { type: 'recycleTelemetry', buffer: m.buffer } });
          else packets.push(m);
        } else messages.push(m);
      },
    };
  });
  vi.stubGlobal('registerProcessor', (_name: string, ctor: typeof Processor) => { Processor = ctor; });
  vi.resetModules();
  await import('./worklet');
  const Worklet = Processor;
  if (!Worklet) throw new Error('worklet did not register a processor');
  const bytes = await readFile(new URL('./wasm/confu_web.wasm', import.meta.url));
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
  function create() {
    const processor = new Worklet({ processorOptions: { bytes } });
    const receive = (data: ToWorklet) => processor.port.onmessage!(new MessageEvent('message', { data }));
    return { processor, receive };
  }
  return { rate, messages, packets, patch, create };
}

test('fills variable render quanta and clocks telemetry and a Keep take across engine blocks', async () => {
  try {
    const { rate, messages, patch, create } = await harness();
    function render(quanta: number[], bars = 1) {
      const { processor, receive } = create();
      receive({ type: 'load', id: 1, patch, live: false, taps: [], records: new Encoder().play().take() });
      const take = takePort();
      receive({ type: 'take', bars, buffers: take.buffers, reply: take.port });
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
      return { left, right, keep: take.samples, messages: take.messages };
    }

    const reference = render([128, 128, 128, 128]);
    messages.length = 0;
    const actual = render([257, 15, 240]);
    expect(actual.left.every(Number.isFinite)).toBe(true);
    expect(actual.right.every(Number.isFinite)).toBe(true);
    expect(actual.left).not.toEqual(actual.right);
    expect(actual).toEqual(reference);
    // Starts on the first bar line; whole chunks go out while it runs.
    expect(actual.keep).toEqual(actual.left.slice(0, 500).flatMap((sample, i) => [sample, actual.right[i]]));

    const frames = messages.flatMap((message) => message.type === 'telemetry' ? [message.renderTime * rate] : []);
    expect(frames[0]).toBe(128);
    expect(frames).toEqual([...frames].sort((a, b) => a - b));
    expect(frames.every((frame) => frame <= 512)).toBe(true);

    // Two bars at 400 Hz (120 BPM, 800 frames a bar) end on the third bar
    // line, with a cue at the second; the chunks recycle through the port.
    vi.stubGlobal('sampleRate', 400);
    const timed = render(Array<number>(16).fill(128), 2);
    expect(timed.keep).toEqual(timed.left.slice(0, 1600).flatMap((sample, i) => [sample, timed.right[i]]));
    expect(timed.messages.filter((m) => m.type !== 'chunk')).toEqual([
      { type: 'bar', frame: 800 }, { type: 'end', frames: 1600, dropped: 0 },
    ]);
  } finally {
    vi.unstubAllGlobals();
  }
});

test('looks up the rendered sample independently of telemetry and rejects a stale graph', async () => {
  try {
    const { create, messages } = await harness(false);
    const { processor, receive } = create();
    const patch = new TextEncoder().encode(JSON.stringify({
      tempo: 187.5,
      modules: [{ slot: 2, type: 'confu.seq', params: { length: 3 } }],
    }));
    receive({ type: 'load', id: 11, patch, live: false, taps: [], records: new Encoder().play().take() });
    let cursor = 64_000;
    const start = cursor;
    const render = (frames: number) => {
      vi.stubGlobal('currentFrame', cursor);
      processor.process([], [[new Float32Array(frames), new Float32Array(frames)]]);
      cursor += frames;
    };
    for (let i = 0; i < 20; i++) render(257);
    const target = (graph: number, frame: number) => {
      receive({ type: 'recordTarget', id: 1, graph, frame, slot: 2 });
      return messages.at(-1);
    };
    // Nearest step: the boundary is halfway through the 3840-frame step.
    expect(target(11, start + 1919)).toEqual({ type: 'recordTarget', id: 1, target: 0 });
    expect(target(11, start + 1920)).toEqual({ type: 'recordTarget', id: 1, target: 1 });
    expect(target(11, start + 3840)).toEqual({ type: 'recordTarget', id: 1, target: 1 });
    expect(target(10, start + 3840)).toMatchObject({ target: -1 });
    expect(target(11, cursor)).toMatchObject({ target: -1 });
    receive({ type: 'control', records: new Encoder().seek(960).take() });
    render(128);
    expect(target(11, start + 3840)).toMatchObject({ target: -1 });
    expect(target(11, cursor - 1)).toMatchObject({ target: 1 });
  } finally {
    vi.unstubAllGlobals();
  }
});

test('audio QA puts the pilot on the right output, across transport stop and a phase wrap', async () => {
  try {
    const render = async (mode: string) => {
      vi.stubEnv('MODE', mode);
      const { rate, patch, create } = await harness();
      const { processor, receive } = create();
      receive({ type: 'load', id: 1, patch, live: false, taps: [], records: new Encoder().play().take() });
      const take = takePort(300);
      receive({ type: 'take', bars: 1, buffers: take.buffers, reply: take.port });
      const first = rate - 100;
      const left = new Float32Array(257);
      const right = new Float32Array(257);
      vi.stubGlobal('currentFrame', first);
      processor.process([], [[left, right]]);
      receive({ type: 'control', records: new Encoder().stop().take() });
      const stopped = new Float32Array(17);
      vi.stubGlobal('currentFrame', first + left.length);
      processor.process([], [[new Float32Array(stopped.length), stopped]]);
      return { rate, first, left, right, keep: take.samples, end: take.messages.at(-1), stopped };
    };

    const normal = await render('production');
    const qa = await render('audio-qa');
    expect(qa.left).toEqual(normal.left);
    // The take holds the program, not the pilot, and the stop ends it.
    expect(qa.keep).toHaveLength(2 * 257);
    expect(qa.keep).toEqual(normal.keep);
    expect(qa.end).toEqual({ type: 'end', frames: 257, dropped: 0 });
    expect(qa.right).not.toEqual(normal.right);
    Array.from([...qa.right, ...qa.stopped]).forEach((value, i) => {
      expect(value).toBeCloseTo(0.125 * Math.sin(2 * Math.PI * 3_000 * (qa.first + i) / qa.rate), 7);
    });
  } finally {
    vi.unstubAllEnvs();
    vi.unstubAllGlobals();
  }
});

test('bounds control bursts without splitting a transaction or reordering a graph edit', async () => {
  try {
    const { messages, patch, create } = await harness();
    const { processor, receive } = create();
    const load = (id: number, graph: Uint8Array, live = false, records = new Uint8Array()) =>
      receive({ type: 'load', id, patch: graph, live, taps: [], records });
    const send = (encoder: Encoder) => receive({ type: 'control', records: encoder.take() });
    const render = (frame: number) => {
      vi.stubGlobal('currentFrame', frame);
      return processor.process([], [[new Float32Array(128), new Float32Array(128)]]);
    };
    const telemetry = () => messages.findLast((message) => message.type === 'telemetry');
    load(1, patch);
    const large = new Encoder();
    for (let i = 0; i < 2048; i++) large.setParam(0, 0, 330);
    send(large.play());
    send(new Encoder().stop());
    render(0);
    expect(telemetry()).toMatchObject({ playing: true, controlQueue: { pending: 1, deferredBlocks: 1 } });
    render(128);
    expect(telemetry()).toMatchObject({ playing: false, controlQueue: { pending: 0, deferredBlocks: 1 } });

    for (let i = 0; i < 24; i++) send(new Encoder().tempo(122));
    send(new Encoder().play());
    render(256);
    // The pending Play must hit the old graph before the new graph's Stop.
    const livePatch = new TextEncoder().encode(JSON.stringify({
      ...JSON.parse(new TextDecoder().decode(patch)), carry: [[0, 0], [1, 1], [2, 2]],
    }));
    load(2, livePatch, true, new Encoder().stop().take());
    expect(messages).toContainEqual({ type: 'error', id: 2, message: 'Audio controls must drain before changing the graph.' });
    render(384);
    load(3, livePatch, true, new Encoder().stop().take());
    render(512);
    expect(messages).toContainEqual({ type: 'loaded', id: 3 });
    expect(telemetry()).toMatchObject({ playing: false, controlQueue: { pending: 0, deferredBlocks: 2 } });

    for (let i = 0; i < 129; i++) send(new Encoder().tempo(122));
    expect(messages).toContainEqual({ type: 'warning', message: 'Audio control backlog exceeded. Playback continues.' });
    for (let frame = 640; frame < 640 + 8 * 128; frame += 128) expect(render(frame)).toBe(true);
    send(new Encoder().play());
    expect(render(640 + 8 * 128)).toBe(true);
    expect(telemetry()).toMatchObject({ playing: true, controlQueue: { pending: 0, rejectedBatches: 1 } });
  } finally {
    vi.unstubAllGlobals();
  }
});

test('rejects a malformed batch atomically and keeps rendering valid controls', async () => {
  try {
    const { messages, patch, create } = await harness();
    const { processor, receive } = create();
    const play = new Encoder().play().take();
    receive({ type: 'load', id: 1, patch, live: false, taps: [], records: play });
    const output = [new Float32Array(128), new Float32Array(128)];
    expect(processor.process([], [output])).toBe(true);
    const stop = new Encoder().stop().take();
    const malformed = new Uint8Array(stop.length + 1);
    malformed.set(stop);
    receive({ type: 'control', records: malformed });
    receive({ type: 'control', records: malformed });
    expect(processor.process([], [output])).toBe(true);
    expect(output[0]?.some((value) => value !== 0)).toBe(true);
    expect(messages.filter((message) => message.type === 'warning')).toHaveLength(1);
    for (let i = 0; i < 8; i++) processor.process([], [output]);
    const telemetry = () => messages.findLast((message) => message.type === 'telemetry');
    expect(telemetry()).toMatchObject({ playing: true, controlQueue: { rejectedBatches: 2 } });
    receive({ type: 'control', records: stop });
    expect(processor.process([], [output])).toBe(true);
    expect(telemetry()).toMatchObject({ playing: false, controlQueue: { rejectedBatches: 2 } });
  } finally {
    vi.unstubAllGlobals();
  }
});

test('reports invalid initialization as a graph error before acknowledging the load', async () => {
  try {
    const { messages, patch, create } = await harness();
    const { processor, receive } = create();
    const output = [[new Float32Array(128), new Float32Array(128)]];
    receive({ type: 'load', id: 1, patch, live: false, taps: [], records: new Uint8Array([0]) });
    expect(processor.process([], output)).toBe(true);
    expect(messages).toContainEqual({ type: 'error', id: 1, message: 'The new audio graph rejected its initial controls.' });
    expect(messages).not.toContainEqual({ type: 'loaded', id: 1 });
    receive({ type: 'load', id: 2, patch, live: false, taps: [], records: new Encoder().play().take() });
    expect(processor.process([], output)).toBe(true);
    expect(messages).toContainEqual({ type: 'loaded', id: 2 });
  } finally {
    vi.unstubAllGlobals();
  }
});

test('only coalesces adjacent previews and reserves capacity for an ordered stop', async () => {
  try {
    const { messages, patch, create } = await harness();
    const { processor, receive } = create();
    const out = [[new Float32Array(128), new Float32Array(128)]];
    receive({ type: 'load', id: 1, patch, live: false, taps: [], records: new Encoder().play().take() });
    processor.process([], out);
    const preview = (slot: number, value: number) =>
      receive({ type: 'control', records: new Encoder().setParam(slot, 0, value).take(), previewKey: slot * 65536 });
    preview(0, 330);
    preview(0, 440);
    receive({ type: 'control', records: new Encoder().tempo(90).take() });
    preview(0, 550);
    for (let i = 0; i < 109; i++) preview((i + 1) % 2, 600 + i);
    for (let i = 0; i < 19; i++) preview(0, 750 + i);
    receive({ type: 'control', records: new Encoder().stop().take() });
    for (let i = 0; i < 8; i++) expect(processor.process([], out)).toBe(true);
    expect(messages.findLast((message) => message.type === 'telemetry')).toMatchObject({
      playing: false, controlQueue: { pending: 0, coalescedPreviews: 1, droppedPreviews: 19 },
    });
  } finally {
    vi.unstubAllGlobals();
  }
});

test('bounds telemetry in flight, then resumes with fresh scopes after recycling', async () => {
  try {
    const { packets, messages, patch, create } = await harness(false);
    const { processor, receive } = create();
    const out = [[new Float32Array(128), new Float32Array(128)]];
    receive({
      type: 'load', id: 76, patch, live: false, records: new Encoder().play().take(),
      taps: [
        { block: 0xf000001f, slot: 0, scope: true },
        { block: 0xf000002f, slot: 1, scope: false, spectrum: true },
      ],
    });
    let frame = 0;
    const run = (blocks: number) => {
      for (let i = 0; i < blocks; i++, frame += 128) {
        vi.stubGlobal('currentFrame', frame);
        expect(processor.process([], out)).toBe(true);
      }
    };
    run(60);
    expect(packets).toHaveLength(4);
    expect(out[0]?.[0]?.some((sample) => sample !== 0)).toBe(true);
    const returned = packets.shift()!;
    receive({ type: 'recycleTelemetry', buffer: returned.buffer });
    run(28);
    expect(packets).toHaveLength(4);
    expect(packets.at(-1)).toMatchObject({ graph: 76, playing: true, skipped: expect.any(Number) });
    expect(packets.at(-1)!.skipped).toBeGreaterThan(0);
    const latestDisplay = messages.at(-1);
    expect(latestDisplay).toMatchObject({
      signals: [{ block: 0xf000001f }, { block: 0xf000002f }],
    });
    if (latestDisplay?.type !== 'telemetry') throw new Error('missing display');
    expect(latestDisplay.signals[0]?.scope).toHaveLength(320);
    expect(latestDisplay.signals[0]?.spectrum).toBeUndefined();
    expect(latestDisplay.signals[1]?.scope).toBeUndefined();
    expect(latestDisplay.signals[1]?.spectrum).toHaveLength(64);
  } finally {
    vi.unstubAllGlobals();
  }
});

test('fades a short or faulted engine block out and raises the fault one quantum later', async () => {
  try {
    const { messages, patch, create } = await harness();
    const { processor, receive } = create();
    receive({ type: 'load', id: 1, patch, live: false, taps: [], records: new Encoder().play().take() });
    const quantum = () => {
      const l = new Float32Array(128).fill(NaN);
      const r = new Float32Array(128).fill(NaN);
      processor.process([], [[l, r]]);
      return [l, r] as const;
    };
    for (let i = 0; i < 3; i++) quantum();
    const [heardL, heardR] = quantum();
    const lastL = heardL[127]!;
    const lastR = heardR[127]!;
    expect(Math.abs(lastL) + Math.abs(lastR)).toBeGreaterThan(0);

    const engine = processor as unknown as { x: Record<string, unknown> };
    const real = engine.x;
    const swap = (process: (e: number, frames: number) => number) => {
      engine.x = Object.assign(Object.create(null), real, { confu_process: process });
    };

    // A short block ramps from the last sample heard instead of stepping.
    const process = real.confu_process as (e: number, frames: number) => number;
    swap((e, frames) => process(e, frames - 28));
    for (let i = 0; i < 8; i++) quantum();
    swap(process);
    for (let i = 0; i < 8; i++) quantum();
    const short = messages.flatMap((m) => m.type === 'telemetry' ? [m.controlQueue?.shortFrames ?? 0] : []);
    expect(short.at(-1)).toBe(8 * 28);

    const [beforeL, beforeR] = quantum();
    swap(() => { throw new WebAssembly.RuntimeError('unreachable'); });
    const [l, r] = quantum();
    const gain = (i: number) => Math.max(0, 1 - (i + 1) / 64);
    for (let i = 0; i < 128; i++) {
      expect(l[i]).toBeCloseTo(beforeL[127]! * gain(i), 6);
      expect(r[i]).toBeCloseTo(beforeR[127]! * gain(i), 6);
    }
    expect(() => quantum()).toThrow('unreachable');
  } finally {
    vi.unstubAllGlobals();
  }
});
