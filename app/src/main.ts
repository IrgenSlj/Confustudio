// The prototype page: transport, step grids, descriptor-driven controls.

import './style.css';
import { EngineHost } from './engine';
import { descriptor, format, fromNormalized, type Param, toNormalized } from './params';
import {
  compile,
  defaultSong,
  drumStep,
  loadSong,
  melodicPitch,
  type MelodicTrack,
  melodicStep,
  saveSong,
  Slot,
  type Song,
  STEPS,
} from './song';

const NOTE_NAMES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
const TICKS_PER_STEP = 240;

let song: Song = loadSong() ?? defaultSong();
let engine: EngineHost | null = null;
const columns: HTMLElement[][] = Array.from({ length: STEPS }, () => []);
const meters = new Map<number, HTMLElement>();
let renderedStep = -1;

const app = document.querySelector<HTMLElement>('#app')!;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> & { class?: string } = {},
  ...children: (Node | string)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  const { class: cls, ...rest } = props;
  Object.assign(node, rest);
  if (cls) node.className = cls;
  node.append(...children);
  return node;
}

function changed(): void {
  saveSong(song);
}

// ---------------------------------------------------------------- controls

function paramValue(slot: number, p: Param): number {
  return song.params[slot]?.[p.id] ?? p.default;
}

function setParamValue(slot: number, index: number, p: Param, value: number): void {
  (song.params[slot] ??= {})[p.id] = value;
  engine?.setParam(slot, index, value);
  changed();
}

function control(slot: number, moduleId: string, id: string, label?: string): HTMLElement {
  const d = descriptor(moduleId);
  const index = d.params.findIndex((p) => p.id === id);
  const p = d.params[index];
  if (!p) throw new Error(`${moduleId} has no param ${id}`);
  const value = el('output', { textContent: format(p, paramValue(slot, p)) });

  if (p.curve.type === 'stepped' && p.curve.steps === 2) {
    const button = el('button', { class: 'toggle', textContent: label ?? p.name });
    const sync = () => button.classList.toggle('on', paramValue(slot, p) >= 0.5);
    button.onclick = () => {
      setParamValue(slot, index, p, paramValue(slot, p) >= 0.5 ? 0 : 1);
      sync();
    };
    sync();
    return button;
  }

  const input = el('input', {
    type: 'range',
    min: '0',
    max: '1',
    step: p.curve.type === 'stepped' ? String(1 / (p.curve.steps - 1)) : '0.001',
    value: String(toNormalized(p, paramValue(slot, p))),
  });
  input.oninput = () => {
    const v = fromNormalized(p, Number(input.value));
    value.textContent = format(p, v);
    setParamValue(slot, index, p, v);
  };
  // Double-click resets to the default.
  input.ondblclick = () => {
    input.value = String(toNormalized(p, p.default));
    input.dispatchEvent(new Event('input'));
  };
  return el('label', { class: 'control', title: `${p.name}: double-click to reset` }, el('span', { textContent: label ?? p.name }), input, value);
}

function controls(slot: number, moduleId: string, ids: string[]): HTMLElement {
  return el('div', { class: 'controls' }, ...ids.map((id) => control(slot, moduleId, id)));
}

// ---------------------------------------------------------------- grids

function cell(step: number, on: boolean, strength = 1): HTMLButtonElement {
  const b = el('button', { class: 'cell' });
  b.dataset.beat = String(step % 4 === 0);
  paint(b, on, strength);
  columns[step]?.push(b);
  return b;
}

function paint(b: HTMLElement, on: boolean, strength = 1): void {
  b.classList.toggle('on', on);
  b.style.setProperty('--strength', String(on ? 0.35 + 0.65 * strength : 0));
}

function drumGrid(): HTMLElement {
  return el(
    'div',
    { class: 'grid' },
    ...song.drums.map((row, k) => {
      const slot = Slot.drumSeqs[k] ?? 0;
      const cells = row.steps.map((v, i) => {
        const b = cell(i, v > 0, v);
        b.onclick = (e) => {
          // Click toggles; shift-click places a soft hit.
          row.steps[i] = row.steps[i] && !e.shiftKey ? 0 : e.shiftKey ? 0.4 : 0.85;
          paint(b, (row.steps[i] ?? 0) > 0, row.steps[i]);
          engine?.writeData(slot, i, drumStep(row, i));
          if ((row.steps[i] ?? 0) > 0 && !playing) engine?.note(Slot.drums, true, row.note / 12, row.steps[i]);
          changed();
        };
        return b;
      });
      const name = el('button', { class: 'row-name', textContent: row.name, title: 'Audition' });
      name.onclick = () => engine?.note(Slot.drums, true, row.note / 12, 0.9);
      return el('div', { class: 'row' }, name, ...cells);
    }),
  );
}

function noteName(pitch: number): string {
  const semis = Math.round(pitch * 12) + 60;
  return `${NOTE_NAMES[semis % 12]}${Math.floor(semis / 12) - 1}`;
}

function melodicGrid(track: MelodicTrack, seqSlot: number, synthSlot: number): HTMLElement {
  const grid = el('div', { class: 'grid melodic' });
  const cells: HTMLButtonElement[][] = [];
  for (let r = track.rows.length - 1; r >= 0; r--) {
    const pitch = melodicPitch(track, r);
    const name = el('button', { class: 'row-name', textContent: noteName(pitch), title: 'Audition' });
    name.onclick = () => audition(synthSlot, pitch);
    const row = Array.from({ length: STEPS }, (_, i) => {
      const b = cell(i, track.steps[i] === r);
      b.onclick = () => {
        const old = track.steps[i];
        track.steps[i] = old === r ? null : r;
        if (old !== null && old !== undefined) paint(cells[old]![i]!, false);
        paint(b, track.steps[i] === r);
        engine?.writeData(seqSlot, i, melodicStep(track, i));
        if (track.steps[i] === r && !playing) audition(synthSlot, pitch);
        changed();
      };
      return b;
    });
    cells[r] = row;
    grid.append(el('div', { class: 'row' }, name, ...row));
  }
  return grid;
}

function audition(slot: number, pitch: number): void {
  engine?.note(slot, true, pitch, 0.85);
  setTimeout(() => engine?.note(slot, false, pitch), 180);
}

// ---------------------------------------------------------------- layout

function meter(slot: number): HTMLElement {
  const bar = el('i');
  meters.set(slot, bar);
  return el('span', { class: 'meter', title: 'Peak' }, bar);
}

function section(title: string, slot: number, ...body: HTMLElement[]): HTMLElement {
  return el('section', {}, el('h2', {}, title, meter(slot)), ...body);
}

let playing = false;
const playButton = el('button', { class: 'play', textContent: 'Play' });
const status = el('span', { class: 'status', textContent: 'click Play to start audio' });

async function boot(): Promise<EngineHost> {
  status.textContent = 'starting…';
  const host = await EngineHost.start((step) => (status.textContent = step));
  await host.load(compile(song));
  host.meter([Slot.drums, Slot.bass, Slot.lead, Slot.master]);
  if (host.context.state !== 'running') status.textContent = 'audio is blocked: tap anywhere to enable it';
  host.telemetry = (t) => {
    playing = t.playing;
    playButton.textContent = t.playing ? 'Stop' : 'Play';
    playButton.classList.toggle('on', t.playing);
    const step = t.playing ? Math.floor(t.position / TICKS_PER_STEP) % STEPS : -1;
    if (step !== renderedStep) {
      columns[renderedStep]?.forEach((c) => c.classList.remove('now'));
      columns[step]?.forEach((c) => c.classList.add('now'));
      renderedStep = step;
    }
    [Slot.drums, Slot.bass, Slot.lead, Slot.master].forEach((slot, i) => {
      const db = 20 * Math.log10(Math.max(t.peaks[i] ?? 0, 1e-6));
      meters.get(slot)?.style.setProperty('--level', String(Math.max(0, (db + 48) / 48)));
    });
    const dsp = t.load >= 0 ? ` · DSP ${(t.load * 100).toFixed(0)}%` : '';
    status.textContent = `${host.context.sampleRate / 1000} kHz · ${(host.context.baseLatency * 1000).toFixed(1)} ms${dsp}`;
  };
  return host;
}

async function togglePlay(): Promise<void> {
  try {
    engine ??= await boot();
  } catch (e) {
    status.textContent = `audio failed: ${(e as Error).message}`;
    throw e;
  }
  if (playing) {
    engine.stop();
    engine.seek(0);
  } else {
    engine.play();
  }
}

function transport(): HTMLElement {
  playButton.onclick = () => void togglePlay();
  const tempo = el('input', { type: 'number', min: '40', max: '240', value: String(song.tempo), class: 'tempo' });
  tempo.onchange = () => {
    song.tempo = Math.min(240, Math.max(40, Number(tempo.value) || 120));
    tempo.value = String(song.tempo);
    engine?.tempo(song.tempo);
    changed();
  };
  const swing = el('input', { type: 'range', min: '0', max: '1', step: '0.01', value: String(song.swing) });
  swing.oninput = () => {
    song.swing = Number(swing.value);
    for (const slot of [...Slot.drumSeqs, Slot.bassSeq, Slot.leadSeq]) engine?.setParam(slot, 2, song.swing);
    changed();
  };
  const reset = el('button', { textContent: 'New', title: 'Back to the demo song' });
  reset.onclick = async () => {
    song = defaultSong();
    changed();
    render();
    if (engine) await engine.load(compile(song));
  };
  return el(
    'header',
    {},
    el('h1', { textContent: 'CONFU' }),
    playButton,
    el('label', { class: 'control inline' }, el('span', { textContent: 'BPM' }), tempo),
    el('label', { class: 'control inline' }, el('span', { textContent: 'Swing' }), swing),
    reset,
    status,
    meter(Slot.master),
  );
}

function render(): void {
  columns.forEach((c) => (c.length = 0));
  meters.clear();
  renderedStep = -1;
  const SYNTH = ['waveform', 'cutoff', 'resonance', 'env_amount', 'filter_decay', 'attack', 'decay', 'sustain', 'release', 'detune', 'pulse_width', 'level'];
  app.replaceChildren(
    transport(),
    section(
      'Drums',
      Slot.drums,
      drumGrid(),
      controls(Slot.drums, 'confu.drums', ['kick_tune', 'kick_decay', 'kick_punch', 'snare_tune', 'snare_decay', 'snare_snap', 'hat_tone', 'hat_decay', 'open_decay', 'clap_decay', 'drive', 'level']),
    ),
    section('Bass', Slot.bass, melodicGrid(song.bass, Slot.bassSeq, Slot.bass), controls(Slot.bass, 'confu.synth', SYNTH)),
    section('Lead', Slot.lead, melodicGrid(song.lead, Slot.leadSeq, Slot.lead), controls(Slot.lead, 'confu.synth', SYNTH)),
    el(
      'section',
      {},
      el('h2', { textContent: 'Mix' }),
      ...['Drums', 'Bass', 'Lead'].map((name, k) => {
        const ch = `ch${k + 1}_`;
        return el(
          'div',
          { class: 'strip' },
          el('span', { class: 'row-name', textContent: name }),
          control(Slot.mixer, 'confu.mixer', `${ch}gain`, 'Gain'),
          control(Slot.mixer, 'confu.mixer', `${ch}pan`, 'Pan'),
          control(Slot.mixer, 'confu.mixer', `${ch}send_a`, 'Delay'),
          control(Slot.mixer, 'confu.mixer', `${ch}send_b`, 'Reverb'),
          control(Slot.mixer, 'confu.mixer', `${ch}mute`, 'M'),
          control(Slot.mixer, 'confu.mixer', `${ch}solo`, 'S'),
        );
      }),
      el(
        'div',
        { class: 'strip' },
        el('span', { class: 'row-name', textContent: 'FX' }),
        control(Slot.delay, 'confu.delay', 'time', 'Delay'),
        control(Slot.delay, 'confu.delay', 'feedback'),
        control(Slot.reverb, 'confu.reverb', 'size', 'Room'),
        control(Slot.reverb, 'confu.reverb', 'decay', 'Decay'),
        control(Slot.master, 'confu.master', 'gain', 'Master'),
      ),
    ),
    el('footer', { textContent: 'Space: play/stop · click a step to toggle, shift-click for a soft hit · double-click a control to reset' }),
  );
}

document.addEventListener('keydown', (e) => {
  if (e.code === 'Space' && !(e.target instanceof HTMLInputElement)) {
    e.preventDefault();
    void togglePlay();
  }
});

render();
