// Makes the pages of long recordings in a worker of its own, so that a page
// busy drawing holds no deck up. Started by sounds.js at the first one, and
// asked by the audio thread itself.
//
// Message from the page: {port, files}, the audio thread's line, and the files
// that found no room, [digest, file] each.
// Messages on the line: as those named `want` and `page` in worklet.js.

import { KEY_BYTES, keyOf } from './host.js';
import { Pages, soundOf } from './long.js';
import { Sounds } from './sounds.js';

/** Answers what is asked for on `port` with the pages of `pages`. */
export function answer(port, pages) {
  port.onmessage = async ({ data: { name } }) => {
    const [hash, number] = [keyOf(new Uint8Array(name)), new DataView(name).getUint32(KEY_BYTES, true)];
    // Without one the engine asks again.
    const sound = await pages.page(hash, number).catch(() => undefined);
    port.postMessage({ type: 'page', name, sound }, sound ? [sound] : []);
  };
}

const pages = new Pages(new Sounds());

globalThis.onmessage = ({ data: { port, files } }) => {
  for (const [hash, file] of files) if (!pages.met.has(hash)) pages.met.set(hash, soundOf(file));
  answer(port, pages);
};
