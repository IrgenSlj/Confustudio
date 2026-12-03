/** A select that also steps through its options with a vertical drag (up for
 * the next one), like a stepped knob or a wheel, so a finger can scroll it without
 * opening the list. A click or tap still opens it. A drag lands once, on
 * release, as one `change` event. */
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
    // Disabled entries and actions (`data-action`, e.g. "Save as preset…") are not stops.
    const open = Array.from(node.options).flatMap((option, i) => option.disabled || 'action' in option.dataset ? [] : [i]);
    const from = Math.max(0, open.indexOf(drag.start));
    node.selectedIndex = open[Math.max(0, Math.min(open.length - 1, from + steps))] ?? drag.start;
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
  return {
    destroy() {
      node.removeEventListener('pointerdown', down);
      node.removeEventListener('pointermove', move);
      node.removeEventListener('pointerup', up);
      node.removeEventListener('pointercancel', cancel);
    },
  };
}
