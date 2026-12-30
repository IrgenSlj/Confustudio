// FLAC files as a deck plays them in pages (long.js), read by our own reader
// (crates/confu-media/src/flac/read.rs), which every browser has. Loaded on
// demand.

import * as pcm from './pcm.js';
import { floats, given, importer, join, reach, read, text } from './pcm.js';
import { WORDS } from './words.js';

/** Bytes of a stream's start, and by which the stretches looked through
 * overlap, as in read.rs. */
const [START, HEADER] = [42, 16];
/** Bytes of a file looked through at once. */
const LOOK = 1 << 20;

/** The sound of the FLAC `file`; none for a file that is not one, that does not
 * say how long it is, or that has more than two channels or 24 bits. */
export async function open(file) {
  const b = await read(file, 0, START);
  if (b.length < START || text(b.subarray(0, 4)) !== 'fLaC' || b[4] & 127) return undefined;
  const view = new DataView(b.buffer);
  // 20 bits of rate, 3 of channels, 5 of depth and 36 of frames.
  const packed = view.getUint32(18);
  const [rate, channels, bits] = [packed >>> 12, ((packed >> 9) & 7) + 1, ((packed >> 4) & 31) + 1];
  const frames = (packed & 15) * 2 ** 32 + view.getUint32(22);
  if (!rate || !frames || channels > 2 || bits > 24) return undefined;
  // Its start alone: what tells of a cover or a name is passed over.
  b[4] |= 128;
  return { file, head: b, channels, rate, frames, size: 2 * file.size };
}

/** Where the frames of `file` are: the byte each starts at and its first
 * sample. */
async function index({ file, frames, head }) {
  let at = 4;
  for (let last = false; !last;) {
    const b = await read(file, at, at + 4);
    if (b.length < 4) break;
    last = b[0] > 127;
    at += 4 + ((b[1] << 16) | (b[2] << 8) | b[3]);
  }
  const [starts, firsts] = [[], []];
  const x = await importer();
  let next = 0;
  while (at < file.size) {
    const b = await read(file, at, at + LOOK);
    const found = new Uint32Array(given(x, join(head, b), () => x.take_frames(next)).buffer);
    for (let i = 0; i < found.length; i += 2) {
      starts.push(at + found[i]);
      firsts.push(next);
      next += found[i + 1];
    }
    at += at + b.length < file.size ? b.length - HEADER : b.length;
  }
  if (next !== frames) throw new Error(WORDS.SOUND_UNREAD);
  return { starts, firsts };
}

/** How many of `list`, which rises, are not above `x`. */
function upTo(list, x) {
  let [from, to] = [0, list.length];
  while (from < to) {
    const half = (from + to) >> 1;
    if (list[half] <= x) from = half + 1;
    else to = half;
  }
  return from;
}

/** Page `n` as it is kept: the frames that hold it and the edges of its
 * neighbours. */
export async function record(sound, n) {
  const { starts, firsts } = await (sound.index ??= index(sound));
  const [from, to] = reach(n, sound.frames);
  return read(sound.file, starts[upTo(firsts, from) - 1], starts[upTo(firsts, to - 1)]);
}

/** The samples of page `n` of its `kept` frames, as a WAV of floats has them. */
async function samples({ frames, head }, kept, n) {
  const x = await importer();
  const [from, to] = reach(n, frames);
  return given(x, join(head, kept), () => x.take_flac(from, to - from));
}

export const piece = async (sound, kept, n) => pcm.piece({ head: floats(sound.channels, sound.rate), align: 4 * sound.channels }, await samples(sound, kept, n), n);

export const page = async (sound, kept, n) => pcm.page({ head: floats(sound.channels, sound.rate) }, await samples(sound, kept, n), n);
