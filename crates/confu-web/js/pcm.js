// PCM WAV files as a deck plays them in pages (long.js), and what the formats
// share: how long a page is and how bytes are put together. Loaded on demand.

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

/** What `call` has the importer's module `x` leave of `data`, as a WAV of its
 * own with the chunks `head`. */
export function made(x, head, data, call) {
  const wav = join(letters('RIFF'), words(12 + head.length + data.length), letters('WAVE'), head, letters('data'), words(data.length), data);
  const at = x.take_input(wav.length);
  new Uint8Array(x.memory.buffer, at, wav.length).set(wav);
  return left(x, call());
}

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
export const record = ({ file, from, align, frames }, n) =>
  read(file, from + align * Math.max(n * PAGE - GUARD, 0), from + align * Math.min((n + 1) * PAGE + GUARD, frames));

/** What the wave is drawn from of a page's `kept` bytes: a WAV's chunks and
 * its data. */
export const piece = ({ head, align }, kept, n) => {
  const from = align * (n && GUARD);
  return [head, kept.subarray(from, from + align * PAGE)];
};

/** Page `n` as the engine reads it, of its `kept` bytes. */
export const page = async ({ head }, kept, n, importer) => {
  const x = await importer();
  return made(x, head, kept, () => x.take_page(n === 0 ? 1 : 0)).buffer;
};
