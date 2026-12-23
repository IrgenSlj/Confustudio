// The device's settings as one file. Loaded on demand.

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
    throw new Error('It is not a CONFUstudio settings file.');
  }
  const look = typeof file.look === 'string' ? file.look : undefined;
  return { look, settings: JSON.stringify(file.settings) };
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
