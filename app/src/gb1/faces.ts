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
export interface FaceCaption { caption: string }
export type FaceCell = FaceControl | FaceControl[] | FaceCaption;

export interface FaceSection {
  name: string;
  /** Section mark on the flow line: round sound, square notes in, triangle modulation. */
  signal: FaceSignal;
  /** The one live readout sits at the top of this section. */
  screen?: true;
  rows: FaceCell[][];
}
export interface Face {
  kit: FaceKit;
  /** Name on the removable title decal, and what it is. */
  title: string;
  kind: string;
  sections: FaceSection[];
}

export const FACES: Record<string, Face> = {
  'confu.piano': {
    kit: 'piano', title: 'Piano', kind: 'Modelled grand',
    sections: [
      {
        name: 'Tone', signal: 'sound',
        rows: [[{ id: 'hardness', kind: 'hero' }],
          [{ id: 'body', kind: 'knob' }, { id: 'bridge_coupling', kind: 'knob', legend: 'BRIDGE' }],
          [{ id: 'width', kind: 'knob' }, { id: 'level', kind: 'knob' }]],
      },
      {
        name: 'Pedal', signal: 'keys',
        rows: [[{ id: 'sustain', kind: 'switch' }]],
      },
    ],
  },

  'confu.acid': {
    kit: 'acid', title: "AcidLove", kind: "Bass synth",
    sections: [
      {
        name: "Voice", signal: 'sound',
        rows: [
          [{ id: "tuning", kind: 'knob' }, { id: "slide", kind: 'knob' }],
          [{ id: "waveform", kind: 'switch' }, { id: "voicing", kind: 'switch' }],
        ],
      },
      {
        name: "Filter", signal: 'sound', screen: true,
        rows: [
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
          [{ id: "osc1_range", kind: 'selector', legend: "RANGE" }, { id: "drift", kind: 'trim' }, { id: "osc1_wave", kind: 'selector', legend: "WAVE" }],
          [{ id: "osc2_range", kind: 'selector', legend: "RANGE" }, { id: "osc2_tune", kind: 'knob', legend: "TUNE" }, { id: "osc2_wave", kind: 'selector', legend: "WAVE" }],
          [{ id: "osc3_range", kind: 'selector', legend: "RANGE" }, { id: "osc3_tune", kind: 'knob', legend: "TUNE" }, { id: "osc3_wave", kind: 'selector', legend: "WAVE" }, { id: "osc3_keys", kind: 'switch' }],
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
          [{ caption: "Modulation" }],
          [{ id: "mod_osc", kind: 'switch' }, { id: "mod_a", kind: 'switch' }, { id: "mod_b", kind: 'switch' }],
          [{ caption: "LFO" }],
          [{ id: "lfo_rate", kind: 'knob' }, { id: "lfo_shape", kind: 'switch', legend: "SHAPE" }, { id: "lfo_sync", kind: 'switch', legend: "SYNC" }],
          [{ caption: "Keys and bend" }],
          [{ id: "priority", kind: 'switch' }, { id: "retrigger", kind: 'switch' }],
          [{ id: "bend", kind: 'trim' }, { id: "bend_range", kind: 'selector' }],
          [{ caption: "Velocity" }],
          [{ id: "vel_cutoff", kind: 'trim' }, { id: "vel_contour", kind: 'trim' }, { id: "vel_loudness", kind: 'trim' }],
        ],
      },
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
          // Pulse sits under its width modulation source; saw under range.
          [{ id: "range", kind: 'switch' }, { id: "pwm_source", kind: 'switch', legend: "PWM" }],
          [{ id: "saw", kind: 'switch' }, { id: "pulse", kind: 'switch' }],
          [{ id: "osc_lfo", kind: 'fader', legend: "LFO" }, { id: "pw", kind: 'fader', legend: "WIDTH" },
            { id: "sub", kind: 'fader' }, { id: "noise", kind: 'fader' }],
        ],
      },
      {
        name: "High-pass", signal: 'sound',
        rows: [
          [{ id: "hpf", kind: 'selector' }],
          [{ caption: "BOOST ADDS LOW END" }],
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
  },
};

export function faceOf(module: string): Face | undefined {
  return FACES[module];
}

/** Rail rows fit three controls, with four columns reserved for faders. */
/**
 * A section's rows for the narrow panel: three controls to a row (four
 * faders). A design row that fits beside the previous one joins it, and a
 * wider row flows on, so short rows do not leave empty bands to scroll past.
 * Captions keep a row of their own.
 */
export function stackedRows(section: FaceSection): FaceCell[][] {
  const rows: FaceCell[][] = [];
  let current: FaceCell[] = [];
  let width = 3;
  const flush = () => { if (current.length) rows.push(current); current = []; };
  for (const row of section.rows) {
    if (row.some((cell) => 'caption' in cell)) {
      flush();
      rows.push(row);
      continue;
    }
    const columns = row.every((cell) => 'kind' in cell && cell.kind === 'fader') ? 4 : 3;
    if (columns !== width) { flush(); width = columns; }
    if (row.length <= columns) {
      if (current.length + row.length > columns) flush();
      current.push(...row);
      continue;
    }
    for (const cell of row) {
      if (current.length === columns) flush();
      current.push(cell);
    }
  }
  flush();
  return rows;
}
