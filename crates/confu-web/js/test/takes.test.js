// The sounds and takes that the page sends the engine, on the real one
// (`cargo xtask web test`). Tests that check a ledger row are named by its id.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Audio, keyOf } from '../host.js';
import { steady } from './fake-audio.js';
import { patch, rebuilt, run, start, trap, until } from './running.js';

test('studio.blend-controls: a processor replacement restores the selected take before loading the deck', async (t) => {
  const { context, audio } = await start(t);
  const frames = 16_384;
  const bytes = new Uint8Array(48 + 4 * frames);
  const view = new DataView(bytes.buffer);
  bytes.fill(0x55, 0, 32);
  bytes.set(new TextEncoder().encode('CFP1'), 32);
  [48_000, 1, frames].forEach((value, i) => view.setUint32(36 + 4 * i, value, true));
  for (let i = 0; i < frames; i++) view.setFloat32(48 + 4 * i, 0.25, true);
  const deck = {
    tempo: 120,
    modules: [{ slot: 0, type: 'confu.deck', params: { play: 1 }, data: [[0, ...Array(16).fill(0x5555)]] }],
    cables: [],
    output: [0, 'l', 'r'],
    assets: { ['55'.repeat(32)]: bytes.length - 32 },
  };
  const broken = bytes.slice(0, 48);
  await assert.rejects(until(context, audio.prepareTake(broken, () => assert.fail('an incomplete take was selected'))),
    /Incomplete sample/);
  await until(context, audio.prepareTake(bytes, () => { audio.state = () => JSON.stringify(deck); }));
  await until(context, audio.load(audio.state()));
  await run(context, 0.03);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
  trap(audio);
  assert.equal(await until(context, rebuilt(audio)), 'the audio processor failed');
  await run(context, 0.03);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
});

test('pattern.E2: the engine gets each sound a patch plays from the store, again after the patch drops it and after a rebuild', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  const asked = [];
  const absent = [];
  const kept = [a, b];
  audio.sounds = async (hash) => {
    asked.push(hash);
    return kept.find((sound) => sound.hash === hash)?.bytes;
  };
  audio.onmissing = (hash) => absent.push(hash);
  const plays = async (patch, level) => {
    audio.state = () => patch;
    await until(context, audio.load(patch));
    await run(context, 0.2);
    assert.equal(context.lastBlock[0].at(-1), level);
  };
  await plays(a.patch, 0.25);
  await plays(a.patch, 0.25);
  assert.deepEqual(asked, [a.hash], 'a sound the engine has is not sent again');
  await plays(b.patch, 0.5);
  await plays(a.patch, 0.25);
  assert.deepEqual(asked, [a.hash, b.hash, a.hash], 'a sound the engine let go comes back');
  trap(audio);
  await until(context, rebuilt(audio));
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), 0.25);

  const gone = steady(0x77, 1);
  await plays(gone.patch, 0);
  await plays(gone.patch, 0);
  assert.deepEqual(absent, [gone.hash], 'a sound nobody has is told once, and stays silent');
  kept.push(gone);
  audio.found(gone.hash);
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), 1, 'until its file is loaded again');
  await plays(b.patch, 0.5);
});

test('studio.blend-controls: a prepared take goes to the engine once, and takes its room', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  const sent = [];
  audio.sendTake = (bytes) => {
    sent.push(keyOf(bytes));
    return Audio.prototype.sendTake.call(audio, bytes);
  };
  audio.room = a.bytes.length + 1000;
  audio.sounds = async (hash) => [a, b].find((sound) => sound.hash === hash)?.bytes;
  await until(context, audio.prepareTake(a.bytes, () => {}));
  const both = { ...JSON.parse(a.patch), assets: { ...JSON.parse(a.patch).assets, ...JSON.parse(b.patch).assets } };
  await until(context, audio.load(JSON.stringify(both)));
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
  assert.deepEqual(sent, [a.hash]);
});

test('studio.set: every take on a deck comes back after a processor is replaced, and one no deck plays is let go', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  // Two decks into one output.
  const [one, two] = [a, b].map(({ patch }) => JSON.parse(patch));
  const both = JSON.stringify({
    ...one,
    modules: [one.modules[0], { ...two.modules[0], slot: 1 }, { slot: 2, type: 'confu.clubmixer', params: {} }],
    cables: [0, 1].flatMap((deck) => ['l', 'r'].map((side) => ({ from: [deck, side], to: [2, `ch${deck + 1}_${side}`] }))),
    output: [2, 'l', 'r'],
    assets: { ...one.assets, ...two.assets },
  });
  const plays = async (patch) => {
    audio.state = () => patch;
    await until(context, audio.load(patch));
    await run(context, 0.2);
    return context.lastBlock[0].at(-1);
  };
  await until(context, audio.prepareTake(a.bytes, () => {}));
  await plays(a.patch);
  await until(context, audio.prepareTake(b.bytes, () => {}));
  const level = await plays(both);
  assert.ok(level > 0.6, `both are heard: ${level}`);
  trap(audio);
  await until(context, rebuilt(audio));
  await run(context, 0.2);
  assert.equal(context.lastBlock[0].at(-1), level);
  // A third does not fit beside them, and does once one has left.
  audio.room = 2.5 * a.bytes.length;
  const c = steady(0x77, 0.125);
  await assert.rejects(until(context, audio.prepareTake(c.bytes, () => assert.fail('selected'))), /no room for another take/);
  await plays(b.patch);
  assert.deepEqual(audio.takes.map(keyOf), [b.hash]);
  await until(context, audio.prepareTake(c.bytes, () => {}));
});

test('pattern.E2: a sound this device has no room for is silent and told, and plays once another left', async (t) => {
  const { context, audio } = await start(t);
  const [a, b] = [steady(0x55, 0.25), steady(0x66, 0.5)];
  const told = [];
  audio.room = a.bytes.length + 1000;
  audio.sounds = async (hash) => [a, b].find((sound) => sound.hash === hash)?.bytes;
  audio.onmissing = (hash, crowded) => told.push([hash, crowded]);
  const plays = async (patch, level) => {
    await until(context, audio.load(patch));
    await run(context, 0.2);
    assert.equal(context.lastBlock[0].at(-1), level);
  };
  // The song has both; the deck of `a` plays, then that of `b`.
  const { assets } = JSON.parse(b.patch);
  const both = (patch) => JSON.stringify({ ...JSON.parse(patch), assets: { ...JSON.parse(a.patch).assets, ...assets } });
  await plays(both(a.patch), 0.25);
  await plays(both(b.patch), 0);
  assert.deepEqual(told, [[b.hash, true]], 'told once');
  await plays(b.patch, 0.5);
  await plays(a.patch, 0.25);
  assert.equal(told.length, 1, 'one that waits for the other to leave is not told');
});

test('pattern.E2: a sound that came in before an older patch did plays all the same', async (t) => {
  const { context, audio } = await start(t);
  const sound = steady(0x55, 0.25, 16_384);
  audio.sounds = async () => sound.bytes;
  // The song has no sound and takes the engine a block a module: it is in
  // after the sound, which then leaves with the patch before.
  audio.load(patch);
  await until(context, audio.load(sound.patch));
  await run(context, 0.1);
  assert.equal(context.lastBlock[0].at(-1), 0.25);
});

/** A deck on a take of three pages at `level` that comes in pages, beside one
 * at `beside` that is resident, through one mixer. */
function pagedSet(level, beside) {
  const [take, other] = [steady(0x55, level, 3 * PAGE), steady(0x66, beside, 5 * PAGE)];
  const [one, two] = [take, other].map(({ patch }) => JSON.parse(patch));
  const both = JSON.stringify({
    ...one,
    modules: [one.modules[0], { ...two.modules[0], slot: 1 }, { slot: 2, type: 'confu.clubmixer', params: {} }],
    cables: [0, 1].flatMap((deck) => ['l', 'r'].map((side) => ({ from: [deck, side], to: [2, `ch${deck + 1}_${side}`] }))),
    output: [2, 'l', 'r'],
    assets: { ...one.assets, ...two.assets },
  });
  const head = take.bytes.slice(0, 48);
  head[35] = 'P'.charCodeAt(0);
  /** Its page `n` with its neighbours' edges, as the engine reads it. */
  const page = (n) => {
    const sound = new Float32Array(128 + PAGE + 128);
    const from = n * PAGE - 128;
    sound.forEach((_, i) => (sound[i] = from + i >= 0 && from + i < 3 * PAGE ? level : 0));
    return sound.buffer;
  };
  return { take, other, both, head, page };
}
const PAGE = 32_768;

test('pl1.media: a page arrives late, the other deck keeps playing, and the same page is asked for again', async (t) => {
  const { context, audio } = await start(t);
  const { take, other, both, head, page } = pagedSet(0.25, 0.5);
  const asked = [];
  let there = false;
  audio.sounds = async (hash) => (hash === take.hash ? head : other.bytes);
  audio.pages = async (hash, n) => {
    asked.push(n);
    assert.equal(hash, take.hash);
    // The second cannot be read at first: once it fails, then it is empty.
    if (n === 1 && !there) {
      if (asked.filter((m) => m === 1).length === 1) throw new Error('unread');
      return undefined;
    }
    return page(n);
  };
  const lone = JSON.parse(both);
  lone.modules[0].params.play = 0;
  const levelAfter = async (seconds) => {
    await run(context, seconds);
    return context.lastBlock[0].at(-1);
  };
  await until(context, audio.load(JSON.stringify(lone)));
  const beside = await levelAfter(0.3);
  assert.ok(beside > 0.3, `the resident take alone: ${beside}`);
  await until(context, audio.load(both));
  const sum = await levelAfter(0.3);
  assert.ok(sum > beside * 1.3, `both: ${sum}`);
  // A page is 0.68 s: just into the second.
  assert.equal(await levelAfter(0.45), beside, 'the other plays on alone');
  const before = asked.filter((n) => n === 1).length;
  assert.ok(before >= 2 && before <= 3, `asked ${before} times, twice a second`);
  there = true;
  assert.equal(await levelAfter(0.55), sum, 'the page has come, and both play');
  assert.deepEqual(asked.filter((n) => n !== 1), [0, 2, 0, 2], 'each other page once for each load');
});

test('pl1.media: a take in pages comes back after a processor is replaced', async (t) => {
  const { context, audio } = await start(t);
  const { take, both, other, head, page } = pagedSet(0.25, 0.5);
  audio.pages = async (_, n) => page(n);
  audio.room = 4_227_072 + other.bytes.length;
  await until(context, audio.prepareTake(other.bytes, () => {}));
  await until(context, audio.prepareTake(head, () => (audio.state = () => both)));
  assert.equal(audio.resident.find(({ hash }) => hash === take.hash).size, 4_227_072, 'it takes the room of its pages');
  await until(context, audio.load(both));
  await run(context, 0.3);
  const level = context.lastBlock[0].at(-1);
  assert.ok(level > 0.6, `both are heard: ${level}`);
  trap(audio);
  await until(context, rebuilt(audio));
  await run(context, 0.3);
  assert.equal(context.lastBlock[0].at(-1), level);
});
