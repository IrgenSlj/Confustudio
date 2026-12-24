// Decode prepared audio on demand using the same PCM importer as the CLI.

import { ROOM } from './host.js';
import { WORDS, fill } from './words.js';

const MAX_WAV_BYTES = 128 * 1024 * 1024;

/** The sample key followed by canonical PCM, of a sound no longer than this
 * device takes. This private instance and its input/output buffers can go as
 * soon as the PCM has been copied. */
export async function decodeTake(file, room = ROOM) {
  const long = () => new Error(fill(WORDS.TAKE_SIZE, room.seconds / 60));
  if (file.size > Math.min(room.bytes, MAX_WAV_BYTES)) throw long();
  const response = await fetch('confu_take.wasm');
  if (!response.ok) throw new Error(WORDS.NO_IMPORTER);
  const { instance } = await (WebAssembly.instantiateStreaming
    ? WebAssembly.instantiateStreaming(response, {})
    : WebAssembly.instantiate(await response.arrayBuffer(), {}));
  const x = instance.exports;
  const wav = new Uint8Array(await file.arrayBuffer());
  const input = x.take_input(wav.length);
  if (!input) throw long();
  new Uint8Array(x.memory.buffer, input, wav.length).set(wav);
  const count = x.take_decode(room.seconds);
  if (!count) throw long();
  const output = new Uint8Array(x.memory.buffer, x.take_output(), Math.abs(count));
  if (count < 0) throw new Error(new TextDecoder().decode(output));
  return output.slice();
}
