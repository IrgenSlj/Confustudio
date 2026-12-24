// Decodes and studies recordings in a worker of its own, so that a long one
// holds no frame. Started by take.js for one job, and ended after it.
//
// Message from the page: {file, room} or {hash}.
// Messages to the page: {bytes}, nothing when this browser does not have the
// recording, or {error}.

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

/** The key of the WAV `file` followed by its canonical PCM, if it is no
 * longer than `room` lets it be. */
export async function decode(file, room) {
  const long = () => new Error(fill(WORDS.TAKE_SIZE, room.seconds / 60));
  if (file.size > Math.min(room.bytes, MAX_WAV_BYTES)) throw long();
  const x = await importer();
  if (!put(x, new Uint8Array(await file.arrayBuffer()))) throw long();
  const count = x.take_decode(room.seconds);
  if (!count) throw long();
  return answer(x, count);
}

/** What the screen draws of canonical PCM and cuts it by. */
export async function study(pcm) {
  const x = await importer();
  put(x, pcm);
  return answer(x, x.take_study());
}

/** The study of the recording `hash`; none without that recording. */
async function kept(hash) {
  const { Sounds } = await import('./sounds.js');
  const bytes = await new Sounds().find(hash);
  return bytes && study(bytes.subarray(KEY_BYTES));
}

globalThis.onmessage = async ({ data }) => {
  try {
    const bytes = await (data.file ? decode(data.file, data.room) : kept(data.hash));
    globalThis.postMessage({ bytes }, bytes ? [bytes.buffer] : []);
  } catch (error) {
    globalThis.postMessage({ error: error.message });
  }
};
