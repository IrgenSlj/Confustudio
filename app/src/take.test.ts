import { expect, test } from 'vitest';
import { maxTakeBars, TakeRecorder, TakeWriter, type TakeMessage } from './take';

function port(recycle: boolean) {
  const messages: TakeMessage[] = [];
  const p = {
    onmessage: null as ((event: MessageEvent) => void) | null,
    postMessage(m: TakeMessage) {
      messages.push(m);
      if (recycle && m.type === 'chunk') p.onmessage?.({ data: m.samples } as MessageEvent);
    },
  };
  return { port: p as unknown as MessagePort, messages };
}

const block = (n: number, value: number) => new Float32Array(n).fill(value);

test('a take waits through a stopped transport for the first bar line', () => {
  const recorder = new TakeRecorder();
  const { port: p, messages } = port(true);
  recorder.start(1, [new Float32Array(8)], p);
  recorder.push(block(4, 1), block(4, 1), 4, -2);
  recorder.push(block(4, 2), block(4, 2), 4, -1);
  expect(messages).toEqual([]);
  recorder.push(block(4, 3), block(4, -3), 4, 2);
  recorder.push(block(4, 4), block(4, -4), 4, 1);
  expect(messages.map((m) => m.type === 'chunk' ? Array.from(m.samples.subarray(0, 2 * m.frames)) : m)).toEqual([
    [3, -3, 3, -3, 4, -4],
    { type: 'end', frames: 3, dropped: 0 },
  ]);
  expect(recorder.active).toBe(false);
});

test('a page that keeps the chunks costs frames, counted, never memory', () => {
  const recorder = new TakeRecorder();
  const { port: p, messages } = port(false);
  recorder.start(4, [new Float32Array(4)], p);
  recorder.push(block(5, 1), block(5, 1), 5, 0);
  recorder.stop();
  expect(messages.at(-1)).toEqual({ type: 'end', frames: 5, dropped: 3 });
});

test('the transport stopping ends a running take', () => {
  const recorder = new TakeRecorder();
  const { port: p, messages } = port(true);
  recorder.start(8, [new Float32Array(64)], p);
  recorder.push(block(4, 1), block(4, 1), 4, 0);
  recorder.push(block(4, 1), block(4, 1), 4, -2);
  expect(messages.at(-1)).toEqual({ type: 'end', frames: 4, dropped: 0 });
});

test('the WAV is 24-bit stereo with a cue at each bar line', async () => {
  const writer = new TakeWriter();
  writer.push(new Float32Array([0.5, -0.5, 1, -1]), 2);
  writer.bar(1);
  writer.bar(9);
  const bytes = new Uint8Array(await writer.finish(48_000)!.arrayBuffer());
  const view = new DataView(bytes.buffer);
  expect(view.getUint16(34, true)).toBe(24);
  expect(view.getUint32(40, true)).toBe(12);
  expect(Array.from(bytes.subarray(44, 50))).toEqual([0, 0, 0x40, 0, 0, 0xc0]);
  expect(view.getUint32(4, true)).toBe(bytes.length - 8);
  // Cues at 0 and 1; a bar line past the end is left out.
  expect(view.getUint32(56 + 8, true)).toBe(2);
  expect(new TakeWriter().finish(48_000)).toBeUndefined();
});

test('the longest take is two hours', () => {
  expect(maxTakeBars(120)).toBe(3600);
});
