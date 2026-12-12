// What the browser host can do (F2) and how a page lives in a browser
// (F6): the first gesture that may start audio, and a playing set kept
// awake and on the device's media keys.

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
