// The device's settings as one file, the player's presets as another, and a
// scale to tune by.
// Loaded on demand.

import { download, hand } from './files.js';
import { WORDS } from './words.js';

const MAX_BYTES = 1024 * 1024;

/** The file's text for what the interface wrote, laid out to be read. */
export function pack(text) {
  return `${JSON.stringify(JSON.parse(text), null, 1)}\n`;
}

/** What the text of such a file holds: `{ look, settings }`, the settings
 * as JSON for the interface, which leaves out what it cannot read. Throws a
 * plain sentence for any other file. */
export function unpack(text) {
  let file;
  try {
    file = JSON.parse(text);
  } catch { /* not ours */ }
  if (file?.confustudio !== 'settings' || !file.settings || typeof file.settings !== 'object') {
    throw new Error(WORDS.NOT_SETTINGS);
  }
  const look = typeof file.look === 'string' ? file.look : undefined;
  return { look, settings: JSON.stringify(file.settings) };
}

/** What `file`, one the player chose, holds. */
export async function open(file) {
  if (file.size > MAX_BYTES) throw new Error(WORDS.NOT_SETTINGS);
  return unpack(await file.text());
}

const named = (text, name) => new File([text], name, { type: 'application/json' });

/** Hands `text` to the browser to save as a file. */
export function save(text) {
  download(named(text, 'confustudio-settings.json'));
}

/** Saves or shares the presets the interface wrote; the file's name, or
 * nothing when the person chose no place for it. */
export async function savePresets(text) {
  const file = named(pack(text), 'confustudio-presets.json');
  return (await hand(file)) ? file.name : undefined;
}

/** The bytes of a file of presets, for the interface, which says when it is
 * none: one cut at the most there can be is none. */
export async function presets(file) {
  return new Uint8Array(await file.slice(0, MAX_BYTES).arrayBuffer());
}

/** What a scale tunes by, for the interface: the name of its file, its text
 * and that of the keyboard map chosen with it, a zero between. */
export async function scale(files) {
  const map = files.find((file) => /\.kbm$/i.test(file.name));
  const keys = files.find((file) => file !== map);
  if (!keys) throw new Error(WORDS.NO_SCALE);
  const texts = [keys, map].filter(Boolean).map((file) => file.slice(0, MAX_BYTES).text());
  return new TextEncoder().encode([keys.name.replace(/\.\w+$/, ''), ...await Promise.all(texts)].join('\0'));
}
