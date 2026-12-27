// The caps for the knobs (`cargo xtask web test`): the list against the
// drawings it names, and the two that show their value by another picture.

import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from 'node:test';
import { CAPS, caps, faces, slices, told } from '../caps.js';
import { capsOf } from '../ui.js';
import { WORDS, fill } from '../words.js';

const assets = new URL('../../../../assets/caps/', import.meta.url);
const read = (path) => readFileSync(new URL(path, assets), 'utf8');

test('settings.knob-caps: the page lists every cap there is, by its own name', () => {
  const folders = readdirSync(assets, { withFileTypes: true }).filter((d) => d.isDirectory());
  assert.deepEqual(CAPS.map(({ id }) => id).sort(), folders.map((d) => d.name).sort());
  for (const { id, name } of CAPS) {
    assert.equal(JSON.parse(read(`${id}/cap.json`)).name, name);
    assert.match(read(`${id}/art.svg`), /viewBox="0 0 200 200"/);
  }
});

test('settings.knob-caps: the die shows one to six pips', () => {
  const pips = (svg) => svg.match(/<circle [^>]*r="8\.2" fill="url/g).length;
  assert.deepEqual(faces(read('dice/art.svg')).map(pips), [1, 2, 3, 4, 5, 6]);
});

test('settings.knob-caps: the sweet opens from a sliver to three quarters', () => {
  const all = slices(read('jawbreaker/art.svg'));
  assert.equal(new Set(all).size, 16);
  // The slice and what is left change which is the longer way round at half.
  const cut = (svg) => /A53\.5 53\.5 0 (\d) 1/.exec(svg)[1];
  const left = (svg) => /A54 54 0 (\d) 1/.exec(svg)[1];
  assert.deepEqual([cut(all[0]), left(all[0])], ['0', '1']);
  assert.deepEqual([cut(all[15]), left(all[15])], ['1', '0']);
});

test('settings.knob-caps: the page reads which caps are worn', () => {
  assert.deepEqual(capsOf('{"caps":{"bpm":"dice","mixer":"marble"}}'), ['dice', 'marble']);
  for (const none of ['{}', '', null]) assert.deepEqual(capsOf(none), []);
});

/** The page's fetch, pictures and canvas, whose `drawImage` asks `fails`. */
function browser(fails) {
  globalThis.fetch = async (path) => ({ ok: true, text: async () => read(path.replace(/^caps\/(.*)\.svg$/, '$1/art.svg')) });
  globalThis.Image = class {
    async decode() {}
  };
  const context = {
    setTransform() {}, translate() {}, rotate() {},
    drawImage() {
      if (fails()) throw new DOMException('The object is in an invalid state.', 'InvalidStateError');
    },
    getImageData: () => ({ data: new Uint8ClampedArray(4) }),
  };
  globalThis.document = { createElement: () => ({ getContext: () => context }) };
}
const [first, second] = CAPS.filter((cap) => !cap.frames);

test('settings.knob-caps: a cap that fails once is drawn again', async () => {
  told.clear();
  let drawn = 0;
  browser(() => drawn++ === 0);
  const came = [];
  await caps([first.id, second.id], (cap) => came.push(cap.id));
  assert.deepEqual(came, [first.id, second.id]);
});

test('settings.knob-caps: one that never draws is named, and the rest come', async () => {
  told.clear();
  let drawn = 0;
  browser(() => drawn++ < 2);
  const came = [];
  const both = () => caps([first.id, second.id], (cap) => came.push(cap.id));
  await assert.rejects(both, { message: fill(WORDS.UNLOADED, first.name, 'The object is in an invalid state.') });
  assert.deepEqual(came, [second.id]);
  await both();
  assert.deepEqual(came, [second.id, first.id], 'asked again, it gets another try');
});
