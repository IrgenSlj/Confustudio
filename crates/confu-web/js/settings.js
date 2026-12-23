// The device's settings as one file: what the interface hands over, and
// what the page keeps itself, the MIDI devices' setups. Loaded on demand.

const MAX_BYTES = 1024 * 1024;

/** The file's text: what the interface wrote, with the MIDI `setups`. */
export function pack(text, setups) {
  return `${JSON.stringify({ ...JSON.parse(text), midi: setups }, null, 1)}\n`;
}

/** What the text of such a file holds: `{ look, settings, midi }`, the
 * settings as JSON for the interface, which leaves out what it cannot
 * read. Throws a plain sentence for any other file. */
export function unpack(text) {
  let file;
  try {
    file = JSON.parse(text);
  } catch { /* not ours */ }
  if (file?.confustudio !== 'settings' || !file.settings || typeof file.settings !== 'object') {
    throw new Error('It is not a CONFUstudio settings file.');
  }
  const midi = {};
  for (const [key, setup] of Object.entries(file.midi ?? {})) {
    const auto = setup?.auto ?? null;
    const channel = auto === null || (Number.isInteger(auto) && auto >= 0 && auto < 16);
    if (typeof setup?.notes === 'boolean' && channel) midi[key] = { notes: setup.notes, auto };
  }
  const look = typeof file.look === 'string' ? file.look : undefined;
  return { look, settings: JSON.stringify(file.settings), midi };
}

/** What `file`, one the player chose, holds. */
export async function open(file) {
  if (file.size > MAX_BYTES) throw new Error('It is not a CONFUstudio settings file.');
  return unpack(await file.text());
}

/** Hands `text` to the browser to save as a file. */
export function save(text) {
  const link = document.createElement('a');
  link.href = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  link.download = 'confustudio-settings.json';
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
}
