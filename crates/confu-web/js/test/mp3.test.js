// Long MP3s (`pl1.media`): a page decoded by itself is that of the whole file,
// however late the browser's decoder is. The decoder here is a stand-in; a
// browser's own is asked in sampler.js.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { decode } from '../importer.js';
import { bring, soundOf } from '../long.js';
import { CLICK_AT } from '../mp3.js';
import { Sounds } from '../sounds.js';
import { WORDS } from '../words.js';
import { Disk } from './disk.js';
import { run, start, until } from './running.js';
import { served } from './site.js';

const [PAGE, GUARD, LENGTH, RATE] = [32_768, 128, 1152, 48_000];
const module = served('confu_take.wasm');
globalThis.fetch = async () => new Response(module);

/** The sample of the file at `frame`, the encoder's silence counted: noise,
 * and now and then what a decoder makes of silence or of a loud master. */
const ODD = [-0, 1e-40, -1e-40, 1.5, -9, NaN];
const level = (frame, channel) => ODD[frame % 5000] ?? (((frame + 7 * channel) * 7919) % 65_536 - 32_768) / 32_768;
/** What the engine takes of it. */
const TAKEN = [0, 0, 0, 1.5, -8, 0];
const taken = (frame, channel) => TAKEN[frame % 5000] ?? level(frame, channel);

/** Packet `n` of a stereo file at 128 kbit/s, which names itself. */
function packet(n, header = 0xfffb9404) {
  const padded = n % 25 === 0;
  const b = new Uint8Array(384 + padded);
  const view = new DataView(b.buffer);
  view.setUint32(0, header | (padded << 9));
  view.setUint32(100, n);
  return b;
}

/** The first packet, in which an encoder says how much silence it put `before`
 * the sound and `after` it. */
function tag(before, after) {
  const b = packet(1).fill(0, 4);
  b.set(new TextEncoder().encode('Info'), 36);
  b[43] = 15;
  b.set([before >> 4, ((before & 15) << 4) | (after >> 8), after & 255], 36 + 120 + 21);
  return b;
}

/** A name and a picture of over a megabyte in which another MP3 stands, and an
 * end of the old kind. */
const picture = () => {
  const b = new Uint8Array(10 + 80 * 128 * 128);
  b.set([73, 68, 51, 4, 0, 0, 0, 80, 0, 0]);
  for (let n = 1; n < 20; n++) b.set(packet(n, 0xfffb9004), 1000 + 417 * n);
  return b;
};
const end = new Uint8Array(128).fill(0xff).fill(32, 0, 60);

/** Browsers' decoders: `late` frames of silence first, and nothing of a packet
 * whose nine before it they were not given. */
const decoder = (late) => class {
  static made = 0;

  static isConfigSupported = async (config) => ({ supported: config.codec === 'mp3' && config.numberOfChannels <= 2 });

  constructor({ output }) {
    this.output = output;
    this.fed = [];
    this.constructor.made++;
  }

  configure(config) {
    this.config = config;
  }

  decode({ data }) {
    this.fed.push(data);
  }

  async flush() {
    const { sampleRate, numberOfChannels } = this.config;
    const clicks = sampleRate === 24_000;
    const length = clicks ? 576 : LENGTH;
    const number = (data) => new DataView(data.buffer, data.byteOffset).getUint32(100);
    const first = clicks ? 0 : number(this.fed[0]);
    this.fed.forEach((data, i) => {
      if (!clicks) assert.equal(number(data), first + i, 'one after the other');
      const at = (first + i) * length;
      const sample = (f, c) => {
        if (clicks) return f === CLICK_AT ? 0.2 : 0;
        const of = Math.floor(f / length);
        return f >= 0 && (first === 0 || of >= first + 9) ? level(f, c) : 0;
      };
      this.output({
        numberOfFrames: length,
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

/** Three pages and a bit, in more than one look at the file. */
const [PACKETS, BEFORE, AFTER] = [2800, 576, 1000];
const packets = Array.from({ length: PACKETS }, (_, n) => packet(n));
const mix = () => new File([picture(), tag(BEFORE, AFTER), ...packets, end], 'mix.mp3');

test('pl1.media: a page of an MP3 is that of the whole file, in a browser that decodes late too', async (t) => {
  t.after(() => delete globalThis.AudioDecoder);
  const frames = PACKETS * LENGTH - BEFORE - AFTER;
  const channels = [0, 1].map((c) => Float32Array.from({ length: frames }, (_, f) => taken(f + BEFORE, c)));
  const said = [];
  for (const late of [0, 529]) {
    globalThis.AudioDecoder = decoder(late);
    // Another browser, which has yet to find out how late its decoder is.
    const format = await import(`../mp3.js?late=${late}`);
    const sound = await format.open(mix());
    assert.deepEqual([sound.frames, sound.rate, sound.channels], [frames, RATE, 2]);
    const { hash, loose, wave, header } = await bring({ format, ...sound }, new Sounds(new Disk()));
    assert.equal(loose, false);
    assert.deepEqual([...new Uint32Array(header.slice(4).buffer)], [RATE, 2, frames]);
    said.push([hash, wave]);
    for (let n = 0; n * PAGE < frames; n++) {
      const page = new Float32Array(await format.page(sound, await format.record(sound, n), n));
      assert.equal(page.length, 2 * (PAGE + 2 * GUARD));
      const wrong = page.findIndex((x, i) => {
        const f = n * PAGE - GUARD + (i % (PAGE + 2 * GUARD));
        return !Object.is(x, f >= 0 && f < frames ? channels[Math.floor(i / (PAGE + 2 * GUARD))][f] : 0);
      });
      assert.equal(wrong, -1, `${late} frames late, page ${n}, sample ${wrong}`);
    }
  }
  assert.deepEqual(said[0], said[1], 'one name and one wave in every browser');

  // The same as a WAV, which the engine's own reader takes whole.
  const samples = new Float32Array(2 * frames);
  for (let i = 0; i < samples.length; i++) samples[i] = channels[i % 2][i >> 1];
  const fmt = new DataView(new ArrayBuffer(44));
  [0x52494646, 0, 0x57415645, 0x666d7420].forEach((n, i) => fmt.setUint32(4 * i, n));
  fmt.setUint32(36, 0x64617461);
  [[4, 36 + 8 * frames], [16, 16], [24, RATE], [28, 8 * RATE], [40, 8 * frames]].forEach(([at, n]) => fmt.setUint32(at, n, true));
  [[20, 3], [22, 2], [32, 8], [34, 32]].forEach(([at, n]) => fmt.setUint16(at, n, true));
  const whole = await decode(new File([fmt, samples], 'mix.wav'), { seconds: 240, bytes: 1e8 });
  assert.deepEqual(said[0][1], whole.wave);
});

test('pl1.media: the engine plays the pages of an MP3, from the disk and from its file', async (t) => {
  globalThis.AudioDecoder = decoder(529);
  t.after(() => delete globalThis.AudioDecoder);
  const { context, audio } = await start(t);
  for (const room of [Infinity, 1]) {
    const disk = new Disk();
    const sounds = new Sounds(disk);
    await sounds.list();
    disk.room = room;
    const sound = await soundOf(mix());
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
    let at = BEFORE;
    while (at < BEFORE + 2 * RATE && !block.slice(0, 16).every((x, i) => x === Math.fround(taken(at + i, 0)))) at++;
    assert.ok(at > BEFORE + RATE / 4 && at < BEFORE + 2 * RATE, `the deck plays the sound of the file, found at ${at}`);
  }
});

test('pl1.media: what is no MP3, or one a page cannot be made of, goes the old way', async (t) => {
  const few = (...more) => new File([...packets.slice(0, 50), ...more], 'a.mp3');
  assert.equal(await soundOf(few()), undefined, 'this browser has no decoder');
  globalThis.AudioDecoder = decoder(0);
  t.after(() => delete globalThis.AudioDecoder);
  assert.equal((await soundOf(few())).frames, 50 * LENGTH);
  assert.equal((await soundOf(few(end, end))).frames, 50 * LENGTH, 'what follows the sound');
  assert.equal((await soundOf(few(new Uint8Array(50), packets[50], new Uint8Array(900)))).frames, 50 * LENGTH, 'one by chance');
  assert.equal((await soundOf(few(packets[50].subarray(0, 200)))).frames, 50 * LENGTH, 'cut short');
  assert.equal(await soundOf(few(packet(50, 0xfffb9004))), undefined, 'another rate half way');
  assert.equal(await soundOf(few(packet(50, 0xfffb94c4))), undefined, 'one channel from there on');
  assert.equal(await soundOf(new File([new Uint8Array(3e6), ...packets.slice(0, 50)], 'a.m4a')), undefined, 'a few that look like it');
  assert.equal(await soundOf(new File([packets[0], new Uint8Array(1e5), packets[1], packets[2], new Uint8Array(1e5)], 'a.ogg')), undefined);
  assert.equal(await soundOf(new File([], 'a.mp3')), undefined);
  globalThis.AudioDecoder.prototype.flush = async () => { throw new DOMException('Decoding error.', 'EncodingError'); };
  await assert.rejects(bring(await soundOf(few()), new Sounds(new Disk())), { message: WORDS.SOUND_UNREAD }, 'a damaged one');
  globalThis.AudioDecoder.isConfigSupported = async () => { throw new TypeError('mp3'); };
  assert.equal(await soundOf(few()), undefined, 'a decoder without MP3');
});
