import type { BlocksWorkspace } from '../blocks/workspace';
import type { BlockId, DocumentCommand, SongDocument, Step } from '../document';
import { descriptor, format, fromNormalized, toNormalized, type Param } from '../params';

export type Page = 'seq' | 'sound' | 'mix';
export type Track = SongDocument['tracks'][number];
export type Tone = 'drums' | 'bass' | 'lead' | 'ink';
export type ControlModel = {
  id: string;
  label: string;
  name: string;
  tone: Tone;
  cap: string;
  light: string;
  normal: number;
  increment: number;
  text: string;
  segment: string;
  stepped: boolean;
  bipolar: boolean;
  disabled: boolean;
  command?: (normal: number | null) => DocumentCommand | undefined;
};

export const light = (tone: Tone) => tone === 'ink' ? 'var(--led)' : `var(--track-${tone}-led)`;
export const cap = (tone: Tone) => tone === 'ink' ? 'var(--ink-900)' : `var(--track-${tone})`;
export const toneOf = (track: Track, song: SongDocument): Tone => track.kind === 'drum'
  ? 'drums' : song.routing.voices[1]?.instrument.id === track.instrument ? 'bass' : 'lead';

export const blankStep = (row?: number): Step => ({
  velocity: 0.8, chance: 1, condition: 0, ratchet: 1, micro: 0, locks: {},
  ...(row === undefined ? {} : { row }),
});

export function noteName(track: Track, row: number): string {
  if (track.kind === 'drum') return '';
  const midi = Math.round(60 + track.root * 12 + (track.rows[row] ?? 0));
  const names = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  return `${names[(midi % 12 + 12) % 12]}${Math.floor(midi / 12) - 1}`;
}

function valueOnScreen(p: Param, value: number): string {
  if (p.labels.length) return format(p, value).toUpperCase().slice(0, 5);
  if (p.unit === 'hz' && value >= 1000) return `${(value / 1000).toFixed(value < 10000 ? 2 : 1)}K`;
  if (p.unit === 'percent') return String(Math.round(value * 100));
  if (p.unit === 'db') return value.toFixed(1);
  if (Math.abs(value) >= 100) return String(Math.round(value));
  return String(Number(value.toPrecision(3))).slice(0, 5);
}

function model(id: string, label: string, name: string, tone: Tone): ControlModel {
  return {
    id, label, name, tone, cap: cap(tone), light: light(tone), normal: 0, increment: 0.01,
    text: 'Unavailable', segment: '--', stepped: false, bipolar: false, disabled: true,
  };
}

export function paramControl(
  ws: BlocksWorkspace, block: BlockId, module: string, id: string, label: string, tone: Tone, name?: string,
): ControlModel {
  const definition = descriptor(module).params.find((p) => p.id === id);
  const control = model(`${block}:${id}`, label, name ?? definition?.name ?? label, tone);
  if (!definition) return control;
  const param = ws.parameters(block).find((p) => p.id === id);
  if (!param) return control;
  return {
    ...control, disabled: false, normal: toNormalized(definition, param.value),
    increment: definition.curve.type === 'stepped' ? 1 / (definition.curve.steps - 1) : 0.01,
    text: format(definition, param.value), segment: valueOnScreen(definition, param.value),
    stepped: definition.labels.length > 0, bipolar: definition.min < 0 && definition.max > 0 && definition.unit !== 'db',
    command: (normal) => ({
      type: 'setParam', block, param: id,
      value: normal === null ? null : fromNormalized(definition, normal),
    }),
  };
}

function numberControl(
  id: string, label: string, name: string, tone: Tone, value: number, min: number, max: number, fallback: number,
  display: (value: number) => string, command: (value: number) => DocumentCommand,
): ControlModel {
  return {
    ...model(id, label, name, tone), disabled: false,
    normal: Math.max(0, Math.min(1, (value - min) / (max - min))), increment: 1 / Math.max(1, max - min),
    text: display(value), segment: display(value), command: (normal) => command(normal === null ? fallback : Math.round(min + normal * (max - min))),
  };
}

export function mixerControl(ws: BlocksWorkspace, song: SongDocument, channel: number, id: string, label: string, tone: Tone, name?: string) {
  return paramControl(ws, song.routing.mixer, 'confu.mixer', `ch${channel + 1}_${id}`, label, tone, name);
}

export function controls(ws: BlocksWorkspace, song: SongDocument, page: Page, track: Track, pattern: number, step: number) {
  const tone = toneOf(track, song);
  const voice = song.routing.voices.find((v) => v.instrument.id === track.instrument)!;
  const instrument = (id: string, label: string, name?: string) => paramControl(ws, voice.instrument.id, voice.instrument.module, id, label, tone, name);
  const mix = [
    mixerControl(ws, song, voice.channel, 'gain', 'Level', tone),
    mixerControl(ws, song, voice.channel, 'pan', 'Pan', tone),
    mixerControl(ws, song, voice.channel, 'send_a', 'Delay', tone),
    mixerControl(ws, song, voice.channel, 'send_b', 'Reverb', tone),
  ];
  const drum = track.kind === 'drum';
  const drumParams = drum ? [
    ['kick_tune', 'kick_decay', 'kick_punch'],
    ['snare_tune', 'snare_decay', 'snare_snap'],
    ['', 'hat_decay', 'hat_tone'],
    ['', 'open_decay', 'hat_tone'],
    ['', 'clap_decay', ''],
  ][track.note] ?? [] : [];
  const [tune = '', decay = '', color = ''] = drumParams;
  if (page === 'mix') {
    return [...mix,
      paramControl(ws, song.routing.returns[0], 'confu.delay', 'time', 'Time', 'ink', 'Delay Time'),
      paramControl(ws, song.routing.returns[1], 'confu.reverb', 'size', 'Room', 'ink'),
      paramControl(ws, song.routing.returns[1], 'confu.reverb', 'decay', 'Decay', 'ink', 'Reverb Decay'),
      paramControl(ws, song.routing.limiter, 'confu.master', 'gain', 'Mstr', 'ink', 'Master Gain'),
    ];
  }
  if (page === 'sound') {
    return drum
      ? [instrument(tune, 'Tune'), instrument(decay, 'Decay'), instrument(color, 'Tone'), instrument('level', 'Volume', 'Drum Kit Volume'), ...mix]
      : [instrument('waveform', 'Wave'), instrument('cutoff', 'Cutoff'), instrument('resonance', 'Reso'),
        instrument('env_amount', 'Env'), instrument('decay', 'Decay'), model('glide', 'Glide', 'Glide', tone),
        model('synth-tune', 'Tune', 'Synth Tune', tone), instrument('level', 'Level')];
  }

  const current = track.patterns[pattern]?.[step] ?? blankStep(drum ? undefined : 0);
  const edit = (value: Step): DocumentCommand => ({ type: 'setStep', track: track.id, pattern, step, value });
  return [
    drum ? instrument(tune, 'Tune') : numberControl('note', 'Note', 'Step Note', tone, current.row ?? 0, 0,
      Math.max(1, track.rows.length - 1), 0, (v) => noteName(track, v), (row) => edit({ ...current, row: Math.min(row, track.rows.length - 1) })),
    numberControl('velocity', 'Velocity', 'Step Velocity', tone, current.velocity * 100, 1, 100, 80, String, (v) => edit({ ...current, velocity: v / 100 })),
    numberControl('bpm', 'BPM', 'Tempo', 'ink', song.tempo, 40, 240, 122, String, (v) => ({ type: 'setTempo', value: v })),
    numberControl('swing', 'Swing', 'Swing', 'ink', song.swing * 100, 0, 100, 0, String, (v) => ({ type: 'setSwing', value: v / 100 })),
    ...mix,
  ];
}
