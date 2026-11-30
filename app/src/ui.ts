// Small DOM helpers and the generic param control.

import { format, fromNormalized, type Param, toNormalized } from './params';

export function el<K extends keyof HTMLElementTagNameMap>(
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

export /** A slider (or toggle) for one param, bound to `get`/`set`. */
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
