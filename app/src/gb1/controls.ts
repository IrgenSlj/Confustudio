import { SEND_LETTERS } from '../document';
import { returnName } from './returns';
import type { BlocksWorkspace } from '../blocks/workspace';
import { CONDITIONS, type BlockId, type DocumentCommand, type SongDocument, type Step, type StepEdit } from '../document';
import { blockDescriptor, descriptor, faderTravel, format, fromNormalized, toNormalized } from '../params';

/** A console fader's printed scale: +12, +6, unity, then every 10 dB down to off. */
const FADER_MARKS = [12, 6, 0, -10, -20, -30, -40, -60].map((db) => ({ at: faderTravel(db), major: db === 0 }));
/** The same scale on a linear-gain fader, whose top is unity. */
const GAIN_MARKS = [0, -10, -20, -30, -40, -60].map((db) => ({ at: faderTravel(db) / 0.75, major: db === 0 }));

export type Page = 'main' | 'seq' | 'sound' | 'filter' | 'amp' | 'fx' | 'mix' | 'mutes' | 'song';
export type Track = SongDocument['tracks'][number];
/** The design palette a track colour can name (the Rust song checks the same list). */
export const TRACK_COLOURS = ['green', 'marine', 'orange', 'ember', 'ice', 'amber'] as const;
export type TrackColour = typeof TRACK_COLOURS[number];
/** A role tone, a palette colour, or the owner's own `#rrggbb`. */
export type Tone = 'drums' | 'bass' | 'lead' | 'ink' | TrackColour | `#${string}`;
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
  /** Where automation has the param right now (0–1), while it moves it. */
  live?: number;
  /** A document param this control sets: lets a drag play it live (an
   * engine record per frame) and commit once on release. */
  param?: { block: BlockId; index: number; value: (normal: number) => number; display: (normal: number) => string };
  /** Scale marks along the travel (0–1); the major one is unity. */
  marks?: { at: number; major: boolean }[];
  command?: (normal: number | null) => DocumentCommand | undefined;
};

/** A page of screen sliders on the wheel. */
export type Bank = { id: string; name: string; page: Page; controls: ControlModel[] };

/** Sliders per bank. */
export const SLIDERS = 4;

/** Every bank the screen wheel turns through, in order. A held step's banks
 * come first; the mixer tab starts on the channel EQ; the wheel wraps. The
 * amp envelope leaves out the track volume, which the mixer owns. */
export function screenBanks(ws: BlocksWorkspace, song: SongDocument, track: Track, pattern: number, step: number,
  { held, mixer, perform }: { held: boolean; mixer: boolean; perform: ControlModel[] }): Bank[] {
  const list = (group: Page) => controls(ws, song, group, track, pattern, step);
  const split = (group: Page, names: string[], all: ControlModel[]) => Array.from({ length: Math.ceil(all.length / SLIDERS) },
    (_, i): Bank => ({ id: `${group}:${i}`, name: names[i] ?? names.at(-1)!, page: group, controls: all.slice(i * SLIDERS, (i + 1) * SLIDERS) }));
  const steps = held ? split('seq', ['Step', 'Note & condition'], list('seq')) : [];
  const main: Bank = { id: 'main:0', name: 'Perform', page: 'main', controls: perform };
  const sound = track.kind === 'drum' ? split('sound', ['Voice', 'Level'], list('sound'))
    : [...split('sound', ['Source'], list('sound')), ...split('filter', ['Filter'], list('filter')),
      ...split('amp', ['Envelope'], list('amp').filter((control) => !control.id.endsWith(':level')))];
  const mix = split('mix', ['EQ gain', 'EQ shape', 'Sends & pan'], list('mix'));
  return mixer ? [...steps, ...mix, main, ...sound] : [...steps, main, ...sound, ...mix];
}

/** Each palette colour's cap (body) and light (LED on the black screens). */
const SWATCHES: Record<TrackColour, [cap: string, light: string]> = {
  green: ['var(--green)', 'var(--green-led)'],
  marine: ['var(--marine)', 'var(--marine-led)'],
  orange: ['var(--orange)', 'var(--orange-led)'],
  ember: ['var(--orange-deep)', 'var(--led-red)'],
  ice: ['var(--grey-600)', 'var(--ice-led)'],
  amber: ['var(--grey-800)', 'var(--led)'],
};
const swatch = (tone: Tone) => SWATCHES[tone as TrackColour] as [string, string] | undefined;
export const isHex = (tone: string): tone is `#${string}` => /^#[0-9a-f]{6}$/.test(tone);
export const light = (tone: Tone) => tone === 'ink' ? 'var(--led)' : isHex(tone) ? tone : swatch(tone)?.[1] ?? `var(--track-${tone}-led)`;
export const cap = (tone: Tone) => tone === 'ink' ? 'var(--ink-900)' : isHex(tone) ? tone : swatch(tone)?.[0] ?? `var(--track-${tone})`;
/** Whether a cap is pale enough to want dark print on it. */
export function paleCap(tone: Tone): boolean {
  if (tone === 'lead' || tone === 'orange') return true;
  if (!isHex(tone)) return false;
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(tone.slice(i, i + 2), 16) / 255);
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b! > 0.45;
}
/** The class a knob cap prints with: a role's own, or pale or dark for a chosen colour. */
export const capClass = (tone: Tone) => tone === 'drums' || tone === 'bass' || tone === 'lead' || tone === 'ink' ? tone : paleCap(tone) ? 'lead' : 'custom';
/** The role colour: drums, or a melodic track's register (below C3 reads as bass). */
export const roleTone = (track: Track): Tone => track.kind === 'drum'
  ? 'drums' : track.root < -1.5 ? 'bass' : 'lead';
/** Track colour: the owner's choice, else the role's. */
export const toneOf = (track: Track): Tone => (track.colour as Tone | undefined) ?? roleTone(track);

export const blankStep = (note?: number): Step => ({
  velocity: 0.8, chance: 1, condition: 0, ratchet: 1, micro: 0, locks: {},
  ...(note === undefined ? {} : { note }),
});

/** Semitone offsets that fit both MIDI and the song's signed note field. */
export function midiNoteRange(track: Track): [number, number] {
  const root = track.kind === 'melodic' ? 60 + track.root * 12 : 60;
  return [Math.max(-128, Math.ceil(-root)), Math.min(127, Math.floor(127 - root))];
}

/** Semitones from the track's root down to the C at or below it, so the
 * roll and keyboard show whole octaves from C to B like a hardware keyboard. */
export function octaveBase(track: Track | null | undefined): number {
  if (track?.kind !== 'melodic') return 0;
  return -((Math.round(track.root * 12) % 12 + 12) % 12);
}

/** A melodic step's note range, in semitones from the root: two octaves
 * down to three up, inside the MIDI range. */
export function noteRange(track: Track): [number, number] {
  const [low, high] = midiNoteRange(track);
  return [Math.max(-24, low), Math.min(36, high)];
}

/** Name of a note given in semitones above the track's root. */
export function noteName(track: Track, semitones: number): string {
  if (track.kind === 'drum') return '';
  const midi = Math.round(60 + track.root * 12 + semitones);
  const names = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
  return `${names[(midi % 12 + 12) % 12]}${Math.floor(midi / 12) - 1}`;
}

function model(id: string, label: string, name: string, tone: Tone): ControlModel {
  return {
    id, label, name, tone, cap: cap(tone), light: light(tone), normal: 0, increment: 0.01,
    text: 'Unavailable', segment: '--', stepped: false, bipolar: false, disabled: true,
  };
}

/** The control with automation's live position, when automation moves it. */
export function withLive(live: Record<string, number>) {
  return (control: ControlModel): ControlModel => {
    const value = live[control.id];
    return value === undefined ? control : { ...control, live: value };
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
    text: format(definition, param.value), segment: format(definition, param.value),
    param: {
      block, index: descriptor(module).params.indexOf(definition),
      value: (normal) => fromNormalized(definition, normal),
      display: (normal) => format(definition, fromNormalized(definition, normal)),
    },
    ...(definition.curve.type === 'fader' ? { marks: definition.unit === 'db' ? FADER_MARKS : GAIN_MARKS } : {}),
    stepped: definition.labels.length > 0, // Symmetric dB ranges (EQ boost/cut) light from the centre; gain does not.
    bipolar: definition.min < 0 && definition.max > 0 && (definition.unit !== 'db' || definition.min === -definition.max),
    command: (normal) => ({
      type: 'setParam', block, param: id,
      value: normal === null ? null : fromNormalized(definition, normal),
    }),
  };
}

/** A runtime performance control (not saved in the song): the host handles it by id. */
export function performanceControl(id: string, label: string, name: string, value: number, min: number, max: number): ControlModel {
  const normal = (value - min) / (max - min);
  return {
    ...model(id, label, name, 'ink'), disabled: false, normal, increment: 0.01,
    text: value.toFixed(2), segment: value.toFixed(2), bipolar: min < 0 && max > 0,
  };
}

export function numberControl(
  id: string, label: string, name: string, tone: Tone, value: number, min: number, max: number, fallback: number,
  display: (value: number) => string, command: (value: number) => DocumentCommand, quantum = 1,
): ControlModel {
  const steps = Math.round((max - min) / quantum);
  return {
    ...model(id, label, name, tone), disabled: false,
    normal: Math.max(0, Math.min(1, (value - min) / (max - min))), increment: 1 / steps,
    text: display(value), segment: display(value),
    command: (normal) => command(normal === null ? fallback : min + Math.round(normal * steps) * quantum),
  };
}

/** Song tempo, for the knob under the transport. */
export const tempoControl = (song: SongDocument) =>
  numberControl('bpm', 'BPM', 'Tempo', 'ink', song.tempo, 40, 240, 122, String, (v) => ({ type: 'setTempo', value: v }));
/** Song swing. */
export const swingControl = (song: SongDocument) =>
  numberControl('swing', 'Swing', 'Swing', 'ink', song.swing * 100, 0, 100, 0, (v) => `${Math.round(v)}%`, (v) => ({ type: 'setSwing', value: v / 100 }));

export function mixerControl(ws: BlocksWorkspace, song: SongDocument, channel: number, id: string, label: string, tone: Tone, name?: string) {
  return paramControl(ws, song.routing.mixer, 'confu.mixer', `ch${channel + 1}_${id}`, label, tone, name);
}

export function controls(ws: BlocksWorkspace, song: SongDocument, page: Page, track: Track, pattern: number, step: number) {
  const tone = toneOf(track);
  const voice = song.routing.voices.find((v) => v.instrument.id === track.instrument)!;
  const instrument = (id: string, label: string, name?: string) => paramControl(ws, voice.instrument.id, voice.instrument.module, id, label, tone, name);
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
    // The selected track's mixer channel: its console EQ, pan and level.
    const shared = song.tracks.filter((lane) => lane.instrument === track.instrument).length > 1;
    const channel = (id: string, label: string) => mixerControl(ws, song, voice.channel, id, label, tone, `${shared ? 'Kit' : track.name} ${label}`);
    // Three banks of four: EQ gain (with the fader), EQ frequency and
    // width, then the sends and pan.
    return [
      channel('eq_low', 'Low'), channel('eq_mid', 'Mid'), channel('eq_high', 'High'), channel('gain', 'Level'),
      channel('eq_low_freq', 'Lo Hz'), channel('eq_mid_freq', 'Mid Hz'), channel('eq_high_freq', 'Hi Hz'), channel('eq_mid_q', 'Q'),
      // The first two return channels' sends; the Shift Send mode has them all.
      ...song.routing.returns.slice(0, 2).map((entry) => channel(`send_${SEND_LETTERS[entry.send]}`, returnName(entry))),
      channel('pan', 'Pan'),
    ];
  }
  // Only controls the engine has: proposed ones stay in the plan, not on
  // the panel as greyed-out knobs.
  const kit = song.tracks.filter((lane) => lane.instrument === track.instrument).length > 1;
  const drive = () => instrument('drive', kit ? 'Kit Drv' : 'Drive');
  const volume = () => instrument('level', kit ? 'Kit Vol' : 'Volume', kit ? 'Drum Kit Volume' : `${track.name} Volume`);
  if (voice.instrument.module === 'confu.sampler') {
    return page === 'sound'
      ? [instrument('tune', 'Tune'), instrument('gate', 'Playback'), instrument('release', 'Release'), instrument('level', 'Volume')]
      : [];
  }
  if (voice.instrument.module === 'confu.piano') {
    if (page === 'sound') return [instrument('hardness', 'Felt'), instrument('body', 'Body'), instrument('width', 'Width'), instrument('level', 'Volume')];
    if (page === 'amp') return [instrument('sustain', 'Pedal')];
    if (page === 'filter') return [];
  }
  // The acid voice: one knob row like its circuit family's (tuning, cutoff,
  // resonance, env mod, decay, accent), split over the three banks.
  if (voice.instrument.module === 'confu.acid') {
    if (page === 'sound') return [instrument('waveform', 'Wave'), instrument('tuning', 'Tune'), instrument('slide', 'Slide'), instrument('level', 'Volume')];
    if (page === 'filter') return [instrument('cutoff', 'Cut'), instrument('resonance', 'Res'), instrument('env_mod', 'Env'), instrument('decay', 'Decay')];
    if (page === 'amp') return [instrument('accent', 'Accent'), instrument('level', 'Volume')];
  }
  // The poly: sources and chorus, the filter, then the envelope.
  if (voice.instrument.module === 'confu.poly') {
    if (page === 'sound') return [instrument('saw', 'Saw'), instrument('pulse', 'Pulse'), instrument('pw', 'PW'), instrument('sub', 'Sub'), instrument('noise', 'Noise'), instrument('range', 'Range'), instrument('chorus', 'Chorus'), instrument('level', 'Volume')];
    if (page === 'filter') return [instrument('cutoff', 'Cut'), instrument('resonance', 'Res'), instrument('env_amount', 'Env'), instrument('filter_lfo', 'LFO'), instrument('key_track', 'Keys'), instrument('hpf', 'HPF')];
    if (page === 'amp') return [instrument('attack', 'Attack'), instrument('decay', 'Decay'), instrument('sustain', 'Sust'), instrument('release', 'Release'), instrument('arp', 'Arp'), instrument('voice_mode', 'Voices')];
  }
  // The mono: oscillators and mixer, the ladder, then the contours and keys.
  if (voice.instrument.module === 'confu.mono') {
    if (page === 'sound') return [instrument('osc1_wave', 'Wave 1'), instrument('osc2_wave', 'Wave 2'), instrument('osc2_tune', 'Tune 2'), instrument('osc2_level', 'Osc 2'), instrument('osc3_level', 'Osc 3'), instrument('noise_level', 'Noise'), instrument('loop', 'Loop'), instrument('level', 'Volume')];
    if (page === 'filter') return [instrument('cutoff', 'Cut'), instrument('emphasis', 'Emph'), instrument('contour', 'Contour'), instrument('f_decay', 'Decay'), instrument('key_track', 'Keys')];
    if (page === 'amp') return [instrument('a_attack', 'Attack'), instrument('a_decay', 'Decay'), instrument('a_sustain', 'Sust'), instrument('decay_release', 'D-Rel'), instrument('level', 'Volume')];
  }
  if (page === 'sound') {
    return drum
      ? [...(tune ? [instrument(tune, 'Tune')] : []), instrument(decay, 'Decay'),
        ...(color ? [instrument(color, color.endsWith('punch') ? 'Punch' : color.endsWith('snap') ? 'Snap' : 'Tone')] : []), drive(), volume()]
      : [instrument('waveform', 'Wave'), instrument('detune', 'Detune'), instrument('pulse_width', 'PW'), instrument('level', 'Volume')];
  }
  if (page === 'filter') {
    return drum ? [drive()] : [
      instrument('cutoff', 'Cut'), instrument('resonance', 'Res'),
      instrument('env_amount', 'Env'), instrument('filter_decay', 'Decay'),
    ];
  }
  if (page === 'amp') {
    return drum ? [instrument(decay, 'Decay'), volume()] : [
      instrument('attack', 'Attack'), instrument('decay', 'Decay'),
      instrument('sustain', 'Sust'), instrument('release', 'Release'), instrument('level', 'Volume'),
    ];
  }
  if (page === 'fx') {
    return [0, 1, 2, 3, 0, 1, 2, 3].map((index, i) => {
      const effect = voice.effects[index];
      const ids = effect && blockDescriptor(effect.module).block.controls;
      const id = ids?.[i < 4 ? ids.length - 1 : 1];
      return effect && id ? paramControl(ws, effect.id, effect.module, id, `${index + 1} ${id}`, tone)
        : model(`empty-fx-${i}`, `FX ${index + 1}`, 'Empty effect slot', tone);
    });
  }
  if (page !== 'seq') return [];
  // The held step: each knob sends one Rust `StepEdit`, so undo is exact.
  const shown = track.patterns[pattern]?.[step] ?? blankStep(drum ? undefined : 0);
  const edit = (value: StepEdit): DocumentCommand => ({ type: 'editStep', track: track.id, pattern, step, edit: value });
  const conditions = CONDITIONS.map((c) => c.code);
  const conditionIndex = Math.max(0, conditions.indexOf(shown.condition));
  const pitchParam = drum ? ws.trackInfo(track.id).pitchParam : null;
  const base = pitchParam ? ws.parameters(voice.instrument.id).find((p) => p.id === pitchParam)?.value : undefined;
  const locked = pitchParam ? shown.locks[pitchParam] : undefined;
  const semitones = locked && base ? Math.round(12 * Math.log2(locked / base)) : 0;
  const pitch = drum
    ? numberControl('pitch', 'Pitch', 'Step Pitch', tone, semitones, -24, 24, 0,
      (v) => `${v > 0 ? '+' : ''}${v} st`, (v) => edit({ pitch: v }))
    : numberControl('note', 'Note', 'Step Note', tone, shown.note ?? 0, noteRange(track)[0], noteRange(track)[1], 0,
      (v) => noteName(track, v), (note) => edit({ note }));
  // A note's own gate in musical steps; the first stop plays the track's.
  const lengths = [0, 0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4, 6, 8, 12, 16, 32, 64];
  const lengthIndex = shown.length === undefined ? 0
    : lengths.reduce((best, v, i) => i && Math.abs(v - shown.length!) < Math.abs(lengths[best]! - shown.length!) ? i : best, 1);
  const melodic = track.kind === 'melodic' ? track : undefined;
  const noteLength = melodic ? [{ ...numberControl('length', 'Len', 'Note Length', tone, lengthIndex, 0, lengths.length - 1, 0,
    (i) => i ? `${lengths[i]} st` : `Trk ${+melodic.gate.toFixed(2)}`, (i) => edit({ length: i ? lengths[i]! : null })), stepped: true }] : [];
  return [
    numberControl('velocity', 'Velo', 'Step Velocity', tone, shown.velocity * 100, 1, 100, 80, (v) => `${v}%`, (v) => edit({ velocity: v / 100 })),
    numberControl('micro', 'Micro', 'Step Timing', tone, shown.micro * 100, -50, 50, 0, (v) => `${v > 0 ? '+' : ''}${v}%`, (v) => edit({ micro: v / 100 })),
    numberControl('chance', 'Prob', 'Step Chance', tone, shown.chance * 100, 0, 100, 100, (v) => `${v}%`, (v) => edit({ chance: v / 100 })),
    { ...numberControl('ratchet', 'Ratch', 'Step Ratchet', tone, shown.ratchet, 1, 8, 1, (v) => `${v}X`, (v) => edit({ ratchet: v })), stepped: true },
    pitchParam || !drum ? pitch : { ...pitch, disabled: true, text: 'No pitch', segment: '--' },
    ...noteLength,
    { ...numberControl('condition', 'Cond', 'Step Condition', tone, conditionIndex, 0, conditions.length - 1, 0,
      (i) => (CONDITIONS[i]?.label ?? 'always').toUpperCase(), (i) => edit({ condition: conditions[i] ?? 0 })), stepped: true },
  ];
}
