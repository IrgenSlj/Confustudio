// The interface module on the page (`cargo xtask web test`): its records
// through the shipped module, and its engine messages through the host to
// the real engine.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { Audio, records } from '../host.js';
import { Painter as GlPainter } from '../painter.js';
import { Interface, TRANSPORT, fullScreen, modifiers, powerOf } from '../ui.js';
import { IN, OUT } from '../wire.js';
import { FakeAudioContext, FakeAudioWorkletNode, settle } from './fake-audio.js';
import { Painter, open } from './interface.js';
import { input, served, worklet } from './site.js';

const patch = input('patch.json').toString('utf8');
const engine = new Uint8Array(served('confu_web.wasm')).buffer;
globalThis.AudioWorkletNode = FakeAudioWorkletNode;

test('the interface opens the song, draws it, and sends the engine the patch the command line compiles', () => {
  const ui = open();
  const loads = [];
  ui.onload = (text) => loads.push(text);
  ui.frame(0);
  const log = ui.painter.log;
  assert.deepEqual(log.find(([what]) => what === 'set')?.slice(2), [true], 'the font atlas, whole');
  const draws = log.find(([kind]) => kind === OUT.DRAWS);
  assert.ok(draws && draws[1] >= 32, 'it draws');
  // The screen's two pixels a point, times the device's fit in a narrow
  // 800 by 600 window: its height, the set's bar on it too, less the edge
  // above and below, and the zoom keys' stripe under it.
  const [what, ppp] = log.at(-1);
  assert.equal(what, 'paint');
  assert.ok(Math.abs(ppp - (2 * (600 - 8 - 8 - 56)) / (1340 + 36)) < 1e-4, `${ppp}`);
  assert.equal(loads.length, 1);
  assert.deepEqual(JSON.parse(loads[0]), JSON.parse(patch));
  assert.equal(ui.patch(), loads[0], 'a new engine starts from what was sent');
  ui.frame(16);
  assert.equal(loads.length, 1, 'an unchanged song is sent once');
});

test('a first visit opens the trailer on its arrangement', () => {
  const demo = served('trailer.json').toString('utf8');
  const ui = open(undefined, demo, true);
  ui.frame(0);
  assert.deepEqual(JSON.parse(ui.patch()), JSON.parse(input('trailer.patch.json')));
});

test('a song the studio brings along opens from its own file, cued as a whole', () => {
  for (const file of ['start.json', 'trailer.json']) {
    const ui = open();
    ui.frame(0);
    const before = ui.patch();
    ui.import(served(file), 3);
    ui.frame(16);
    const whole = open(undefined, served(file).toString('utf8'), true);
    whole.frame(0);
    assert.notEqual(ui.patch(), before, file);
    assert.deepEqual(JSON.parse(ui.patch()), JSON.parse(whole.patch()), file);
  }
});

test('the page puts on a theme by name', () => {
  const ui = open();
  ui.frame(0);
  assert.equal(ui.module.theme('stage'), true);
  assert.equal(ui.module.theme('no such theme'), false, 'and keeps the one it wears');
  ui.painter.log.length = 0;
  ui.frame(16);
  assert.ok(ui.painter.log.some(([kind]) => kind === OUT.DRAWS), 'drawn again in it');
});

test('the page hears the desk\'s colour once for each look', () => {
  const ui = open();
  const desks = [];
  ui.ondesk = (colour) => desks.push(colour);
  ui.frame(0);
  ui.frame(16);
  ui.module.theme('stage');
  ui.frame(32);
  assert.deepEqual(desks, ['#c0bdb9', '#0b152d']);
});

/** A key pressed and let go at `time` ms, a frame each, as the page sends
 * it: its place on the keyboard, then what it types. Returns the time
 * after. */
function press(ui, code, name, time) {
  const encode = (text) => new TextEncoder().encode(text);
  for (const down of [1, 0]) {
    const [c, n] = [encode(code), encode(name)];
    ui.records.push(IN.KEY, 16 + c.length + n.length, (v, at) => {
      [down, 0, 0, c.length].forEach((x, i) => v.setUint32(at + i * 4, x, true));
      ui.records.bytes.set(c, at + 16);
      ui.records.bytes.set(n, at + 16 + c.length);
    });
    ui.frame((time += 16));
  }
  return time;
}

test('the look the device switches to reaches the page to keep', () => {
  const ui = open();
  const kept = [];
  ui.ontheme = (name) => kept.push(name);
  let time = 0;
  ui.frame(time);
  // The wordmark leads the keyboard order: CONFU, then studio.
  time = press(ui, 'Tab', 'Tab', time);
  time = press(ui, 'Tab', 'Tab', time);
  time = press(ui, 'Space', ' ', time);
  assert.deepEqual(kept, ['stage']);
  press(ui, 'Space', ' ', time);
  assert.deepEqual(kept, ['stage', 'studio']);
});

test('the device\'s settings reach the page to keep, and come back at the next start', () => {
  const ui = open();
  const kept = [];
  ui.onsettings = (text) => kept.push(text);
  let time = 0;
  ui.frame(time);
  // U opens Settings; Tab goes round its keys: Close, the six pages,
  // Swap knobs and the screensaver's, then the first switch.
  time = press(ui, 'KeyU', 'u', time);
  ui.frame((time += 16));
  for (let i = 0; i < 10; i++) time = press(ui, 'Tab', 'Tab', time);
  press(ui, 'Space', ' ', time);
  assert.deepEqual(kept.map((text) => JSON.parse(text)), [{ version: 2, status: false, metronome: { on: false } }]);
  const next = open();
  assert.equal(next.module.settings(kept[0]), true);
  assert.equal(next.module.settings('not settings'), true, 'and starts as it starts');
});

test('studio.sessions: what the studio keeps reaches the page, and comes back at the next start', () => {
  const ui = open();
  const kept = [];
  ui.onstudio = (text) => kept.push(text);
  const hash = '0a'.repeat(32);
  const text = `{"version":1,"decks":[{"id":1,"hash":"${hash}","name":"evening"}]}`;
  assert.equal(ui.module.studio(text), true);
  ui.frame(0);
  press(ui, 'KeyU', 'u', 0);
  ui.frame(1_000);
  assert.deepEqual(kept, [], 'nothing changed');
  ui.module.take({ hash, bytes: 0 }, 5);
  ui.frame(2_000);
  ui.frame(3_000);
  assert.deepEqual(kept, ['{"version":1}'], 'the recording is gone');
});

test('a key the interface runs stays out of the page\'s own shortcuts', (t) => {
  const listeners = new Map();
  const canvas = { style: {}, addEventListener: (type, f) => listeners.set(type, f), focus() {} };
  const was = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class { observe() {} };
  t.after(() => (globalThis.ResizeObserver = was));
  const ui = open(canvas);
  ui.listen();
  ui.frame(0);
  let time = 0;
  // The command key on a Mac, Ctrl elsewhere.
  const command = modifiers({ ctrlKey: true }) & 8 ? 'ctrlKey' : 'metaKey';
  const key = (code, name, mod) => {
    let kept = false;
    const e = {
      type: 'keydown', code, key: name, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false,
      [command]: mod, repeat: false, timeStamp: (time += 16), preventDefault: () => (kept = true),
    };
    listeners.get('keydown')(e);
    listeners.get('keyup')({ ...e, type: 'keyup', timeStamp: (time += 16) });
    return kept;
  };
  assert.equal(key('Equal', '=', true), true, 'zoom in is the device\'s');
  assert.equal(key('KeyJ', 'j', false), false, 'a key it has no use for is the page\'s');
});

test('the primary pointer and motion preference reach the interface on each change', (t) => {
  const was = [globalThis.ResizeObserver, globalThis.matchMedia];
  globalThis.ResizeObserver = class { observe() {} };
  const media = (matches) => ({
    matches,
    addEventListener(type, f) { this[type] = f; },
  });
  const less = media(true);
  const coarse = media(false);
  const queries = { '(prefers-reduced-motion: reduce)': less, '(pointer: coarse)': coarse };
  globalThis.matchMedia = (query) => queries[query];
  t.after(() => ([globalThis.ResizeObserver, globalThis.matchMedia] = was));
  const sent = [];
  const frame = (records) => {
    const v = new DataView(records.buffer, records.byteOffset, records.byteLength);
    for (let at = 0; at < records.byteLength; at += 8 + Math.ceil(v.getUint32(at + 4, true) / 4) * 4) {
      const kind = v.getUint16(at, true);
      if (kind === IN.MOTION || kind === IN.COARSE) sent.push([kind, v.getUint32(at + 8, true)]);
    }
    return new Uint8Array(0);
  };
  const ui = new Interface({ style: {}, addEventListener() {}, focus() {} }, { frame }, new Painter());
  ui.listen();
  ui.frame(16);
  less.matches = false;
  less.change();
  coarse.matches = true;
  coarse.change();
  ui.frame(32);
  assert.deepEqual(sent, [[IN.MOTION, 1], [IN.COARSE, 0], [IN.MOTION, 0], [IN.COARSE, 1]]);
});

test('the interface draws at the pixels the canvas holds, whatever the window says', (t) => {
  const canvas = { style: {}, addEventListener() {}, focus() {} };
  let resized;
  const was = [globalThis.ResizeObserver, globalThis.devicePixelRatio];
  globalThis.ResizeObserver = class {
    constructor(f) {
      resized = f;
    }
    observe() {}
  };
  globalThis.devicePixelRatio = 2;
  t.after(() => ([globalThis.ResizeObserver, globalThis.devicePixelRatio] = was));
  const ui = open(canvas);
  ui.listen();
  const fit = (600 - 8 - 8 - 56) / (1340 + 36);
  const painted = (box) => {
    resized([{ contentRect: { width: 800, height: 600 }, devicePixelContentBoxSize: box && [box] }]);
    ui.frame(0);
    // Textures a frame lets go are freed after its paint.
    return ui.painter.log.findLast(([kind]) => kind === 'paint')[1];
  };
  // The browser's own count of the canvas's pixels.
  assert.ok(Math.abs(painted({ inlineSize: 1600, blockSize: 1200 }) - 2 * fit) < 1e-4);
  assert.deepEqual([canvas.width, canvas.height], [1600, 1200]);
  // An emulated screen: twice the pixels by its ratio, one by its count.
  assert.ok(Math.abs(painted({ inlineSize: 800, blockSize: 600 }) - fit) < 1e-4);
  // No count at all: the window's ratio.
  assert.ok(Math.abs(painted(undefined) - 2 * fit) < 1e-4);
  assert.deepEqual([canvas.width, canvas.height], [1600, 1200]);
});

test('audio-host.resize-paints-at-once: a new size paints at once, so the cleared canvas never shows; the same size leaves the canvas be', (t) => {
  const canvas = { style: {}, addEventListener() {}, focus() {} };
  let resized;
  const was = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class {
    constructor(f) {
      resized = f;
    }
    observe() {}
  };
  t.after(() => (globalThis.ResizeObserver = was));
  const ui = open(canvas);
  ui.listen();
  const paints = () => ui.painter.log.filter(([what]) => what === 'paint').length;
  const box = (inlineSize) => [{ contentRect: { width: inlineSize / 2, height: 300 }, devicePixelContentBoxSize: [{ inlineSize, blockSize: 600 }] }];
  resized(box(1600));
  assert.equal(paints(), 1, 'painted in the observer');
  assert.deepEqual([canvas.width, canvas.height], [1600, 600]);
  let set = 0;
  Object.defineProperty(canvas, 'width', { get: () => 1600, set: () => set++ });
  resized(box(1600));
  assert.equal(set, 0, 'the same size is not set again: setting it clears the canvas');
  assert.equal(paints(), 1, 'nothing cleared, so the next display frame paints');
});

test('a full screen record switches the page, and the next one switches it back', () => {
  const frame = new Uint8Array(28);
  const v = new DataView(frame.buffer);
  v.setUint16(0, OUT.FULL_SCREEN, true);
  v.setUint16(8, OUT.FRAME, true);
  v.setUint32(12, 12, true);
  v.setFloat32(16, 1, true);
  const ui = new Interface({ style: {} }, { frame: () => frame }, new Painter());
  let element;
  const page = { requestFullscreen: async () => { element = page; } };
  const doc = {
    documentElement: page,
    get fullscreenElement() { return element; },
    exitFullscreen: async () => { element = undefined; },
  };
  ui.onfull = () => fullScreen(doc);
  ui.frame(0);
  assert.equal(doc.fullscreenElement, page);
  ui.frame(16);
  assert.equal(doc.fullscreenElement, undefined);
  // A browser that refuses is no error.
  page.requestFullscreen = () => Promise.reject(new Error('no gesture'));
  fullScreen(doc);
  fullScreen({ documentElement: {} });
});

test('a texture freed in a frame stays until that frame is painted', () => {
  const frame = new Uint8Array(32);
  const v = new DataView(frame.buffer);
  v.setUint16(0, OUT.TEXTURE_FREE, true);
  v.setUint32(4, 4, true);
  v.setUint32(8, 5, true);
  v.setUint16(12, OUT.FRAME, true);
  v.setUint32(16, 12, true);
  v.setFloat32(20, 1, true);
  const ui = new Interface({ style: {} }, { frame: () => frame }, new Painter());
  ui.frame(0);
  assert.deepEqual(ui.painter.log, [['paint', 1], ['free', 5]]);
});

test('the page paints again when the frame asks: next, after its wait, or not until something happens', (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] });
  const raf = globalThis.requestAnimationFrame;
  let next;
  let asked = 0;
  globalThis.requestAnimationFrame = (f) => {
    asked++;
    next = f;
    return 1;
  };
  t.after(() => (globalThis.requestAnimationFrame = raf));
  let wait = 0;
  const frame = () => {
    const bytes = new Uint8Array(20);
    const v = new DataView(bytes.buffer);
    v.setUint16(0, OUT.FRAME, true);
    v.setUint32(4, 12, true);
    v.setFloat32(8, 1, true);
    v.setFloat32(12, wait, true);
    return bytes;
  };
  const ui = new Interface({ style: {} }, { frame }, new Painter());
  ui.request();
  assert.equal(asked, 1);
  next(0);
  assert.equal(asked, 2, 'the next display frame');
  wait = 50;
  next(16);
  assert.equal(asked, 2);
  t.mock.timers.tick(49);
  assert.equal(asked, 2);
  t.mock.timers.tick(1);
  assert.equal(asked, 3, 'after its wait');
  wait = Infinity;
  next(66);
  t.mock.timers.tick(10_000);
  assert.equal(asked, 3, 'none until something happens');
});

test('pattern.B10: while the engine eases off the page paints 30 pictures a second, and a press at once', (t) => {
  const raf = globalThis.requestAnimationFrame;
  let next;
  globalThis.requestAnimationFrame = (f) => ((next = f), 1);
  t.after(() => (globalThis.requestAnimationFrame = raf));
  let painted = 0;
  const frame = () => {
    painted++;
    const bytes = new Uint8Array(20);
    const v = new DataView(bytes.buffer);
    v.setUint16(0, OUT.FRAME, true);
    v.setUint32(4, 12, true);
    v.setFloat32(8, 1, true);
    return bytes;
  };
  const ui = new Interface({ style: {} }, { frame }, new Painter());
  const second = (from, hz) => {
    painted = 0;
    for (let i = 0; i < hz; i++) next(from + (i * 1000) / hz);
    return painted;
  };
  ui.request();
  assert.equal(second(0, 60), 60);
  ui.eased = true;
  assert.equal(second(1000, 60), 30);
  assert.equal(second(2000, 120), 30);
  painted = 0;
  ui.pump({ timeStamp: 3000, type: 'pointermove' });
  assert.equal(painted, 1);
  ui.eased = false;
  assert.equal(second(4000, 60), 60);
});

test('the kept settings pick the engine power, and Auto stands for what cannot be read', () => {
  const of = (power) => powerOf(JSON.stringify({ version: 2, power }));
  assert.deepEqual(['auto', 'full', 'light', 'other', undefined].map(of), [0, 1, 2, 0, 0]);
  assert.deepEqual([null, undefined, 'null', '{'].map(powerOf), [0, 0, 0, 0]);
});

test('reports that come while no frame runs reach the next frame as the latest one of each', (t) => {
  const raf = globalThis.requestAnimationFrame;
  globalThis.requestAnimationFrame = () => 1;
  t.after(() => (globalThis.requestAnimationFrame = raf));
  const kinds = [];
  const frame = (records) => {
    const v = new DataView(records.buffer, records.byteOffset, records.byteLength);
    for (let at = 0; at < records.byteLength; at += 8 + Math.ceil(v.getUint32(at + 4, true) / 4) * 4) {
      const kind = v.getUint16(at, true);
      kinds.push(kind === IN.CLOCK ? [kind, Number(v.getBigUint64(at + 8, true))] : [kind, v.getUint8(at + 8)]);
    }
    return new Uint8Array(0);
  };
  const ui = new Interface({ style: {} }, { frame }, new Painter());
  // A hidden page: the engine reports, no display frame runs.
  for (let n = 1; n <= 1000; n++) {
    ui.clock(n * 128, 48_000, true);
    ui.status(Uint8Array.of(n % 256, 0));
  }
  assert.equal(ui.records.len, 0, 'nothing piles up');
  ui.frame(16);
  assert.deepEqual(kinds, [[IN.CLOCK, 128_000], [IN.STATUS, 1000 % 256]]);
  kinds.length = 0;
  ui.frame(32);
  assert.deepEqual(kinds.filter(([kind]) => kind !== IN.WORK), [], 'each goes once');
});

test('pattern.A3: no note played is lost between two frames, however slow', (t) => {
  const raf = globalThis.requestAnimationFrame;
  globalThis.requestAnimationFrame = () => 1;
  t.after(() => (globalThis.requestAnimationFrame = raf));
  const told = [];
  const frame = (records) => {
    const v = new DataView(records.buffer, records.byteOffset, records.byteLength);
    for (let at = 0; at < records.byteLength; at += 8 + Math.ceil(v.getUint32(at + 4, true) / 4) * 4) {
      if (v.getUint16(at, true) === IN.STATUS) told.push(v.getUint8(at + 8 + 4));
    }
    return new Uint8Array(0);
  };
  const ui = new Interface({ style: {} }, { frame }, new Painter());
  // The engine's own report, which tells of notes, and one that does not.
  const heard = Buffer.from(readFileSync(new URL('../../../../tests/protocol/status.hex', import.meta.url), 'utf8').replace(/\s/g, ''), 'hex');
  const quiet = Buffer.from(heard).fill(0, 1436, 1438);
  // A slow frame: ten reports, the third and the sixth with a note.
  for (let n = 0; n < 10; n++) {
    const bytes = Uint8Array.from(n === 3 || n === 6 ? heard : quiet);
    bytes[4] = n;
    ui.status(bytes);
  }
  ui.frame(16);
  assert.deepEqual(told, [3, 6, 9], 'both, in order, and the latest');
  told.length = 0;
  ui.frame(32);
  assert.deepEqual(told, [], 'each goes once');
  // A hidden page draws no frame, and a take can be long.
  for (let n = 0; n < 1000; n++) ui.status(Uint8Array.from(heard));
  assert.ok(told.length > 900, `${told.length} handed on without a frame drawn`);
});

test('each frame tells the next what it cost the page, for the stats', (t) => {
  const raf = globalThis.requestAnimationFrame;
  globalThis.requestAnimationFrame = () => 1;
  t.after(() => (globalThis.requestAnimationFrame = raf));
  let clock = 0;
  t.mock.method(performance, 'now', () => clock);
  const work = [];
  const frame = (records) => {
    const v = new DataView(records.buffer, records.byteOffset, records.byteLength);
    for (let at = 0; at < records.byteLength; at += 8 + Math.ceil(v.getUint32(at + 4, true) / 4) * 4) {
      if (v.getUint16(at, true) === IN.WORK) work.push(v.getFloat32(at + 8, true));
    }
    clock += 2.5;
    return new Uint8Array(0);
  };
  const ui = new Interface({ style: {} }, { frame }, new Painter());
  ui.frame(16);
  assert.deepEqual(work, [], 'the first frame has none before it');
  ui.frame(32);
  ui.frame(48);
  assert.deepEqual(work, [2.5, 2.5]);
});

/** The interface on the real engine, wired as the page wires them, with
 * the song loaded. */
async function studio(t) {
  const ui = open();
  const context = new FakeAudioContext();
  await context.audioWorklet.addModule(worklet);
  const audio = new Audio(context, engine, new WebAssembly.Module(engine), () => ui.patch(), context.devices);
  await audio.boot();
  t.after(() => audio.close());
  let loading;
  ui.onload = (text) => (loading = audio.load(text));
  ui.onrecords = (bytes) => audio.edit(bytes);
  audio.onresync = () => ui.resync();
  // A status the interface could not read would end the read there, and
  // the transport keys after it would never reach the engine.
  audio.onstatus = (s, _, bytes) => {
    ui.clock(s.frames, audio.hello.sampleRate, s.playing);
    ui.status(bytes);
  };
  const render = async (blocks) => {
    for (let b = 0; b < blocks; b++) {
      context.render(1);
      await settle(1);
    }
  };

  ui.frame(0);
  let done = false;
  loading.then(() => (done = true));
  for (let blocks = 0; !done; blocks++) {
    assert.ok(blocks < 200, 'the load never finished');
    await render(1);
  }
  return { ui, audio, render };
}

test('play and stop from the interface start and stop the engine', async (t) => {
  const { ui, audio, render } = await studio(t);
  ui.transport(TRANSPORT.PLAY_PAUSE);
  assert.equal(ui.frame(16), true, 'play went to the engine');
  await render(400);
  assert.equal(audio.status.playing, true);
  assert.ok(Math.max(...audio.status.peak) > 0, 'it sounds');

  ui.transport(TRANSPORT.STOP);
  assert.equal(ui.frame(48), true, 'stop went to the engine');
  await render(40);
  assert.equal(audio.status.playing, false);
  ui.transport(TRANSPORT.PLAY_PAUSE);
  assert.equal(ui.frame(80), true);
  await render(100);
  assert.equal(audio.status.playing, true);
});

test('audio-host.stop-lands-under-backpressure: a press the saturated host dropped lands with the resync', async (t) => {
  const { ui, audio, render } = await studio(t);
  ui.module.settings('{"tape":0}');
  let time = 0;
  let resyncs = 0;
  audio.onresync = () => (resyncs++, ui.resync());
  const loud = () => Math.max(...audio.status.peak);
  // Fills the host's window with edits that keep the transport as it is,
  // then presses `input` in a frame that reads the latest status.
  const dropped = async (input) => {
    const keep = audio.status.playing ? records.play : records.stop;
    while (audio.edit(keep()));
    ui.frame(time);
    ui.transport(input);
    const pressed = audio.status.ticks;
    assert.equal(ui.frame(time), false, 'the host dropped the press');
    const before = resyncs;
    await render(80);
    assert.equal(resyncs, before + 1, 'the host asked for a resync');
    ui.frame((time += 16));
    await render(400);
    return pressed;
  };

  ui.transport(TRANSPORT.PLAY_PAUSE);
  ui.frame((time += 16));
  await render(400);
  assert.ok(audio.status.playing && loud() > 0, 'it plays');

  await dropped(TRANSPORT.STOP);
  assert.equal(audio.status.playing, false, 'Stop stops it');
  assert.equal(audio.status.ticks, 0, 'at the start');
  assert.equal(loud(), 0, 'its notes released');

  await dropped(TRANSPORT.PLAY_PAUSE);
  assert.ok(audio.status.playing && loud() > 0, 'Play plays');

  const pressed = await dropped(TRANSPORT.PLAY_PAUSE);
  assert.ok(pressed > 0);
  assert.equal(audio.status.playing, false, 'a pause stops it');
  assert.equal(audio.status.ticks, pressed, 'where it was pressed');
  assert.equal(loud(), 0);
});

test('audio-host.stop-lands-under-backpressure: a dropped Stop still runs the tape down, then stops', async (t) => {
  const { ui, audio, render } = await studio(t);
  let time = 0;
  audio.onresync = () => ui.resync();
  ui.transport(TRANSPORT.PLAY_PAUSE);
  ui.frame((time += 16));
  await render(400);
  while (audio.edit(records.play()));
  ui.frame(time);
  ui.transport(TRANSPORT.STOP);
  assert.equal(ui.frame(time), false, 'the host dropped the press');
  await render(80);
  ui.frame((time += 16));
  await render(20);
  assert.equal(audio.status.playing, true, 'the tape runs down');
  // Two beats are a second at the song's tempo.
  for (let i = 0; i < 80 && audio.status.playing; i++) {
    ui.frame((time += 16));
    await render(6);
  }
  assert.equal(audio.status.playing, false, 'then it stops');
  assert.equal(audio.status.ticks, 0, 'at the start');
  await render(400);
  assert.equal(Math.max(...audio.status.peak), 0, 'and is silent');
});

/** A WebGL2 context that logs its calls: constants are their names, and
 * every shader and program compiles. */
function fakeGl(log, own = {}) {
  return new Proxy(own, {
    get(_, name) {
      if (typeof name !== 'string') return undefined;
      if (name in own) return own[name];
      if (name === name.toUpperCase()) return name;
      if (name.endsWith('Parameter')) return () => true;
      return (...args) => {
        log.push([name, ...args]);
        return {};
      };
    },
  });
}

/** A texture record: a header and `w` by `h` pixels of `value`. */
function texture(id, x, y, w, h, whole, value) {
  const bytes = new Uint8Array(28 + w * h * 4).fill(value, 28);
  const v = new DataView(bytes.buffer);
  [id, x, y, w, h, whole ? 1 : 0, 1].forEach((n, i) => v.setUint32(i * 4, n, true));
  return [v, 0, bytes.length];
}

test('a texture the GPU context lost comes back with its patches', () => {
  const log = [];
  const canvas = new EventTarget();
  canvas.getContext = () => fakeGl(log);
  const painter = new GlPainter(canvas);
  let asked = 0;
  painter.onrestored = () => asked++;
  painter.setTexture(...texture(3, 0, 0, 4, 2, true, 1));
  painter.setTexture(...texture(3, 1, 1, 2, 1, false, 9));
  const lost = new Event('webglcontextlost', { cancelable: true });
  canvas.dispatchEvent(lost);
  assert.ok(lost.defaultPrevented, 'without it the context never returns');
  log.length = 0;
  canvas.dispatchEvent(new Event('webglcontextrestored'));
  const uploads = log.filter(([name]) => name === 'texImage2D');
  assert.equal(uploads.length, 1);
  const pixels = [...uploads[0].at(-1)].filter((_, i) => i % 4 === 0);
  assert.deepEqual(pixels, [1, 1, 1, 1, 1, 9, 9, 1]);
  assert.equal(asked, 1, 'a frame is asked for, to send the geometry');
  assert.ok(log.some(([name]) => name === 'linkProgram'), 'the program is made again');
});

test('a buffer smaller than the canvas still takes every point', () => {
  const log = [];
  // A 4000 by 3000 canvas the GPU gives 2000 by 1500 pixels, at 2 pixels a
  // point: the page is 2000 by 1500 points, a buffer pixel each.
  const canvas = Object.assign(new EventTarget(), { width: 4000, height: 3000 });
  canvas.getContext = () => fakeGl(log, { drawingBufferWidth: 2000, drawingBufferHeight: 1500 });
  const painter = new GlPainter(canvas);
  painter.setTexture(...texture(1, 0, 0, 1, 1, true, 255));
  const draws = new Uint8Array(32);
  const v = new DataView(draws.buffer);
  [10, 20, 110, 70].forEach((n, i) => v.setFloat32(4 + i * 4, n, true));
  [1, 0, 6].forEach((n, i) => v.setUint32(20 + i * 4, n, true));
  painter.draws = draws;
  log.length = 0;
  painter.paint(2);
  const calls = (name) => log.filter(([n]) => n === name).map(([, ...args]) => args);
  assert.deepEqual(calls('viewport'), [[0, 0, 2000, 1500]]);
  assert.deepEqual(calls('uniform2f').map(([, ...size]) => size), [[2000, 1500]]);
  assert.deepEqual(calls('scissor').at(-1), [10, 1500 - 70, 100, 50], 'the clip in buffer pixels');
});

test('the interface takes each later file as the site serves it, and no other', async (t) => {
  const ui = open();
  ui.base = new URL('https://example.test/confu_app.wasm');
  let cut = 1;
  t.mock.method(globalThis, 'fetch', async (url) => {
    const file = new Uint8Array(served(url.pathname.slice(1)));
    return { ok: true, arrayBuffer: async () => file.slice(url.pathname.endsWith('.ttf') ? cut : 0).buffer };
  });
  await ui.loadLater();
  assert.deepEqual(ui.missing, ['Saira-Label-latin-ext', 'MartianMono-500-latin-ext'], 'a broken font is refused');
  cut = 0;
  await ui.loadLater();
  assert.deepEqual(ui.missing, []);
});

test('a failed face or font can be fetched again on the open interface', async (t) => {
  let unavailable = ['pl1.json', 'Saira-Label-latin-ext.ttf'];
  let requested = [];
  t.mock.method(globalThis, 'fetch', async (url) => {
    const file = url.pathname.split('/').at(-1);
    requested.push(url.pathname);
    return { ok: !unavailable.includes(file), arrayBuffer: async () => new TextEncoder().encode(file).buffer };
  });
  const taken = new Map();
  const later = (name, bytes) => Boolean(taken.set(name, new TextDecoder().decode(bytes)));
  const ui = new Interface({}, { later, boardFailed: () => false }, new Painter());
  ui.base = new URL('https://example.test/confu_app.wasm');
  const errors = [];
  ui.onFacesError = (failed) => errors.push(failed);
  await ui.loadLater();
  assert.equal(requested.length, 8, 'six faces and two fonts');
  assert.equal(taken.get('MartianMono-500-latin-ext'), 'MartianMono-500-latin-ext.ttf');
  unavailable = ['Saira-Label-latin-ext.ttf'];
  requested = [];
  await ui.loadLater();
  assert.deepEqual(requested, ['/boards/pl1.json', '/fonts/Saira-Label-latin-ext.ttf']);
  assert.deepEqual(errors, [true, false], 'a font alone is no error');
});
