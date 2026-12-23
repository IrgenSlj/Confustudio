// Renders a song to a WAV in a worker of its own, beside the music: the
// engine the page already has, run as fast as it goes, and the WAV writer
// of the take importer. Started by export.js, which ends it to stop it.
//
// Message from the page: {play, tail, rate, start, stop, patch}, the first
// three in frames and samples a second, the rest as bytes.
// Messages to the page: {percent}, {wav} or {error}.

import { load } from './files.js';
import { Wav } from './wav.js';
import { WORDS, fill } from './words.js';

/** Frames a call of the engine. */
const BLOCK = 1024;

/** The WAV of a job as a blob; `progress` hears each new percent. */
export async function render(job, progress) {
  const [x, wav] = await Promise.all([load('confu_web.wasm', WORDS.NO_EXPORT), Wav.begin(job.rate, BLOCK)]);
  const web = x.confu_create(job.rate, BLOCK);
  const put = (bytes) => {
    const at = x.confu_input(web, bytes.length);
    new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes);
    return bytes.length;
  };
  const why = x.confu_load(web, put(job.patch));
  if (why) {
    const text = new Uint8Array(x.memory.buffer, x.confu_error(web), why);
    throw new Error(fill(WORDS.SONG_REFUSED, new TextDecoder().decode(text)));
  }
  while (x.confu_stage(web));

  const frames = job.play + job.tail;
  // What the slowest path lags is left out: the first beat comes first.
  let at = -x.confu_latency(web);
  let left = job.play;
  let told = 0;
  x.confu_apply(web, put(job.start));
  while (at < frames) {
    // It stops on its exact frame.
    const n = Math.min(BLOCK, left || BLOCK, at < 0 ? -at : frames - at);
    if (x.confu_process(web, n) !== n) throw new Error(WORDS.NO_EXPORT);
    if (left && !(left -= n)) x.confu_apply(web, put(job.stop));
    if (at >= 0) {
      const [l, r] = [0, 1].map((c) => new Float32Array(x.memory.buffer, x.confu_output(web, c), n));
      const both = wav.room(n);
      for (let i = 0; i < n; i++) {
        both[2 * i] = l[i];
        both[2 * i + 1] = r[i];
      }
      wav.push(n);
    }
    at += n;
    const percent = Math.floor((100 * Math.max(at, 0)) / frames);
    if (percent > told) progress(told = percent);
  }
  return wav.finish();
}

globalThis.onmessage = async ({ data }) => {
  try {
    const wav = await render(data, (percent) => globalThis.postMessage({ percent }));
    globalThis.postMessage({ wav });
  } catch (error) {
    globalThis.postMessage({ error: error.message });
  }
};
