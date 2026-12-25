// A person's own caps (`cargo xtask web test`): which files are taken, what
// is shared, and what the browser keeps.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { all, forget, keep, pack, read } from '../own-caps.js';
import { Disk } from './disk.js';

/** The start of a PNG, `size` bytes in all. */
function png(width, height, size = 64) {
  const bytes = new Uint8Array(size);
  const v = new DataView(bytes.buffer);
  [0x89504e47, 0x0d0a1a0a, 13, 0x49484452, width, height].forEach((n, i) => v.setUint32(4 * i, n));
  return bytes;
}
const file = (part, name) => new File([part], name);

test('settings.knob-caps: a square PNG and a shared cap come in', async () => {
  const cap = await read(file(png(256, 256), 'Acorn hat.PNG'));
  assert.deepEqual(cap, { name: 'Acorn hat', author: '', art: png(256, 256) });
  const sent = pack({ ...cap, author: 'A friend' });
  assert.equal(sent.name, 'Acorn-hat.confu-cap.json');
  assert.deepEqual(await read(sent), { ...cap, author: 'A friend' });
  // As the first version wrote it, without an author.
  assert.equal('author' in JSON.parse(await pack(cap).text()), false);
});

test('settings.knob-caps: any other file is refused in a plain sentence', async () => {
  const shared = (change) => JSON.stringify({ format: 'confu.cap-art/1', name: 'x', artwork: 'data:image/png;base64,AAAA', ...change });
  const files = [
    png(256, 128), png(0, 0), png(1024, 1024), png(256, 256, 180_001), png(256, 256).slice(0, 20),
    '', 'null', '[]', '{}', '<svg/>', shared({}), shared({ format: 'other' }),
    shared({ artwork: 'https://example.com/cap.png' }), shared({ artwork: 7 }),
    'x'.repeat(250_001),
  ];
  for (const [i, part] of files.entries()) await assert.rejects(read(file(part, 'x.png')), /square PNG/, `${i}`);
  await assert.rejects(read(file(png(8, 8), ' .png')), /square PNG/, 'no name');
});

test('settings.knob-caps: twelve are kept, by numbers that outlive the page', async () => {
  const disk = new Disk();
  const art = png(8, 8);
  const kept = [];
  for (let i = 0; i < 12; i++) kept.push(await keep({ name: `cap ${i}`, author: '', art }, disk));
  assert.equal(new Set(kept.map(({ own }) => own)).size, 12);
  await assert.rejects(keep({ name: 'one more', art }, disk), /Twelve/);
  await forget(kept[3].own, disk);
  const names = (await all(disk)).map(({ name }) => name);
  assert.equal(names.length, 11);
  assert.ok(!names.includes('cap 3'));
  disk.full = true;
  await assert.rejects(keep({ name: 'no room', art }, disk), { name: 'QuotaExceededError' });
});
