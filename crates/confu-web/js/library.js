// The library: the recordings this browser keeps, as the interface lists them,
// and their way onto a player and into the song. Loaded on demand.

import { KEY_BYTES, keyOf } from './host.js';
import { decodeTake, drawTake } from './take.js';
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
  await audio.prepareTake(bytes, () => ui.take({ hash: keyOf(bytes), bytes: bytes.length - KEY_BYTES, name, wave }, 0));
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
    ui.take({ hash, bytes: take ? bytes.length - KEY_BYTES : 0, name, wave }, 4 + id);
  }
  return gone;
}

/** The take in `file`, kept if there is room; `loose` when there is not. */
async function fresh(file, sounds, decode = decodeTake) {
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

/** Gives the song `from`, a file or the digest of a kept recording, `to` as
 * `ui.take` has it; what to say. */
export async function sample(from, to, page) {
  const { audio, ui, sounds } = page;
  const kept = typeof from === 'string';
  const sound = kept ? (await sounds.list()).find(({ hash }) => hash === from) : await sounds.import(from, (file) => decodeTake(file));
  if (!sound) throw new Error(WORDS.TAKE_GONE);
  audio?.found(sound.hash);
  ui.take(sound, to);
  if (!kept) await list(page);
  // It is the only copy the song has: the browser should not clear it.
  return fill((await stays()) ? WORDS.SOUND_LOADED : WORDS.SOUND_LOOSE, sound.name);
}
