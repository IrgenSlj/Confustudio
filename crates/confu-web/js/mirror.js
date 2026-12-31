// The web mirror (D6): one hidden element per control the interface
// draws, laid over the canvas where it shows, for a screen reader and the
// Tab key. The interface sends what changed each frame (`mirror.rs`); the
// elements act back on its controls by number.
//
// The mirror takes no pointer until the screen reader is switched on, in
// Settings or by a "Screen reader" button only a screen reader finds: then
// its touch reaches the elements, and through them the controls. A finger
// or a mouse on an element plays the canvas under it (`ui.js`), so both
// ways work with it on. Keys on a
// mirrored control go to the interface as the canvas's do, except Tab,
// which the browser walks through the elements in the tree's order and
// out of the page after the last. Focus follows both ways.

import { WORDS } from './words.js';

/** Record kinds, app to page. */
export const MIRROR = { NODE: 13, GONE: 14, FOCUS: 15 };
/** What a node is (`mirror::kind`). */
export const KIND = { GROUP: 0, BUTTON: 1, CHECK: 2, RADIO: 3, TAB: 4, TABS: 5, RANGE: 6, METER: 7, FIELD: 8, TEXT: 9, STATUS: 10, DIALOG: 11, REGION: 12, FIGURE: 13 };
/** Its flags (`mirror::flag`). */
export const FLAG = { FOCUSABLE: 1, DISABLED: 2, TOGGLES: 4, ON: 8, SELECTED: 16 };
/** What the page asks of a node (`mirror::act`). */
export const ACT = { CLICK: 0, FOCUS: 1, SET: 2, UP: 3, DOWN: 4 };

/** Milliseconds the live region gathers what is said before it speaks. */
export const GATHER_MS = 150;

/** The element and role each kind is shown as. */
const SHAPE = {
  [KIND.GROUP]: ['div', 'group'],
  [KIND.DIALOG]: ['div', 'dialog'],
  [KIND.REGION]: ['div', 'region'],
  [KIND.FIGURE]: ['figure'],
  [KIND.BUTTON]: ['button'],
  [KIND.CHECK]: ['button', 'checkbox'],
  [KIND.RADIO]: ['button', 'radio'],
  [KIND.TAB]: ['button', 'tab'],
  [KIND.TABS]: ['div', 'tablist'],
  [KIND.RANGE]: ['input'],
  [KIND.METER]: ['div', 'meter'],
  [KIND.FIELD]: ['input'],
  [KIND.TEXT]: ['div'],
};

/** Reads a node record at `at`. */
export function readNode(v, at) {
  const u = (i) => v.getUint32(at + i, true);
  const node = {
    id: u(0), parent: u(4), after: u(8), kind: u(12), flags: u(16),
    rect: [0, 1, 2, 3].map((i) => v.getFloat32(at + 20 + 4 * i, true)),
    range: [0, 1, 2, 3].map((i) => v.getFloat64(at + 36 + 8 * i, true)),
  };
  let i = 68;
  const text = () => {
    const n = u(i);
    const s = new TextDecoder().decode(new Uint8Array(v.buffer, v.byteOffset + at + i + 4, n));
    i += 4 + n;
    return s;
  };
  [node.name, node.value, node.tip] = [text(), text(), text()];
  return node;
}

/** The page's one live region (D6): it gathers what is said for a moment,
 * joins it, and speaks a deliberate repeat too. */
export class Speech {
  constructor(region, { setTimeout: later = globalThis.setTimeout } = {}) {
    this.region = region;
    // Called bare: the page's own refuses another `this`.
    this.later = (f, ms) => later(f, ms);
    this.queue = [];
    this.timer = 0;
    this.last = '';
  }

  say(text) {
    if (!text) return;
    this.queue.push(text);
    this.timer ||= this.later(() => this.flush(), GATHER_MS);
  }

  flush() {
    this.timer = 0;
    let text = this.queue.join(' ');
    this.queue = [];
    // The same words again change the region all the same.
    if (text === this.last) text += ' ';
    this.last = text;
    this.region.textContent = text;
  }
}

/** The elements, kept in step with the interface's tree. */
export class Mirror {
  /** `root` lies over the canvas; `act(id, action, value)` reaches the
   * interface; `speech` speaks the status line. */
  constructor(root, { act, speech, canvas, onreader }) {
    this.root = root;
    this.act = act;
    this.speech = speech;
    this.canvas = canvas;
    this.doc = root.ownerDocument;
    this.nodes = new Map();
    this.focus = 0;
    this.reading = false;
    // While a pointer on an element plays the canvas, and its click comes.
    this.pressed = false;
    this.ended = 0;
    // Out of Tab's walk, so only a screen reader finds it.
    const button = (this.switch = this.doc.createElement('button'));
    button.type = 'button';
    button.tabIndex = -1;
    button.textContent = WORDS.READER;
    button.style.cssText = 'position:absolute;left:0;top:0;width:1px;height:1px;margin:0;padding:0;opacity:0;pointer-events:auto';
    button.setAttribute('aria-pressed', 'false');
    button.addEventListener('click', () => onreader?.(!this.reading));
    root.parentNode?.insertBefore(button, root);
    // Focus moved by the interface, not by the person.
    this.moving = false;
    root.addEventListener('focusin', (e) => {
      const id = Number(e.target.dataset?.id);
      if (id && !this.moving) this.act(id, ACT.FOCUS, 0);
    });
  }

  /** A pointer goes down on an element, or is over: the canvas has the
   * press, so the click and the value the browser makes of it, which come
   * right after its end, do not count. */
  press(down) {
    clearTimeout(this.ended);
    if (down) this.pressed = true;
    else this.ended = setTimeout(() => (this.pressed = false), 0);
  }

  /** Whether a screen reader's touch reaches the elements. */
  reader(on) {
    this.reading = on;
    this.switch.setAttribute('aria-pressed', String(on));
    for (const { el, n } of this.nodes.values()) if (el) this.dress(el, n);
  }

  /** Applies one record of the frame. The page drops its focus with an
   * element that goes or moves: the interface's own focus takes the keys
   * then, or the canvas. */
  record(kind, v, at, size) {
    const held = this.root.contains(this.doc.activeElement);
    this.apply(kind, v, at, size);
    if (held && !this.root.contains(this.doc.activeElement) && this.doc.activeElement !== this.canvas) this.give(this.nodes.get(this.focus)?.el);
  }

  apply(kind, v, at, size) {
    if (kind === MIRROR.NODE) this.node(readNode(v, at));
    else if (kind === MIRROR.GONE) {
      for (let i = 0; i < size; i += 4) this.gone(v.getUint32(at + i, true));
    } else if (kind === MIRROR.FOCUS) this.focused(v.getUint32(at, true));
  }

  node(n) {
    if (n.kind === KIND.STATUS) {
      this.speech?.say(n.value);
      this.nodes.set(n.id, { n });
      return;
    }
    let kept = this.nodes.get(n.id);
    if (kept?.n.kind !== n.kind) {
      const el = this.make(n);
      // What it held stays where it is, in the new element.
      while (kept?.el?.firstChild) el.appendChild(kept.el.firstChild);
      kept?.el?.remove();
      kept = { el };
      this.nodes.set(n.id, kept);
    }
    const was = kept.n;
    kept.n = n;
    this.dress(kept.el, n);
    if (!was || was.parent !== n.parent || was.after !== n.after) this.place(kept.el, n);
  }

  make(n) {
    const [tag, role] = SHAPE[n.kind] ?? ['div'];
    const el = this.doc.createElement(tag);
    el.dataset.id = String(n.id);
    if (role) el.setAttribute('role', role);
    if (tag === 'button') {
      el.type = 'button';
      el.addEventListener('click', () => this.pressed || this.act(n.id, ACT.CLICK, 0));
    }
    if (n.kind === KIND.RANGE) {
      el.type = 'range';
      el.addEventListener('input', () => this.pressed || this.act(n.id, ACT.SET, Number(el.value)));
    }
    return el;
  }

  /** Sets what the element says and where it lies. */
  dress(el, n) {
    const [x, y, w, h] = n.rect;
    const group = n.kind === KIND.GROUP || n.kind === KIND.TABS || n.kind === KIND.DIALOG || n.kind === KIND.REGION || n.kind === KIND.FIGURE;
    // A group holds its controls without boxing them: they lie where
    // they show, over the canvas.
    // Switched on, a touch on a control reaches its element; the space
    // between still reaches the canvas.
    const touch = this.reading ? 'auto' : 'none';
    el.style.cssText = group ? 'position:static;margin:0' : `position:absolute;left:${x}px;top:${y}px;width:${w}px;height:${h}px;margin:0;padding:0;pointer-events:${touch}`;
    const set = (name, value) => (value === undefined ? el.removeAttribute(name) : el.setAttribute(name, value));
    const flag = (f) => (n.flags & f) !== 0;
    set('aria-label', n.name || undefined);
    set('aria-description', n.tip || undefined);
    set('aria-disabled', flag(FLAG.DISABLED) ? 'true' : undefined);
    const on = flag(FLAG.TOGGLES) ? String(flag(FLAG.ON)) : undefined;
    set('aria-pressed', n.kind === KIND.BUTTON ? on : undefined);
    set('aria-checked', n.kind === KIND.CHECK || n.kind === KIND.RADIO ? on ?? String(flag(FLAG.SELECTED)) : undefined);
    set('aria-selected', n.kind === KIND.TAB ? String(flag(FLAG.SELECTED)) : undefined);
    el.tabIndex = flag(FLAG.FOCUSABLE) ? 0 : -1;
    const [value, min, max, step] = n.range;
    if (n.kind === KIND.RANGE) {
      el.min = String(Number.isNaN(min) ? 0 : min);
      el.max = String(Number.isNaN(max) ? Math.max(1, value) : max);
      el.step = Number.isNaN(step) ? 'any' : String(step);
      el.value = String(Number.isNaN(value) ? 0 : value);
      set('aria-valuetext', n.value || undefined);
    } else if (n.kind === KIND.METER) {
      set('aria-valuenow', Number.isNaN(value) ? undefined : String(value));
      set('aria-valuemin', Number.isNaN(min) ? undefined : String(min));
      set('aria-valuemax', Number.isNaN(max) ? undefined : String(max));
      set('aria-valuetext', n.value || undefined);
    } else if (n.kind === KIND.FIELD) {
      el.value = n.value;
    } else if (n.kind === KIND.TEXT) {
      el.textContent = n.name && n.value ? `${n.name}: ${n.value}` : n.name || n.value;
      set('aria-label', undefined);
    }
  }

  /** Puts the element under its parent, after its sibling. */
  place(el, n) {
    const parent = n.parent ? this.nodes.get(n.parent)?.el : this.root;
    if (!parent) return;
    const before = n.after ? this.nodes.get(n.after)?.el?.nextSibling ?? null : parent.firstChild;
    if (before !== el) parent.insertBefore(el, before);
  }

  gone(id) {
    this.nodes.get(id)?.el?.remove();
    this.nodes.delete(id);
  }

  /** The interface moved its focus to `id`: the page's follows while the
   * page has the keyboard. */
  focused(id) {
    this.focus = id;
    const active = this.doc.activeElement;
    if (active !== this.canvas && !this.root.contains(active)) return;
    this.give(this.nodes.get(id)?.el);
  }

  /** Gives the page's focus to `el`, or without one to the canvas. */
  give(el = this.canvas) {
    if (el === this.doc.activeElement) return;
    this.moving = true;
    el.focus({ preventScroll: true });
    this.moving = false;
  }
}
