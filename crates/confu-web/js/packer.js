// Packs the song with its recordings, or opens such a file, in a worker of
// its own. Started by song.js for one job, and ended after it.
//
// Message from the page: the interface's record, or the file.
// Messages to the page: {file, lacks}, {what, song, sounds} or {error}.

import { open, pack } from './song.js';
import { Sounds } from './sounds.js';

const disk = new Sounds();

async function read(file) {
  const sounds = [];
  const { what, song } = await open(file, async (sound) => sounds.push(await disk.keep(sound)));
  return { what, song, sounds };
}

globalThis.onmessage = async ({ data }) => {
  try {
    globalThis.postMessage(await (data instanceof File ? read(data) : pack(data, disk)));
  } catch (error) {
    globalThis.postMessage({ error: error.message });
  }
};
