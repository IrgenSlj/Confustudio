// What the browser host can do (F2) and how a page lives in a browser
// (F6): the first gesture that may start audio, a playing set kept awake
// and on the device's media keys, and jobs that take turns.

import { WORDS, fill } from './words.js';

/** Capability names, in the order of `confu_control::Capability`
 * (tests/protocol/capabilities.txt). Features ask for one by name. */
export const CAPABILITIES = [
  'output-select',
  'audio-input',
  'midi',
  'files',
  'share',
  'background-audio',
  'wake-lock',
  'media-keys',
];

/** What nothing runs without: the engine is built with WebAssembly SIMD and
 * plays in an audio worklet, and the interface draws with WebGL2. */
export const REQUIRED = ['WebAssembly SIMD', 'AudioWorklet', 'WebGL2'];

/** A module whose one function returns a v128 constant: it validates only
 * where WebAssembly SIMD does. */
const SIMD_PROBE = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, // magic, version 1
  0x01, 0x05, 0x01, 0x60, 0x00, 0x01, 0x7b, // types: () -> v128
  0x03, 0x02, 0x01, 0x00, // function 0 has type 0
  0x0a, 0x16, 0x01, 0x14, 0x00, 0xfd, 0x0c, // code: no locals, v128.const
  ...new Array(16).fill(0), 0x0b, // sixteen zero bytes, end
]);

/** One plain sentence for a browser that lacks a requirement, else ''.
 * SIMD sets the oldest that work: those from 2023 on. */
export function unsupported(scope = globalThis) {
  const has = {
    'WebAssembly SIMD': (() => {
      try {
        return scope.WebAssembly?.validate(SIMD_PROBE) === true;
      } catch {
        return false;
      }
    })(),
    'AudioWorklet': typeof scope.AudioWorkletNode === 'function',
    'WebGL2': typeof scope.WebGL2RenderingContext === 'function',
  };
  const lacks = REQUIRED.filter((name) => !has[name]);
  if (!lacks.length) return '';
  const names = lacks.length > 1 ? fill(WORDS.AND, lacks.slice(0, -1).join(', '), lacks.at(-1)) : lacks[0];
  return fill(WORDS.TOO_OLD, names);
}

/** The capabilities this browser has, as names. Each comes from the API
 * that serves it, never from the browser's name. */
export function capabilities(scope = globalThis) {
  const nav = scope.navigator ?? {};
  const has = {
    // On the context only: a media element's route bypasses the context's
    // output clock (B6).
    'output-select': typeof scope.AudioContext?.prototype?.setSinkId === 'function',
    'audio-input': typeof nav.mediaDevices?.getUserMedia === 'function',
    'midi': typeof nav.requestMIDIAccess === 'function',
    // A library folder, and saving over the file that was opened.
    'files': typeof scope.showDirectoryPicker === 'function' && typeof scope.showSaveFilePicker === 'function',
    'share': typeof nav.share === 'function' && shareable(nav, scope),
    // A hidden or locked page is throttled or stopped (F6).
    'background-audio': false,
    'wake-lock': typeof nav.wakeLock?.request === 'function',
    'media-keys': typeof nav.mediaSession?.setActionHandler === 'function',
  };
  return CAPABILITIES.filter((name) => has[name]);
}

/** Whether a rendered file may go to the share sheet, not just a link. */
function shareable(nav, scope) {
  if (typeof nav.canShare !== 'function' || typeof scope.File !== 'function') return false;
  try {
    return nav.canShare({ files: [new scope.File([], 'song.wav', { type: 'audio/wav' })] });
  } catch {
    return false;
  }
}

/** Whether `event` lets the page start audio: the HTML standard's
 * activation-triggering input events. A touch grants it as the finger
 * lifts, not as it lands. */
export function activates(event) {
  switch (event.type) {
    case 'keydown':
      return event.key !== 'Escape';
    case 'mousedown':
    case 'touchend':
      return true;
    case 'pointerdown':
      return event.pointerType === 'mouse';
    case 'pointerup':
      return event.pointerType !== 'mouse';
    default:
      return false;
  }
}

const GESTURES = ['keydown', 'mousedown', 'pointerdown', 'pointerup', 'touchend'];

/** Calls `then(event)` on every gesture that may start audio, until the
 * returned function is called. Autoplay waits for the first one. */
export function onGesture(target, then) {
  const listener = (event) => event.isTrusted !== false && activates(event) && then(event);
  for (const type of GESTURES) target.addEventListener(type, listener, { capture: true });
  return () => {
    for (const type of GESTURES) target.removeEventListener(type, listener, { capture: true });
  };
}

const HOLDS = ['Meta', 'Shift', 'Alt', 'Control'];

/** Gives every press of a key its end. A Mac tells of no key let go while Cmd
 * is down, so as Cmd is let go, those still down are told to be too: a note
 * ends, and nobody who listens takes a hand for busy. */
export function everyKeyUp(page = globalThis) {
  const down = new Map();
  page.addEventListener('keydown', ({ code, key }) => HOLDS.includes(key) || down.set(code, key), true);
  page.addEventListener('keyup', (e) => {
    down.delete(e.code);
    if (e.key !== 'Meta') return;
    const { shiftKey, altKey, ctrlKey } = e;
    for (const [code, key] of down) {
      down.delete(code);
      e.target.dispatchEvent(new KeyboardEvent('keyup', { code, key, shiftKey, altKey, ctrlKey, bubbles: true }));
    }
  }, true);
  page.addEventListener('blur', () => down.clear());
}

/** Runs `act`, which asks for something a browser gives only in a gesture: a
 * file window, a share sheet, full screen. A key acts as the finger lands, so
 * for a touch it waits until that lifts; one the system takes away asks for
 * nothing. */
export function onLift(act, page = globalThis.document, event = globalThis.event) {
  if (event?.type !== 'pointerdown' || activates(event)) return act();
  const [lift, lost] = event.pointerType === 'touch' && 'ontouchend' in page ? ['touchend', 'touchcancel'] : ['pointerup', 'pointercancel'];
  const over = (e) => {
    page.removeEventListener(lift, over, true);
    page.removeEventListener(lost, over, true);
    if (e.type === lift) act();
  };
  page.addEventListener(lift, over, true);
  page.addEventListener(lost, over, true);
}

/**
 * Keeps a playing set alive (F6): while it plays, the screen stays on and
 * the device's media keys and lock screen play and stop it.
 *
 * The page reports the transport with `playing(on)`; `onplay` and `onstop`
 * are the media keys asking the page to start or stop.
 */
export class Life {
  constructor({ navigator = globalThis.navigator, document = globalThis.document, onplay, onstop } = {}) {
    this.navigator = navigator;
    this.document = document;
    this.on = false;
    this.lock = undefined;
    this.asking = false;
    const session = navigator?.mediaSession;
    if (typeof session?.setActionHandler === 'function') {
      this.session = session;
      // A browser throws for an action it does not know.
      for (const [action, handler] of [['play', onplay], ['pause', onstop], ['stop', onstop]]) {
        try {
          session.setActionHandler(action, handler ? () => handler() : null);
        } catch {}
      }
    }
    // The system lets a wake lock go when the page hides; it is asked for
    // again when the page comes back.
    this.shown = () => this.document?.visibilityState === 'visible' && this.awake();
    this.document?.addEventListener?.('visibilitychange', this.shown);
  }

  /** The transport started or stopped. */
  playing(on) {
    if (on === this.on) return;
    this.on = on;
    if (this.session) this.session.playbackState = on ? 'playing' : 'paused';
    if (on) this.awake();
    else this.sleep();
  }

  async awake() {
    if (!this.on || this.lock || this.asking || typeof this.navigator?.wakeLock?.request !== 'function') return;
    if (this.document && this.document.visibilityState !== 'visible') return;
    this.asking = true;
    let lock;
    try {
      lock = await this.navigator.wakeLock.request('screen');
    } catch {
      // Refused (battery saver, a hidden page): the screen may sleep.
      return;
    } finally {
      this.asking = false;
    }
    if (!this.on) {
      lock.release();
      return;
    }
    this.lock = lock;
    lock.addEventListener?.('release', () => {
      if (this.lock === lock) this.lock = undefined;
    });
  }

  sleep() {
    const lock = this.lock;
    this.lock = undefined;
    lock?.release();
  }

  close() {
    this.playing(false);
    this.document?.removeEventListener?.('visibilitychange', this.shown);
    for (const action of ['play', 'pause', 'stop']) {
      try {
        this.session?.setActionHandler(action, null);
      } catch {}
    }
  }
}

/** Runs the jobs it is given one at a time, each after those before it, also
 * where one failed; a call answers as its job does. */
export function inTurn() {
  let last = Promise.resolve();
  return (job) => (last = last.then(job, job));
}
