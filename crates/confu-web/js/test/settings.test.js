// The device's settings as one file: what goes in comes back, and any
// other file is refused whole.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { open, pack, presets, scale, unpack } from '../settings.js';

const own = '{"confustudio":"settings","look":"stage","settings":{"version":2,"live":true}}';

test('a settings file brings back the look and the settings', () => {
  assert.deepEqual(unpack(pack(own)), { look: 'stage', settings: '{"version":2,"live":true}' });
});

test('any other file is refused in a plain sentence', async () => {
  for (const text of ['', 'no', 'null', '[]', '{}', '{"confustudio":"settings"}', '{"confustudio":"song","settings":{}}']) {
    assert.throws(() => unpack(text), /not a CONFUstudio settings file/, text);
  }
  await assert.rejects(open({ size: 2 ** 21, text: async () => own }), /not a CONFUstudio settings file/);
  assert.equal((await open({ size: own.length, text: async () => own })).look, 'stage');
});

test('a file of presets reaches the interface whole, and cut where it is too long to be one', async () => {
  const text = '{"format":"confustudio-presets","version":1,"presets":[]}';
  assert.equal(new TextDecoder().decode(await presets(new Blob([text]))), text);
  assert.equal((await presets(new Blob([new Uint8Array(2 ** 21)]))).length, 2 ** 20);
});

test('a scale reaches the interface with its name, and its keyboard map whichever was chosen first', async () => {
  const [scl, kbm] = [new File(['just\n1\n2/1\n'], 'My just.scl'), new File(['0\n'], 'white.KBM')];
  const read = async (...files) => new TextDecoder().decode(await scale(files));
  assert.equal(await read(scl), 'My just\0just\n1\n2/1\n');
  assert.equal(await read(kbm, scl), 'My just\0just\n1\n2/1\n\x000\n');
  await assert.rejects(scale([kbm]), /scale file/);
});
