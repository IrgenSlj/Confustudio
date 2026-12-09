import { readFileSync } from 'node:fs';
import { expect, test } from 'vitest';
import { Encoder } from './protocol';

test('encodes exactly the bytes of the shared Rust fixture', () => {
  const fixture = readFileSync(new URL('../../tests/protocol/fixture.hex', import.meta.url), 'utf8').trim();
  const bytes = new Encoder()
    .setParam(3, 1, 0.25)
    .note(2, true, 0.75, 0.5)
    .play()
    .stop()
    .seek(1920)
    .tempo(133)
    .writeData(0, 4, [1, 2])
    .setParamAt(5, 8, 1, 3840)
    .bypass(6, 2)
    .click(true)
    .countIn(4)
    .repeat(7, 240)
    .take();
  expect(Buffer.from(bytes).toString('hex')).toBe(fixture);
});

test('grows past its initial buffer and resets on take', () => {
  const e = new Encoder();
  for (let i = 0; i < 100; i++) e.setParam(i, 0, i);
  expect(e.take().length).toBe(100 * 12);
  expect(e.size).toBe(0);
});
