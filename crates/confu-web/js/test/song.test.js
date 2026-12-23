// The song as a file (`pattern.E1`): what the interface hands over goes
// into a `.confu` file and back through the real modules, in one undo step.

import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { WHAT, open, pack } from '../song.js';
import { Module } from '../ui.js';
import { WORDS } from '../words.js';

const site = process.env.CONFU_SITE;
assert.ok(site, 'run through `cargo xtask web test`');
const load = (name) => new WebAssembly.Instance(new WebAssembly.Module(readFileSync(join(site, name))), {}).exports;
const files = () => load('confu_file.wasm');
const song = readFileSync(join(site, 'song.json'), 'utf8');
const saves = fileURLToPath(new URL('../../../../tests/project/', import.meta.url));

/** The record the interface writes to save `json` as `name`. */
function record(name, json, track = 0) {
  const [n, s] = [name, json].map((t) => new TextEncoder().encode(t));
  const bytes = new Uint8Array(8 + n.length + s.length);
  const v = new DataView(bytes.buffer);
  v.setUint32(0, track, true);
  v.setUint32(4, n.length, true);
  bytes.set(n, 8);
  bytes.set(s, 8 + n.length);
  return bytes;
}

const text = (bytes) => new TextDecoder().decode(bytes);

test('project.exports-current-song-imports-separate-copy: a song goes out as a file and comes back the same', async () => {
  const w = files();
  const file = await pack(record('Nächte.confu', song), w);
  assert.equal(file.name, 'Nächte.confu');
  const back = await open(file, w);
  assert.deepEqual([back.what, JSON.parse(text(back.song))], [WHAT.SONG, JSON.parse(song)]);

  const module = new Module(load('confu_app.wasm'));
  module.open(song);
  assert.doesNotThrow(() => module.import(back.song, back.what));
  assert.throws(() => module.import(new TextEncoder().encode('{}'), WHAT.SONG), /version/);
});

test('pattern.E1: a song of any earlier version opens, and a newer one says so', async () => {
  const w = files();
  const names = readdirSync(saves).filter((n) => /^v\d+\.json$/.test(n));
  assert.ok(names.length > 5);
  for (const name of names) {
    const { what, song: now } = await open(new File([readFileSync(join(saves, name))], name), w);
    assert.equal(what, WHAT.SONG, name);
    assert.equal(JSON.parse(text(now)).version, JSON.parse(song).version, name);
  }
  const later = JSON.stringify({ ...JSON.parse(song), version: 99 });
  assert.equal((await open(new File([later], 'later.json'), w)).what, WHAT.NEWER);
});

test('pattern.E1: another file says why and the module goes on', async () => {
  const w = files();
  await assert.rejects(open(new File(['RIFF'], 'a.wav'), w), { message: 'This is not a CONFUstudio song or track.' });
  const file = await pack(record('a.confu', song), w);
  const cut = file.slice(0, file.size - 9);
  await assert.rejects(open(new File([cut], 'a.confu'), w), /^Error: The file cannot be read: /);
  const long = { size: 0, arrayBuffer: async () => new ArrayBuffer((64 << 20) + 1) };
  await assert.rejects(open(long, w), { message: WORDS.LONG_SONG });
  assert.equal((await open(file, w)).what, WHAT.SONG);
});

test('project.track-exported-from-instrument-panel-imports: a track goes out as a file and joins a song', async () => {
  const w = files();
  const file = await pack(record('Kick.confu', song, 1), w);
  const back = await open(file, w);
  assert.equal(back.what, WHAT.TRACK);
  const module = new Module(load('confu_app.wasm'));
  module.open(song);
  assert.doesNotThrow(() => module.import(back.song, back.what));
});
