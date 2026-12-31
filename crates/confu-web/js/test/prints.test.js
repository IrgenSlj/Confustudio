// The faces' pictures (`cargo xtask web test`): what is asked for again, and
// what is let go before it came.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Prints } from '../prints.js';

/** Prints whose pictures come from `load`, and what they painted. */
function prints(load) {
  const seen = { set: [], ready: 0, closed: 0 };
  const picture = async (name) => {
    await load(name);
    return { name, close: () => seen.closed++ };
  };
  const painter = { setPicture: (id, bitmap) => seen.set.push([id, bitmap.name]) };
  return [new Prints(painter, () => seen.ready++, picture, 0), seen];
}

test('device.face-art: a picture is painted when it comes, and its memory let go', async () => {
  const [all, seen] = prints(async () => {});
  await all.ask(7, 'delay-pads');
  assert.deepEqual(seen, { set: [[7, 'delay-pads']], ready: 1, closed: 1 });
});

test('device.face-art: a picture that does not come is asked for four times', async () => {
  let asked = 0;
  const [all, seen] = prints(async () => {
    asked += 1;
    throw new Error('offline');
  });
  await all.ask(7, 'delay-pads');
  assert.deepEqual([asked, seen.ready], [4, 0]);
});

test('device.face-art: one let go on its way is closed, not painted', async () => {
  let come;
  const [all, seen] = prints(() => new Promise((then) => (come = then)));
  const asked = all.ask(7, 'delay-pads');
  all.free(7);
  come();
  await asked;
  assert.deepEqual(seen, { set: [], ready: 0, closed: 1 });
});

test('device.face-art: a lost GPU gets every picture still in use again', async () => {
  const [all, seen] = prints(async () => {});
  await Promise.all([all.ask(1, 'list'), all.ask(2, 'parts')]);
  all.free(1);
  all.again();
  await new Promise((then) => setTimeout(then));
  assert.deepEqual(seen.set, [[1, 'list'], [2, 'parts'], [2, 'parts']]);
});
