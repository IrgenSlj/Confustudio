// The song as a `.confu` file: packs and saves it, and opens one, or a
// song file of any earlier version. Loaded on demand.

import { hand, load } from './files.js';
import { WORDS } from './words.js';

/** What `call` makes of `bytes` in the song file module `w`; throws the
 * module's own reason. */
function run(w, call, bytes) {
  const at = w.file_input(bytes.length);
  if (!at) throw new Error(WORDS.LONG_SONG);
  new Uint8Array(w.memory.buffer, at, bytes.length).set(bytes);
  const n = w[call]();
  const out = new Uint8Array(w.memory.buffer, w.file_output(), Math.abs(n)).slice();
  if (n < 0) throw new Error(new TextDecoder().decode(out));
  return out;
}

const module = () => load('confu_file.wasm', WORDS.NO_SONG_FILES);

/** The file in the interface's record (`wire::output::SAVE_SONG`). */
export async function pack(record, w) {
  const v = new DataView(record.buffer, record.byteOffset, record.byteLength);
  const song = 4 + v.getUint32(0, true);
  const name = new TextDecoder().decode(record.subarray(4, song));
  const bytes = run(w ?? (await module()), 'file_pack', record.subarray(song));
  // No type of ours: a phone would not know what to do with it.
  return new File([bytes], name, { type: 'application/octet-stream' });
}

/** Saves the song in the record; its file's name, or nothing when the
 * phone's sheet was closed without a choice. */
export async function save(record) {
  const file = await pack(record);
  return (await hand(file)) ? file.name : undefined;
}

/** What `file`, one the player chose, holds: `{ newer, song }`, the song
 * as JSON bytes in the current format. */
export async function open(file, w) {
  const out = run(w ?? (await module()), 'file_open', new Uint8Array(await file.arrayBuffer()));
  return { newer: out[0] !== 0, song: out.subarray(1) };
}
