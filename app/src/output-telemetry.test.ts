import { expect, test } from 'vitest';
import type { Telemetry } from './messages';
import { inputOutputTime, OutputTelemetry } from './output-telemetry';

function frame(renderTime: number, noteOns: number[] = [], playing = true): Telemetry {
  return { renderTime, playing, position: renderTime * 960, signals: [], noteOns, heads: [], sounds: [] };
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
  output.push(frame(1.1));
  expect(output.read({ ...clock, currentTime: 1.2 }, 1000)).toMatchObject({ renderTime: 1.1, noteOns: [] });
  output.push(frame(1.2, [7]));
  output.push(frame(1.21, [], false));
  expect(output.read({ ...clock, currentTime: 1.28 }, 1000)).toMatchObject({ playing: false, noteOns: [] });
  output.push(frame(1.3, [7]));
  output.clear();
  expect(output.read({ ...clock, currentTime: 1.4 }, 1000)).toBeUndefined();
});

test('never freezes the playhead when the device clock stalls or stops', () => {
  const output = new OutputTelemetry();
  const stalled = {
    state: 'running' as const,
    currentTime: 0,
    baseLatency: 0,
    getOutputTimestamp: () => ({ contextTime: 0.001, performanceTime: 1 }),
  };
  output.push(frame(1));
  output.push(frame(1.3));
  // A clock far behind the engine is capped at the maximum latency.
  expect(output.read(stalled, 1)).toMatchObject({ renderTime: 1 });
  output.push(frame(1.4, [7], false));
  // Suspended or interrupted: there is no device clock, so follow the engine.
  expect(output.read({ ...stalled, state: 'suspended' }, 1)).toMatchObject({ renderTime: 1.4, playing: false, noteOns: [] });
  // Following the engine, fresh hits still pulse.
  output.push(frame(1.5, [7]));
  expect(output.read({ ...stalled, state: 'suspended' }, 1)).toMatchObject({ renderTime: 1.5, noteOns: [7] });
});

test('retains a due display frame when a newer note-only quantum is consumed', () => {
  const output = new OutputTelemetry();
  const signals = [{ block: 3, rms: 0.2, peak: 0.4, truePeak: 0, lufs: -70, reduction: 0 }];
  const clock = { state: 'running' as const, currentTime: 1.05, baseLatency: 0 };
  output.push({ ...frame(1), signals });
  output.push(frame(1.02, [7]));
  expect(output.read(clock, 1000)).toMatchObject({ renderTime: 1.02, noteOns: [7], signals });
});

test('maps delayed input events against the output clock and latency fallback', () => {
  const clock = {
    state: 'running' as const, currentTime: 2, baseLatency: 0.02, outputLatency: 0.04,
  };
  expect(inputOutputTime(clock, 950, 1000)).toBeCloseTo(1.89);
  const anchored = { ...clock, getOutputTimestamp: () => ({ contextTime: 1.8, performanceTime: 980 }) };
  expect(inputOutputTime(anchored, 950, 1000)).toBeCloseTo(1.77);
  expect(inputOutputTime(anchored, 1001, 1000)).toBeUndefined();
  expect(inputOutputTime({ ...anchored, state: 'suspended' }, 950, 1000)).toBeUndefined();
});
