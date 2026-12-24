// The song kept in the browser (`pattern.C10`, `proto.single-writer`): the
// real interface's journal through every write that fails or never ends, and
// tabs that share one store, with the platform's own locks and channel. The
// database itself is a stand-in here; the browser journeys use the real one.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { crc32 } from 'node:zlib';
import { test } from 'node:test';
import { setTimeout as sleep } from 'node:timers/promises';
import { upgrade } from '../song.js';
import { Songs, Taken, joined, unframed } from '../songs.js';
import { IN, Interface, Module } from '../ui.js';

const site = process.env.CONFU_SITE;
assert.ok(site, 'run through `cargo xtask web test`');
const app = new WebAssembly.Module(readFileSync(join(site, 'confu_app.wasm')));
const files = new WebAssembly.Module(readFileSync(join(site, 'confu_file.wasm')));
const song = readFileSync(join(site, 'song.json'), 'utf8');
const v23 = readFileSync(new URL('../../../../tests/project/v23.journal', import.meta.url));

/** What the tabs of one browser share, a write at a time. */
class Disk {
  constructor() {
    this.parts = new Map();
    /** The copies of what tabs could not store. */
    this.asides = new Map();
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

  async append(n, part, bytes) {
    await this.write(`${n} ${part}`, bytes);
    if (this.newest > n) throw new Taken();
  }

  async copy(bytes) {
    this.asides.set(this.asides.size + 1, bytes);
    return this.asides.size;
  }

  async copies() {
    return [...this.asides].map(([n, bytes]) => ({ n, bytes }));
  }

  async drop(n) {
    this.asides.delete(n);
  }

  async trim(n) {
    for (const k of this.parts.keys()) if (Number(k.split(' ')[0]) < n) this.parts.delete(k);
  }
}

const painter = { setTexture() {}, freeTexture() {}, geometry() {}, paint() {} };

/** A tab: the interface on the song in `disk`, kept there. Without `locks`
 * it is alone. */
async function tab(t, disk, locks = null) {
  const told = { lost: 0, free: 0, failed: [], back: 0, copy: undefined };
  const module = new Module(new WebAssembly.Instance(app, {}).exports);
  const songs = new Songs({
    shelf: disk,
    locks,
    file: () => module.file(),
    upgrade: (segments) => upgrade(segments, new WebAssembly.Instance(files, {}).exports),
    onlost: (copy) => {
      told.lost += 1;
      told.copy = copy;
    },
    onfree: () => (told.free += 1),
    onfail: (error) => told.failed.push(error.message),
    onretry: () => module.keep(true),
    onback: () => (told.back += 1),
  });
  t.after(() => close(songs));
  const segments = await songs.open();
  const found = await songs.reopen(module, segments);
  if (!found.opened) module.open(song);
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
  const file = () => {
    const bytes = module.file();
    return new TextDecoder().decode(bytes.subarray(8 + new DataView(bytes.buffer).getUint32(4, true)));
  };
  return { songs, told, found, key, song: file, patch: () => (module.x.ui_resync(module.ui), module.patch()) };
}

/** A tab that goes, as the browser lets its lock go with it. */
function close(songs) {
  songs.mine = false;
  songs.lost = true;
  songs.free?.();
  songs.channel?.close();
  clearTimeout(songs.timer);
  clearTimeout(songs.recent);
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

/** Segment `n` in `disk` with its song changed by `spoil`: whole, but not a
 * song this build reads. */
function spoil(disk, n, change) {
  const bytes = disk.segment(n);
  const size = new DataView(bytes.buffer, bytes.byteOffset).getUint32(0, true);
  const head = JSON.parse(new TextDecoder().decode(bytes.subarray(8, 8 + size)));
  change(head.song);
  const text = new TextEncoder().encode(JSON.stringify(head));
  const out = new Uint8Array(8 + text.length);
  const v = new DataView(out.buffer);
  v.setUint32(0, text.length, true);
  v.setUint32(4, crc32(text), true);
  out.set(text, 8);
  for (const k of disk.parts.keys()) if (Number(k.split(' ')[0]) === n) disk.parts.delete(k);
  disk.parts.set(`${n} 0`, out);
  return out;
}

test('project.falls-back-to-a-backup: a song that does not open gives way to the newest that does, and is kept aside', async (t) => {
  const disk = new Disk();
  let kept;
  for (let visit = 0; visit < 4; visit++) {
    const now = await tab(t, disk);
    await now.key(STEP);
    kept = now.patch();
    close(now.songs);
  }
  assert.equal(disk.newest, 4);
  const wrong = (song) => (song.songs[0].tempo = -5);
  const [older, newest] = [spoil(disk, 3, wrong), spoil(disk, 4, wrong)];

  // Neither of the newest two opens: the one before does, and edits go on.
  const saved = await tab(t, disk);
  assert.ok(saved.found.opened);
  assert.deepEqual(saved.found.spoilt, newest);
  await saved.key(STEP);
  assert.ok(await saved.songs.kept());
  assert.equal(disk.newest, 5);
  assert.deepEqual([disk.segment(3), disk.segment(4)], [older, newest], 'nothing is written over');
  const after = saved.patch();
  assert.notDeepEqual(after, kept);
  close(saved.songs);

  // From then on the new one opens, and says nothing of the old.
  const again = await tab(t, disk);
  assert.ok(again.found.opened);
  assert.equal(again.found.spoilt, undefined);
  assert.deepEqual(again.patch(), after);
  close(again.songs);

  // A newer build's song is not one to step over.
  spoil(disk, 5, (song) => Object.assign(song, { version: 99, minReader: 99 }));
  await assert.rejects(tab(t, disk), /newer/);
  // And with nothing that opens, the reason is the newest one's.
  for (let n = 1; n <= 5; n++) if (disk.segment(n).length) spoil(disk, n, (song) => Object.assign(song, { version: 23, minReader: 23, tempo: 1, songs: [] }));
  await assert.rejects(tab(t, disk));
});

test('pattern.C10: a song an older build kept opens, and is kept as this one keeps it', async (t) => {
  const disk = new Disk();
  const old = unframed(new Uint8Array(v23));
  old.forEach((bytes, i) => disk.parts.set(`${i + 1} 0`, bytes));
  const now = await tab(t, disk);
  assert.deepEqual(now.found, { opened: true });
  assert.equal(disk.newest, old.length, 'nothing is written before an edit');
  await now.key(STEP);
  assert.ok(await now.songs.kept());
  assert.deepEqual([disk.newest, disk.segment(2)], [old.length + 1, old[1]], 'the old one is not written over');
  const opened = now.patch();
  close(now.songs);

  // The next visit reads what this one wrote, and needs no help.
  const again = await tab(t, disk);
  assert.equal(again.patch(), opened);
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
  assert.equal(told.back, 1, 'and says that it is kept again');
  await key(STEP);
  assert.equal(told.back, 1, 'once');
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
  assert.equal(one.told.copy, undefined, 'all of it was stored');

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

/** The song in the copies kept in `disk`, as JSON. */
const copied = async (disk) => {
  const [{ bytes }, ...more] = await disk.copies();
  assert.equal(more.length, 0, 'one copy');
  const v = new DataView(bytes.buffer, bytes.byteOffset);
  return JSON.parse(new TextDecoder().decode(bytes.subarray(8 + v.getUint32(4, true))));
};

test('project.recovers-second-two-tab-edits-without: a frozen tab wakes and edits: the edit goes to a copy, not over the other tab', async (t) => {
  const disk = new Disk();
  const { locks } = navigator;
  const one = await tab(t, disk, locks);
  await one.key(STEP);
  one.songs.channel.onmessage = null;
  one.songs.lose = () => {};
  const two = await tab(t, disk, locks);
  await two.key(NEXT);
  await two.key(STEP);
  const [theirs, kept] = [two.patch(), disk.segment(2)];
  // It wakes, and its next edit comes before the word that the lock is gone.
  delete one.songs.lose;
  await one.key(NEXT);
  await one.key(STEP);
  assert.equal(one.told.lost, 1);
  assert.deepEqual(disk.segment(2), kept);
  const song = await copied(disk);
  assert.deepEqual(song, JSON.parse(one.song()));
  close(one.songs);
  close(two.songs);

  const back = await tab(t, disk, locks);
  assert.equal(back.patch(), theirs, 'the song is the one of the tab that had it');
  const [copy] = await back.songs.copies();
  await copy.drop();
  assert.equal(disk.asides.size, 0, 'saved, it is offered no more');
});

test('project.recovers-second-two-tab-edits-without: edits a full disk refused go to a copy when another tab takes the song', async (t) => {
  const disk = new Disk();
  const { locks } = navigator;
  const one = await tab(t, disk, locks);
  await one.key(STEP);
  disk.before = () => { throw new Error('the disk is full'); };
  await one.key(NEXT);
  await one.key(STEP);
  assert.equal(one.told.failed.length, 1);
  disk.before = () => {};
  const two = await tab(t, disk, locks);
  assert.notEqual(two.patch(), one.patch());
  assert.deepEqual(await copied(disk), JSON.parse(one.song()));
  assert.equal(await one.told.copy.stored, true);
});

test('project.recovers-second-two-tab-edits-without: a copy that has no room either is offered from the tab itself', async (t) => {
  const disk = new Disk();
  const { locks } = navigator;
  const one = await tab(t, disk, locks);
  disk.before = () => { throw new Error('the disk is full'); };
  disk.copy = () => Promise.reject(new Error('the disk is full'));
  await one.key(STEP);
  await tab(t, disk, locks);
  assert.equal(await one.told.copy.stored, false);
  assert.ok(one.told.copy.bytes.length);
  await one.told.copy.drop();
});
