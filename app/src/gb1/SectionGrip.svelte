<script lang="ts">
  /**
   * The small drag handle on an instrument panel section, like a pedal's
   * grip. Drag it up or down past the other sections of the same list
   * (`[data-order-list]` holding `[data-order-slot]`s), or press Alt and an
   * arrow key; the panel saves the order.
   */
  let { name, index, count, onMove }: {
    name: string;
    index: number;
    count: number;
    onMove: (from: number, to: number) => void;
  } = $props();

  let drag: { pointer: number; to: number } | null = null;
  let marked: HTMLElement | null = null;

  function slots(node: HTMLElement) {
    return Array.from(node.closest('[data-order-list]')?.querySelectorAll<HTMLElement>(':scope > [data-order-slot]') ?? []);
  }

  function mark(target: HTMLElement | null) {
    if (marked === target) return;
    marked?.removeAttribute('data-order-drop');
    marked = target;
    marked?.setAttribute('data-order-drop', '');
  }

  function move(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    const list = slots(event.currentTarget as HTMLElement);
    const at = list.findIndex((slot) => event.clientY < slot.getBoundingClientRect().bottom);
    drag.to = at < 0 ? list.length - 1 : at;
    mark(drag.to === index ? null : list[drag.to] ?? null);
  }

  function end(event: PointerEvent, commit: boolean) {
    if (drag?.pointer !== event.pointerId) return;
    const to = drag.to;
    drag = null;
    mark(null);
    if (commit && to !== index) onMove(index, to);
  }
</script>

<button type="button" class="cx-section-grip" aria-label={`Move the ${name} section`} title="Drag to reorder (Alt + arrow keys)" disabled={count < 2}
  onpointerdown={(event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, to: index };
  }}
  onpointermove={move} onpointerup={(event) => end(event, true)} onpointercancel={(event) => end(event, false)}
  onkeydown={(event) => {
    if (!event.altKey || !['ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    const to = index + (event.key === 'ArrowUp' ? -1 : 1);
    if (to >= 0 && to < count) onMove(index, to);
  }}><svg viewBox="0 0 16 16" aria-hidden="true"><g fill="currentColor">{#each [3.5, 8, 12.5] as y (y)}<circle cx="5.5" cy={y} r="1.5" /><circle cx="10.5" cy={y} r="1.5" />{/each}</g></svg></button>
