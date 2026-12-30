// Long recordings, which a deck plays in pages (docs/PL-1.md): kept as their
// file has them, a record a page, and made into the engine's page when a deck
// asks for it. Each format has its own file: pcm.js, mp3.js, m4a.js. Loaded on demand.

import { load } from './files.js';
import { ROOM, hex } from './host.js';
import * as m4a from './m4a.js';
import * as mp3 from './mp3.js';
import * as pcm from './pcm.js';
import { PAGE, join, left, letters, made, text, words } from './pcm.js';
import { PCM, Sounds } from './sounds.js';
import { WORDS, fill } from './words.js';

/** The longest one a deck takes, in seconds. */
const LONGEST = 20 * 60;
/** Pages studied at once, each with a decoder of its own. */
const AHEAD = 4;
/** Pages stored at once: up to 8 MB. */
const BATCH = 32;
/** Bytes of the header the engine gets; the chunks that tell of the sound
 * follow it in the store. */
const HEADER = 16;
/** What the engine has room for as a whole (crates/confu-assets/src/lib.rs):
 * bytes of a file, and of its samples. */
const WHOLE = [128 * 1024 * 1024, 96 * 1024 * 1024];

/** The sound of `file` with its format, whose pages this browser can make;
 * none for one of another kind. */
export async function soundOf(file) {
  for (const format of [pcm, m4a, mp3]) {
    const sound = await format.open(file);
    if (sound) return { format, ...sound };
  }
  return undefined;
}

/** The format of a kept sound, whose first bytes name it. */
const formatOf = (head) => ({ 'mp3 ': mp3, 'm4a ': m4a })[text(head.subarray(0, 4))] ?? pcm;

/** Whether a deck plays this sound in pages, as the device does not take it
 * whole. */
export const isLong = ({ file, channels, rate, frames }, room = ROOM) =>
  frames > room.seconds * rate || file.size > Math.min(room.bytes, WHOLE[0]) || 4 * channels * frames > WHOLE[1];

let module;
/** The importer's module, once. */
const importer = () => (module ??= load('confu_take.wasm', WORDS.NO_IMPORTER).catch((error) => {
  module = undefined;
  throw error;
}));
const digest = async (bytes) => new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));

/** Reads all of `sound`, a page at a time, for the digest it is kept under,
 * that of its pages' digests, and for what a screen draws of it. */
async function study(sound) {
  const { format, frames, head, rate } = sound;
  if (frames > LONGEST * rate) throw new Error(fill(WORDS.TAKE_SIZE, LONGEST / 60));
  const x = await importer();
  const digests = [await digest(head)];
  const read = async (n) => {
    const kept = await format.record(sound, n);
    return Promise.all([digest(kept), format.piece(sound, kept, n)]);
  };
  const coming = [];
  let wave;
  for (let n = 0; n * PAGE < frames; n++) {
    for (let next = n + coming.length; coming.length < AHEAD && next * PAGE < frames; next++) {
      coming.push(read(next));
      // One that fails is told in its turn.
      coming.at(-1).catch(() => {});
    }
    const [told, [chunks, data]] = await coming.shift();
    digests.push(told);
    wave = made(x, chunks, data, () => x.take_slice(n === 0 ? 1 : 0, frames));
  }
  return { hash: hex(await digest(join(...digests))), wave, card: left(x, x.take_card()) };
}

/** Studies the long `sound` and keeps it: what a player loads of it, `loose`
 * when this browser has no room for it. For a worker: it takes seconds. */
export async function bring(sound, sounds = new Sounds()) {
  const studied = await study(sound);
  const { channels, rate, frames, file } = sound;
  const header = join(letters('CFPP'), words(rate, channels, frames));
  const kept = await alone(() => keep(sound, { ...studied, header }, sounds)).catch(() => undefined);
  const { hash, wave } = studied;
  return { name: file.name, ...kept, hash, wave, header, loose: !kept };
}

/** One import at a time in this browser, as each clears what one that was cut
 * short has left. */
const alone = (job) => (navigator.locks ? navigator.locks.request('confu.long', job) : job());

async function keep(sound, { hash, wave, card, header }, sounds) {
  const { channels, file, format, frames, head, size } = sound;
  const name = await sounds.named(file.name, hash);
  if (await sounds.get(PCM, (store) => store.count(hash))) return { name: file.name };
  await sweep(sounds);
  const { quota, usage } = (await navigator.storage?.estimate?.()) ?? {};
  if (quota - usage < size) return undefined;
  const pages = Math.ceil(frames / PAGE);
  try {
    for (let n = 0; n < pages; n += BATCH) {
      const batch = await Promise.all(Array.from({ length: Math.min(BATCH, pages - n) }, (_, i) => format.record(sound, n + i)));
      await sounds.roomy(() => sounds.change([PCM], (tx) => batch.forEach((bytes, i) => tx.objectStore(PCM).put(bytes, `${hash}.${n + i}`))));
    }
    const bytes = HEADER + 4 * channels * frames;
    // Last, as what stands without it is swept away.
    await sounds.put(join(header, head), { hash, ...name, bytes, card, long: true }, hash, wave);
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
    /** Digest → the sound with its format; one that found no room has its
     * file too. */
    this.met = new Map();
  }

  /** Page `n` of the recording `hash`, as the engine reads it; none when it is
   * not to be had. */
  async page(hash, n) {
    const sound = this.met.get(hash) ?? (await this.meet(hash));
    const kept = sound && (await (sound.file ? sound.format.record(sound, n) : this.sounds.get(PCM, (store) => store.get(`${hash}.${n}`))));
    return kept && sound.format.page(sound, kept, n, importer);
  }

  async meet(hash) {
    const kept = await this.sounds.get(PCM, (store) => store.get(hash));
    if (!kept) return undefined;
    const [rate, channels, frames] = new Uint32Array(kept.slice(4, HEADER).buffer);
    const head = kept.slice(HEADER);
    const sound = { format: formatOf(head), head, rate, channels, frames };
    this.met.set(hash, sound);
    return sound;
  }
}
