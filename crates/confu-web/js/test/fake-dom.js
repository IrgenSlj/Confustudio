// The few DOM parts the mirror uses (mirror.js): elements in a tree,
// attributes, focus and events that bubble.

class Element {
  constructor(doc, tag) {
    this.ownerDocument = doc;
    this.tagName = tag.toUpperCase();
    this.children = [];
    this.parentNode = null;
    this.attributes = new Map();
    this.dataset = {};
    this.style = {};
    this.listeners = new Map();
    this.tabIndex = -1;
    this.textContent = '';
  }

  get firstChild() {
    return this.children[0] ?? null;
  }

  get nextSibling() {
    const siblings = this.parentNode?.children ?? [];
    return siblings[siblings.indexOf(this) + 1] ?? null;
  }

  setAttribute(name, value) {
    this.attributes.set(name, String(value));
  }

  getAttribute(name) {
    return this.attributes.get(name) ?? null;
  }

  removeAttribute(name) {
    this.attributes.delete(name);
  }

  insertBefore(el, before) {
    el.remove();
    el.parentNode = this;
    const at = before ? this.children.indexOf(before) : -1;
    this.children.splice(at < 0 ? this.children.length : at, 0, el);
    this.ownerDocument.changes++;
    return el;
  }

  appendChild(el) {
    return this.insertBefore(el, null);
  }

  remove() {
    if (!this.parentNode) return;
    const siblings = this.parentNode.children;
    siblings.splice(siblings.indexOf(this), 1);
    // As in a browser: the focus goes with what held it, and no control
    // gets it.
    const doc = this.ownerDocument;
    if (this.contains(doc.activeElement)) doc.activeElement = doc.body;
    this.parentNode = null;
    this.ownerDocument.changes++;
  }

  contains(el) {
    for (let at = el; at; at = at.parentNode) if (at === this) return true;
    return false;
  }

  addEventListener(type, f) {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), f]);
  }

  /** Sends `e` here and up the tree; returns whether a listener kept it. */
  dispatch(type, e = {}) {
    let kept = false;
    const event = { type, target: this, preventDefault: () => (kept = true), timeStamp: 0, ...e };
    for (let at = this; at; at = at.parentNode) for (const f of at.listeners.get(type) ?? []) f(event);
    return kept;
  }

  focus() {
    const doc = this.ownerDocument;
    const was = doc.activeElement;
    if (was === this) return;
    doc.activeElement = this;
    was?.dispatch('focusout', { relatedTarget: this });
    this.dispatch('focusin', { relatedTarget: was });
  }

  click() {
    this.dispatch('click');
  }

  /** Every element under this one, in the order Tab walks them. */
  all() {
    return this.children.flatMap((el) => [el, ...el.all()]);
  }
}

export class Document {
  constructor() {
    this.changes = 0;
    this.activeElement = null;
    this.body = this.createElement('body');
  }

  createElement(tag) {
    return new Element(this, tag);
  }
}
