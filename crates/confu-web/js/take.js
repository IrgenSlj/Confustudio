// Asks the importer about recordings, beside the frames. Loaded on demand.

import { ask } from './files.js';
import { ROOM } from './host.js';
import { WORDS, fill } from './words.js';

const start = () => new Worker(new URL('./importer.js', import.meta.url), { type: 'module' });

/** The key of the sound `file` followed by its canonical PCM, if it is no
 * longer than this device takes. */
export async function decodeTake(file, worker = start, browser = OWN) {
  const wav = await waveOf(file, browser);
  return (await ask({ file: wav, room: ROOM }, worker())).bytes;
}

/** The study of the recording `hash` in this browser, for the screen; none
 * when it does not have it. */
export const studyTake = async (hash, worker = start) => (await ask({ hash }, worker())).bytes;

/** `file` as a WAV: one of another kind goes through the browser's decoder,
 * at the rate it was made in, and this once. */
async function waveOf(file, browser) {
  const head = new Uint8Array(await file.slice(0, 4).arrayBuffer());
  if (/^(RIFF|RIFX|RF64)$/.test(text(head, 0))) return file;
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
  return new File([waveFile(sound)], file.name);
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
  const word = (at) => new DataView(b.buffer, b.byteOffset).getUint16(at);
  // A tag with the name and the picture may stand first.
  const tag = text(b, 0).startsWith('ID3') ? 10 + b.slice(6, 10).reduce((n, x) => n * 128 + x, 0) : 0;
  const kind = text(b, tag);
  if (kind === 'fLaC') return (word(tag + 18) << 4) | (b[tag + 20] >> 4);
  if (kind === 'OggS') {
    const packet = 27 + b[26];
    const vorbis = text(b, packet + 1) === 'vorb';
    return vorbis ? new DataView(b.buffer, b.byteOffset).getUint32(packet + 12, true) : 48_000;
  }
  if (text(b, 4) === 'ftyp') {
    for (let at = b.indexOf(109); at >= 0; at = b.indexOf(109, at + 1)) {
      if (text(b, at) === 'mp4a') return full(word(at + 28));
    }
  }
  if (b[tag] === 0xff && (b[tag + 1] & 0xe0) === 0xe0) {
    const [version, layer] = [(b[tag + 1] >> 3) & 3, (b[tag + 1] >> 1) & 3];
    if (layer === 0) return full(AAC[(b[tag + 2] >> 2) & 15]);
    return (MP3[(b[tag + 2] >> 2) & 3] ?? 48_000) / [4, 1, 2, 1][version];
  }
  return 48_000;
}
const MP3 = [44_100, 48_000, 32_000];
const AAC = [96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000];
/** A file that names half its rate has the upper half of its sound apart. */
const full = (rate) => (rate > 24_000 ? rate : 2 * rate || 48_000);

/** `sound` as a WAV of 32-bit floats. A decoder overshoots a loud master:
 * that one is turned down to full scale, so that 24 bits hold it. */
function waveFile(sound) {
  const { numberOfChannels: count, length, sampleRate: rate } = sound;
  const bytes = new ArrayBuffer(44 + 4 * count * length);
  const view = new DataView(bytes);
  [[0, 0x52494646], [8, 0x57415645], [12, 0x666d7420], [36, 0x64617461]].forEach(([at, n]) => view.setUint32(at, n));
  [[4, bytes.byteLength - 8], [16, 16], [24, rate], [28, 4 * count * rate], [40, bytes.byteLength - 44]]
    .forEach(([at, n]) => view.setUint32(at, n, true));
  [[20, 3], [22, count], [32, 4 * count], [34, 32]].forEach(([at, n]) => view.setUint16(at, n, true));
  const samples = new Float32Array(bytes, 44);
  let peak = 1;
  for (let c = 0; c < count; c++) {
    sound.getChannelData(c).forEach((x, i) => {
      samples[i * count + c] = x;
      peak = Math.max(peak, Math.abs(x));
    });
  }
  if (peak > 1) samples.forEach((x, i) => { samples[i] = x / peak; });
  return bytes;
}
