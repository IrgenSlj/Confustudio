// Decodes and studies recordings in a worker of its own, so that a long one
// holds no frame. Started by take.js for one job, and ended after it.
//
// Message from the page: {file, room}, {sound, room}, {long} or {hash}, where a
// sound is {channels, rate}, as the browser decoded it, and `long` a file that a
// deck plays in pages; with a hash, `wave` asks for that in place of the study.
// Messages to the page: {bytes, wave, card}, for a long one what `bring` in
// long.js says, nothing when this browser does not have the recording, or
// {error}.

import { load } from './files.js';
import { KEY_BYTES } from './host.js';
import { WORDS, fill } from './words.js';

const MAX_WAV_BYTES = 128 * 1024 * 1024;

const importer = () => load('confu_take.wasm', WORDS.NO_IMPORTER);

/** Copies `bytes` in; false when they are more than the module takes. */
function put(x, bytes) {
  // First the room, which may move the memory.
  const at = x.take_input(bytes.length);
  if (at) new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes);
  return at !== 0;
}

/** `count` bytes of what `x` answered, or the reason when it is negative. */
function answer(x, count) {
  const output = new Uint8Array(x.memory.buffer, x.take_output(), Math.abs(count));
  if (count < 0) throw new Error(new TextDecoder().decode(output));
  return output.slice();
}

/** What a player's screen draws of the sound `x` has, and a list. */
const drawn = (x) => ({ wave: answer(x, x.take_wave()), card: answer(x, x.take_card()) });

/** The key of the WAV `file` followed by its canonical PCM, if it is no
 * longer than `room` lets it be, and what a screen draws of it. */
export async function decode(file, room) {
  const long = () => new Error(fill(WORDS.TAKE_SIZE, room.seconds / 60));
  if (file.size > Math.min(room.bytes, MAX_WAV_BYTES)) throw long();
  const x = await importer();
  if (!put(x, new Uint8Array(await file.arrayBuffer()))) throw long();
  const count = x.take_decode(room.seconds);
  if (!count) throw long();
  const bytes = answer(x, count);
  return { bytes, ...drawn(x) };
}

/** `channels` as a WAV of 32-bit floats. A decoder overshoots a loud master:
 * that one is turned down to full scale, so that 24 bits hold it. */
export function wavOf({ channels, rate }) {
  const [count, length] = [channels.length, channels[0].length];
  const bytes = new ArrayBuffer(44 + 4 * count * length);
  const view = new DataView(bytes);
  [[0, 0x52494646], [8, 0x57415645], [12, 0x666d7420], [36, 0x64617461]].forEach(([at, n]) => view.setUint32(at, n));
  [[4, bytes.byteLength - 8], [16, 16], [24, rate], [28, 4 * count * rate], [40, bytes.byteLength - 44]]
    .forEach(([at, n]) => view.setUint32(at, n, true));
  [[20, 3], [22, count], [32, 4 * count], [34, 32]].forEach(([at, n]) => view.setUint16(at, n, true));
  const samples = new Float32Array(bytes, 44);
  let peak = 1;
  for (const channel of channels) {
    for (let i = 0; i < length; i++) if (Math.abs(channel[i]) > peak) peak = Math.abs(channel[i]);
  }
  channels.forEach((channel, c) => {
    for (let i = 0; i < length; i++) samples[i * count + c] = channel[i] / peak;
  });
  return new Blob([bytes]);
}

/** What the screen draws of canonical PCM and cuts it by. */
export async function study(pcm) {
  const x = await importer();
  put(x, pcm);
  return answer(x, x.take_study());
}

/** The study of the recording `hash`, or what a screen draws of it with
 * `wave`; none without that recording. */
async function kept(hash, wave) {
  const { Sounds } = await import('./sounds.js');
  const bytes = await new Sounds().find(hash);
  if (!bytes) return {};
  if (!wave) return { bytes: await study(bytes.subarray(KEY_BYTES)) };
  const x = await importer();
  put(x, bytes);
  return drawn(x);
}

/** Keeps the long `file`; what `bring` says of it. */
async function long(file) {
  const { bring, soundOf } = await import('./long.js');
  return bring(await soundOf(file));
}

globalThis.onmessage = async ({ data }) => {
  try {
    const { file, hash, room, sound, wave } = data;
    const said = await (data.long ? long(data.long) : hash ? kept(hash, wave) : decode(file ?? wavOf(sound), room));
    globalThis.postMessage(said, Object.values(said).flatMap((b) => b?.buffer ?? []));
  } catch (error) {
    globalThis.postMessage({ error: error.message });
  }
};
