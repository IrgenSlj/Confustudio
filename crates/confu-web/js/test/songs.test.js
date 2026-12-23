// The song kept in the browser (`pattern.C10`, `proto.single-writer`): the
// real interface's journal through every write that fails or never ends, and
// tabs that share one store, with the platform's own locks and channel. The
// database itself is a stand-in here; the browser journeys use the real one.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { Songs, Taken, joined } from '../songs.js';
import { IN, Interface, Module } from '../ui.js';

const site = process.env.CONFU_SITE;
assert.ok(site, 'run through `cargo xtask web test`');
const app = new WebAssembly.Module(readFileSync(join(site, 'confu_app.wasm')));
const song = readFileSync(join(site, 'song.json'), 'utf8');

/** What the tabs of one browser share, a write at a time. */
class Disk {
  constructor() {
    this.parts = new Map();
    /** Runs before each write with its number; throwing makes it fail. */
    this.before = () => {};
    this.writes = 0;
  }

  get newest() {
    return Math.max(0, ...[...this.parts.keys()].map((k) => Number(k.split(' ')[0])));
  }

  segment(n) {
    const parts = [...this.parts].filter(([k]) => Number(k.split(' ')[0]) === n);
    return joined(parts.sort(([a], [b]) => a.split(' ')[1] - b.split(' ')[1]).map(([, bytes]) => bytes));
  }

  async read() {
    const { newest } = this;
    const segments = [newest - 1, newest].map((n) => this.segment(n)).filter((s) => s.length);
    return { newest, segments };
  }

  async write(key, bytes) {
    await this.before(++this.writes);
    this.parts.set(key, bytes);
  }

  async start(n, bytes) {
    if (this.parts.has(`${n} 0`)) throw new Taken();
    await this.write(`${n} 0`, bytes);
  }

  append(n, part, bytes) {
    return this.write(`${n} ${part}`, bytes);
  }

  async trim(n) {
    for (const k of this.parts.keys()) if (Number(k.split(' ')[0]) < n) this.parts.delete(k);
  }
}

const painter = { setTexture() {}, freeTexture() {}, geometry() {}, paint() {} };

/** A tab: the interface on the song in `disk`, kept there. Without `locks`
 * it is alone. */
async function tab(t, disk, locks = null) {
  const told = { lost: 0, free: 0, failed: [] };
  const module = new Module(new WebAssembly.Instance(app, {}).exports);
  const songs = new Songs({
    shelf: disk,
    locks,
    onlost: () => (told.lost += 1),
    onfree: () => (told.free += 1),
    onfail: (error) => told.failed.push(error.message),
    onretry: () => module.keep(true),
  });
  t.after(() => close(songs));
  const segments = await songs.open();
  if (!segments.length || !module.reopen(segments)) module.open(song);
  const ui = new Interface({ style: {} }, module, painter);
  ui.onsegment = (bytes) => songs.start(bytes);
  ui.onjournal = (bytes) => songs.append(bytes);
  module.keep();
  let now = 0;
  const frames = (n) => {
    for (let i = 0; i < n; i++) ui.frame((now += 1000 / 60));
  };
  ui.records.push(IN.RESIZE, 12, (v, at) => [1024, 768, 1].forEach((x, i) => v.setFloat32(at + 4 * i, x, true)));
  frames(3);
  /** A key pressed and let go, and what it stores: written, or stuck. */
  const key = async (code) => {
    for (const down of [1, 0]) {
      const name = new TextEncoder().encode(code);
      const text = new TextEncoder().encode(code);
      ui.records.push(IN.KEY, 16 + name.length + text.length, (v, at) => {
        [down, 0, 0, name.length].forEach((x, i) => v.setUint32(at + 4 * i, x, true));
        ui.records.bytes.set(name, at + 16);
        ui.records.bytes.set(text, at + 16 + name.length);
      });
      frames(2);
    }
    await settled();
  };
  // The first arrow only shows where the hand is.
  await key(NEXT);
  return { songs, told, key, patch: () => (module.x.ui_resync(module.ui), module.patch()) };
}

/** A tab that goes, as the browser lets its lock go with it. */
function close(songs) {
  songs.mine = false;
  songs.lost = true;
  songs.free?.();
  songs.channel?.close();
  clearTimeout(songs.timer);
}

/** Every write that can end has ended. */
const settled = async () => {
  for (let i = 0; i < 20; i++) await new Promise(setImmediate);
};

// The step in hand on or off, and the hand to the next step.
const STEP = 'Enter';
const NEXT = 'ArrowRight';
const EDITS = [STEP, NEXT, STEP, STEP, NEXT, STEP];

test('pattern.C10: a tab that dies at any write reopens on the last edit stored', async (t) => {
  const whole = new Disk();
  const first = await tab(t, whole);
  assert.equal(whole.writes, 0, 'nothing is written before an edit');
  // The song as it was when each number of writes had ended.
  const songs = [first.patch()];
  for (const code of EDITS) {
    await first.key(code);
    songs[whole.writes] = first.patch();
  }
  assert.equal(whole.writes, EDITS.filter((code) => code === STEP).length, 'an edit is one write');
  assert.equal(new Set(songs).size, whole.writes, 'one step goes on and off again');

  for (let dies = 1; dies <= whole.writes + 1; dies++) {
    const disk = new Disk();
    disk.before = (n) => n >= dies && new Promise(() => {});
    const dying = await tab(t, disk);
    for (const code of EDITS) await dying.key(code);
    disk.before = () => {};
    assert.equal(disk.parts.size, dies - 1);
    assert.equal((await tab(t, disk)).patch(), songs[dies - 1], `${dies - 1} writes`);
  }
});

test('pattern.C10: storing fails, says so once, and the whole song goes in when it works again', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const disk = new Disk();
  const { told, key, patch } = await tab(t, disk);
  await key(STEP);
  assert.equal(disk.newest, 1);
  disk.before = () => { throw new Error('the disk is full'); };
  await key(STEP);
  await key(STEP);
  assert.deepEqual(told.failed, ['the disk is full']);
  t.mock.timers.tick(5_000);
  await key(NEXT);
  t.mock.timers.tick(5_000);
  await key(NEXT);
  assert.equal(told.failed.length, 1, 'said once');
  disk.before = () => {};
  t.mock.timers.tick(5_000);
  await key(NEXT);
  assert.equal(disk.newest, 2);
  await key(STEP);
  const back = await tab(t, disk);
  assert.equal(back.patch(), patch());
});

test('pattern.C10: the song is called kept once its last edit is stored, and not while storing fails', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const disk = new Disk();
  const { songs, key } = await tab(t, disk);
  assert.equal(await songs.kept(), true, 'nothing to lose yet');
  let write;
  disk.before = () => new Promise((done) => (write = done));
  await key(STEP);
  let said;
  songs.kept().then((kept) => (said = kept));
  await settled();
  assert.equal(said, undefined, 'the edit is still on its way');
  write();
  await settled();
  assert.equal(said, true);
  disk.before = () => { throw new Error('the disk is full'); };
  await key(STEP);
  assert.equal(await songs.kept(), false);
  disk.before = () => {};
  t.mock.timers.tick(5_000);
  await key(NEXT);
  assert.equal(await songs.kept(), true, 'stored again');
  songs.lose();
  assert.equal(await songs.kept(), false, 'another tab has it');
});

test('proto.single-writer: the newest tab gets the song, and the one before it when that goes', async (t) => {
  const disk = new Disk();
  const { locks } = navigator;
  const one = await tab(t, disk, locks);
  await one.key(STEP);
  const two = await tab(t, disk, locks);
  assert.equal(one.told.lost, 1);
  assert.equal(two.patch(), one.patch(), 'as the first left it');

  // The first tab's edits go nowhere now; the second's are stored.
  const { writes } = disk;
  await one.key(STEP);
  assert.equal(disk.writes, writes);
  await two.key(STEP);
  assert.ok(disk.writes > writes);
  assert.equal(disk.newest, 2, 'its own segment: nothing written over');

  assert.equal(one.told.free, 0);
  close(two.songs);
  await sleep(20);
  assert.equal(one.told.free, 1, 'the first tab may take it back');
});

test('proto.single-writer: a frozen tab loses the song, and cannot write over it when it wakes', async (t) => {
  const disk = new Disk();
  const { locks } = navigator;
  const one = await tab(t, disk, locks);
  await one.key(STEP);
  // Frozen: it hears nothing, and does not know the lock is gone.
  one.songs.channel.onmessage = null;
  one.songs.lose = () => {};
  const two = await tab(t, disk, locks);
  await two.key(STEP);
  const kept = disk.segment(2);
  delete one.songs.lose;
  one.songs.start(new Uint8Array([1]));
  while (one.songs.writing) await one.songs.writing;
  assert.equal(one.told.lost, 1);
  assert.equal(disk.newest, 2);
  assert.deepEqual(disk.segment(2), kept);
});
