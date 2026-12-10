import { describe, expect, it } from 'vitest';
import { CHANNEL_METERS, CHANNEL_VALUES, type BlockSignal } from '../messages';
import { ladder, meterPosition, readMeters, REFERENCE_AT, WARN_AT } from './meter';

const db = (value: number) => 10 ** (value / 20);
const signal = (block: number, extra: Partial<BlockSignal> = {}): BlockSignal =>
  ({ block, rms: 0, peak: 0, truePeak: 0, lufs: -70, reduction: 0, hold: 0, overs: 0, correlation: 0, ...extra });

describe('mixer meters', () => {
  it('spends the top 40% of the scale on the last 12 dB', () => {
    expect(meterPosition(1)).toBe(1);
    expect(meterPosition(db(-12))).toBeCloseTo(0.6, 1);
    expect(meterPosition(db(-30))).toBe(0.25);
    expect(meterPosition(db(-60))).toBe(0);
    expect(meterPosition(0)).toBe(0);
    expect(meterPosition(Number.NaN)).toBe(0);
    expect(meterPosition(4)).toBe(1);
    expect(WARN_AT).toBe(0.8);
    expect(REFERENCE_AT).toBeCloseTo(0.48, 2);
  });

  it('lights warning colours only above −6 dBFS and keeps the hold light', () => {
    const quiet = ladder({ level: meterPosition(db(-7)), hold: 0, clip: false }, 11);
    expect(quiet.some((light) => light.on && light.warn)).toBe(false);
    const loud = ladder({ level: meterPosition(db(-3)), hold: 1, clip: false }, 11);
    expect(loud.filter((light) => light.on && light.warn).length).toBe(2);
    expect(loud[0]!.on).toBe(true);
  });

  it('reads post-fader channels by mixer channel and returns by send', () => {
    const channels = new Float32Array(CHANNEL_METERS * CHANNEL_VALUES);
    channels.set([0.1, 0.5, 0.7, 3], 2 * CHANNEL_VALUES);
    const meters = readMeters(
      [signal(10, { channels }), signal(11, { channels }), signal(12, { peak: 1, hold: 1, overs: 1 })],
      { mixer: 10, bus: 11, limiter: 12, voices: [{ instrument: { id: 5 }, channel: 2 }], returns: [{ send: 2 }] },
    );
    expect(meters['track:5']).toEqual({ level: meterPosition(0.5), hold: meterPosition(0.7), overs: 3 });
    expect(meters['return:2']).toEqual(meters['track:5']);
    expect(meters.master).toEqual({ level: 1, hold: 1, overs: 1 });
  });
});
