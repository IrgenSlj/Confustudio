// The journeys' own reporter (evidence.js), over a page that is not there.

import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { Journeys } from './evidence.js';

/** A page whose picture and audio say how many actions came before. */
const page = (journeys) => ({
  shot: async () => Buffer.from(`after ${journeys.timeline.length}`),
  audio: async () => ({ says: `after ${journeys.timeline.length}` }),
});

function start(t) {
  const folder = mkdtempSync(join(tmpdir(), 'confu-evidence-'));
  t.after(() => rmSync(folder, { recursive: true, force: true }));
  const said = [];
  // Each look at the clock is 5 ms after the last.
  let ms = 0;
  const journeys = new Journeys('a.row', folder, () => (ms += 5), (line) => said.push(line));
  journeys.page = page(journeys);
  const read = (name) => readFileSync(join(folder, readdirSync(folder)[0], name), 'utf8');
  return { folder, journeys, said, read };
}

/** A wait that ends as `error`, as a page reports it. */
async function waits(journeys, what, error) {
  await journeys.did(what, error);
  if (error) throw error;
}

test('core.journey-evidence: a pass, a failure and a skip are told apart, each by its row', async (t) => {
  const { folder, journeys, said, read } = start(t);
  assert.equal(await journeys.run('b.row: it plays', async () => 'loud'), true);
  assert.equal(readdirSync(folder).length, 0, 'a pass leaves nothing');
  assert.equal(await journeys.run('it stops', () => waits(journeys, 'Stop', new Error('it plays on'))), false);
  journeys.skip('c.row: it slows', 'no slowdown here');
  assert.equal(journeys.finish(), 1, 'a skip is no failure');
  assert.match(said[0], /^ok - a\.row: b\.row: it plays \(5 ms\): loud$/);
  assert.equal(said[1], 'not ok - a.row: it stops: it plays on');
  assert.ok(said.includes('ok - a.row: c.row: it slows # SKIP no slowdown here'));
  assert.equal(said.at(-1), '1 of 2 journeys pass, 1 skipped');
  const results = JSON.parse(read('results.json')).map(({ row, result }) => [row, result]);
  assert.deepEqual(results, [['b.row', 'pass'], ['a.row', 'fail'], ['c.row', 'skip']]);
});

test('core.journey-evidence: the first failed action is kept as the page was, before the clean-up', async (t) => {
  const { journeys, read } = start(t);
  await journeys.run('it stops', async () => {
    try {
      await journeys.did('press Stop');
      await waits(journeys, 'the speakers fall silent', new Error('0.4, not silence'));
    } finally {
      await journeys.did('press GROOVER');
      await waits(journeys, 'GB-1 comes back', new Error('it does not')).catch(() => {});
    }
  });
  journeys.finish();
  const kept = JSON.parse(read('first-failure.json'));
  assert.equal(kept.journey, 'it stops');
  assert.equal(kept.action, 'the speakers fall silent');
  assert.equal(kept.error, '0.4, not silence');
  assert.equal(kept.ended, '0.4, not silence', 'and the journey ended with it');
  assert.deepEqual(kept.audio, { says: 'after 2' });
  assert.equal(read('first-failure.png'), 'after 2');
  assert.deepEqual(kept.timeline.map((a) => a.what), ['press Stop', 'the speakers fall silent']);
});

test('core.journey-evidence: a retry that passes leaves the failure and what it kept', async (t) => {
  const { journeys, said, read } = start(t);
  let tries = 0;
  const flaky = () => waits(journeys, `try ${++tries}`, tries === 1 ? new Error('late') : undefined);
  assert.equal(await journeys.run('it lands', flaky), false);
  assert.equal(await journeys.run('it lands', flaky), true);
  assert.equal(await journeys.run('another', () => waits(journeys, 'more', new Error('later'))), false);
  assert.equal(journeys.finish(), 2);
  assert.equal(JSON.parse(read('first-failure.json')).action, 'try 1');
  assert.deepEqual(JSON.parse(read('results.json')).map((r) => r.result), ['fail', 'pass', 'fail']);
  assert.equal(said.at(-1), '1 of 3 journeys pass');
});

test('core.journey-evidence: a wait that a journey forgives keeps nothing, and a page that hangs holds nothing up', async (t) => {
  const { folder, journeys, read } = start(t);
  assert.equal(await journeys.run('it copes', () => waits(journeys, 'maybe', new Error('no')).catch(() => 'fine')), true);
  assert.equal(readdirSync(folder).length, 0);
  journeys.page = { shot: () => new Promise(() => {}), audio: async () => { throw new Error('gone'); } };
  journeys.patience = 20;
  assert.equal(await journeys.run('it hangs', async () => { throw new Error('no answer'); }), false);
  journeys.finish();
  const kept = JSON.parse(read('first-failure.json'));
  assert.deepEqual([kept.error, kept.audio, kept.picture], ['no answer', 'gone', 'not within 20 ms']);
});
