import { describe, expect, it } from 'vitest';
import { descriptor } from './params';
import { capture, matches, presetCommand, presetFile, readPresets } from './presets';

const synth = descriptor('confu.synth');
const values = synth.params.map((p) => ({ id: p.id, default: p.default, value: p.id === 'cutoff' ? 2400 : p.default }));

describe('presets', () => {
  it('captures only what differs from the defaults', () => {
    const preset = capture('confu.synth', '  Warm bass ', values);
    expect(preset).toMatchObject({ name: 'Warm bass', module: 'confu.synth', version: synth.version, params: { cutoff: 2400 } });
    expect(Object.keys(preset.params)).toEqual(['cutoff']);
    expect(matches(preset, values)).toBe(true);
    expect(matches(preset, values.map((v) => v.id === 'resonance' ? { ...v, value: 0.9 } : v))).toBe(false);
  });

  it('applies as one batch that sets every param, clamped, or back to default', () => {
    const command = presetCommand(7, { module: 'confu.synth', params: { cutoff: 99999, gone: 1 } });
    expect(command.type).toBe('batch');
    const commands = command.type === 'batch' ? command.commands : [];
    expect(commands).toHaveLength(synth.params.length);
    expect(commands).toContainEqual({ type: 'setParam', block: 7, param: 'cutoff', value: 20000 });
    expect(commands).toContainEqual({ type: 'setParam', block: 7, param: 'resonance', value: null });
    expect(commands.some((c) => c.type === 'setParam' && c.param === 'gone')).toBe(false);
  });

  it('round-trips a file and drops what it cannot use', () => {
    const preset = capture('confu.synth', 'Lead', values);
    const file = JSON.parse(JSON.stringify(presetFile([preset])));
    expect(readPresets(file)).toEqual([{ name: 'Lead', module: 'confu.synth', version: synth.version, params: { cutoff: 2400 } }]);
    expect(readPresets({ format: 'confustudio-presets', version: 1, presets: [
      { name: 'Bad module', module: 'confu.nope', version: 1, params: {} },
      { name: 'Bad value', module: 'confu.synth', version: 1, params: { cutoff: 'loud', unknown: 3 } },
      null,
    ] })).toEqual([{ name: 'Bad value', module: 'confu.synth', version: 1, params: {} }]);
    expect(readPresets('nonsense')).toEqual([]);
  });
});
