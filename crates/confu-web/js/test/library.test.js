// The library's way onto a player and into the song (`studio.library`), over
// a stand-in for the database, the engine and the interface.

import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { hex, keyOf } from '../host.js';
import { forget, play, recall, sample } from '../library.js';
import { Sounds } from '../sounds.js';
import { Disk } from './disk.js';

/** Answers the importer's jobs: a file's bytes are its sound, but for one
 * with none past its head. */
globalThis.Worker = class {
  async postMessage({ file, hash }) {
    const drawn = { wave: new Uint8Array([1]), card: new Uint8Array([2]) };
    if (hash) return this.onmessage({ data: drawn });
    const pcm = new Uint8Array(await file.arrayBuffer());
    if (pcm.length < 5) return this.onmessage({ data: { error: 'Not a sound.' } });
    const bytes = new Uint8Array([...createHash('sha256').update(pcm).digest(), ...pcm]);
    this.onmessage({ data: { bytes, ...drawn } });
  }

  terminate() {}
};

const file = (name, ...bytes) => new File(['RIFF', new Uint8Array(bytes)], name);

const page = (disk = new Disk()) => {
  const heard = { takes: [], lists: [], found: [], played: [] };
  return {
    heard,
    disk,
    sounds: new Sounds(disk),
    audio: {
      prepareTake: async (bytes, select) => {
        heard.played.push(keyOf(bytes));
        select();
      },
      found: (hash) => heard.found.push(hash),
    },
    ui: {
      take: (take, to) => heard.takes.push([take.name, to]),
      library: (list) => heard.lists.push(list.map(({ name }) => name)),
    },
  };
};

test('studio.library: a take a player loads stays for the next visit, on a deck and on a sampler', async () => {
  const first = page();
  assert.equal(await play(file('set.wav', 1), first), 'PL-1 loaded set.wav.');
  assert.deepEqual([first.heard.takes, first.heard.lists], [[['set.wav', 0]], [['set.wav']]]);
  await play(file('set.wav', 1), first);
  assert.deepEqual(first.heard.lists[1], ['set.wav'], 'met before');

  const later = page(first.disk);
  const [{ hash }] = await later.sounds.list();
  assert.equal(await play(hash, later), 'PL-1 loaded set.wav.');
  assert.match(await sample(hash, 1, later), /^set\.wav is loaded/);
  assert.deepEqual(later.heard.takes, [['set.wav', 0], ['set.wav', 1]]);
  assert.deepEqual([later.heard.played, later.heard.found], [[hash], [hash]]);
  const gone = hex(new Uint8Array(32));
  await assert.rejects(play(gone, later), /no longer has it/);
  await assert.rejects(sample(gone, 1, later), /no longer has it/);
});

test('studio.sessions: each player gets the take it had, and one that is gone is told', async () => {
  const first = page();
  await play(file('set.wav', 1), first);
  const [{ hash }] = await first.sounds.list();
  const decks = [{ id: 1, hash }, { id: 2, range: 1 }];
  const later = page(first.disk);
  assert.equal(await recall(JSON.stringify({ decks }), later), false);
  assert.deepEqual(later.heard.takes, [['set.wav', 5]], 'the engine asks for its sound itself');
  decks[1].hash = hex(new Uint8Array(32));
  assert.equal(await recall(JSON.stringify({ decks }), later), true);
  assert.deepEqual(later.heard.takes.slice(1), [['set.wav', 5], [undefined, 6]]);
  assert.equal(await recall('{"version":1}', later), false);
  later.sounds.db = async () => { throw new Error('refused'); };
  assert.equal(await recall(JSON.stringify({ decks }), later), false, 'it may be there the next time');
  assert.equal(later.heard.takes.length, 3);
});

test('studio.library: a take plays where there is no room to keep it, and a file that is no sound says so', async () => {
  const full = page();
  full.disk.full = true;
  assert.match(await play(file('set.wav', 1), full), /no room to keep it/);
  assert.deepEqual([full.heard.takes, full.heard.lists], [[['set.wav', 0]], []]);
  const shut = page();
  shut.sounds.db = async () => { throw new Error('refused'); };
  assert.match(await play(file('set.wav', 1), shut), /no room to keep it/);
  await assert.rejects(play(file('text.wav'), page()), { message: 'Not a sound.' });
});

test('studio.library: a take leaves the list, and the disk only when nothing plays it', async () => {
  const one = page();
  for (const n of [1, 2, 3]) await play(file(`${n}.wav`, n), one);
  const [three, two, first] = (await one.sounds.list()).map(({ hash }) => hash);
  const free = { names: () => false };
  const kept = () => [...one.disk.stores.get('pcm').keys()].filter((key) => !key.includes('.')).length;

  assert.equal(await forget({ hash: first, played: false }, one, free), '1.wav is off the list. Its file is where it was.');
  assert.deepEqual(one.heard.lists.at(-1), ['3.wav', '2.wav']);
  assert.equal(await one.sounds.take(first), undefined);
  assert.deepEqual([kept(), one.disk.stores.get('files').size], [2, 2]);

  // On a deck, or in a song this browser keeps.
  await forget({ hash: two, played: true }, one, free);
  await forget({ hash: three, played: false }, one, { names: (hash) => hash === three });
  assert.deepEqual([one.heard.lists.at(-1), kept()], [[], 2]);
  assert.equal((await one.sounds.take(two)).name, '2.wav', 'the deck has it at the next visit');

  // Their files bring them back.
  await play(file('2.wav', 2), one);
  await play(file('1.wav', 1), one);
  assert.deepEqual(one.heard.lists.at(-1), ['1.wav', '2.wav']);
});
