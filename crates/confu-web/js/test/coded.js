// Compressed recordings to test with (`pl1.media`): a stand-in for a browser's
// decoder, whose own is asked in sampler.js, and what every format must do.

import assert from 'node:assert/strict';
import { bring, soundOf } from '../long.js';
import { Sounds } from '../sounds.js';
import { Disk } from './disk.js';
import { run, start, until } from './running.js';

const [PAGE, GUARD] = [32_768, 128];
const EDGED = PAGE + 2 * GUARD;

/** The sample of the file at `frame`, the encoder's silence counted: noise,
 * and now and then what a decoder makes of silence or of a loud master. */
const ODD = [-0, 1e-40, -1e-40, 1.5, -9, NaN];
const level = (frame, channel) => ODD[frame % 5000] ?? (((frame + 7 * channel) * 7919) % 65_536 - 32_768) / 32_768;
/** What the engine takes of it. */
const TAKEN = [0, 0, 0, 1.5, -8, 0];
export const taken = (frame, channel) => TAKEN[frame % 5000] ?? level(frame, channel);

/** A browser's decoder of `codec`, packets of `length` frames whose `number`
 * they say: `late` frames of silence first, and nothing of a packet whose
 * `leans` before it it was not given. `click` is where the built-in one is. */
export const decoderOf = ({ codec, length, leans, number, late = 0, click }) => class {
  static isConfigSupported = async (config) => ({ supported: config.codec === codec });

  constructor({ output }) {
    this.output = output;
    this.fed = [];
  }

  configure(config) {
    this.config = config;
  }

  decode({ data }) {
    this.fed.push(data);
  }

  async flush() {
    const { sampleRate, numberOfChannels } = this.config;
    const clicks = click !== undefined && sampleRate === 24_000;
    const numberOfFrames = clicks ? 576 : length;
    const first = clicks ? 0 : number(this.fed[0]);
    this.fed.forEach((data, i) => {
      if (!clicks) assert.equal(number(data), first + i, 'one after the other');
      const at = (first + i) * numberOfFrames;
      const sample = (f, c) => {
        if (clicks) return f === click ? 0.2 : 0;
        return f >= 0 && (first === 0 || Math.floor(f / length) >= first + leans) ? level(f, c) : 0;
      };
      this.output({
        numberOfFrames,
        numberOfChannels,
        copyTo: (to, { planeIndex }) => to.forEach((_, k) => (to[k] = sample(at + k - late, planeIndex))),
        close() {},
      });
    });
  }

  close() {}
};
globalThis.EncodedAudioChunk = class {
  constructor(chunk) {
    Object.assign(this, chunk);
  }
};

/** That each page of `sound` is what the whole file has there, `sample` by
 * sample, after the `before` frames of silence its encoder put first. */
export async function whole(format, sound, before, sample = taken) {
  const { channels, frames } = sound;
  for (let n = 0; n * PAGE < frames; n++) {
    const page = new Float32Array(await format.page(sound, await format.record(sound, n), n));
    assert.equal(page.length, channels * EDGED);
    const wrong = page.findIndex((x, i) => {
      const f = n * PAGE - GUARD + (i % EDGED);
      return !Object.is(x, f >= 0 && f < frames ? Math.fround(sample(f + before, Math.floor(i / EDGED))) : 0);
    });
    assert.equal(wrong, -1, `page ${n}, sample ${wrong}`);
  }
}

/** The same `frames` of two channels as a WAV of floats. */
export function wavOf(frames, rate, before, sample = taken) {
  const samples = Float32Array.from({ length: 2 * frames }, (_, i) => sample((i >> 1) + before, i % 2));
  const fmt = new DataView(new ArrayBuffer(44));
  [0x52494646, 0, 0x57415645, 0x666d7420].forEach((n, i) => fmt.setUint32(4 * i, n));
  fmt.setUint32(36, 0x64617461);
  [[4, 36 + 8 * frames], [16, 16], [24, rate], [28, 8 * rate], [40, 8 * frames]].forEach(([at, n]) => fmt.setUint32(at, n, true));
  [[20, 3], [22, 2], [32, 8], [34, 32]].forEach(([at, n]) => fmt.setUint16(at, n, true));
  return new File([fmt, samples], 'mix.wav');
}

/** That a deck of the real engine plays `file`, from the disk and, where that
 * has no room, from the file itself. */
export async function plays(t, file, before, sample = taken) {
  const { context, audio } = await start(t);
  for (const room of [Infinity, 1]) {
    const disk = new Disk();
    const sounds = new Sounds(disk);
    await sounds.list();
    disk.room = room;
    const sound = await soundOf(file);
    const { hash, header, loose } = await bring(sound, sounds);
    assert.equal(loose, room === 1);
    if (loose) (await sounds.pages()).met.set(hash, sound);
    audio.pages = (of, n) => sounds.page(of, n);
    const key = Uint8Array.from(hash.match(/../g), (b) => parseInt(b, 16));
    const bytes = new Uint8Array([...key, ...header]);
    const size = 16 + 8 * sound.frames;
    const deck = { slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...new Uint16Array(key.buffer)]] };
    await until(context, audio.prepareTake(bytes, () => {}));
    await until(context, audio.load(JSON.stringify({ tempo: 120, modules: [deck], cables: [], output: [0, 'l', 'r'], assets: { [hash]: size } })));
    await run(context, 1);
    const block = context.lastBlock[0];
    // The noise says where in the file it is, and goes on from there.
    let at = before;
    while (at < before + 2 * sound.rate && !block.slice(0, 16).every((x, i) => x === Math.fround(sample(at + i, 0)))) at++;
    assert.ok(at > before + sound.rate / 4 && at < before + 2 * sound.rate, `the deck plays the sound of the file, found at ${at}`);
  }
}
