/** Direction C face layouts. Section membership follows the engine Block pages. */
export type FaceKit = 'acid' | 'mono' | 'poly' | 'piano';
export type FaceSignal = 'sound' | 'keys' | 'mod';
export type FaceKind = 'knob' | 'hero' | 'trim' | 'switch' | 'selector' | 'fader' | 'lamp';

export interface FaceControl {
  /** The param id. */
  id: string;
  kind: FaceKind;
  /** A short printed legend that also appears in the param’s accessible name. */
  legend?: string;
}
export interface FaceCaption { caption: string; span: number }
export type FaceCell = FaceControl | FaceControl[] | FaceCaption | null;

export interface FaceSection {
  name: string;
  /** Section mark on the flow line: round sound, square notes in, triangle modulation. */
  signal: FaceSignal;
  /** The one live readout sits at the top of this section. */
  screen?: true;
  rows: FaceCell[][];
  phone?: FaceCell[][];
}
export interface FaceSpread { label: string; sections: string[] }
export interface Face {
  kit: FaceKit;
  /** Name on the removable title decal, and what it is. */
  title: string;
  kind: string;
  sections: FaceSection[];
  spreads: FaceSpread[];
}

export const FACES: Record<string, Face> = {
  'confu.piano': {
    kit: 'piano', title: 'Piano', kind: 'Modelled grand',
    sections: [
      {
        name: 'Tone', signal: 'sound',
        rows: [[{ id: 'hardness', kind: 'hero' }, { id: 'body', kind: 'knob' }],
          [{ id: 'width', kind: 'knob' }, { id: 'level', kind: 'knob' }]],
      },
      {
        name: 'Pedal', signal: 'keys',
        rows: [[{ id: 'sustain', kind: 'switch' }]],
      },
    ],
    spreads: [{ label: 'Piano', sections: ['Tone', 'Pedal'] }],
  },

  'confu.acid': {
    kit: 'acid', title: "AcidLove", kind: "Bass synth",
    sections: [
      {
        name: "Voice", signal: 'sound',
        rows: [
          [{ id: "tuning", kind: 'knob' }, { id: "slide", kind: 'knob' }],
          [{ id: "waveform", kind: 'switch' }],
        ],
      },
      {
        name: "Filter", signal: 'sound', screen: true,
        rows: [
          [{ id: "cutoff", kind: 'hero' }, { id: "resonance", kind: 'knob', legend: "RES" }],
          [{ id: "env_mod", kind: 'knob' }, { id: "decay", kind: 'knob' }],
        ],
        phone: [
          [{ id: "cutoff", kind: 'hero' }, { id: "resonance", kind: 'knob', legend: "RES" }],
          [{ id: "env_mod", kind: 'knob' }, { id: "decay", kind: 'knob' }],
        ],
      },
      {
        name: "Accent", signal: 'sound',
        rows: [
          [{ id: "accent", kind: 'knob' }],
          [{ id: "accented", kind: 'lamp' }],
        ],
      },
      {
        name: "Output", signal: 'sound',
        rows: [
          [{ id: "level", kind: 'knob' }],
        ],
      },
    ],
    spreads: [
      { label: "Whole face", sections: ["Voice", "Filter", "Accent", "Output"] },
    ],
  },
  'confu.mono': {
    kit: 'mono', title: "MonoCeros", kind: "Mono synth",
    sections: [
      {
        name: "Controllers", signal: 'keys',
        rows: [
          [{ id: "glide", kind: 'knob' }],
          [{ id: "mod_mix", kind: 'knob' }],
          [{ id: "mod_amount", kind: 'knob' }],
        ],
      },
      {
        name: "Oscillators", signal: 'sound',
        rows: [
          [{ id: "osc1_range", kind: 'selector', legend: "RANGE" }, { id: "drift", kind: 'trim' }, { id: "osc1_wave", kind: 'selector', legend: "WAVE" }, null],
          [{ id: "osc2_range", kind: 'selector', legend: "RANGE" }, { id: "osc2_tune", kind: 'knob', legend: "TUNE" }, { id: "osc2_wave", kind: 'selector', legend: "WAVE" }, null],
          [{ id: "osc3_range", kind: 'selector', legend: "RANGE" }, { id: "osc3_tune", kind: 'knob', legend: "TUNE" }, { id: "osc3_wave", kind: 'selector', legend: "WAVE" }, { id: "osc3_keys", kind: 'switch' }],
        ],
        phone: [
          [{ id: "osc1_range", kind: 'selector', legend: "RANGE" }, { id: "drift", kind: 'trim' }, { id: "osc1_wave", kind: 'selector', legend: "WAVE" }],
          [{ id: "osc2_range", kind: 'selector', legend: "RANGE" }, { id: "osc2_tune", kind: 'knob', legend: "TUNE" }, { id: "osc2_wave", kind: 'selector', legend: "WAVE" }],
          [{ id: "osc3_range", kind: 'selector', legend: "RANGE" }, { id: "osc3_tune", kind: 'knob', legend: "TUNE" }, { id: "osc3_wave", kind: 'selector', legend: "WAVE" }],
          [{ id: "osc3_keys", kind: 'switch' }],
        ],
      },
      {
        name: "Mixer", signal: 'sound',
        rows: [
          [{ id: "osc1_level", kind: 'knob', legend: "OSC 1" }, { id: "noise_level", kind: 'knob' }],
          [{ id: "osc2_level", kind: 'knob', legend: "OSC 2" }, { id: "noise_color", kind: 'switch', legend: "COLOR" }],
          [{ id: "osc3_level", kind: 'knob', legend: "OSC 3" }, { id: "loop", kind: 'knob' }],
        ],
      },
      {
        name: "Filter", signal: 'sound', screen: true,
        rows: [
          [{ id: "cutoff", kind: 'hero' }, { id: "emphasis", kind: 'knob' }, { id: "contour", kind: 'knob' }, { id: "key_track", kind: 'selector' }],
          [{ id: "mod_filter", kind: 'switch' }, { id: "f_attack", kind: 'knob', legend: "ATTACK" }, { id: "f_decay", kind: 'knob', legend: "DECAY" }, { id: "f_sustain", kind: 'knob', legend: "SUSTAIN" }],
        ],
      },
      {
        name: "Loudness", signal: 'sound',
        rows: [
          [{ id: "a_attack", kind: 'knob', legend: "ATTACK" }, { id: "a_decay", kind: 'knob', legend: "DECAY" }],
          [{ id: "a_sustain", kind: 'knob', legend: "SUSTAIN" }, { id: "decay_release", kind: 'switch' }],
        ],
      },
      {
        name: "Output", signal: 'sound',
        rows: [
          [{ id: "level", kind: 'knob' }],
        ],
      },
      {
        name: "Strip", signal: 'mod',
        rows: [
          [{ caption: "MODULATION", span: 3 }, { caption: "LFO", span: 3 }],
          [{ id: "mod_osc", kind: 'switch' }, { id: "mod_a", kind: 'switch' }, { id: "mod_b", kind: 'switch' }, { id: "lfo_rate", kind: 'knob' }, { id: "lfo_shape", kind: 'switch', legend: "SHAPE" }, { id: "lfo_sync", kind: 'switch', legend: "SYNC" }],
          [{ caption: "KEYS", span: 2 }, { caption: "VELOCITY", span: 3 }, { caption: "BEND", span: 2 }],
          [{ id: "priority", kind: 'switch' }, { id: "retrigger", kind: 'switch' }, { id: "vel_cutoff", kind: 'trim' }, { id: "vel_contour", kind: 'trim' }, { id: "vel_loudness", kind: 'trim' }, { id: "bend", kind: 'trim' }, { id: "bend_range", kind: 'selector' }],
        ],
      },
    ],
    spreads: [
      { label: "Sources", sections: ["Controllers", "Oscillators", "Mixer"] },
      { label: "Modifiers", sections: ["Filter", "Loudness", "Output"] },
      { label: "Strip", sections: ["Strip"] },
    ],
  },
  'confu.poly': {
    kit: 'poly', title: "PolyPragmon", kind: "Polyphonic synth",
    sections: [
      {
        name: "LFO", signal: 'mod',
        rows: [
          [{ id: "lfo_rate", kind: 'fader', legend: "RATE" }, { id: "lfo_delay", kind: 'fader', legend: "DELAY" }, { id: "lfo_sync", kind: 'selector', legend: "SYNC" }],
        ],
      },
      {
        name: "Oscillator", signal: 'sound',
        rows: [
          [{ id: "range", kind: 'switch' }, { id: "osc_lfo", kind: 'fader', legend: "LFO" }, { id: "pw", kind: 'fader', legend: "WIDTH" }, { id: "pwm_source", kind: 'switch', legend: "PWM" }, [{ id: "pulse", kind: 'switch' }, { id: "saw", kind: 'switch' }], { id: "sub", kind: 'fader' }, { id: "noise", kind: 'fader' }],
        ],
      },
      {
        name: "High-pass", signal: 'sound',
        rows: [
          [{ id: "hpf", kind: 'selector' }],
          [{ caption: "BOOST ADDS LOW END", span: 1 }],
        ],
      },
      {
        name: "Filter", signal: 'sound', screen: true,
        rows: [
          [{ id: "cutoff", kind: 'hero' }, { id: "resonance", kind: 'fader', legend: "RES" }, [{ id: "env_polarity", kind: 'switch', legend: "POLARITY" }, { id: "vel_cutoff", kind: 'trim', legend: "VEL" }], { id: "env_amount", kind: 'fader', legend: "ENV" }, { id: "filter_lfo", kind: 'fader', legend: "LFO" }, { id: "key_track", kind: 'fader', legend: "KEY" }],
        ],
      },
      {
        name: "Amp", signal: 'sound',
        rows: [
          [[{ id: "amp_mode", kind: 'switch', legend: "MODE" }, { id: "vel_amp", kind: 'trim', legend: "VEL" }], { id: "amp_level", kind: 'fader', legend: "LEVEL" }],
        ],
      },
      {
        name: "Envelope", signal: 'mod',
        rows: [
          [{ id: "attack", kind: 'fader', legend: "ATT" }, { id: "decay", kind: 'fader', legend: "DEC" }, { id: "sustain", kind: 'fader', legend: "SUS" }, { id: "release", kind: 'fader', legend: "REL" }],
        ],
      },
      {
        name: "Voice", signal: 'keys',
        rows: [
          [{ id: "voice_mode", kind: 'switch' }, { id: "detune", kind: 'knob' }],
          [{ id: "glide", kind: 'knob' }],
        ],
      },
      {
        name: "Arpeggio", signal: 'keys',
        rows: [
          [{ id: "arp", kind: 'selector' }, { id: "arp_range", kind: 'selector', legend: "RANGE" }],
          [{ id: "arp_rate", kind: 'selector', legend: "RATE" }, { id: "arp_hold", kind: 'switch', legend: "HOLD" }],
        ],
      },
      {
        name: "Chorus", signal: 'sound',
        rows: [
          [{ id: "chorus", kind: 'selector' }],
        ],
      },
      {
        name: "Bender", signal: 'mod',
        rows: [
          [{ id: "bend", kind: 'knob' }, { id: "bend_range", kind: 'selector', legend: "RANGE" }, { id: "bend_filter", kind: 'fader', legend: "FILTER" }],
        ],
      },
      {
        name: "Output", signal: 'sound',
        rows: [
          [{ id: "level", kind: 'fader' }],
        ],
      },
    ],
    spreads: [
      { label: "Source", sections: ["LFO", "Oscillator", "High-pass"] },
      { label: "Filter", sections: ["Filter"] },
      { label: "Amp and envelope", sections: ["Amp", "Envelope"] },
      { label: "Performance", sections: ["Voice", "Arpeggio", "Chorus", "Bender", "Output"] },
    ],
  },
};

export function faceOf(module: string): Face | undefined {
  return FACES[module];
}

/** Touch cards keep oscillator rows together and reflow wide strips into groups of three. */
export function phoneRows(section: FaceSection): FaceCell[][] {
  if (section.phone) return section.phone;
  const rows: FaceCell[][] = [];
  for (const row of section.rows) {
    if (row.some((cell) => cell && 'caption' in cell)) continue;
    const cells = row.filter((cell) => cell !== null);
    const columns = cells.every((cell) => 'kind' in cell && cell.kind === 'fader') ? 4 : 3;
    for (let i = 0; i < cells.length; i += columns) rows.push(cells.slice(i, i + columns));
  }
  return rows;
}
