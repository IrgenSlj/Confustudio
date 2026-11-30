// The prototype page: transport, patterns, step grids, step editor,
// descriptor-driven controls. Functional UI in the seed look; the visual
// identity comes from the owner's design track.

import './style.css';
import { EngineHost } from './engine';
import { descriptor, format, fromNormalized, type Param, toNormalized } from './params';
import {
  CONDITIONS,
  compile,
  defaultSong,
  encodeStep,
  loadSong,
  MAX_LOCKS,
  type MelodicTrack,
  newStep,
  PATTERNS,
  pitchOf,
  saveSong,
  SeqParam,
  Slot,
  type Song,
  type Step,
  STEPS,
  stepOffset,
  type Track,
} from './song';

const NOTE_NAMES = ['C', 'C♯', 'D', 'D♯', 'E', 'F', 'F♯', 'G', 'G♯', 'A', 'A♯', 'B'];
const TICKS_PER_STEP = 240;
const LOOP_TICKS = STEPS * TICKS_PER_STEP;
const LONG_PRESS_MS = 380;

let song: Song = loadSong() ?? defaultSong();
let engine: EngineHost | null = null;
let playing = false;
/** Pattern shown and edited; also the one queued to play. */
let pattern = 0;
/** Pattern the engine is playing (switches at the loop end). */
let playingPattern = 0;
let lastLoop = -1;
let selected: { track: number; step: number } | null = null;
let clipboard: (Step | null)[][] | null = null;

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

const allSeqs = () => song.tracks.map((t) => t.seqSlot);

// ---------------------------------------------------------------- controls

function paramValue(slot: number, p: Param): number {
  return song.params[slot]?.[p.id] ?? p.default;
}

function setParamValue(slot: number, index: number, p: Param, value: number): void {
  (song.params[slot] ??= {})[p.id] = value;
  engine?.setParam(slot, index, value);
  changed();
}

/** A slider (or toggle) for one param, bound to `get`/`set`. */
function paramControl(p: Param, get: () => number, set: (v: number) => void, label?: string): HTMLElement {
  const value = el('output', { textContent: format(p, get()) });
  if (p.curve.type === 'stepped' && p.curve.steps === 2) {
    const button = el('button', { class: 'toggle', textContent: label ?? p.name });
    const sync = () => button.classList.toggle('on', get() >= 0.5);
    button.onclick = () => {
      set(get() >= 0.5 ? 0 : 1);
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
    value: String(toNormalized(p, get())),
  });
  input.oninput = () => {
    const v = fromNormalized(p, Number(input.value));
    value.textContent = format(p, v);
    set(v);
  };
  input.ondblclick = () => {
    input.value = String(toNormalized(p, p.default));
    input.dispatchEvent(new Event('input'));
  };
  return el('label', { class: 'control', title: `${p.name}: double-click to reset` }, el('span', { textContent: label ?? p.name }), input, value);
}

function control(slot: number, moduleId: string, id: string, label?: string): HTMLElement {
  const d = descriptor(moduleId);
  const index = d.params.findIndex((p) => p.id === id);
  const p = d.params[index];
  if (!p) throw new Error(`${moduleId} has no param ${id}`);
  return paramControl(p, () => paramValue(slot, p), (v) => setParamValue(slot, index, p, v), label);
}

function controls(slot: number, moduleId: string, ids: string[]): HTMLElement {
  return el('div', { class: 'controls' }, ...ids.map((id) => control(slot, moduleId, id)));
}

// ---------------------------------------------------------------- steps

function writeStep(t: Track, p: number, i: number): void {
  engine?.writeData(t.seqSlot, stepOffset(p, i), encodeStep(t, t.patterns[p]![i] ?? null));
  changed();
}

function hasExtras(s: Step): boolean {
  return s.chance < 1 || s.condition !== 0 || s.ratchet > 1 || s.micro !== 0 || Object.keys(s.locks).length > 0;
}

function paint(b: HTMLElement, s: Step | null | undefined, on: boolean): void {
  b.classList.toggle('on', on);
  b.classList.toggle('extra', on && !!s && hasExtras(s));
  b.style.setProperty('--strength', String(on && s ? 0.35 + 0.65 * s.velocity : 0));
}

/** Click toggles; long-press or right-click opens the step editor. */
function bindCell(b: HTMLButtonElement, toggle: () => void, edit: () => void): void {
  let timer = 0;
  let long = false;
  b.onpointerdown = () => {
    long = false;
    timer = window.setTimeout(() => {
      long = true;
      edit();
    }, LONG_PRESS_MS);
  };
  const cancel = () => window.clearTimeout(timer);
  b.onpointerup = cancel;
  b.onpointerleave = cancel;
  b.onclick = (e) => {
    if (long) return;
    if (e.altKey) edit();
    else toggle();
  };
  b.oncontextmenu = (e) => {
    e.preventDefault();
    cancel();
    edit();
  };
}

function cell(step: number): HTMLButtonElement {
  const b = el('button', { class: 'cell' });
  b.dataset.beat = String(step % 4 === 0);
  columns[step]?.push(b);
  return b;
}

function select(track: number, step: number): void {
  const t = song.tracks[track]!;
  const steps = t.patterns[pattern]!;
  if (!steps[step]) {
    steps[step] = t.kind === 'melodic' ? newStep(0.85, 0) : newStep();
    writeStep(t, pattern, step);
  }
  selected = { track, step };
  render();
}

function drumGrid(): HTMLElement {
  return el(
    'div',
    { class: 'grid' },
    ...song.tracks.flatMap((t, k) => {
      if (t.kind !== 'drum') return [];
      const steps = t.patterns[pattern]!;
      const cells = steps.map((s, i) => {
        const b = cell(i);
        paint(b, s, !!s);
        b.classList.toggle('selected', selected?.track === k && selected.step === i);
        bindCell(
          b,
          () => {
            steps[i] = steps[i] ? null : newStep();
            paint(b, steps[i], !!steps[i]);
            writeStep(t, pattern, i);
            if (steps[i] && !playing) engine?.note(t.target, true, t.note / 12, steps[i]!.velocity);
          },
          () => select(k, i),
        );
        return b;
      });
      const name = el('button', { class: 'row-name', textContent: t.name, title: 'Audition' });
      name.onclick = () => engine?.note(t.target, true, t.note / 12, 0.9);
      return [el('div', { class: 'row' }, name, ...cells)];
    }),
  );
}

function noteName(pitch: number): string {
  const semis = Math.round(pitch * 12) + 60;
  return `${NOTE_NAMES[semis % 12]}${Math.floor(semis / 12) - 1}`;
}

function audition(slot: number, pitch: number): void {
  engine?.note(slot, true, pitch, 0.85);
  setTimeout(() => engine?.note(slot, false, pitch), 180);
}

function melodicGrid(k: number): HTMLElement {
  const t = song.tracks[k] as MelodicTrack;
  const steps = t.patterns[pattern]!;
  const grid = el('div', { class: 'grid melodic' });
  const cells: HTMLButtonElement[][] = [];
  for (let r = t.rows.length - 1; r >= 0; r--) {
    const pitch = pitchOf(t, r);
    const name = el('button', { class: 'row-name', textContent: noteName(pitch), title: 'Audition' });
    name.onclick = () => audition(t.target, pitch);
    const row = Array.from({ length: STEPS }, (_, i) => {
      const b = cell(i);
      paint(b, steps[i], steps[i]?.row === r);
      b.classList.toggle('selected', selected?.track === k && selected.step === i && steps[i]?.row === r);
      bindCell(
        b,
        () => {
          const old = steps[i];
          if (old?.row === r) steps[i] = null;
          else steps[i] = old ? { ...old, row: r } : newStep(0.85, r);
          if (old?.row !== undefined) paint(cells[old.row]![i]!, null, false);
          paint(b, steps[i], steps[i]?.row === r);
          writeStep(t, pattern, i);
          if (steps[i] && !playing) audition(t.target, pitch);
        },
        () => {
          if (steps[i]?.row !== r) {
            steps[i] = steps[i] ? { ...steps[i]!, row: r } : newStep(0.85, r);
            writeStep(t, pattern, i);
          }
          select(k, i);
        },
      );
      return b;
    });
    cells[r] = row;
    grid.append(el('div', { class: 'row' }, name, ...row));
  }
  return grid;
}

// ---------------------------------------------------------------- step editor

const STEP_PARAMS: Record<string, Param> = {
  velocity: { id: 'velocity', name: 'Velocity', unit: 'percent', min: 0.05, max: 1, default: 0.85, curve: { type: 'linear' } },
  chance: { id: 'chance', name: 'Chance', unit: 'percent', min: 0, max: 1, default: 1, curve: { type: 'linear' } },
  micro: { id: 'micro', name: 'Timing', unit: 'none', min: -0.5, max: 0.5, default: 0, curve: { type: 'linear' } },
};

function stepEditor(k: number, i: number): HTMLElement {
  const t = song.tracks[k]!;
  const s = t.patterns[pattern]![i];
  if (!s) return el('div');
  const commit = () => writeStep(t, pattern, i);
  const repaint = () => render();
  const field = (id: keyof typeof STEP_PARAMS & keyof Step) =>
    paramControl(STEP_PARAMS[id]!, () => s[id] as number, (v) => {
      (s[id] as number) = v;
      commit();
    });

  const condition = el('select', {}, ...CONDITIONS.map((c) => el('option', { value: String(c.code), textContent: c.label })));
  condition.value = String(s.condition);
  condition.onchange = () => {
    s.condition = Number(condition.value);
    commit();
  };
  const ratchet = el('select', {}, ...Array.from({ length: 8 }, (_, n) => el('option', { value: String(n + 1), textContent: n === 0 ? 'off' : `×${n + 1}` })));
  ratchet.value = String(s.ratchet);
  ratchet.onchange = () => {
    s.ratchet = Number(ratchet.value);
    commit();
  };

  // Locks: per-step values for any param of the track's instrument.
  const params = descriptor(t.targetType).params;
  const locks = el('div', { class: 'locks' });
  for (const [id, value] of Object.entries(s.locks)) {
    const p = params.find((q) => q.id === id);
    if (!p) continue;
    const remove = el('button', { textContent: '×', title: 'Remove lock' });
    remove.onclick = () => {
      delete s.locks[id];
      commit();
      repaint();
    };
    locks.append(
      el(
        'div',
        { class: 'lock' },
        paramControl(p, () => s.locks[id] ?? value, (v) => {
          s.locks[id] = v;
          commit();
        }),
        remove,
      ),
    );
  }
  if (Object.keys(s.locks).length < MAX_LOCKS) {
    const add = el('select', {}, el('option', { value: '', textContent: '+ lock a sound setting…' }), ...params.filter((p) => !(p.id in s.locks)).map((p) => el('option', { value: p.id, textContent: p.name })));
    add.onchange = () => {
      const p = params.find((q) => q.id === add.value);
      if (!p) return;
      s.locks[p.id] = song.params[t.target]?.[p.id] ?? p.default;
      commit();
      repaint();
    };
    locks.append(add);
  }

  const close = el('button', { textContent: 'Done' });
  close.onclick = () => {
    selected = null;
    render();
  };
  return el(
    'div',
    { class: 'step-editor' },
    el('h3', { textContent: `${t.name} · step ${i + 1}` }, close),
    el(
      'div',
      { class: 'controls' },
      field('velocity'),
      field('chance'),
      field('micro'),
      el('label', { class: 'control' }, el('span', { textContent: 'Condition' }), condition),
      el('label', { class: 'control' }, el('span', { textContent: 'Ratchet' }), ratchet),
    ),
    locks,
  );
}

// ---------------------------------------------------------------- patterns

function choosePattern(p: number): void {
  pattern = p;
  for (const slot of allSeqs()) engine?.setParam(slot, SeqParam.pattern, p);
  if (!playing) playingPattern = p;
  selected = null;
  render();
}

function patternBar(): HTMLElement {
  const buttons = Array.from({ length: PATTERNS }, (_, p) => {
    const b = el('button', { class: 'pattern', textContent: String(p + 1), title: `Pattern ${p + 1}` });
    b.classList.toggle('on', p === pattern);
    b.classList.toggle('playing', playing && p === playingPattern);
    b.classList.toggle('queued', playing && p === pattern && p !== playingPattern);
    b.classList.toggle('empty', song.tracks.every((t) => t.patterns[p]!.every((s) => !s)));
    b.onclick = () => choosePattern(p);
    return b;
  });
  const copy = el('button', { textContent: 'Copy' });
  copy.onclick = () => (clipboard = song.tracks.map((t) => structuredClone(t.patterns[pattern]!)));
  const paste = el('button', { textContent: 'Paste' });
  paste.onclick = () => {
    if (!clipboard) return;
    song.tracks.forEach((t, k) => {
      t.patterns[pattern] = structuredClone(clipboard![k]!);
      for (let i = 0; i < STEPS; i++) writeStep(t, pattern, i);
    });
    render();
  };
  const clear = el('button', { textContent: 'Clear' });
  clear.onclick = () => {
    song.tracks.forEach((t) => {
      t.patterns[pattern] = Array.from({ length: STEPS }, () => null);
      for (let i = 0; i < STEPS; i++) writeStep(t, pattern, i);
    });
    selected = null;
    render();
  };
  const fill = el('button', { class: 'fill', textContent: 'Fill', title: 'Hold (or hold F) for fills' });
  const hold = (on: boolean) => {
    fill.classList.toggle('on', on);
    for (const slot of allSeqs()) engine?.setParam(slot, SeqParam.fill, on ? 1 : 0);
  };
  fill.onpointerdown = () => hold(true);
  fill.onpointerup = () => hold(false);
  fill.onpointerleave = () => fill.classList.contains('on') && hold(false);
  fillKey = hold;
  return el('nav', { class: 'patterns' }, ...buttons, el('span', { class: 'gap' }), copy, paste, clear, fill);
}

let fillKey: (on: boolean) => void = () => {};

// ---------------------------------------------------------------- layout

function meter(slot: number): HTMLElement {
  const bar = el('i');
  meters.set(slot, bar);
  return el('span', { class: 'meter', title: 'Peak' }, bar);
}

function section(title: string, slot: number, trackIndices: number[], ...body: HTMLElement[]): HTMLElement {
  const editor = selected && trackIndices.includes(selected.track) ? [stepEditor(selected.track, selected.step)] : [];
  return el('section', {}, el('h2', {}, title, meter(slot)), body[0]!, ...editor, ...body.slice(1));
}

const playButton = el('button', { class: 'play', textContent: 'Play' });
const status = el('span', { class: 'status', textContent: 'click Play to start audio' });

async function boot(): Promise<EngineHost> {
  status.textContent = 'starting…';
  const host = await EngineHost.start((step) => (status.textContent = step));
  await host.load(compile(song));
  for (const slot of allSeqs()) host.setParam(slot, SeqParam.pattern, pattern);
  playingPattern = pattern;
  host.meter([Slot.drums, Slot.bass, Slot.lead, Slot.master]);
  if (host.context.state !== 'running') status.textContent = 'audio is blocked: tap anywhere to enable it';
  host.telemetry = (t) => {
    const wasPlaying = playing;
    playing = t.playing;
    playButton.textContent = t.playing ? 'Stop' : 'Play';
    playButton.classList.toggle('on', t.playing);
    const loop = Math.floor(t.position / LOOP_TICKS);
    if (t.playing && (loop !== lastLoop || !wasPlaying)) {
      lastLoop = loop;
      if (playingPattern !== pattern) {
        playingPattern = pattern;
        updatePatternBar();
      }
    }
    const step = t.playing ? Math.floor(t.position / TICKS_PER_STEP) % STEPS : -1;
    if (step !== renderedStep) {
      columns[renderedStep]?.forEach((c) => c.classList.remove('now'));
      // The playhead shows only on the pattern that is actually playing.
      if (playingPattern === pattern) columns[step]?.forEach((c) => c.classList.add('now'));
      renderedStep = step;
    }
    [Slot.drums, Slot.bass, Slot.lead, Slot.master].forEach((slot, i) => {
      const db = 20 * Math.log10(Math.max(t.peaks[i] ?? 0, 1e-6));
      meters.get(slot)?.style.setProperty('--level', String(Math.max(0, (db + 48) / 48)));
    });
    if (wasPlaying !== playing) updatePatternBar();
    const dsp = t.load >= 0 ? ` · DSP ${(t.load * 100).toFixed(0)}%` : '';
    status.textContent = `${host.context.sampleRate / 1000} kHz · ${(host.context.baseLatency * 1000).toFixed(1)} ms${dsp}`;
  };
  return host;
}

function updatePatternBar(): void {
  document.querySelector('nav.patterns')?.replaceWith(patternBar());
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
    lastLoop = -1;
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
    for (const slot of allSeqs()) engine?.setParam(slot, SeqParam.swing, song.swing);
    changed();
  };
  const reset = el('button', { textContent: 'New', title: 'Back to the demo song' });
  reset.onclick = async () => {
    song = defaultSong();
    pattern = 0;
    selected = null;
    changed();
    render();
    if (engine) {
      await engine.load(compile(song));
      for (const slot of allSeqs()) engine.setParam(slot, SeqParam.pattern, 0);
    }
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

const SYNTH = ['waveform', 'cutoff', 'resonance', 'env_amount', 'filter_decay', 'attack', 'decay', 'sustain', 'release', 'detune', 'pulse_width', 'level'];
const DRUMS = ['kick_tune', 'kick_decay', 'kick_punch', 'snare_tune', 'snare_decay', 'snare_snap', 'hat_tone', 'hat_decay', 'open_decay', 'clap_decay', 'drive', 'level'];

function render(): void {
  columns.forEach((c) => (c.length = 0));
  meters.clear();
  renderedStep = -1;
  const drumTracks = song.tracks.flatMap((t, k) => (t.kind === 'drum' ? [k] : []));
  const bass = song.tracks.findIndex((t) => t.name === 'Bass');
  const lead = song.tracks.findIndex((t) => t.name === 'Lead');
  app.replaceChildren(
    transport(),
    patternBar(),
    section('Drums', Slot.drums, drumTracks, drumGrid(), controls(Slot.drums, 'confu.drums', DRUMS)),
    section('Bass', Slot.bass, [bass], melodicGrid(bass), controls(Slot.bass, 'confu.synth', SYNTH)),
    section('Lead', Slot.lead, [lead], melodicGrid(lead), controls(Slot.lead, 'confu.synth', SYNTH)),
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
    el('footer', { textContent: 'Space: play/stop · F: hold for fills · click a step to toggle · long-press or right-click a step to edit it (chance, condition, ratchet, timing, sound locks) · double-click a control to reset' }),
  );
}

document.addEventListener('keydown', (e) => {
  if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
  if (e.code === 'Space') {
    e.preventDefault();
    void togglePlay();
  } else if (e.code === 'KeyF' && !e.repeat) {
    fillKey(true);
  } else if (e.code === 'Escape' && selected) {
    selected = null;
    render();
  }
});
document.addEventListener('keyup', (e) => {
  if (e.code === 'KeyF') fillKey(false);
});

render();
