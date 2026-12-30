// Compressed recordings as a deck plays them in pages (long.js): a page is a
// few packets, which the browser's own decoder makes sound of. What mp3.js and
// m4a.js share. Loaded on demand.

import { GUARD, PAGE, join, letters, words } from './pcm.js';
import { WORDS } from './words.js';

/** Frames by which a decoder may be late. */
export const MOST_LATE = 1152;
/** Frames of a page with its neighbours' edges. */
const EDGED = PAGE + 2 * GUARD;

/** Whether this browser decodes packets of `config`. */
export const takes = async (config) => !!(await globalThis.AudioDecoder?.isConfigSupported(config).catch(() => undefined))?.supported;

/** What `config` has the browser's decoder make of `list`, packets of `length`
 * frames: the samples of each channel. */
export async function decode(config, list, length) {
  const parts = [];
  let failed;
  const decoder = new AudioDecoder({
    output: (sound) => {
      parts.push(Array.from({ length: sound.numberOfChannels }, (_, planeIndex) => {
        const samples = new Float32Array(sound.numberOfFrames);
        sound.copyTo(samples, { planeIndex, format: 'f32-planar' });
        return samples;
      }));
      sound.close();
    },
    error: (error) => (failed = error),
  });
  decoder.configure(config);
  list.forEach((data, i) => decoder.decode(new EncodedAudioChunk({ type: 'key', timestamp: Math.round((i * length * 1e6) / config.sampleRate), data })));
  await decoder.flush().catch((error) => (failed ??= error));
  if (failed) throw new Error(WORDS.SOUND_UNREAD);
  decoder.close();
  return Array.from({ length: config.numberOfChannels }, (_, c) => {
    const all = new Float32Array(parts.reduce((n, part) => n + part[0].length, 0));
    let at = 0;
    for (const part of parts) {
      all.set(part[c] ?? part[0], at);
      at += part[0].length;
    }
    return all;
  });
}

/** What the `head` of a sound says, `before` its frames of silence before the
 * first and `length` those of a packet, and `from`, the packet that page `n`
 * is decoded from. */
function placed(head, n, runUp) {
  const [before, length] = new Uint32Array(head.slice(4, 12).buffer);
  return { before, length, from: Math.max(Math.floor((n * PAGE - GUARD + before) / length) - runUp, 0) };
}

/** The pages of a format: `configOf` a sound for the decoder, `gather` the
 * bytes of packets of a file, `split` them again, and the frames of silence,
 * its `lateness`, that this browser's decoder puts first. It decodes `runUp`
 * packets before the first that is heard. */
export function compressed({ configOf, gather, lateness, runUp, split }) {
  /** The samples of page `n` with its neighbours' edges, channel after
   * channel, of its `kept` packets. */
  async function samples(sound, kept, n) {
    const { head, channels, frames } = sound;
    const { before, length, from } = placed(head, n, runUp);
    const [late, heard] = [await lateness(), await decode(configOf(sound), split(kept), length)];
    // Where the page's first frame, its neighbour's, is in what was decoded.
    const at = n * PAGE - GUARD + before + late - from * length;
    const [start, end] = [Math.max(GUARD - n * PAGE, 0), Math.min(EDGED, frames - n * PAGE + GUARD)];
    const all = new Float32Array(channels * EDGED);
    heard.forEach((channel, c) => all.set(channel.subarray(at + start, at + end), c * EDGED + start));
    // The engine takes no minus zero, nothing next to nothing and none above 8.
    for (let i = 0; i < all.length; i++) {
      const x = all[i];
      if (!(Math.abs(x) >= 2 ** -126)) all[i] = 0;
      else if (Math.abs(x) > 8) all[i] = 8 * Math.sign(x);
    }
    return all;
  }

  return {
    /** Page `n` as it is kept: its packets and those of its run-up, and
     * enough after them for the latest decoder. */
    record({ file, head, starts }, n) {
      const { before, length, from } = placed(head, n, runUp);
      const to = Math.ceil(((n + 1) * PAGE + GUARD + before + MOST_LATE) / length);
      return gather(file, starts.slice(from, to));
    },

    /** Page `n` as the engine reads it, of its `kept` packets. */
    page: async (sound, kept, n) => (await samples(sound, kept, n)).buffer,

    /** What the wave is drawn from of a page's `kept` packets: a WAV's chunks
     * and its data. */
    async piece(sound, kept, n) {
      const { channels, rate, frames } = sound;
      const all = await samples(sound, kept, n);
      const data = new Float32Array(channels * Math.min(PAGE, frames - n * PAGE));
      for (let i = 0; i < data.length; i++) data[i] = all[(i % channels) * EDGED + GUARD + Math.floor(i / channels)];
      const fmt = new Uint8Array(16);
      const view = new DataView(fmt.buffer);
      [[0, 3], [2, channels], [12, 4 * channels], [14, 32]].forEach(([at, x]) => view.setUint16(at, x, true));
      [[4, rate], [8, 4 * channels * rate]].forEach(([at, x]) => view.setUint32(at, x, true));
      return [join(letters('fmt '), words(16), fmt), new Uint8Array(data.buffer)];
    },
  };
}
