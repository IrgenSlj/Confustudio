// The interface on the page (D4). An import-free module runs the app; this
// file is its glue: input forwarded as records, and what it returns handed
// to the painter, the mirror and the page.

import { onLift } from './life.js';
import { Mirror } from './mirror.js';
import { Painter } from './painter.js';
import { Newer, framed } from './songs.js';
import { stamped, stopwatch } from './stopwatch.js';
import { IN, OUT, Records, readRecords } from './wire.js';
import { WORDS, fill } from './words.js';

const PHASE = { pointermove: 0, pointerdown: 1, pointerup: 2, pointercancel: 3, pointerleave: 4 };
const KIND = { mouse: 0, pen: 1, touch: 2 };
/** Where a status counts the notes heard since the one before, 16 at most
 * (crates/confu-engine/src/status.rs), and how many wait for a frame. */
const HEARD_AT = 1436;
const KEPT = 60;
/** Transport inputs from outside the canvas, such as media keys. */
export const TRANSPORT = { PLAY_PAUSE: 0, STOP: 1, RESTART: 2 };
/** The board-drawn faces' files, as product.rs names them. */
export const FACES = ['pl1', 'pl1-controls', 'mx1-1ch', 'mx1-2ch', 'mx1-4ch', 'mx1-controls'];
/** The letters past western Europe's, as fonts.rs names them. */
const FONTS = ['Saira-Label-latin-ext', 'MartianMono-500-latin-ext'];
/** What is fetched once the interface runs: each file's name and place. */
const LATER = new Map([
  ...FACES.map((name) => [name, `boards/${name}.json`]),
  ...FONTS.map((name) => [name, `fonts/${name}.ttf`]),
]);
/** Whether kept settings switch the screen reader on. */
function reading(settings) {
  try {
    return JSON.parse(settings).reader === true;
  } catch {
    return false;
  }
}
/** The engine power kept settings pick, as `Audio.setMode` takes it. */
export function powerOf(settings) {
  try {
    return Math.max(['auto', 'full', 'light'].indexOf(JSON.parse(settings).power), 0);
  } catch {
    return 0;
  }
}
/** The output kept settings pick, by its id; '' for the system's. */
export function outputOf(settings) {
  try {
    return JSON.parse(settings).output ?? '';
  } catch {
    return '';
  }
}
/** The caps kept settings put on the knobs, by their ids. */
export function capsOf(settings) {
  try {
    return Object.values(JSON.parse(settings).caps ?? {});
  } catch {
    return [];
  }
}
/** Least time between two pictures while the engine eases off: 30 a
 * second, and a little less for a display frame that comes early. */
const EASED_MS = 1000 / 30 - 3;
const MAC = /Mac|iP(hone|ad|od)/.test(globalThis.navigator?.platform ?? '');

/** The modifier bits of an input event. */
export function modifiers(e) {
  return (e.altKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.shiftKey ? 4 : 0)
    | ((MAC ? e.metaKey : e.ctrlKey) ? 8 : 0) | (MAC && e.metaKey ? 16 : 0);
}

/** Switches the page to full screen, or back. */
export function fullScreen(doc = globalThis.document) {
  const quiet = (p) => p?.catch?.(() => {});
  if (doc.fullscreenElement ?? doc.webkitFullscreenElement) quiet((doc.exitFullscreen ?? doc.webkitExitFullscreen)?.call(doc));
  else {
    const page = doc.documentElement;
    quiet((page.requestFullscreen ?? page.webkitRequestFullscreen)?.call(page));
  }
}

/** The interface module: the app and its session, fed input records and
 * returning a frame's output records. */
export class Module {
  /** The module in `exports`, with `song` (JSON) open if there is one. */
  constructor(exports, song, songMode) {
    this.x = exports;
    this.ui = exports.ui_create();
    if (song !== undefined) this.open(song, songMode);
  }

  /** Opens the song whose journal's newest `segments` the page stored,
   * oldest first; false when they hold none. Throws when this build cannot
   * read it, `Newer` when a later one wrote it. */
  reopen(segments) {
    const bytes = framed(segments);
    this.input(bytes);
    const refused = this.x.ui_reopen(this.ui, bytes.length);
    // The sign tells a newer build's song.
    if (refused < 0) throw new Newer(this.text(refused & 0x7fff_ffff));
    if (refused > 1) throw new Error(this.text(refused));
    return refused === 0;
  }

  /** From here on the frames give out the song's journal: from its next edit
   * on, or whole and at once when `now`. */
  keep(now = false) {
    this.x.ui_keep(this.ui, Number(now));
  }

  /** Puts `song`, JSON bytes in the current format, in the open one's place
   * as one undo step, or its track in the open song: `what` it is, song.js
   * numbers. */
  import(song, what) {
    this.input(song);
    const refused = this.x.ui_import(this.ui, song.length, what);
    if (refused) throw new Error(this.text(refused));
  }

  /** Opens `song` (JSON). */
  open(song, songMode = false) {
    const bytes = new TextEncoder().encode(song);
    this.input(bytes);
    const refused = this.x.ui_open(this.ui, bytes.length, Number(songMode));
    if (refused) throw new Error(fill(WORDS.NO_SONG, this.text(refused)));
  }

  /** Wears the built-in `theme`; false when there is none by that name. */
  theme(name) {
    const bytes = new TextEncoder().encode(name);
    this.input(bytes);
    return this.x.ui_theme(this.ui, bytes.length) === 1;
  }

  /** The colour the desk is painted in. */
  desk() {
    return `#${this.x.ui_desk(this.ui).toString(16).padStart(6, '0')}`;
  }

  /** Takes the settings the page kept (JSON); what the module cannot read
   * stays as it starts. */
  settings(json) {
    const bytes = new TextEncoder().encode(json);
    this.input(bytes);
    return this.x.ui_settings(this.ui, bytes.length) === 1;
  }

  /** Takes what the page kept of the studio (JSON); its takes follow
   * (library.js, `recall`). */
  studio(json) {
    const bytes = new TextEncoder().encode(json);
    this.input(bytes);
    return this.x.ui_studio(this.ui, bytes.length) === 1;
  }

  /** Hands over `file`, the bytes of the later file `name`; false when it
   * is no such file. */
  later(name, file) {
    const head = new TextEncoder().encode(`${name}\n`);
    const bytes = new Uint8Array(head.length + file.length);
    bytes.set(head);
    bytes.set(file, head.length);
    this.input(bytes);
    return this.x.ui_file(this.ui, bytes.length) === 1;
  }

  boardFailed() {
    return this.x.ui_board_failed() === 1;
  }

  /** Copies `bytes` into the module's input. */
  input(bytes) {
    const at = this.x.ui_input(this.ui, bytes.length);
    // Read the memory after the call: growing it detaches the old buffer.
    new Uint8Array(this.x.memory.buffer, at, bytes.length).set(bytes);
  }

  /** The first `len` output bytes, valid until the next call. */
  output(len) {
    return new Uint8Array(this.x.memory.buffer, this.x.ui_output(this.ui), len);
  }

  text(len) {
    return new TextDecoder().decode(this.output(len));
  }

  /** Runs a frame on `records` at `seconds`; returns its output records. */
  frame(records, seconds) {
    this.input(records);
    return this.output(this.x.ui_frame(this.ui, records.length, seconds));
  }

  /** A MIDI controller moved; whether the song has that knob. */
  knob(channel, controller, value, seconds) {
    return this.x.ui_knob(this.ui, channel, controller, value, seconds) === 1;
  }

  take({ hash, bytes, name = '', wave = [] }, to) {
    const said = new TextEncoder().encode(name);
    const reference = new Uint8Array(40 + said.length + wave.length);
    reference.set(hash.match(/../g).map((b) => parseInt(b, 16)));
    new Uint32Array(reference.buffer, 32, 2).set([bytes, said.length]);
    reference.set(said, 40);
    reference.set(wave, 40 + said.length);
    this.input(reference);
    const why = this.x.ui_take(this.ui, reference.length, to);
    if (why) throw new Error(this.text(why));
  }

  /** The song as the engine was last sent it, as patch JSON for a new
   * engine. */
  patch() {
    return this.text(this.x.ui_patch(this.ui));
  }

  /** The song as `OUT.SAVE_SONG` gives it; nothing when none is open. */
  file() {
    const n = this.x.ui_song(this.ui);
    return n ? this.output(n).slice() : undefined;
  }

  /** The engine lost what it was sent: the next frame sends the song. */
  resync() {
    this.x.ui_resync(this.ui);
  }
}

/** The interface on a canvas. Its engine messages go to `onload(patch)`
 * and `onrecords(bytes)`, which returns whether the engine took them; a
 * press whose frame sent records goes to `onpress(timeStamp)`; a look the
 * device switches to goes to `ontheme(name)`, the desk's colour as it
 * changes to `ondesk(colour)`, and its settings as they
 * change to `onsettings(json)`, for the page to keep; what the studio keeps
 * besides, to `onstudio(json)`. */
export class Interface {
  /** Fetches the interface module, opens `song` (JSON) and draws it on
   * `canvas` in `theme`, or the first theme, with the `settings` (JSON) the
   * page kept, taking its input. Its controls are mirrored in `mirror`,
   * an element over the canvas, and what it says goes to `speech`, the
   * page's live region (mirror.js). */
  /** Starts the interface in `wasm` on `canvas`; `open` opens a song in its
   * module. */
  static async start(canvas, { wasm, open, theme, settings, studio, mirror, speech }) {
    const response = await fetch(wasm, { cache: 'no-cache' });
    if (!response.ok) throw new Error(`${wasm}: ${response.status} ${response.statusText}`);
    // Compiled as it downloads, and kept compiled by the browser, where the
    // server names the type; whole after the download where it does not.
    const streams = response.headers.get('content-type')?.startsWith('application/wasm');
    const { instance } = await (streams
      ? WebAssembly.instantiateStreaming(response, {})
      : WebAssembly.instantiate(await response.arrayBuffer(), {}));
    const module = new Module(instance.exports);
    await open(module);
    if (theme && !module.theme(theme)) console.warn(fill(WORDS.NO_THEME, theme));
    if (settings) module.settings(settings);
    if (studio) module.studio(studio);
    const ui = new Interface(canvas, module);
    if (mirror) ui.mirrorTo(mirror, speech);
    if (settings) ui.mirror?.reader(reading(settings));
    ui.listen();
    ui.base = new URL(wasm, document.baseURI);
    const load = () => ui.loadLater();
    if (globalThis.requestIdleCallback) requestIdleCallback(load, { timeout: 1_500 });
    else setTimeout(load, 0);
    return ui;
  }

  /** Wears a settings file's `settings` (JSON) and its `look`, and hands
   * both to the page to keep. */
  wear(look, settings) {
    this.module.settings(settings);
    this.mirror?.reader(reading(settings));
    this.onsettings?.(settings);
    if (look && this.module.theme(look)) this.ontheme?.(look);
    this.request();
  }

  /** Opens a song file's `song`; see `Module.import`. */
  import(song, what) {
    this.module.import(song, what);
    this.request();
  }

  /** Fetches the later files, or those still missing, without replacing the
   * open project. */
  async loadLater() {
    if (this.loading) return;
    this.loading = true;
    // A parse error can involve both a board and its control sheet.
    // Retry those together. A failed transfer needs only its own file.
    const names = this.missing?.length && !this.module.boardFailed() ? this.missing : [...LATER.keys()];
    const failures = await Promise.all(names.map(async (name) => {
      try {
        const response = await fetch(new URL(LATER.get(name), this.base), { cache: 'no-cache' });
        if (response.ok && this.module.later(name, new Uint8Array(await response.arrayBuffer()))) return null;
      } catch {
        // Report the missing file together with any other failed downloads.
      }
      return name;
    }));
    this.loading = false;
    this.missing = failures.filter((name) => name !== null);
    this.request();
    this.faceErrors();
  }

  faceErrors() {
    if (!this.onFacesError || this.loading) return;
    // Without a font a few letters show as boxes: nothing to stop for.
    const failed = Boolean(this.missing?.some((name) => FACES.includes(name))) || this.module.boardFailed();
    if (failed === this.facesFailed) return;
    this.facesFailed = failed;
    this.onFacesError(failed);
  }

  constructor(canvas, module, painter = new Painter(canvas)) {
    this.module = module;
    this.canvas = canvas;
    this.painter = painter;
    painter.onrestored = () => {
      this.prints?.then((prints) => prints.again());
      this.request();
    };
    this.records = new Records();
    this.onload = this.onrecords = this.onpress = this.ontheme = this.onsettings = undefined;
    this.onfull = fullScreen;
    this.time = 0;
    // Milliseconds until the last frame wants another: zero for the next
    // display frame, infinity for none.
    this.wait = 0;
    /** Whether the engine eases off (B10), and when it last painted. */
    this.eased = false;
    this.painted = -Infinity;
    this.keyed = false;
    this.pending = this.timer = 0;
    /** The engine's latest clock, for the next frame. */
    this.transportClock = undefined;
    /** The engine's reports for the next frame, the latest last. */
    this.engine = [];
    this.mirror = undefined;
  }

  /** Mirrors the controls in elements under `root` (mirror.js), saying
   * what the status line says through `speech`. Before `listen`. */
  mirrorTo(root, speech) {
    this.mirror = new Mirror(root, {
      act: (id, action, value) => this.act(id, action, value),
      speech,
      canvas: this.canvas,
      onreader: (on) => {
        this.records.push(IN.READER, 4, (v, at) => v.setUint32(at, on ? 1 : 0, true));
        this.request();
      },
    });
  }

  /** A controller of a MIDI device moved at `timeStamp` (midi.js, `knob`).
   * A hidden page draws nothing, and its next frame sends the engine all
   * that was turned. */
  knob(channel, controller, value, timeStamp) {
    this.time = Math.max(this.time, timeStamp);
    const taken = this.module.knob(channel, controller, value, this.time / 1000);
    if (taken) this.request();
    return taken;
  }

  /** Says `text` in the status card's `slot` (`NOTE`), when it changed. */
  note(slot, text) {
    this.notes ??= [];
    if (this.notes[slot] === text) return;
    this.notes[slot] = text;
    const bytes = new TextEncoder().encode(text);
    this.records.push(IN.NOTE, 4 + bytes.length, (v, at) => {
      v.setUint32(at, slot, true);
      this.records.bytes.set(bytes, at + 4);
    });
    this.request();
  }

  /** The MIDI ports there are (midi.js, `onports`). */
  ports(ports) {
    const names = ports.map(({ name }) => new TextEncoder().encode(name));
    const len = names.reduce((sum, name) => sum + 12 + name.length, 0);
    this.records.push(IN.PORTS, len, (v, at) => {
      ports.forEach(({ input, port }, i) => {
        v.setUint32(at, input ? 1 : 0, true);
        v.setUint32(at + 4, port, true);
        v.setUint32(at + 8, names[i].length, true);
        this.records.bytes.set(names[i], at + 12);
        at += 12 + names[i].length;
      });
    });
    this.request();
  }

  /** A cap for the knobs, drawn (caps.js). */
  cap({ id, name, own, fresh, cols, frames, turns, side, radius, centre, pixels }) {
    const words = [id, name].map((s) => new TextEncoder().encode(s));
    const len = 36 + words.reduce((sum, word) => sum + 4 + word.length, 0) + pixels.length;
    this.records.push(IN.CAP, len, (v, at) => {
      [radius, ...centre].forEach((n, i) => v.setFloat32(at + 4 * i, n, true));
      [cols, frames, turns, side, own, fresh].forEach((n, i) => v.setUint32(at + 12 + 4 * i, Number(n ?? 0), true));
      at += 36;
      for (const word of words) {
        v.setUint32(at, word.length, true);
        this.records.bytes.set(word, at + 4);
        at += 4 + word.length;
      }
      this.records.bytes.set(pixels, at);
    });
    this.request();
  }

  /** The library (`Sounds.list`). */
  library(list) {
    this.records.mixed(IN.LIBRARY, list.flatMap(({ hash, name, bytes, card = [] }) => [hash, name, card, bytes]));
    this.request();
  }

  /** Where the audio goes (outputs.js). */
  outputs({ rate, delay, chooses, list }) {
    const words = list.flatMap(({ id, label }) => [id, label]).map((s) => new TextEncoder().encode(s));
    const len = words.reduce((sum, word) => sum + 4 + word.length, 12);
    this.records.push(IN.OUTPUTS, len, (v, at) => {
      v.setFloat32(at, rate, true);
      v.setFloat32(at + 4, delay, true);
      v.setUint32(at + 8, chooses ? 1 : 0, true);
      at += 12;
      for (const word of words) {
        v.setUint32(at, word.length, true);
        this.records.bytes.set(word, at + 4);
        at += 4 + word.length;
      }
    });
    this.request();
  }

  /** The times of a press and its sound (`Audio.sounded`), for the
   * interface to work out (`stats::Timing`). */
  press(times) {
    this.records.push(IN.PRESS, 8 * times.length, (v, at) => times.forEach((t, i) => v.setFloat64(at + 8 * i, t, true)));
    this.request();
  }

  /** How far the song is as sound (`Export` in export.js). */
  exported(state, percent) {
    this.far(IN.EXPORT, state, percent);
  }

  /** How far a take is (`STATE` in share.js). */
  shared(state, n) {
    this.far(IN.SHARE, state, n);
  }

  /** How far the microphone's recording is (`STATE` in mic.js). */
  listening(state, tenths, level) {
    this.far(IN.MIC, state, tenths, level);
  }

  /** The mixer's input is open, heard so many milliseconds `late`, or
   * without it closed (`feed` in input.js). */
  fed(late) {
    this.records.push(IN.INPUT, 8, (v, at) => {
      v.setUint32(at, late === undefined ? 0 : 1, true);
      v.setFloat32(at + 4, late ?? 0, true);
    });
    this.request();
  }

  /** Another tab has the song from here on. */
  elsewhere() {
    this.records.push(IN.ELSEWHERE, 0, () => {});
    this.request();
  }

  /** The study of the recording with the digest `key`; without `study`, the
   * page does not have it. */
  studied(key, study = new Uint8Array()) {
    const both = new Uint8Array(key.length + study.length);
    both.set(key);
    both.set(study, key.length);
    this.records.raw(IN.STUDIED, both);
    this.request();
  }

  far(kind, ...n) {
    this.records.push(kind, 4 * n.length, (v, at) => n.forEach((x, i) => v.setUint32(at + 4 * i, x, true)));
    this.request();
  }

  /** The page asks a control, by its mirror's number, to act (`ACT`). */
  act(id, action, value) {
    this.records.push(IN.ACT, 16, (v, at) => {
      v.setUint32(at, id, true);
      v.setUint32(at + 4, action, true);
      v.setFloat64(at + 8, value, true);
    });
    this.request();
  }

  /** The engine's transport, from its status: every status asks for a
   * frame, so a count-in or a tape stop ends on time. Only the latest goes
   * to the frame, so reports that come while no frame runs, in a hidden
   * page, never pile up. */
  clock(frame, rate, playing) {
    this.transportClock = { frame, rate, playing };
    this.request();
  }

  /** The engine's status as its host sent it
   * (crates/confu-engine/src/status.rs). Only the latest goes to the frame,
   * with those before it that tell of notes heard: each note is told once,
   * and a take must have them all, however slow the frames are. A hidden
   * page has none, so a full list goes at once. */
  status(bytes) {
    if (!this.engine.at(-1)?.[HEARD_AT]) this.engine.pop();
    if (this.engine.push(bytes.slice()) > KEPT) this.frame(this.time);
    this.request();
  }

  /** The clock and the statuses, for the frame about to run. */
  reports() {
    const clock = this.transportClock;
    if (clock) {
      this.records.push(IN.CLOCK, 20, (v, at) => {
        v.setBigUint64(at, BigInt(clock.frame), true);
        v.setFloat64(at + 8, clock.rate, true);
        v.setUint32(at + 16, clock.playing ? 1 : 0, true);
      });
    }
    for (const status of this.engine.splice(0)) this.records.raw(IN.STATUS, status);
    const work = this.work;
    if (work !== undefined) this.records.push(IN.WORK, 4, (v, at) => v.setFloat32(at, work, true));
    this.transportClock = this.work = undefined;
  }

  /** A transport input from outside the canvas (`TRANSPORT`). */
  transport(input) {
    this.records.push(IN.TRANSPORT, 4, (v, at) => v.setUint32(at, input, true));
    this.request();
  }

  /** The engine lost what it was sent: the next frame sends the song. */
  resync() {
    this.module.resync();
    this.request();
  }

  /** The page may close, and no later frame is sure to run: this one hands
   * out what is still to be kept. */
  closing() {
    this.records.push(IN.CLOSING, 0, () => {});
    this.frame(this.time);
  }

  /** Gives the song a recording, as `Sounds.import` tells it: `to` 0 the
   * player, 1 the sampler that asked for one, 2 a sampler track, 3 the drums it
   * asked for. */
  take(sound, to) {
    this.module.take(sound, to);
    this.request();
  }

  /** The song as patch JSON, for a new engine. */
  patch() {
    return this.module.patch();
  }

  /** Runs a frame at `time` (the clock of event time stamps) and paints
   * it. Returns whether it sent the engine records. */
  frame(time) {
    // Event and frame stamps share a clock but arrive out of order.
    this.time = Math.max(this.time, time);
    const took = stopwatch();
    this.reports();
    const out = this.module.frame(this.records.bytes.subarray(0, this.records.len), this.time / 1000);
    this.faceErrors();
    this.records.clear();
    let sent = false;
    let ppp = 1;
    const freed = [];
    readRecords(out, (kind, v, at, size) => {
      const bytes = () => new Uint8Array(v.buffer, v.byteOffset + at, size);
      const text = () => new TextDecoder().decode(bytes());
      switch (kind) {
        case OUT.TEXTURE_SET: this.painter.setTexture(v, at, size); break;
        // This frame may still draw with it.
        case OUT.TEXTURE_FREE: freed.push(v.getUint32(at, true)); break;
        case OUT.PRINT: {
          const [id, name] = [v.getUint32(at, true), new TextDecoder().decode(bytes().subarray(4))];
          this.print((prints) => prints.ask(id, name));
          break;
        }
        case OUT.VERTICES:
        case OUT.INDICES:
        case OUT.DRAWS: this.painter.geometry(kind, v, at, size); break;
        case OUT.CURSOR: this.canvas.style.cursor = text(); break;
        case OUT.COPY: globalThis.navigator?.clipboard?.writeText(text()).catch(() => {}); break;
        case OUT.ENGINE_LOAD: this.onload?.(text()); break;
        case OUT.ENGINE_RECORDS: sent = this.onrecords?.(bytes().slice().buffer) || sent; break;
        case OUT.THEME: this.ontheme?.(text()); break;
        case OUT.SETTINGS: {
          const kept = text();
          this.mirror?.reader(reading(kept));
          this.onsettings?.(kept);
          break;
        }
        case OUT.MIRROR_NODE:
        case OUT.MIRROR_GONE:
        case OUT.MIRROR_FOCUS: this.mirror?.record(kind, v, at, size); break;
        // The frame runs in the press's own handler; what the browser gives
        // only to a gesture waits for a finger to lift.
        case OUT.CHOOSE_TAKE: onLift(() => this.ontake?.()); break;
        case OUT.CHOOSE_SOUND: onLift(() => this.onsound?.()); break;
        case OUT.STUDIO: this.onstudio?.(text()); break;
        case OUT.LIBRARY: this.onlibrary?.(); break;
        case OUT.PICK: this.onpick?.(bytes().slice(0, 32), v.getUint32(at + 32, true)); break;
        case OUT.FORGET: this.onforget?.(bytes().slice(0, 32), Boolean(v.getUint32(at + 32, true))); break;
        case OUT.STUDY: this.onstudy?.(bytes().slice()); break;
        case OUT.SAVE_SETTINGS: this.onsave?.(text()); break;
        case OUT.LOAD_SETTINGS: onLift(() => this.onchoose?.()); break;
        case OUT.SAVE_PRESETS: {
          const file = text();
          onLift(() => this.onpresets?.(file));
          break;
        }
        case OUT.LOAD_PRESETS: onLift(() => this.onpresets?.()); break;
        case OUT.LOAD_SCALE: onLift(() => this.onscale?.()); break;
        case OUT.EXPORT: this.onexport?.(bytes().slice()); break;
        case OUT.SAMPLE_KIT: this.onkit?.(bytes().slice()); break;
        case OUT.STOP_EXPORT: this.onexport?.('stop'); break;
        case OUT.SAVE_EXPORT: onLift(() => this.onexport?.('save')); break;
        case OUT.SHARE: this.onshare?.(v.getInt32(at, true)); break;
        case OUT.OUTPUTS: this.onoutputs?.(v.getUint32(at, true) === 1); break;
        case OUT.CAPS: {
          const [what, own] = [v.getUint32(at, true), v.getUint32(at + 4, true)];
          onLift(() => this.oncaps?.(what, own));
          break;
        }
        case OUT.MIC: this.onmic?.(v.getUint32(at, true)); break;
        case OUT.INPUT: this.onfeed?.(v.getUint32(at, true) === 1); break;
        case OUT.SEND_TAKE: {
          const to = v.getUint32(at, true);
          onLift(() => this.onsend?.(to));
          break;
        }
        case OUT.SEGMENT: this.onsegment?.(bytes().slice()); break;
        case OUT.JOURNAL: this.onjournal?.(bytes().slice()); break;
        case OUT.REOPEN: this.onreopen?.(); break;
        case OUT.SAVE_SONG: {
          const song = bytes().slice();
          onLift(() => this.onsong?.(song));
          break;
        }
        case OUT.OPEN_SONG: onLift(() => this.onopen?.()); break;
        case OUT.KEPT: this.onkept?.(); break;
        case OUT.OURS: this.onours?.(new TextDecoder().decode(bytes())); break;
        case OUT.FULL_SCREEN: onLift(() => this.onfull?.()); break;
        case OUT.FRAME:
          ppp = v.getFloat32(at, true);
          this.wait = v.getFloat32(at + 4, true);
          this.keyed = v.getUint32(at + 8, true) !== 0;
          break;
      }
    });
    this.painter.paint(ppp);
    if (this.ondesk) {
      const desk = this.module.desk();
      if (desk !== this.desk) this.ondesk((this.desk = desk));
    }
    for (const id of freed) {
      this.painter.freeTexture(id);
      if (this.prints) this.print((prints) => prints.free(id));
    }
    // What the frame cost the page, for the stats.
    this.work = took();
    return sent;
  }

  /** Does `what` with the faces' pictures, whose code comes with the first. */
  print(what) {
    this.prints ??= import('./prints.js').then(({ Prints }) => new Prints(this.painter, () => this.request()));
    this.prints.then(what).catch(() => (this.prints = undefined));
  }

  /** Paints on the next display frame, and on as the frames ask; at most
   * 30 times a second while the engine eases off. A press never waits:
   * it paints in `pump`. */
  request() {
    this.pending ||= requestAnimationFrame((t) => {
      this.pending = 0;
      if (this.eased && t - this.painted < EASED_MS) return this.request();
      this.painted = t;
      this.frame(t);
      this.follow();
    });
  }

  /** Asks for the frame the last one wanted: on the next display frame,
   * after its wait, or none until something happens. */
  follow() {
    clearTimeout(this.timer);
    this.timer = 0;
    if (this.wait <= 0) this.request();
    else if (Number.isFinite(this.wait)) this.timer = setTimeout(() => this.request(), this.wait);
  }

  /** Runs a frame now, for an event that can sound: waiting for the next
   * display frame would add up to a frame's time to the press. */
  pump(e) {
    const at = stamped(e);
    if (this.frame(at) && e.type.endsWith('down')) this.onpress?.(at);
    this.follow();
  }

  listen() {
    const c = this.canvas;
    c.style.touchAction = 'none';
    // With a mirror, Tab walks its elements and leaves the page after the
    // last; the canvas still takes the focus a press gives it.
    const mirror = this.mirror?.root;
    c.tabIndex = mirror ? -1 : 0;
    // Switched on for a screen reader, the mirror's elements lie over the
    // canvas: a finger on one plays the control under it all the same.
    const touched = mirror ? [c, mirror] : [c];
    // Some phones still zoom the page on a quick second tap and drag it
    // along, whatever the touch action says, and two fingers at once may
    // open a menu: two fast notes on a pad are neither. Pointers carry
    // every press, so the touch's own default is never needed.
    const own = (e) => e.preventDefault();
    for (const el of touched) {
      for (const type of ['touchmove', 'touchend', 'contextmenu']) el.addEventListener(type, own, { passive: false });
    }
    const pointer = (e) => {
      const phase = PHASE[e.type];
      // As the canvas takes a press on the mirror, the browser has it leave
      // the mirror: it goes on.
      if (phase === PHASE.pointerleave && c.hasPointerCapture?.(e.pointerId)) return;
      // The canvas holds the pointer from its press, so it hears the end.
      if (phase !== PHASE.pointermove) this.mirror?.press(phase === PHASE.pointerdown && e.target !== c);
      if (e.type === 'pointerdown') {
        c.setPointerCapture?.(e.pointerId);
        c.focus({ preventScroll: true });
      }
      const r = c.getBoundingClientRect();
      this.records.push(IN.POINTER, 32, (v, at) => {
        v.setUint32(at, phase, true);
        v.setUint32(at + 4, e.pointerId >>> 0, true);
        v.setUint32(at + 8, KIND[e.pointerType] ?? 0, true);
        v.setUint32(at + 12, Math.max(e.button, 0), true);
        v.setFloat32(at + 16, e.clientX - r.left, true);
        v.setFloat32(at + 20, e.clientY - r.top, true);
        v.setFloat32(at + 24, e.pressure, true);
        v.setUint32(at + 28, modifiers(e), true);
      });
      if (phase === PHASE.pointermove) this.request();
      else this.pump(e);
    };
    for (const el of touched) for (const type of Object.keys(PHASE)) el.addEventListener(type, pointer);
    // A press on the mirror leaves the focus with the canvas.
    mirror?.addEventListener('mousedown', own);
    c.addEventListener('wheel', (e) => {
      e.preventDefault();
      this.records.push(IN.WHEEL, 16, (v, at) => {
        v.setUint32(at, e.deltaMode, true);
        v.setFloat32(at + 4, e.deltaX, true);
        v.setFloat32(at + 8, e.deltaY, true);
        v.setUint32(at + 12, modifiers(e), true);
      });
      this.request();
    }, { passive: false });
    const key = (e) => {
      if (mirror && e.key === 'Tab') return;
      // The key's place on the keyboard, then what it types.
      const code = new TextEncoder().encode(e.code ?? '');
      const name = new TextEncoder().encode(e.key);
      this.records.push(IN.KEY, 16 + code.length + name.length, (v, at) => {
        v.setUint32(at, e.type === 'keydown' ? 1 : 0, true);
        v.setUint32(at + 4, e.repeat ? 1 : 0, true);
        v.setUint32(at + 8, modifiers(e), true);
        v.setUint32(at + 12, code.length, true);
        this.records.bytes.set(code, at + 16);
        this.records.bytes.set(name, at + 16 + code.length);
      });
      if (e.type === 'keydown' && [...e.key].length === 1 && !e.ctrlKey && !e.metaKey) this.records.text(IN.TEXT, e.key);
      this.pump(e);
      // Keys the interface uses stay out of the page's own shortcuts. On a
      // mirrored control every key is the interface's: the element's own
      // press would act twice. The paste shortcut alone stays the
      // browser's, which answers it with the text.
      if ((e.ctrlKey || e.metaKey) && (e.key === 'v' || e.code === 'KeyV')) return;
      if (this.keyed || e.key === 'Tab' || e.key === ' ' || e.key.startsWith('Arrow') || (mirror && e.target !== c)) e.preventDefault();
    };
    // The interface keeps the keyboard while the focus moves between the
    // canvas and its mirror.
    const ours = (el) => el === c || (el && mirror?.contains(el));
    const focus = (on) => (e) => {
      if (ours(e.relatedTarget)) return;
      this.records.push(IN.FOCUS, 4, (v, at) => v.setUint32(at, on ? 1 : 0, true));
      this.request();
    };
    const paste = (e) => {
      const text = e.clipboardData?.getData('text/plain');
      if (!text) return;
      e.preventDefault();
      this.records.text(IN.PASTE, text);
      this.request();
    };
    for (const target of mirror ? [c, mirror] : [c]) {
      target.addEventListener('paste', paste);
      target.addEventListener('keydown', key);
      target.addEventListener('keyup', key);
      target.addEventListener('focusin', focus(true));
      target.addEventListener('focusout', focus(false));
    }
    // The canvas's own device pixels where the browser reports them, so
    // nothing is resampled; they change with the window and with the
    // screen's scale, as when the window moves to another display.
    // A new size clears the canvas: the frame for it paints now, before
    // the browser shows the cleared one.
    const size = (width, height, pixels) => {
      const ratio = globalThis.devicePixelRatio || 1;
      const w = Math.max(1, pixels?.inlineSize ?? Math.round(width * ratio));
      const h = Math.max(1, pixels?.blockSize ?? Math.round(height * ratio));
      const cleared = c.width !== w || c.height !== h;
      if (cleared) [c.width, c.height] = [w, h];
      // The canvas's own pixels a CSS pixel, which may not be the window's
      // ratio (an emulated screen reports one and sizes by the other):
      // the interface draws at what the canvas holds.
      const ppp = width > 0 ? c.width / width : ratio;
      this.records.push(IN.RESIZE, 12, (v, at) => {
        v.setFloat32(at, width, true);
        v.setFloat32(at + 4, height, true);
        v.setFloat32(at + 8, ppp, true);
      });
      if (!cleared) return this.request();
      cancelAnimationFrame(this.pending);
      this.pending = 0;
      this.frame(this.time);
      this.follow();
    };
    const observer = new ResizeObserver(([e]) => size(e.contentRect.width, e.contentRect.height, e.devicePixelContentBoxSize?.[0]));
    try {
      observer.observe(c, { box: 'device-pixel-content-box' });
    } catch {
      observer.observe(c);
    }
    for (const [query, kind] of [['(prefers-reduced-motion: reduce)', IN.MOTION], ['(pointer: coarse)', IN.COARSE]]) {
      const media = globalThis.matchMedia?.(query);
      if (!media) continue;
      const send = () => {
        this.records.push(kind, 4, (v, at) => v.setUint32(at, media.matches ? 1 : 0, true));
        this.request();
      };
      send();
      media.addEventListener('change', send);
    }
  }
}
