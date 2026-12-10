import { describe, expect, it } from 'vitest';
import type { DocumentCommand, SongDocument } from '../document';
import { clearCommand, clearTarget, resetMix, RESET_TRACK_DB } from './clear';

const song = (params: SongDocument['params']) => ({
  params,
  tracks: [
    { id: 10, name: 'Kick', instrument: 4 }, { id: 11, name: 'Hat', instrument: 4 }, { id: 12, name: 'Bass', instrument: 6 },
  ],
  routing: {
    voices: [
      { channel: 0, instrument: { id: 4, module: 'confu.drums' }, effects: [], group: 20 },
      { channel: 2, instrument: { id: 6, module: 'confu.synth' }, effects: [{ id: 7, module: 'confu.overdrive' }] },
    ],
    groups: [{ strip: { id: 20, module: 'confu.group' }, name: 'Drums', effects: [] }],
    returns: [{ send: 1, effects: [{ id: 8, module: 'confu.reverb' }] }], master: [], mixer: 1, bus: 2, limiter: 3,
  },
}) as unknown as SongDocument;

const set = (command: DocumentCommand | null) =>
  command?.type === 'batch' ? command.commands : command ? [command] : [];

describe('clear key', () => {
  it('resets the mix: used track faders to −3 dB, everything else and every pedal to default, instruments untouched', () => {
    const edits = set(resetMix(song({
      1: { ch1_gain: 4, ch3_eq_low: 6, ch3_send_b: 0.7, ch5_gain: -10 },
      2: { gain: -6, return_b: 0.2 }, 6: { cutoff: 0.1 }, 7: { drive: 0.9 }, 8: { size: 0.1 }, 20: { gain: -12 },
    })));
    expect(edits).toEqual(expect.arrayContaining([
      { type: 'setParam', block: 1, param: 'ch1_gain', value: RESET_TRACK_DB },
      { type: 'setParam', block: 1, param: 'ch3_gain', value: RESET_TRACK_DB },
      { type: 'setParam', block: 1, param: 'ch3_eq_low', value: null },
      { type: 'setParam', block: 1, param: 'ch3_send_b', value: null },
      { type: 'setParam', block: 1, param: 'ch5_gain', value: null },
      { type: 'setParam', block: 2, param: 'gain', value: null },
      { type: 'setParam', block: 2, param: 'return_b', value: null },
      { type: 'setParam', block: 7, param: 'drive', value: null },
      { type: 'setParam', block: 8, param: 'size', value: null },
      { type: 'setParam', block: 20, param: 'gain', value: null },
    ]));
    expect(edits.some((edit) => edit.type === 'setParam' && edit.block === 6)).toBe(false);
    expect(edits).toHaveLength(10);
  });

  it('deletes a group with its tracks and their voice, keeps the master and the last track', () => {
    const s = song({});
    const group = clearTarget(s, 'group', s.tracks[0], 0);
    expect(typeof group === 'object' && clearCommand(s, group)).toEqual({ type: 'batch', commands: [
      { type: 'ungroup', group: 20 }, { type: 'removeTrack', track: 10 }, { type: 'removeTrack', track: 11 }, { type: 'removeVoice', instrument: 4 },
    ] });
    const one = clearTarget(s, 'voice', s.tracks[0], 0);
    expect(typeof one === 'object' && clearCommand(s, one)).toEqual({ type: 'batch', commands: [{ type: 'removeTrack', track: 10 }] });
    expect(clearTarget(s, 'master', undefined, 0)).toMatchObject({ kind: 'reset' });
    expect(clearTarget(s, 'return', undefined, 1)).toMatchObject({ kind: 'return', send: 1 });
    const lone = { ...s, tracks: [s.tracks[2]!] } as SongDocument;
    expect(clearTarget(lone, 'voice', lone.tracks[0], 0)).toBe('A song keeps at least one track');
  });
});
