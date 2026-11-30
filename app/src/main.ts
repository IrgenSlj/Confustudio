// The prototype page: transport, patterns, step grids, step editor,
// descriptor-driven controls. Functional UI in the seed look; the visual
// identity comes from the owner's design track.

import './style.css';
import { ActionMap } from './actions';
import { Autosave } from './autosave';
import { EngineHost } from './engine';
import { History } from './history';
import { descriptor, type Param } from './params';
import { deleteSong, loadLibrary, newId, putSong, rememberSong, lastSongId, type SongEntry } from './store';
import { diff, type EngineOp, engineState } from './sync';
import { el, paramControl } from './ui';
import {
  CONDITIONS,
  compile,
  defaultSong,
  morph,
  migrate,
  slotType,
  encodeStep,
  MAX_LOCKS,
  type MelodicTrack,
  newStep,
  PATTERNS,
  pitchOf,
  SeqParam,
  SONG_ROWS,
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

let song: Song = defaultSong();
let entry: SongEntry<Song> = { id: '', name: '', updated: 0, song };
let library: SongEntry<Song>[] = [];
const history = new History<Song>(structuredClone(song));
let songMode = false;
let engine: EngineHost | null = null;
let startingAudio = false;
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

// ---------------------------------------------------------------- document

const saveState = el('span', { class: 'saved' });
const deleting = new Set<string>();
const autosave = new Autosave<SongEntry<Song>>(putSong, deleteSong, (id, status) => {
  if (entry.id === id) saveState.textContent = status;
});

/** Records an edit: undo history, then a debounced, visible autosave. */
function changed(key: string | null = null): void {
  history.push(structuredClone(song), key);
  stageSave();
  updateUndo();
}

function stageSave(): void {
  if (deleting.has(entry.id)) return;
  // Update the library immediately so switching back sees the newest edit
  // even when IndexedDB is still flushing the previous revision.
  entry.song = structuredClone(song);
  entry.updated = Date.now();
  autosave.stage(entry);
}

function save(): Promise<void> {
  stageSave();
  return autosave.flush();
}

function applyOps(ops: EngineOp[]): void {
  for (const o of ops) {
    if (o.kind === 'data') engine?.writeData(o.slot, o.offset, o.values);
    else if (o.kind === 'param') engine?.setParam(o.slot, o.index, o.value);
    else engine?.tempo(o.bpm);
  }
}

/** Moves to another version of the song, sending the engine only what changed. */
function switchTo(next: Song): void {
  applyOps(diff(engineState(compile(song)), engineState(compile(next))));
  song = next;
  selected = null;
  render();
}

const undoButton = el('button', { textContent: 'Undo', title: 'Undo (⌘Z / Ctrl+Z)' });
const redoButton = el('button', { textContent: 'Redo', title: 'Redo (⇧⌘Z / Ctrl+Y)' });
function updateUndo(): void {
  undoButton.disabled = !history.canUndo;
  redoButton.disabled = !history.canRedo;
}
function undo(): void {
  const prev = history.undo();
  if (prev) {
    switchTo(structuredClone(prev));
    void save();
  }
  updateUndo();
}
function redo(): void {
  const next = history.redo();
  if (next) {
    switchTo(structuredClone(next));
    void save();
  }
  updateUndo();
}
undoButton.onclick = undo;
redoButton.onclick = redo;

const allSeqs = () => song.tracks.map((t) => t.seqSlot);

// ---------------------------------------------------------------- controls

function paramValue(slot: number, p: Param): number {
  return song.params[slot]?.[p.id] ?? p.default;
}

function setParamValue(slot: number, index: number, p: Param, value: number): void {
  (song.params[slot] ??= {})[p.id] = value;
  engine?.setParam(slot, index, value);
  changed(`param:${slot}:${p.id}`);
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

function writeStep(t: Track, p: number, i: number, key: string | null = null): void {
  engine?.writeData(t.seqSlot, stepOffset(p, i), encodeStep(t, t.patterns[p]![i] ?? null));
  changed(key);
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
  b.onpointercancel = cancel;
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
  velocity: { id: 'velocity', name: 'Velocity', unit: 'percent', min: 0.05, max: 1, default: 0.85, curve: { type: 'linear' }, labels: [] },
  chance: { id: 'chance', name: 'Chance', unit: 'percent', min: 0, max: 1, default: 1, curve: { type: 'linear' }, labels: [] },
  micro: { id: 'micro', name: 'Timing', unit: 'none', min: -0.5, max: 0.5, default: 0, curve: { type: 'linear' }, labels: [] },
};

function stepEditor(k: number, i: number): HTMLElement {
  const t = song.tracks[k]!;
  const s = t.patterns[pattern]![i];
  if (!s) return el('div');
  const commit = (key: string | null = null) => writeStep(t, pattern, i, key);
  const repaint = () => render();
  const field = (id: keyof typeof STEP_PARAMS & keyof Step) =>
    paramControl(STEP_PARAMS[id]!, () => s[id] as number, (v) => {
      (s[id] as number) = v;
      commit(`step:${k}:${i}:${id}`);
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
          commit(`lock:${k}:${i}:${id}`);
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
      for (let i = 0; i < STEPS; i++) writeStep(t, pattern, i, `paste:${Date.now()}`);
    });
    render();
  };
  const clear = el('button', { textContent: 'Clear' });
  clear.onclick = () => {
    song.tracks.forEach((t) => {
      t.patterns[pattern] = Array.from({ length: STEPS }, () => null);
      for (let i = 0; i < STEPS; i++) writeStep(t, pattern, i, `clear:${pattern}`);
    });
    selected = null;
    render();
  };
  const fill = el('button', { class: 'fill', textContent: 'Fill', title: 'Hold (or hold F) for fills' });
  const hold = (on: boolean) => {
    fill.classList.toggle('on', on);
    for (const slot of allSeqs()) engine?.setParam(slot, SeqParam.fill, on ? 1 : 0);
  };
  fillKey = hold;
  bindHold(fill, 'fill');
  return el('nav', { class: 'patterns' }, ...buttons, el('span', { class: 'gap' }), copy, paste, clear, fill);
}

let fillKey: (on: boolean) => void = () => {};

// ---------------------------------------------------------------- perform

/**
 * Performance effects (confu.punch). Gestures, not song settings: they live
 * here and in the engine only, never in the document.
 */
const perform = new Map<string, number>(descriptor('confu.punch').params.map((p) => [p.id, p.default]));
const performKeys = new Map<string, (on: boolean) => void>();

function setPerform(id: string, value: number): void {
  const d = descriptor('confu.punch');
  const index = d.params.findIndex((p) => p.id === id);
  perform.set(id, value);
  engine?.setParam(Slot.punch, index, value);
}

// Mutes and solos: gestures too (runtime only). While playing they land on
// the next bar, on its exact sample; Shift (or stopped) applies at once.
const muted = new Set<number>();
const soloed = new Set<number>();
let soloMode = false;
/** Track → bar tick its pending mute change lands on. */
const pendingMute = new Map<number, number>();
const BAR_TICKS = 4 * 960;

const silenced = (k: number): boolean => muted.has(k) || (soloed.size > 0 && !soloed.has(k));

function toggleTrack(k: number, immediate: boolean): void {
  const before = song.tracks.map((_, i) => silenced(i));
  const set = soloMode ? soloed : muted;
  if (set.has(k)) set.delete(k);
  else set.add(k);
  const tick = Math.ceil((position + 1) / BAR_TICKS) * BAR_TICKS;
  song.tracks.forEach((t, i) => {
    const now = silenced(i);
    if (now === before[i]) return;
    const value = now ? 1 : 0;
    if (playing && !immediate) {
      engine?.setParamAt(t.seqSlot, SeqParam.mute, value, tick);
      pendingMute.set(i, tick);
    } else {
      engine?.setParam(t.seqSlot, SeqParam.mute, value);
      pendingMute.delete(i);
    }
  });
  updateMutes();
}

function updateMutes(): void {
  document.querySelector('.mutes')?.replaceWith(mutesStrip());
}

function mutesStrip(): HTMLElement {
  const solo = el('button', { class: 'toggle', textContent: 'Solo', title: 'Solo mode: tracks toggle solo instead of mute' });
  solo.classList.toggle('on', soloMode);
  solo.onclick = () => {
    soloMode = !soloMode;
    updateMutes();
  };
  const buttons = song.tracks.map((t, k) => {
    const b = el('button', {
      class: 'mute',
      textContent: t.name,
      title: 'Mute on the next bar (Shift: now). In Solo mode: solo.',
    });
    b.classList.toggle('silenced', silenced(k));
    b.classList.toggle('soloed', soloed.has(k));
    b.classList.toggle('queued', pendingMute.has(k));
    b.onclick = (e) => toggleTrack(k, e.shiftKey);
    return b;
  });
  return el('div', { class: 'strip mutes' }, solo, ...buttons);
}

// Scenes: saved sounds (in the song); which two are loaded and the
// crossfader position are gestures (runtime only).
let sceneA = 0;
let sceneB = 1;
let crossfade = 0;
/** Slots a scene captures: the instruments, the mixer and the effects. */
const SCENE_SLOTS = [Slot.drums, Slot.bass, Slot.lead, Slot.mixer, Slot.delay, Slot.reverb];

function applyMorph(): void {
  for (const o of morph(song, sceneA, sceneB, crossfade)) engine?.setParam(o.slot, o.index, o.value);
}

function captureScene(index: number): void {
  const params: Record<number, Record<string, number>> = {};
  for (const slot of SCENE_SLOTS) {
    const type = slotType(slot)!;
    for (const p of descriptor(type).params) {
      if (/_(mute|solo)$/.test(p.id)) continue; // mutes are gestures of their own
      (params[slot] ??= {})[p.id] = song.params[slot]?.[p.id] ?? p.default;
    }
  }
  song.scenes[index] = { params };
  changed();
  render();
}

function scenesStrip(): HTMLElement {
  const pick = (value: number, set: (v: number) => void) => {
    const select = el('select', {}, ...song.scenes.map((s, i) => el('option', { value: String(i), textContent: `Scene ${i + 1}${Object.keys(s.params).length ? '' : ' (empty)'}` })));
    select.value = String(value);
    select.onchange = () => {
      set(Number(select.value));
      applyMorph();
    };
    return select;
  };
  const save = (label: string, index: () => number) => {
    const b = el('button', { textContent: label, title: 'Save the current sound into this scene' });
    b.onclick = () => captureScene(index());
    return b;
  };
  const fader = el('input', { type: 'range', min: '0', max: '1', step: '0.001', value: String(crossfade), class: 'crossfade' });
  fader.oninput = () => {
    crossfade = Number(fader.value);
    applyMorph();
  };
  fader.ondblclick = () => {
    fader.value = '0';
    fader.dispatchEvent(new Event('input'));
  };
  return el(
    'div',
    { class: 'strip scenes' },
    el('span', { class: 'row-name', textContent: 'Scenes' }),
    pick(sceneA, (v) => (sceneA = v)),
    save('Save A', () => sceneA),
    fader,
    save('Save B', () => sceneB),
    pick(sceneB, (v) => (sceneB = v)),
  );
}

function performSection(): HTMLElement {
  const d = descriptor('confu.punch');
  const param = (id: string) => d.params.find((p) => p.id === id)!;
  const holdButton = (id: string, label: string, hint: string, key: string) => {
    const b = el('button', { class: 'fill', textContent: label, title: `${hint}: hold (or hold ${key})` });
    const hold = (on: boolean) => {
      b.classList.toggle('on', on);
      setPerform(id, on ? 1 : 0);
    };
    performKeys.set(id, hold);
    bindHold(b, id);
    return b;
  };
  const choice = (id: string, labels: string[]) => {
    const select = el('select', {}, ...labels.map((l, i) => el('option', { value: String(i), textContent: l })));
    select.value = String(perform.get(id));
    select.onchange = () => setPerform(id, Number(select.value));
    return select;
  };
  const knob = (id: string, label: string) =>
    paramControl(param(id), () => perform.get(id) ?? 0, (v) => setPerform(id, v), label);
  return el(
    'section',
    { class: 'perform' },
    el('h2', { textContent: 'Perform' }),
    el(
      'div',
      { class: 'strip' },
      holdButton('repeat', 'Repeat', 'Repeat the current slice', 'G'),
      choice('repeat_div', ['1/32', '1/16', '1/8', '1/4']),
      holdButton('tape', 'Tape', 'Tape stop', 'H'),
      choice('tape_time', ['½ beat', '1 beat', '2 beats', '4 beats']),
      knob('filter', 'Filter'),
      knob('crush', 'Crush'),
    ),
    mutesStrip(),
    scenesStrip(),
  );
}

// ---------------------------------------------------------------- songs

let position = 0;

/** The arrangement row at a playhead position (mirrors seq.rs). */
function songRowAt(tick: number): { row: number; pattern: number } | null {
  const rows = song.arrangement.slice(0, SONG_ROWS).filter((r) => r.bars > 0);
  const total = rows.reduce((n, r) => n + r.bars, 0);
  if (total === 0) return null;
  let bar = Math.floor(Math.max(0, tick) / (4 * 960)) % total;
  for (const [row, r] of rows.entries()) {
    if (bar < r.bars) return { row, pattern: r.pattern };
    bar -= r.bars;
  }
  return null;
}

function showSongRow(): void {
  const now = songRowAt(position)?.row ?? -1;
  document.querySelectorAll('.arrangement li').forEach((li, i) => li.classList.toggle('now', i === now));
}

function openSong(e: SongEntry<Song>): void {
  void autosave.flush();
  entry = e;
  rememberSong(e.id);
  history.reset(structuredClone(e.song));
  pattern = 0;
  if (engine) {
    switchTo(structuredClone(e.song));
    for (const slot of allSeqs()) engine.setParam(slot, SeqParam.pattern, 0);
  } else {
    song = structuredClone(e.song);
    selected = null;
    render();
  }
  saveState.textContent = autosave.status(e.id);
  updateUndo();
}

async function addSong(name: string, doc: Song): Promise<void> {
  const e = { id: newId(), name, updated: Date.now(), song: doc };
  library = [e, ...library];
  openSong(e);
  await save();
}

function songBar(): HTMLElement {
  const pick = el('select', { title: 'Songs' }, ...library.map((e) => el('option', { value: e.id, textContent: e.name })));
  pick.value = entry.id;
  pick.onchange = () => {
    const e = library.find((x) => x.id === pick.value);
    if (e) openSong(e);
  };
  const create = el('button', { textContent: 'New', title: 'A new song from the demo' });
  create.onclick = () => void addSong(`Song ${library.length + 1}`, defaultSong());
  const copy = el('button', { textContent: 'Duplicate' });
  copy.onclick = () => void addSong(`${entry.name} copy`, structuredClone(song));
  const rename = el('button', { textContent: 'Rename' });
  rename.onclick = () => {
    const name = window.prompt('Song name', entry.name)?.trim();
    if (!name) return;
    entry.name = name;
    void save().then(render);
  };
  const remove = el('button', { textContent: 'Delete' });
  remove.disabled = library.length < 2;
  remove.onclick = async () => {
    const target = entry;
    if (deleting.has(target.id) || library.length - deleting.size < 2 || !window.confirm(`Delete "${target.name}"? This cannot be undone.`)) return;
    deleting.add(target.id);
    try {
      await autosave.delete(target.id);
      library = library.filter((e) => e.id !== target.id);
      if (entry.id === target.id) openSong(library[0]!);
      else render();
    } catch {
      if (entry.id === target.id) saveState.textContent = 'delete failed (storage unavailable)';
    } finally {
      deleting.delete(target.id);
    }
  };
  return el('nav', { class: 'songs' }, pick, create, copy, rename, remove, saveState);
}

function setSongMode(on: boolean): void {
  songMode = on;
  for (const slot of allSeqs()) engine?.setParam(slot, SeqParam.song, on ? 1 : 0);
  render();
}

function arrangementSection(): HTMLElement {
  const mode = el(
    'div',
    { class: 'mode' },
    ...(['Pattern', 'Song'] as const).map((label) => {
      const b = el('button', { textContent: label });
      b.classList.toggle('on', (label === 'Song') === songMode);
      b.onclick = () => setSongMode(label === 'Song');
      return b;
    }),
  );
  if (!songMode) return el('section', { class: 'arrangement compact' }, el('h2', { textContent: 'Play mode' }), mode);
  const rows = song.arrangement.map((r, i) => {
    const pat = el('select', {}, ...Array.from({ length: PATTERNS }, (_, p) => el('option', { value: String(p), textContent: `Pattern ${p + 1}` })));
    pat.value = String(r.pattern);
    pat.onchange = () => {
      r.pattern = Number(pat.value);
      syncArrangement();
    };
    const bars = el('input', { type: 'number', min: '1', max: '64', value: String(r.bars), class: 'tempo' });
    bars.onchange = () => {
      r.bars = Math.min(64, Math.max(1, Math.round(Number(bars.value) || 1)));
      bars.value = String(r.bars);
      syncArrangement();
    };
    const remove = el('button', { textContent: '×', title: 'Remove row' });
    remove.onclick = () => {
      song.arrangement.splice(i, 1);
      syncArrangement(true);
    };
    return el('li', {}, el('span', { class: 'row-name', textContent: String(i + 1) }), pat, bars, el('span', { textContent: 'bars' }), remove);
  });
  const add = el('button', { textContent: '+ Add row' });
  add.disabled = song.arrangement.length >= SONG_ROWS;
  add.onclick = () => {
    song.arrangement.push({ pattern, bars: 4 });
    syncArrangement(true);
  };
  const total = song.arrangement.reduce((n, r) => n + r.bars, 0);
  const seconds = (total * 4 * 60) / song.tempo;
  return el(
    'section',
    { class: 'arrangement' },
    el('h2', { textContent: 'Song' }),
    mode,
    el('ol', {}, ...rows),
    el('div', { class: 'arrangement-foot' }, add, el('span', { class: 'status', textContent: total ? `${total} bars · ${Math.floor(seconds / 60)}:${String(Math.round(seconds % 60)).padStart(2, '0')}` : 'add rows to arrange patterns into a song' })),
  );
}

/** Sends arrangement edits to every sequencer (diffed, so only changed rows). */
function syncArrangement(rerender = false): void {
  // `song` already holds the edit; the history still holds the song before it.
  applyOps(diff(engineState(compile(history.peek())), engineState(compile(song))));
  changed('arrangement');
  if (rerender) render();
}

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
  try {
    await host.load(compile(song));
  } catch (error) {
    await host.close().catch(() => {});
    throw error;
  }
  host.onError = (error) => {
    if (engine !== host) return;
    engine = null;
    playing = false;
    playButton.textContent = 'Play';
    playButton.classList.remove('on');
    status.textContent = `audio failed: ${error.message}`;
    void host.close().catch(() => {});
  };
  for (const slot of allSeqs()) {
    host.setParam(slot, SeqParam.pattern, pattern);
    host.setParam(slot, SeqParam.song, songMode ? 1 : 0);
  }
  descriptor('confu.punch').params.forEach((p, i) => host.setParam(Slot.punch, i, perform.get(p.id) ?? p.default));
  song.tracks.forEach((t, k) => host.setParam(t.seqSlot, SeqParam.mute, silenced(k) ? 1 : 0));
  playingPattern = pattern;
  host.meter([Slot.drums, Slot.bass, Slot.lead, Slot.punch]);
  if (host.context.state !== 'running') status.textContent = 'audio is blocked: tap anywhere to enable it';
  host.telemetry = (t) => {
    const wasPlaying = playing;
    playing = t.playing;
    playButton.textContent = t.playing ? 'Stop' : 'Play';
    playButton.classList.toggle('on', t.playing);
    position = t.position;
    let landed = false;
    for (const [k, tick] of pendingMute) {
      if (!t.playing || t.position >= tick) {
        pendingMute.delete(k);
        landed = true;
      }
    }
    if (landed) updateMutes();
    if (songMode && t.playing) showSongRow();
    const loop = Math.floor(t.position / LOOP_TICKS);
    if (t.playing && (loop !== lastLoop || !wasPlaying)) {
      lastLoop = loop;
      const want = songMode ? (songRowAt(t.position)?.pattern ?? pattern) : pattern;
      if (playingPattern !== want) {
        playingPattern = want;
        updatePatternBar();
      }
    }
    const step = t.playing ? Math.floor(t.position / TICKS_PER_STEP) % STEPS : -1;
    if (step !== renderedStep) {
      columns[renderedStep]?.forEach((c) => c.classList.remove('now'));
      // The playhead shows only on the pattern that is actually playing.
      if (playingPattern === pattern) columns[step]?.forEach((c) => c.classList.add('now'));
      else columns.forEach((col) => col.forEach((c) => c.classList.remove('now')));
      renderedStep = step;
    }
    [Slot.drums, Slot.bass, Slot.lead, Slot.punch].forEach((slot, i) => {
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
  if (startingAudio) return;
  if (!engine) {
    startingAudio = true;
    try {
      engine = await boot();
    } catch (e) {
      status.textContent = `audio failed: ${(e as Error).message}`;
      return;
    } finally {
      startingAudio = false;
    }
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
    changed('tempo');
  };
  const swing = el('input', { type: 'range', min: '0', max: '1', step: '0.01', value: String(song.swing) });
  swing.oninput = () => {
    song.swing = Number(swing.value);
    for (const slot of allSeqs()) engine?.setParam(slot, SeqParam.swing, song.swing);
    changed('swing');
  };
  return el(
    'header',
    {},
    el('h1', { textContent: 'CONFU' }),
    playButton,
    el('label', { class: 'control inline' }, el('span', { textContent: 'BPM' }), tempo),
    el('label', { class: 'control inline' }, el('span', { textContent: 'Swing' }), swing),
    undoButton,
    redoButton,
    status,
    meter(Slot.punch),
  );
}

async function init(): Promise<void> {
  try {
    const entries = await loadLibrary();
    library = entries.flatMap((item) => {
      try {
        const migrated = migrate(item.song);
        return migrated ? [{ ...item, song: migrated }] : [];
      } catch {
        return [];
      }
    });
  } catch {
    library = [];
  }
  if (library.length === 0) {
    await addSong('Demo', defaultSong());
    document.body.dataset.ready = 'true';
    return;
  }
  const last = library.find((e) => e.id === lastSongId()) ?? library[0]!;
  openSong(last);
  document.body.dataset.ready = 'true';
}

// Never lose the last edit to a reload or a closed tab.
const keyActions: Record<string, string> = { Space: 'transport', KeyF: 'fill', KeyG: 'repeat', KeyH: 'tape' };
const runtimeActions = new ActionMap([
  { id: 'transport', label: 'Play or stop', kind: 'trigger', run: () => void togglePlay() },
  { id: 'fill', label: 'Fill', kind: 'hold', run: (value) => fillKey(value > 0) },
  { id: 'repeat', label: 'Repeat', kind: 'hold', run: (value) => performKeys.get('repeat')?.(value > 0) },
  { id: 'tape', label: 'Tape stop', kind: 'hold', run: (value) => performKeys.get('tape')?.(value > 0) },
]);

function bindHold(button: HTMLButtonElement, action: string): void {
  button.classList.toggle('on', runtimeActions.isHeld(action));
  button.onpointerdown = (event) => {
    if (event.button === 0) runtimeActions.dispatch(action, `pointer:${event.pointerId}`, 'press');
  };
  const release = (event: PointerEvent) => runtimeActions.dispatch(action, `pointer:${event.pointerId}`, 'release');
  button.onpointerup = release;
  button.onpointercancel = release;
  button.onpointerleave = release;
}

function releaseHeldActions(): void {
  runtimeActions.releaseSources((source) => source.startsWith('pointer:') || source.startsWith('keyboard:'));
}

document.addEventListener('visibilitychange', () => {
  if (document.visibilityState === 'hidden') {
    releaseHeldActions();
    void autosave.flush();
  }
});
window.addEventListener('blur', releaseHeldActions);
// A rerender can detach the original pointer target before release.
function releasePointer(event: PointerEvent): void {
  runtimeActions.releaseSources((source) => source === `pointer:${event.pointerId}`);
}
window.addEventListener('pointerup', releasePointer);
window.addEventListener('pointercancel', releasePointer);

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
    songBar(),
    patternBar(),
    performSection(),
    arrangementSection(),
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
    el('footer', { textContent: 'Space: play/stop · F: hold for fills · G: hold to repeat · H: hold for tape stop · click a step to toggle · long-press or right-click a step to edit it (chance, condition, ratchet, timing, sound locks) · double-click a control to reset' }),
  );
}

document.addEventListener('keydown', (e) => {
  if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
  const action = keyActions[e.code];
  if (action && !e.metaKey && !e.ctrlKey && !(e.code === 'Space' && e.target instanceof HTMLButtonElement)) {
    e.preventDefault();
    if (!e.repeat) runtimeActions.dispatch(action, `keyboard:${e.code}`, 'press');
  } else if ((e.metaKey || e.ctrlKey) && e.code === 'KeyZ') {
    e.preventDefault();
    if (e.shiftKey) redo();
    else undo();
  } else if (e.ctrlKey && e.code === 'KeyY') {
    e.preventDefault();
    redo();
  } else if (e.code === 'Escape' && selected) {
    selected = null;
    render();
  }
});
document.addEventListener('keyup', (e) => {
  const action = keyActions[e.code];
  if (action) runtimeActions.dispatch(action, `keyboard:${e.code}`, 'release');
});

void init();
