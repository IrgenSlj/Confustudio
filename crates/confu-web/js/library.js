// The library: the recordings this browser keeps, as the interface lists them,
// and their way onto a player and into the song. Loaded on demand.

import { KEY_BYTES, ROOM, keyOf } from './host.js';
import { isLong, soundOf } from './long.js';
import { sizeOf } from './sounds.js';
import { decodeTake, drawTake, keepLong } from './take.js';
import { WORDS, fill } from './words.js';

/** Has the browser keep what it stores: whether it will. It may ask the
 * listener, who may not answer. */
const stays = () => Promise.race([
  Promise.resolve(navigator.storage?.persist?.()).catch(() => false),
  new Promise((done) => setTimeout(done, 1000)),
]);

/** Hands the interface the library. */
export async function list({ ui, sounds }) {
  ui.library(await sounds.list());
}

/** Loads `from`, a file or the digest of a kept recording, on the player that
 * asked; what to say. A take that finds no room to be kept plays all the
 * same. */
export async function play(from, page) {
  const { audio, ui, sounds } = page;
  const take = typeof from === 'string' ? await sounds.take(from, drawTake) : await fresh(from, sounds);
  if (!take) throw new Error(WORDS.TAKE_GONE);
  const { name, bytes, wave, loose } = take;
  await audio.prepareTake(bytes, () => ui.take({ hash: keyOf(bytes), bytes: sizeOf(bytes), name, wave }, 0));
  if (!loose) {
    stays();
    await list(page);
  }
  return fill(loose ? WORDS.TAKE_LOOSE : WORDS.TAKE_LOADED, name);
}

/** Puts the takes back on the players that had them, by `text`, what the page
 * kept of the studio: whether one is no longer in this browser. Their sounds
 * reach the engine as the song's do. */
export async function recall(text, { ui, sounds }) {
  let gone = false;
  for (const { id, hash } of JSON.parse(text).decks ?? []) {
    if (!hash) continue;
    // One that cannot be read now may be at the next visit.
    const take = await sounds.take(hash, drawTake).catch(() => null);
    if (take === null) continue;
    gone ||= !take;
    const { bytes, name, wave } = take ?? {};
    ui.take({ hash, bytes: take ? sizeOf(bytes) : 0, name, wave }, 4 + id);
  }
  return gone;
}

/** The take in `file`, kept if there is room; `loose` when there is not. */
async function fresh(file, sounds, decode = decodeTake) {
  const sound = await soundOf(file);
  if (sound && isLong(sound)) return paged(sound, sounds);
  let made;
  const once = () => (made ??= decode(file));
  try {
    const { hash, name } = await sounds.import(file, once);
    return made ? { ...(await made), name } : await sounds.take(hash, drawTake);
  } catch {
    // Its own reason first, when it is the file that cannot be read.
    return { ...(await once()), name: file.name, loose: true };
  }
}

/** The long `sound`, which a deck plays in pages: `bytes` is its key and
 * header alone. */
async function paged(sound, sounds) {
  const { hash, header, name, wave, loose } = await keepLong(sound.file);
  if (loose) (await sounds.pages()).met.set(hash, sound);
  const bytes = new Uint8Array(KEY_BYTES + header.length);
  bytes.set(hash.match(/../g).map((b) => parseInt(b, 16)));
  bytes.set(header, KEY_BYTES);
  return { name, bytes, wave, loose };
}

/** Takes the recording `hash` from the library; what to say. What is
 * `played`, on a deck or in the open song, or named by a song this browser
 * keeps in `shelf` stays on the disk. */
export async function forget({ hash, played }, page, shelf) {
  const { sounds } = page;
  const name = (await sounds.list()).find((sound) => sound.hash === hash)?.name ?? '';
  await sounds.forget(hash, played || (await shelf.names(hash)));
  await list(page);
  return fill(WORDS.TAKE_FORGOTTEN, name);
}

const tooLong = () => new Error(fill(WORDS.TAKE_SIZE, ROOM.seconds / 60));

/** Gives the song `from`, a file or the digest of a kept recording, `to` as
 * `ui.take` has it; what to say. */
export async function sample(from, to, page) {
  const { audio, ui, sounds } = page;
  const kept = typeof from === 'string';
  const found = !kept && (await soundOf(from));
  if (found && isLong(found)) throw tooLong();
  const sound = kept ? (await sounds.list()).find(({ hash }) => hash === from) : await sounds.import(from, (file) => decodeTake(file));
  if (!sound) throw new Error(WORDS.TAKE_GONE);
  if (sound.long) throw tooLong();
  audio?.found(sound.hash);
  ui.take(sound, to);
  if (!kept) await list(page);
  // It is the only copy the song has: the browser should not clear it.
  return fill((await stays()) ? WORDS.SOUND_LOADED : WORDS.SOUND_LOOSE, sound.name);
}
