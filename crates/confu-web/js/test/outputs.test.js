// The settings' audio page in the browser (`cargo xtask web test`): what it
// is told of the outputs, over the stand-in for Web Audio. The page itself
// is the interface's (crates/confu-app/tests/app/midi.rs).

import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Output } from '../output.js';
import { outputs } from '../outputs.js';
import { outputOf } from '../ui.js';
import { FakeAudioContext, FakeDevices } from './fake-audio.js';

test('settings.audio-output: the outputs are named once the person lets the page hear them, and nothing is kept open', async () => {
  const devices = new FakeDevices(['desk'], { named: false });
  const context = new FakeAudioContext({ sampleRate: 44_100, devices });
  context.outputLatency = 0.012;
  const output = new Output(context, devices);
  let stopped = 0;
  devices.getUserMedia = async (want) => {
    assert.deepEqual(want, { audio: true });
    devices.named = true;
    return { getTracks: () => [{ stop: () => stopped++ }] };
  };
  const { list, ...how } = await outputs(output, false);
  assert.deepEqual(list, [], 'no name, and nobody asked');
  assert.equal(stopped, 0);
  assert.deepEqual(how, { rate: 44_100, delay: 12, chooses: true });
  const asked = await outputs(output, true);
  assert.deepEqual(asked.list, [{ id: 'desk', label: 'desk' }]);
  assert.equal(stopped, 1, 'the microphone is let go');
  output.close();
});

test('settings.audio-output: one who says no, and a browser that chooses, leave the system its output', async () => {
  const devices = new FakeDevices(['desk'], { named: false });
  devices.getUserMedia = async () => {
    throw new DOMException('no', 'NotAllowedError');
  };
  const refused = new Output(new FakeAudioContext({ devices }), devices);
  assert.deepEqual((await outputs(refused, true)).list, []);
  const fixed = new Output(new FakeAudioContext({ devices, chooses: false }), devices);
  const { chooses, list } = await outputs(fixed, false);
  assert.deepEqual([chooses, list], [false, []]);
  for (const output of [refused, fixed]) output.close();
});

test('settings.audio-output: the page reads the kept choice', () => {
  assert.equal(outputOf('{"version":2,"output":"desk"}'), 'desk');
  for (const none of ['{"version":2}', '', null]) assert.equal(outputOf(none), '');
});
