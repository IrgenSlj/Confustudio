// The device's settings as one file: what goes in comes back, and any
// other file is refused whole.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { open, pack, unpack } from '../settings.js';

const own = '{"confustudio":"settings","look":"stage","settings":{"version":2,"live":true}}';

test('a settings file brings back the look, the settings and the MIDI setups', () => {
  const midi = { 'Keys #1': { notes: true, auto: 3 }, 'Pads #1': { notes: false, auto: null } };
  assert.deepEqual(unpack(pack(own, midi)), { look: 'stage', settings: '{"version":2,"live":true}', midi });
  assert.deepEqual(unpack(own).midi, {}, 'a file without setups has none');
});

test('any other file is refused in a plain sentence', async () => {
  for (const text of ['', 'no', 'null', '[]', '{}', '{"confustudio":"settings"}', '{"confustudio":"song","settings":{}}']) {
    assert.throws(() => unpack(text), /not a CONFUstudio settings file/, text);
  }
  await assert.rejects(open({ size: 2 ** 21, text: async () => own }), /not a CONFUstudio settings file/);
  assert.equal((await open({ size: own.length, text: async () => own })).look, 'stage');
});

test('a setup no device could have is left out', () => {
  const midi = { a: { notes: true, auto: 16 }, b: { notes: 'yes', auto: 1 }, c: null, d: { notes: true } };
  assert.deepEqual(unpack(pack(own, midi)).midi, { d: { notes: true, auto: null } });
});
