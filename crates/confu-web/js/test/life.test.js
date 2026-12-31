// What the browser host can do (F2) and how its page lives in a browser
// (F6), over stand-ins for the browser's objects.

import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { CAPABILITIES, Life, REQUIRED, activates, capabilities, everyKeyUp, inTurn, onGesture, onLift, unsupported } from '../life.js';
import { settle } from './fake-audio.js';

const repo = new URL('../../../../', import.meta.url);

/** A browser with every API the capabilities look for. */
function browser() {
  const fn = () => {};
  return {
    AudioContext: class { setSinkId() {} },
    HTMLMediaElement: class {},
    File,
    showDirectoryPicker: fn,
    showSaveFilePicker: fn,
    navigator: {
      mediaDevices: { getUserMedia: fn },
      requestMIDIAccess: fn,
      share: fn,
      canShare: ({ files }) => files.every((f) => f instanceof File),
      wakeLock: { request: fn },
      mediaSession: { setActionHandler: fn },
    },
  };
}

test('pattern.F2: the names match the engine side in order', () => {
  const fixture = readFileSync(new URL('tests/protocol/capabilities.txt', repo), 'utf8').trim().split('\n');
  assert.deepEqual(CAPABILITIES, fixture);
});

test('pattern.F2: each capability comes from the API that serves it', () => {
  const all = browser();
  assert.deepEqual(capabilities(all), CAPABILITIES.filter((c) => c !== 'background-audio'));
  assert.deepEqual(capabilities({}), []);
  const without = (change) => {
    const b = browser();
    change(b);
    return CAPABILITIES.filter((c) => c !== 'background-audio' && !capabilities(b).includes(c));
  };
  assert.deepEqual(without((b) => delete b.navigator.requestMIDIAccess), ['midi']);
  assert.deepEqual(without((b) => delete b.navigator.wakeLock), ['wake-lock']);
  assert.deepEqual(without((b) => delete b.navigator.mediaSession), ['media-keys']);
  assert.deepEqual(without((b) => delete b.navigator.mediaDevices), ['audio-input']);
  assert.deepEqual(without((b) => delete b.showDirectoryPicker), ['files']);
  assert.deepEqual(without((b) => delete b.showSaveFilePicker), ['files']);
  // A share sheet that takes only links cannot take a render.
  assert.deepEqual(without((b) => (b.navigator.canShare = () => false)), ['share']);
  assert.deepEqual(without((b) => delete b.navigator.canShare), ['share']);
  assert.deepEqual(without((b) => (b.navigator.canShare = () => { throw new TypeError(); })), ['share']);
  // The output is chosen on the context; a media element's does not count.
  assert.deepEqual(without((b) => (b.AudioContext = class {})), ['output-select']);
  assert.deepEqual(without((b) => {
    b.AudioContext = class {};
    b.HTMLMediaElement = class { setSinkId() {} };
  }), ['output-select']);
});

test('pattern.F6: a touch may start audio as the finger lifts, a mouse as it presses', () => {
  const yes = [
    { type: 'keydown', key: 'a' },
    { type: 'mousedown' },
    { type: 'pointerdown', pointerType: 'mouse' },
    { type: 'pointerup', pointerType: 'touch' },
    { type: 'pointerup', pointerType: 'pen' },
    { type: 'touchend' },
  ];
  const no = [
    { type: 'keydown', key: 'Escape' },
    { type: 'pointerdown', pointerType: 'touch' },
    { type: 'pointerup', pointerType: 'mouse' },
    { type: 'pointermove', pointerType: 'mouse' },
    { type: 'click' },
  ];
  for (const event of yes) assert.equal(activates(event), true, JSON.stringify(event));
  for (const event of no) assert.equal(activates(event), false, JSON.stringify(event));
});

test('pattern.F6: autoplay waits for a gesture, and an event a script made is none', () => {
  const listeners = new Map();
  const page = {
    addEventListener: (type, listener) => listeners.set(type, listener),
    removeEventListener: (type, listener) => listeners.get(type) === listener && listeners.delete(type),
  };
  const seen = [];
  const stop = onGesture(page, (e) => seen.push(e.type));
  const fire = (event) => listeners.get(event.type)?.({ isTrusted: true, ...event });
  fire({ type: 'pointerdown', pointerType: 'touch' });
  assert.deepEqual(seen, []);
  fire({ type: 'pointerup', pointerType: 'touch' });
  fire({ type: 'keydown', key: 'a', isTrusted: false });
  fire({ type: 'keydown', key: 'a' });
  assert.deepEqual(seen, ['pointerup', 'keydown']);
  stop();
  assert.equal(listeners.size, 0);
});

test('pattern.F6: what needs a gesture waits for a finger to lift, and for nothing else', () => {
  const page = Object.assign(new EventTarget(), { ontouchend: null });
  const mouseOnly = new EventTarget();
  let ran = 0;
  const act = () => ran++;
  const fire = (on, type) => on.dispatchEvent(new Event(type));
  for (const event of [undefined, { type: 'click' }, { type: 'keydown', key: 'Enter' }, { type: 'pointerdown', pointerType: 'mouse' }, { type: 'pointerup', pointerType: 'touch' }]) {
    ran = 0;
    onLift(act, page, event);
    assert.equal(ran, 1, JSON.stringify(event));
  }
  for (const [on, pointerType, lift, lost] of [[page, 'touch', 'touchend', 'touchcancel'], [page, 'pen', 'pointerup', 'pointercancel'], [mouseOnly, 'touch', 'pointerup', 'pointercancel']]) {
    ran = 0;
    onLift(act, on, { type: 'pointerdown', pointerType });
    assert.equal(ran, 0, 'not as it lands');
    fire(on, lift);
    fire(on, lift);
    assert.equal(ran, 1, `once, at ${lift}`);
    onLift(act, on, { type: 'pointerdown', pointerType });
    fire(on, lost);
    fire(on, lift);
    assert.equal(ran, 1, 'a finger taken away asks for nothing');
  }
});

/** A wake lock the test can take back, as the system does when the page
 * hides. */
function wakeLocks() {
  const held = [];
  return {
    held,
    request: async (type) => {
      assert.equal(type, 'screen');
      const lock = new EventTarget();
      lock.released = false;
      lock.release = async () => {
        if (lock.released) return;
        lock.released = true;
        held.splice(held.indexOf(lock), 1);
        lock.dispatchEvent(new Event('release'));
      };
      held.push(lock);
      return lock;
    },
  };
}

function page() {
  const document = new EventTarget();
  document.visibilityState = 'visible';
  const handlers = {};
  const mediaSession = {
    playbackState: 'none',
    setActionHandler(action, handler) {
      if (action === 'stop' && handler && this.noStop) throw new TypeError('not supported');
      handlers[action] = handler;
    },
  };
  const wakeLock = wakeLocks();
  return { document, navigator: { wakeLock, mediaSession }, handlers, held: wakeLock.held };
}

test('pattern.F6: a playing set keeps the screen on, again after the page hides', async () => {
  const p = page();
  const life = new Life(p);
  life.playing(true);
  await settle();
  assert.equal(p.held.length, 1);
  // Hidden: the system takes the lock back.
  p.document.visibilityState = 'hidden';
  await p.held[0].release();
  p.document.dispatchEvent(new Event('visibilitychange'));
  await settle();
  assert.equal(p.held.length, 0);
  p.document.visibilityState = 'visible';
  p.document.dispatchEvent(new Event('visibilitychange'));
  await settle();
  assert.equal(p.held.length, 1);
  life.playing(false);
  await settle();
  assert.equal(p.held.length, 0);
  // Stopped: coming back holds nothing.
  p.document.dispatchEvent(new Event('visibilitychange'));
  await settle();
  assert.equal(p.held.length, 0);
  life.close();
});

test('pattern.F6: a stop while the lock is being granted lets it go', async () => {
  const p = page();
  const life = new Life(p);
  life.playing(true);
  life.playing(false);
  await settle();
  assert.equal(p.held.length, 0);
  // A refusal leaves the set playing without a lock, and the next start asks again.
  p.navigator.wakeLock.request = async () => {
    throw new DOMException('battery saver', 'NotAllowedError');
  };
  life.playing(true);
  await settle();
  assert.equal(life.lock, undefined);
  life.close();
});

test('pattern.F6: the media keys play and stop through the page', async () => {
  const p = page();
  p.navigator.mediaSession.noStop = true;
  const asked = [];
  const life = new Life({ ...p, onplay: () => asked.push('play'), onstop: () => asked.push('stop') });
  assert.equal(p.handlers.stop, undefined, 'a browser that refuses an action keeps the others');
  p.handlers.play();
  p.handlers.pause();
  assert.deepEqual(asked, ['play', 'stop']);
  life.playing(true);
  assert.equal(p.navigator.mediaSession.playbackState, 'playing');
  life.playing(false);
  assert.equal(p.navigator.mediaSession.playbackState, 'paused');
  life.close();
  assert.equal(p.handlers.play, null);
  assert.equal(p.handlers.pause, null);
});

test('pattern.F6: a browser without a wake lock or media keys still plays', () => {
  const document = new EventTarget();
  document.visibilityState = 'visible';
  const life = new Life({ navigator: {}, document });
  life.playing(true);
  life.playing(false);
  life.close();
});

test('audio-host.unsupported-browser-says-why: a browser that lacks a requirement gets one plain sentence', () => {
  const able = { WebAssembly, AudioWorkletNode: class {}, WebGL2RenderingContext: class {} };
  assert.equal(unsupported(able), '', 'this runtime validates the SIMD probe');
  const noSimd = { ...able, WebAssembly: { validate: () => false } };
  assert.equal(unsupported(noSimd),
    'This browser lacks WebAssembly SIMD; the studio needs a browser from 2023 or later.');
  const broken = { ...able, WebAssembly: { validate() { throw new Error('at line 1'); } } };
  assert.match(unsupported(broken), /^This browser lacks WebAssembly SIMD;/);
  assert.equal(unsupported({ WebAssembly }),
    'This browser lacks AudioWorklet and WebGL2; the studio needs a browser from 2023 or later.');
  assert.equal(unsupported({}), `This browser lacks ${REQUIRED[0]}, ${REQUIRED[1]} and ${REQUIRED[2]}; `
    + 'the studio needs a browser from 2023 or later.');
  // The page says it, aloud too, before it starts either module.
  const page = readFileSync(new URL('crates/confu-web/js/index.html', repo), 'utf8');
  const said = page.indexOf('if (unable) tell(unable);');
  assert.ok(said > 0 && said < page.indexOf('Interface.start(') && said < page.indexOf('Audio.start('));
});

test('project.sampler: a file that comes while another loads waits for its turn', async () => {
  const turn = inTurn();
  const heard = [];
  let done;
  const slow = turn(() => new Promise((resolve) => { done = resolve; }).then(() => { heard.push('take'); return true; }));
  const broken = turn(async () => { heard.push('broken'); throw new Error('no WAV'); });
  const recording = turn(async () => { heard.push('recording'); return 'kept'; });
  await settle();
  assert.deepEqual(heard, []);
  done();
  assert.equal(await slow, true);
  await assert.rejects(broken, /no WAV/);
  assert.equal(await recording, 'kept');
  assert.deepEqual(heard, ['take', 'broken', 'recording']);
});

/** A page with one key pressed after another; what a listener on it hears. */
function keyed(t) {
  const was = globalThis.KeyboardEvent;
  globalThis.KeyboardEvent = class extends Event {
    constructor(type, { code = '', key = '', shiftKey = false } = {}) {
      super(type);
      Object.assign(this, { code, key, shiftKey });
    }
  };
  t.after(() => (globalThis.KeyboardEvent = was));
  const page = new EventTarget();
  everyKeyUp(page);
  const heard = [];
  for (const type of ['keydown', 'keyup']) page.addEventListener(type, (e) => heard.push(`${type === 'keyup' ? '-' : '+'}${e.code}${e.shiftKey ? '^' : ''}`));
  const tell = (said) => {
    for (const [, up, code, shiftKey] of said.matchAll(/([+-])(\w+)(\^?)/g)) {
      const key = code.replace(/(Left|Right)$/, '').replace(/^Key/, '');
      page.dispatchEvent(new KeyboardEvent(up === '-' ? 'keyup' : 'keydown', { code, key, shiftKey: !!shiftKey }));
    }
    return heard.splice(0).join(' ');
  };
  return { page, tell };
}

test('every press of a key ends, also one a Mac let go under Cmd', (t) => {
  const { page, tell } = keyed(t);
  assert.equal(tell('+KeyA -KeyA'), '+KeyA -KeyA', 'a key alone is told once');
  assert.equal(tell('+MetaLeft +KeyZ -MetaLeft'), '+MetaLeft +KeyZ -KeyZ -MetaLeft', 'undo');
  assert.equal(tell('+KeyC +MetaLeft -MetaLeft'), '+KeyC +MetaLeft -KeyC -MetaLeft', 'a note, then Cmd');
  assert.equal(tell('+MetaLeft +ShiftLeft^ +KeyZ^ -MetaLeft^ -ShiftLeft'),
    '+MetaLeft +ShiftLeft^ +KeyZ^ -KeyZ^ -MetaLeft^ -ShiftLeft', 'Shift tells its own end');
  assert.equal(tell('+MetaLeft +MetaRight +KeyZ -MetaLeft -MetaRight'), '+MetaLeft +MetaRight +KeyZ -KeyZ -MetaLeft -MetaRight', 'told once');
  tell('+KeyC');
  page.dispatchEvent(new Event('blur'));
  assert.equal(tell('+MetaLeft -MetaLeft'), '+MetaLeft -MetaLeft', 'whoever leaves the window has let go of all');
});
