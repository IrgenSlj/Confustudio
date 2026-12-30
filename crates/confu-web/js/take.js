// Asks the importer about recordings, beside the frames. Loaded on demand.

import { ask } from './files.js';
import { ROOM } from './host.js';
import { WORDS, fill } from './words.js';

const start = () => new Worker(new URL('./importer.js', import.meta.url), { type: 'module' });

/** The key of the sound `file` followed by its canonical PCM as `bytes`, if it
 * is no longer than this device takes, the `wave` a player's screen draws of
 * it and the `card` a list does. */
export async function decodeTake(file, worker = start, browser = OWN) {
  const [job, moved] = await jobOf(file, browser);
  return ask({ ...job, room: ROOM }, worker(), moved);
}

/** Has the browser keep the long `file`; what `bring` in long.js says. */
export const keepLong = (file, worker = start) => ask({ long: file }, worker());

/** The `wave` and `card` of the recording `hash` in this browser. */
export const drawTake = (hash, worker = start) => ask({ hash, wave: true }, worker());

/** The study of the recording `hash` in this browser, for the screen; none
 * when it does not have it. */
export const studyTake = async (hash, worker = start) => (await ask({ hash }, worker())).bytes;

/** What the importer gets of `file`, and which of it is handed over: a WAV as
 * it is, one of another kind as the browser's decoder reads it, at the rate it
 * was made in, and this once. */
async function jobOf(file, browser) {
  const head = new Uint8Array(await file.slice(0, 4).arrayBuffer());
  if (/^(RIFF|RIFX|RF64)$/.test(text(head, 0))) return [{ file }];
  const seconds = await browser.seconds(file);
  // Its length first: an hour of it would not fit in a phone's memory.
  if (seconds > ROOM.seconds) throw new Error(fill(WORDS.TAKE_SIZE, ROOM.seconds / 60));
  const bytes = await file.arrayBuffer();
  let sound;
  try {
    sound = await browser.decode(bytes, rateOf(new Uint8Array(bytes)));
  } catch {
    throw new Error(WORDS.SOUND_UNREAD);
  }
  const channels = Array.from({ length: sound.numberOfChannels }, (_, c) => sound.getChannelData(c));
  return [{ sound: { channels, rate: sound.sampleRate } }, channels.map((channel) => channel.buffer)];
}

const OWN = {
  /** Seconds `file` says it lasts; 0 when the browser cannot tell. */
  seconds: (file) => new Promise((resolve) => {
    const sound = new globalThis.Audio();
    const url = URL.createObjectURL(file);
    const end = () => {
      URL.revokeObjectURL(url);
      resolve(Number.isFinite(sound.duration) ? sound.duration : 0);
    };
    sound.onloadedmetadata = sound.onerror = end;
    setTimeout(end, 3000);
    sound.preload = 'metadata';
    sound.src = url;
  }),
  decode: (bytes, rate) => new OfflineAudioContext(1, 1, rate).decodeAudioData(bytes),
};

const text = (bytes, at) => String.fromCharCode(...bytes.subarray(at, at + 4));

/** The rate the sound in `b` was made in, which a browser does not say: it
 * would change it to its own. 48 kHz where the file does not tell. */
export function rateOf(b) {
  const view = new DataView(b.buffer, b.byteOffset);
  const word = (at) => view.getUint16(at);
  // A tag with the name and the picture may stand first.
  const tag = text(b, 0).startsWith('ID3') ? 10 + b.slice(6, 10).reduce((n, x) => n * 128 + x, 0) : 0;
  const kind = text(b, tag);
  if (kind === 'fLaC') return (word(tag + 18) << 4) | (b[tag + 20] >> 4);
  if (kind === 'OggS') {
    const packet = 27 + b[26];
    const vorbis = text(b, packet + 1) === 'vorb';
    return vorbis ? view.getUint32(packet + 12, true) : 48_000;
  }
  if (text(b, 4) === 'ftyp') {
    // The sound itself, tens of megabytes, may come before what tells of it.
    let at = 0;
    while (/ftyp|wide|free|mdat/.test(text(b, at + 4)) && view.getUint32(at) >= 8) at += view.getUint32(at);
    for (; at + 68 <= b.length; at++) {
      // Lossless: the place both have for the rate ends at 65,535.
      if (b[at] === 97 && text(b, at) === 'alac' && text(b, at + 36) === 'alac') return view.getUint32(at + 64);
      if (b[at] === 109 && text(b, at) === 'mp4a') return full(word(at + 28));
    }
  }
  if (kind === 'FORM') {
    let at = 12;
    while (at + 26 < b.length && text(b, at) !== 'COMM') at += 8 + view.getUint32(at + 4) + (b[at + 7] & 1);
    // An 80-bit float: its exponent, then the upper half of its digits.
    if (at + 26 < b.length) return view.getUint32(at + 18) * 2 ** (word(at + 16) - 16_414);
  }
  if (b[tag] === 0xff && (b[tag + 1] & 0xe0) === 0xe0) {
    const [version, layer] = [(b[tag + 1] >> 3) & 3, (b[tag + 1] >> 1) & 3];
    if (layer === 0) return full(AAC[(b[tag + 2] >> 2) & 15]);
    return (MP3[(b[tag + 2] >> 2) & 3] ?? 48_000) / [4, 1, 2, 1][version];
  }
  return 48_000;
}
export const MP3 = [44_100, 48_000, 32_000];
export const AAC = [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000];
/** A file that names half its rate has the upper half of its sound apart. */
const full = (rate) => (rate > 24_000 ? rate : 2 * rate || 48_000);
