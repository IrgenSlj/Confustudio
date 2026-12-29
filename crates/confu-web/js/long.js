// Long recordings, which a deck plays in pages (docs/PL-1.md): kept as their
// file has them, a record a page with its neighbours' edges, and made into the
// engine's page when a deck asks for it. Loaded on demand.

import { load } from './files.js';
import { ROOM, hex } from './host.js';
import { PCM, Sounds } from './sounds.js';
import { WORDS, fill } from './words.js';

/** The longest one a deck takes, in seconds. */
const LONGEST = 20 * 60;
/** Frames of a page, and of each neighbour it has with it
 * (crates/confu-assets/src/pages.rs). */
const PAGE = 32_768;
const GUARD = 128;
/** Pages stored at once: up to 8 MB. */
const BATCH = 32;
/** Bytes of the header the engine gets; the chunks that tell of the sound
 * follow it in the store. */
const HEADER = 16;
/** What the engine has room for as a whole (crates/confu-assets/src/lib.rs):
 * bytes of a file, and of its samples. */
const WHOLE = [128 * 1024 * 1024, 96 * 1024 * 1024];

const join = (...parts) => {
  const all = new Uint8Array(parts.reduce((n, part) => n + part.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
};
const word = (n) => new Uint8Array(new Uint32Array([n]).buffer);
const letters = (text) => new TextEncoder().encode(text);
const text = (bytes) => String.fromCharCode(...bytes);

/** Where the sound of the WAV `file` lies, how long it is, and its `head`, the
 * chunks that tell of it; none for a file that is not one or is cut short. */
export async function wavOf(file) {
  const read = async (from, to) => new Uint8Array(await file.slice(from, to).arrayBuffer());
  const start = await read(0, 12);
  if (text(start.subarray(0, 4)) !== 'RIFF' || text(start.subarray(8)) !== 'WAVE') return undefined;
  const chunks = {};
  // A sound file has a handful; a damaged one may seem to have millions.
  for (let at = 12, n = 0; at + 8 <= file.size && n < 256; n++) {
    const head = await read(at, at + 8);
    const length = new DataView(head.buffer).getUint32(4, true);
    const [kind, from, next] = [text(head.subarray(0, 4)), at + 8, at + 8 + length + (length & 1)];
    if (kind === 'data') chunks.data ??= { from, length };
    else if ((kind === 'fmt ' || kind === 'bars') && length < 1 << 20) chunks[kind] ??= join(head, await read(from, next));
    at = next;
  }
  const { 'fmt ': fmt, bars = [], data } = chunks;
  if (!data || !(fmt?.length >= 24) || data.from + data.length > file.size) return undefined;
  const view = new DataView(fmt.buffer);
  const [channels, rate, align] = [view.getUint16(10, true), view.getUint32(12, true), view.getUint16(20, true)];
  if (!channels || !rate || !align) return undefined;
  const frames = Math.floor(data.length / align);
  return { file, head: join(fmt, bars), channels, rate, align, frames, from: data.from };
}

/** Whether a deck plays `wav` in pages, as this device does not take it whole. */
export const isLong = ({ file, channels, rate, frames }, room = ROOM) =>
  frames > room.seconds * rate || file.size > Math.min(room.bytes, WHOLE[0]) || 4 * channels * frames > WHOLE[1];

/** The bytes of the frames of `wav` from `first` to before `last`, those it
 * has. */
const slice = async ({ file, from, align, frames }, first, last) =>
  new Uint8Array(await file.slice(from + align * Math.max(first, 0), from + align * Math.min(last, frames)).arrayBuffer());

/** Page `n` as it is kept: its frames and the edges of its neighbours. */
const record = (wav, n) => slice(wav, n * PAGE - GUARD, (n + 1) * PAGE + GUARD);

/** What `call` has the importer's module `x` leave of `data`, as a WAV of its
 * own with the chunks `head`. */
function made(x, head, data, call) {
  const wav = join(letters('RIFF'), word(12 + head.length + data.length), letters('WAVE'), head, letters('data'), word(data.length), data);
  const at = x.take_input(wav.length);
  new Uint8Array(x.memory.buffer, at, wav.length).set(wav);
  return left(x, call());
}

/** `count` bytes of what `x` left, or the reason when it is negative. */
function left(x, count) {
  const output = new Uint8Array(x.memory.buffer, x.take_output(), Math.abs(count)).slice();
  if (count < 0) throw new Error(new TextDecoder().decode(output));
  return output;
}

const importer = () => load('confu_take.wasm', WORDS.NO_IMPORTER);
const digest = async (bytes) => new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));

/** Reads all of `wav`, a page at a time, for the digest it is kept under,
 * that of its pages' digests, and for what a screen draws of it. */
async function study(wav) {
  if (wav.frames > LONGEST * wav.rate) throw new Error(fill(WORDS.TAKE_SIZE, LONGEST / 60));
  const x = await importer();
  const digests = [await digest(wav.head)];
  let wave;
  for (let first = 0; first < wav.frames; first += PAGE) {
    const data = await slice(wav, first, first + PAGE);
    digests.push(await digest(data));
    wave = made(x, wav.head, data, () => x.take_slice(first === 0 ? 1 : 0, wav.frames));
  }
  return { hash: hex(await digest(join(...digests))), wave, card: left(x, x.take_card()) };
}

/** Studies the long `wav` and keeps it: what a player loads of it, `loose`
 * when this browser has no room for it. For a worker: it takes seconds. */
export async function bring(wav, sounds = new Sounds()) {
  const { hash, wave, card } = await study(wav);
  const { channels, rate, frames } = wav;
  const header = join(letters('CFPP'), word(rate), word(channels), word(frames));
  const kept = await alone(() => keep(wav, { hash, wave, card, header }, sounds)).catch(() => undefined);
  return { name: wav.file.name, ...kept, hash, wave, header, loose: !kept };
}

/** One import at a time in this browser, as each clears what one that was cut
 * short has left. */
const alone = (job) => (navigator.locks ? navigator.locks.request('confu.long', job) : job());

async function keep(wav, { hash, wave, card, header }, sounds) {
  const name = await sounds.named(wav.file.name, hash);
  if (await sounds.get(PCM, (store) => store.count(hash))) return { name: wav.file.name };
  await sweep(sounds);
  const { quota, usage } = (await navigator.storage?.estimate?.()) ?? {};
  if (quota - usage < wav.align * wav.frames) return undefined;
  const pages = Math.ceil(wav.frames / PAGE);
  try {
    for (let n = 0; n < pages; n += BATCH) {
      const batch = await Promise.all(Array.from({ length: Math.min(BATCH, pages - n) }, (_, i) => record(wav, n + i)));
      await sounds.roomy(() => sounds.change([PCM], (tx) => batch.forEach((bytes, i) => tx.objectStore(PCM).put(bytes, `${hash}.${n + i}`))));
    }
    const bytes = HEADER + 4 * wav.channels * wav.frames;
    // Last, as what stands without it is swept away.
    await sounds.put(join(header, wav.head), { hash, ...name, bytes, card, long: true }, hash, wave);
    return name;
  } catch {
    await sweep(sounds);
    return undefined;
  }
}

/** Drops the pages of recordings that never came to be whole. */
async function sweep(sounds) {
  const keys = await sounds.get(PCM, (store) => store.getAllKeys());
  const whole = new Set(keys);
  const lost = keys.filter((key) => /\.\d+$/.test(key) && !whole.has(key.split('.')[0]));
  if (lost.length) await sounds.change([PCM], (tx) => lost.forEach((key) => tx.objectStore(PCM).delete(key)));
}

/** Makes the pages of long recordings, of the kept ones and of the files
 * that found no room. */
export class Pages {
  constructor(sounds) {
    this.sounds = sounds;
    /** Digest → what tells of the sound, `head`, and the WAV if it is not
     * kept. */
    this.met = new Map();
  }

  /** Page `n` of the recording `hash`, as the engine reads it; none when it is
   * not to be had. */
  async page(hash, n) {
    const { head, wav } = this.met.get(hash) ?? (await this.meet(hash));
    const data = head && (await (wav ? record(wav, n) : this.sounds.get(PCM, (store) => store.get(`${hash}.${n}`))));
    if (!data) return undefined;
    this.module ??= importer().catch((error) => {
      this.module = undefined;
      throw error;
    });
    const x = await this.module;
    return made(x, head, data, () => x.take_page(n === 0 ? 1 : 0)).buffer;
  }

  async meet(hash) {
    const kept = await this.sounds.get(PCM, (store) => store.get(hash));
    if (!kept) return {};
    const met = { head: kept.slice(HEADER) };
    this.met.set(hash, met);
    return met;
  }
}
