/** A select that also steps through its options with a vertical drag (up for
 * the next one), like a stepped knob or a wheel, so a finger can scroll it without
 * opening the list. A click or tap still opens it. A drag lands once, on
 * release, as one `change` event; a mouse wheel steps it too (one notch, one
 * option) and lands once it rests. */
export function dragSelect(node: HTMLSelectElement) {
  /** Pixels of travel per option. */
  const STEP = 14;
  let drag: { pointer: number; y: number; start: number; moved: boolean; touch: boolean } | null = null;

  function down(event: PointerEvent) {
    if (event.button !== 0 || node.disabled || drag) return;
    const touch = event.pointerType === 'touch';
    // A mouse opens a select on press: hold that until we know it's a click.
    if (!touch) event.preventDefault();
    node.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, y: event.clientY, start: node.selectedIndex, moved: false, touch };
  }

  function move(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    const steps = Math.trunc((drag.y - event.clientY) / STEP);
    if (!drag.moved && !steps) return;
    drag.moved = true;
    step(drag.start, steps);
  }

  /** Selects the option `steps` stops from `start`. Disabled entries and
   * actions (`data-action`, e.g. "Save as preset…") are not stops. */
  function step(start: number, steps: number) {
    const open = Array.from(node.options).flatMap((option, i) => option.disabled || 'action' in option.dataset ? [] : [i]);
    const from = open.indexOf(start);
    const at = from < 0 ? (steps > 0 ? -1 : open.length) : from;
    node.selectedIndex = open[Math.max(0, Math.min(open.length - 1, at + steps))] ?? start;
  }

  /** Wheel: 40 px or one notch per option; the change lands 350 ms after the last. */
  let wheelFrom: number | null = null;
  let rest = 0;
  let settle: ReturnType<typeof setTimeout> | undefined;
  function wheel(event: WheelEvent) {
    if (node.disabled || drag || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    wheelFrom ??= node.selectedIndex;
    rest += -(event.deltaMode === WheelEvent.DOM_DELTA_LINE ? event.deltaY * 40 : event.deltaY);
    const steps = Math.trunc(rest / 40);
    if (steps) {
      rest -= steps * 40;
      step(node.selectedIndex, steps);
    }
    clearTimeout(settle);
    settle = setTimeout(() => {
      const start = wheelFrom;
      wheelFrom = null;
      rest = 0;
      if (start !== null && node.selectedIndex !== start) node.dispatchEvent(new Event('change', { bubbles: true }));
    }, 350);
  }

  function up(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    const { moved, start, touch } = drag;
    drag = null;
    if (moved) {
      if (node.selectedIndex !== start) node.dispatchEvent(new Event('change', { bubbles: true }));
    } else if (!touch) {
      node.focus();
      try { (node as HTMLSelectElement & { showPicker?: () => void }).showPicker?.(); } catch { /* not allowed here: focus only */ }
    }
  }

  function cancel(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    node.selectedIndex = drag.start;
    drag = null;
  }

  node.addEventListener('pointerdown', down);
  node.addEventListener('pointermove', move);
  node.addEventListener('pointerup', up);
  node.addEventListener('pointercancel', cancel);
  node.addEventListener('wheel', wheel, { passive: false });
  return {
    destroy() {
      clearTimeout(settle);
      node.removeEventListener('wheel', wheel);
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointermove', move);
      node.removeEventListener('pointerup', up);
      node.removeEventListener('pointercancel', cancel);
    },
  };
}
