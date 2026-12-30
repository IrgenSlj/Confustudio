// PCM WAV files as a deck plays them in pages (long.js), and what the formats
// share: how long a page is, how bytes are put together and the importer's
// module. Loaded on demand.

import { load } from './files.js';
import { WORDS } from './words.js';

/** Frames of a page, and of each neighbour it has with it
 * (crates/confu-assets/src/pages.rs). */
export const PAGE = 32_768;
export const GUARD = 128;

export const join = (...parts) => {
  const all = new Uint8Array(parts.reduce((n, part) => n + part.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
};
export const words = (...all) => new Uint8Array(new Uint32Array(all).buffer);
export const letters = (text) => new TextEncoder().encode(text);
export const text = (bytes) => String.fromCharCode(...bytes);
/** The bytes of `file` from `from` to before `to`, those it has. */
export const read = async (file, from, to) => new Uint8Array(await file.slice(from, to).arrayBuffer());

let module;
/** The importer's module, once. */
export const importer = () => (module ??= load('confu_take.wasm', WORDS.NO_IMPORTER).catch((error) => {
  module = undefined;
  throw error;
}));

/** What `call` has the importer's module `x` leave of `bytes`. */
export function given(x, bytes, call) {
  const at = x.take_input(bytes.length);
  new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes);
  return left(x, call());
}

/** What `call` has it leave of `data`, as a WAV of its own with the chunks
 * `head`. */
export const made = (x, head, data, call) =>
  given(x, join(letters('RIFF'), words(12 + head.length + data.length), letters('WAVE'), head, letters('data'), words(data.length), data), call);

/** The chunk that tells of a WAV of floats. */
export function floats(channels, rate) {
  const fmt = new Uint8Array(16);
  const view = new DataView(fmt.buffer);
  [[0, 3], [2, channels], [12, 4 * channels], [14, 32]].forEach(([at, x]) => view.setUint16(at, x, true));
  [[4, rate], [8, 4 * channels * rate]].forEach(([at, x]) => view.setUint32(at, x, true));
  return join(letters('fmt '), words(16), fmt);
}

/** The frames of page `n` with the edges of its neighbours: from which to
 * before which. */
export const reach = (n, frames) => [Math.max(n * PAGE - GUARD, 0), Math.min((n + 1) * PAGE + GUARD, frames)];

/** `count` bytes of what `x` left, or the reason when it is negative. */
export function left(x, count) {
  const output = new Uint8Array(x.memory.buffer, x.take_output(), Math.abs(count)).slice();
  if (count < 0) throw new Error(new TextDecoder().decode(output));
  return output;
}

/** Where the sound of the WAV `file` lies, how long it is, and its `head`, the
 * chunks that tell of it; none for a file that is not one or is cut short. */
export async function open(file) {
  const start = await read(file, 0, 12);
  if (text(start.subarray(0, 4)) !== 'RIFF' || text(start.subarray(8)) !== 'WAVE') return undefined;
  const chunks = {};
  // A sound file has a handful; a damaged one may seem to have millions.
  for (let at = 12, n = 0; at + 8 <= file.size && n < 256; n++) {
    const head = await read(file, at, at + 8);
    const length = new DataView(head.buffer).getUint32(4, true);
    const [kind, from, next] = [text(head.subarray(0, 4)), at + 8, at + 8 + length + (length & 1)];
    if (kind === 'data') chunks.data ??= { from, length };
    else if ((kind === 'fmt ' || kind === 'bars') && length < 1 << 20) chunks[kind] ??= join(head, await read(file, from, next));
    at = next;
  }
  const { 'fmt ': fmt, bars = [], data } = chunks;
  if (!data || !(fmt?.length >= 24) || data.from + data.length > file.size) return undefined;
  const view = new DataView(fmt.buffer);
  const [channels, rate, align] = [view.getUint16(10, true), view.getUint32(12, true), view.getUint16(20, true)];
  if (!channels || !rate || !align) return undefined;
  const frames = Math.floor(data.length / align);
  return { file, head: join(fmt, bars), channels, rate, align, frames, from: data.from, size: data.length };
}

/** Page `n` as it is kept: its frames and the edges of its neighbours. */
export const record = ({ file, from, align, frames }, n) => read(file, ...reach(n, frames).map((frame) => from + align * frame));

/** What the wave is drawn from of a page's `kept` bytes: a WAV's chunks and
 * its data. */
export const piece = ({ head, align }, kept, n) => {
  const from = align * (n && GUARD);
  return [head, kept.subarray(from, from + align * PAGE)];
};

/** Page `n` as the engine reads it, of its `kept` bytes. */
export const page = async ({ head }, kept, n) => {
  const x = await importer();
  return made(x, head, kept, () => x.take_page(n === 0 ? 1 : 0)).buffer;
};
