// Packs the song with its recordings, in a worker of its own. Started by
// song.js for one save, and ended after it.
//
// Message from the page: the interface's record.
// Messages to the page: {file, lacks} or {error}.

import { pack } from './song.js';
import { Sounds } from './sounds.js';

globalThis.onmessage = async ({ data }) => {
  try {
    globalThis.postMessage(await pack(data, new Sounds()));
  } catch (error) {
    globalThis.postMessage({ error: error.message });
  }
};
