// MP3 files as a deck plays them in pages (long.js), a few packets at a time by
// the browser's own decoder. Loaded on demand.

import { GUARD, PAGE, join, letters, read, text, words } from './pcm.js';
import { WORDS } from './words.js';

/** Kilobits a second by the header's four bits: MPEG 1, then 2 and 2.5. */
const KBPS = [
  [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
  [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
];
const RATES = [44_100, 48_000, 32_000];
/** Packets decoded before the first that is heard: each leans on the ones
 * before it, and after ten the sound is that of the whole file. */
const RUN_UP = 10;
/** Frames by which a decoder may be late. */
const MOST_LATE = 1152;
/** Bytes of a file looked through at once. */
const LOOK = 1 << 20;
/** No packet is longer. */
const LONGEST = 1441;

/** The packet that begins at `b[at]`; none where none of layer III does. */
function packet(b, at) {
  if (b[at] !== 0xff || (b[at + 1] & 0xe6) !== 0xe2) return undefined;
  const version = (b[at + 1] >> 3) & 3;
  const kbps = KBPS[version === 3 ? 0 : 1][b[at + 2] >> 4];
  const base = RATES[(b[at + 2] >> 2) & 3];
  if (version === 1 || !kbps || !base) return undefined;
  const rate = base / [4, 0, 2, 1][version];
  const frames = version === 3 ? 1152 : 576;
  const length = Math.floor((frames * 125 * kbps) / rate) + ((b[at + 2] >> 1) & 1);
  return { length, frames, rate, channels: b[at + 3] >> 6 === 3 ? 1 : 2 };
}

const like = (p, q) => p?.rate === q.rate && p.channels === q.channels;

/** Where a tag that stands before the sound ends. */
const past = (b) => (text(b.subarray(0, 3)) === 'ID3' ? 10 + b.subarray(6, 10).reduce((n, x) => n * 128 + x, 0) : 0);

/** The packets of the MP3 `file`: where each begins, what the first says of
 * them all, and what the encoder's tag says, frames of silence it put first
 * and last. None for a file that is not one, or whose packets change. */
async function packets(file) {
  const begin = past(await read(file, 0, 10));
  let at = begin;
  const starts = [];
  let [first, tag] = [undefined, [0, 0]];
  while (at < file.size) {
    const b = await read(file, at, at + LOOK);
    const last = at + b.length >= file.size;
    let i = 0;
    while (i + 4 <= b.length && (last || i < b.length - 2 * LONGEST)) {
      const p = packet(b, i);
      const next = starts.at(-1)?.end === at + i;
      if (p && next && !like(p, first)) return undefined;
      // Past what is no packet, one alone may be chance.
      if (!p || !(next || like(p, first ?? p) && (i + p.length + 4 > b.length || like(packet(b, i + p.length), p)))) {
        if (!first && at + i - begin > LOOK) return undefined;
        i++;
        continue;
      }
      const whole = i + p.length <= b.length;
      const told = first ? undefined : tagOf(b.subarray(i, i + p.length));
      first ??= p;
      if (told) tag = told;
      else if (whole) starts.push({ at: at + i, end: at + i + p.length });
      i += p.length;
    }
    if (last) break;
    at += i;
  }
  // By chance another kind of file has a few.
  const sound = starts.reduce((n, p) => n + p.end - p.at, 0);
  return 2 * sound > file.size - begin ? { starts, first, tag } : undefined;
}

/** What the encoder's tag in the first packet `b` says: the frames it put
 * before the sound and after it; none when it has no tag and is sound. */
function tagOf(b) {
  const at = text(b.subarray(0, 64)).search(/Xing|Info|VBRI/);
  if (at < 0) return undefined;
  if (b[at] === 86) return [0, 0];
  // Its fields come before the encoder's, those that the flags name.
  const flags = b[at + 7];
  const own = at + 8 + (flags & 1 && 4) + (flags & 2 && 4) + (flags & 4 && 100) + (flags & 8 && 4);
  const [x, y, z] = b.subarray(own + 21, own + 24);
  return z === undefined ? [0, 0] : [(x << 4) | (y >> 4), ((y & 15) << 8) | z];
}

/** What `config` has the browser's decoder make of `list`: the samples of each
 * channel. */
async function decode(config, list) {
  const parts = [];
  let failed;
  const decoder = new AudioDecoder({
    output: (sound) => {
      parts.push(Array.from({ length: sound.numberOfChannels }, (_, planeIndex) => {
        const samples = new Float32Array(sound.numberOfFrames);
        sound.copyTo(samples, { planeIndex, format: 'f32-planar' });
        return samples;
      }));
      sound.close();
    },
    error: (error) => (failed = error),
  });
  decoder.configure(config);
  let time = 0;
  for (const data of list) {
    decoder.decode(new EncodedAudioChunk({ type: 'key', timestamp: Math.round(time), data }));
    time += (1e6 * packet(data, 0).frames) / config.sampleRate;
  }
  await decoder.flush().catch((error) => (failed ??= error));
  if (failed) throw new Error(WORDS.SOUND_UNREAD);
  decoder.close();
  return Array.from({ length: config.numberOfChannels }, (_, c) => {
    const all = new Float32Array(parts.reduce((n, part) => n + part[0].length, 0));
    let at = 0;
    for (const part of parts) {
      all.set(part[c] ?? part[0], at);
      at += part[0].length;
    }
    return all;
  });
}

const configOf = ({ rate, channels }) => ({ codec: 'mp3', sampleRate: rate, numberOfChannels: channels });

/** Seven packets of 24 bytes with one click, which a decoder that adds no
 * silence of its own has at `CLICK_AT`. */
export const CLICK = '//MUxAAAAANIAAAAAPlP/p/o/0pnxn8f//MUxAsAAANIAUAAAPjP1D5MQU1FNC4w//MUxBYBqALUAYAAAKqqqqqqqqqqqqqq//MUxBoB8ALoAYAAAKqqqqqqqqqqqqqq//MUxB0AAANIAcAAAKqqqqqqqqqqqqqq//MUxCgAAANIAAAAAKqqqqqqqqqqqqqq//MUxDMAAANIAAAAAKqqqqqqqqqqqqqq';
export const CLICK_AT = 1776;

/** Frames by which this browser's decoder is late: 529 in some, none in
 * others. */
async function lateness() {
  const click = Uint8Array.from(atob(CLICK), (c) => c.charCodeAt(0));
  const [heard] = await decode(configOf({ rate: 24_000, channels: 1 }), Array.from({ length: 7 }, (_, i) => click.subarray(24 * i, 24 * i + 24)));
  const late = heard.reduce((most, x, i) => (Math.abs(x) > Math.abs(heard[most]) ? i : most), 0) - CLICK_AT;
  if (!(late >= 0 && late <= MOST_LATE)) throw new Error(WORDS.SOUND_UNREAD);
  return late;
}
let late;

/** The sound of the MP3 `file`; none for a file that is not one, or where the
 * browser does not decode a few packets of it. */
export async function open(file) {
  const all = await packets(file);
  if (!all) return undefined;
  const { starts, first, tag: [before, after] } = all;
  const told = await globalThis.AudioDecoder?.isConfigSupported(configOf(first)).catch(() => undefined);
  if (!told?.supported) return undefined;
  const { rate, channels } = first;
  const frames = starts.length * first.frames - before - after;
  if (frames <= 0) return undefined;
  return { file, head: join(letters('mp3 '), words(before, first.frames)), channels, rate, frames, starts, size: 2 * file.size };
}

/** What the `head` of an MP3 says, and which of its packets page `n` starts
 * at. */
function placed(head, n) {
  const [before, length] = new Uint32Array(head.slice(4, 12).buffer);
  return { before, length, from: Math.max(Math.floor((n * PAGE - GUARD + before) / length) - RUN_UP, 0) };
}

/** Page `n` as it is kept: its packets and those of its run-up, and enough
 * after them for the latest decoder. */
export function record({ file, head, starts }, n) {
  const { before, length, from } = placed(head, n);
  const to = Math.ceil(((n + 1) * PAGE + GUARD + before + MOST_LATE) / length);
  return read(file, starts[from].at, starts[Math.min(to, starts.length) - 1].end);
}

/** The samples of page `n` with its neighbours' edges, channel after channel,
 * of its `kept` packets. */
async function samples({ head, rate, channels, frames }, kept, n) {
  const { before, length, from } = placed(head, n);
  late ??= lateness().catch((error) => {
    late = undefined;
    throw error;
  });
  const list = [];
  for (let at = 0; at < kept.length;) {
    const p = packet(kept, at);
    if (p) list.push(kept.subarray(at, at + p.length));
    at += p?.length ?? 1;
  }
  const heard = await decode(configOf({ rate, channels }), list);
  // Where the page's first frame, its neighbour's, is in what was decoded.
  const at = n * PAGE - GUARD + before + (await late) - from * length;
  const [start, end] = [Math.max(GUARD - n * PAGE, 0), Math.min(PAGE + 2 * GUARD, frames - n * PAGE + GUARD)];
  const all = new Float32Array(channels * (PAGE + 2 * GUARD));
  heard.forEach((channel, c) => all.set(channel.subarray(at + start, at + end), c * (PAGE + 2 * GUARD) + start));
  // The engine takes no minus zero, nothing next to nothing and none above 8.
  for (let i = 0; i < all.length; i++) {
    const x = all[i];
    if (!(Math.abs(x) >= 2 ** -126)) all[i] = 0;
    else if (Math.abs(x) > 8) all[i] = 8 * Math.sign(x);
  }
  return all;
}

/** Page `n` as the engine reads it, of its `kept` packets. */
export const page = async (sound, kept, n) => (await samples(sound, kept, n)).buffer;

/** What the wave is drawn from of a page's `kept` packets: a WAV's chunks and
 * its data. */
export async function piece(sound, kept, n) {
  const { channels, rate, frames } = sound;
  const all = await samples(sound, kept, n);
  const data = new Float32Array(channels * Math.min(PAGE, frames - n * PAGE));
  for (let i = 0; i < data.length; i++) data[i] = all[(i % channels) * (PAGE + 2 * GUARD) + GUARD + Math.floor(i / channels)];
  const fmt = new Uint8Array(new Uint16Array([3, channels, rate & 0xffff, rate >> 16, 0, 0, 4 * channels, 32]).buffer);
  new DataView(fmt.buffer).setUint32(8, 4 * channels * rate, true);
  return [join(letters('fmt '), words(16), fmt), new Uint8Array(data.buffer)];
}
