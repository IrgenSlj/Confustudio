import { expect, test } from 'vitest';
import type { Telemetry } from './messages';
import { OutputTelemetry } from './output-telemetry';

function frame(renderTime: number, noteOns: number[] = [], playing = true): Telemetry {
  return { renderTime, playing, position: renderTime * 960, peaks: [], signals: [], noteOns, load: -1 };
}

test('holds the playhead and note-ons until the output device reaches their quantum', () => {
  const output = new OutputTelemetry();
  const clock = {
    state: 'running' as const,
    currentTime: 1.2,
    baseLatency: 0.01,
    getOutputTimestamp: () => ({ contextTime: 0.9, performanceTime: 1000 }),
  };
  output.push(frame(1, [7]));
  output.push(frame(1.02));
  expect(output.read(clock, 1090)).toBeUndefined();
  expect(output.read(clock, 1121)).toMatchObject({ renderTime: 1.02, noteOns: [7] });
  expect(output.read(clock, 1130)).toBeUndefined();
});

test('uses reported latencies during startup and avoids replaying stale pulses', () => {
  const output = new OutputTelemetry();
  const clock = {
    state: 'running' as const,
    currentTime: 1.05,
    baseLatency: 0.01,
    outputLatency: 0.05,
    getOutputTimestamp: () => ({ contextTime: 0, performanceTime: 0 }),
  };
  output.push(frame(1, [7]));
  expect(output.read(clock, 1000)).toBeUndefined();
  expect(output.read({ ...clock, state: 'suspended', currentTime: 1.2 }, 1000)).toBeUndefined();
  output.push(frame(1.1));
  expect(output.read({ ...clock, currentTime: 1.2 }, 1000)).toMatchObject({ renderTime: 1.1, noteOns: [] });
  output.push(frame(1.2, [7]));
  output.push(frame(1.21, [], false));
  expect(output.read({ ...clock, currentTime: 1.28 }, 1000)).toMatchObject({ playing: false, noteOns: [] });
  output.push(frame(1.3, [7]));
  output.clear();
  expect(output.read({ ...clock, currentTime: 1.4 }, 1000)).toBeUndefined();
});
