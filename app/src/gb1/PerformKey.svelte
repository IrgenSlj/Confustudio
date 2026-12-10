<script lang="ts">
  /**
   * A performance strip key with a setting above and below it. Holding it
   * plays (`onHold`); with `latching` a clean tap switches it instead
   * (`onToggle`). Dragging steps the setting (`onStep`): with `split` the
   * first clear direction picks the axis (vertical `y`, sideways `x`),
   * otherwise any direction steps `y` (up or right is +1). Arrow keys step
   * the same way. A held key lets go on lift, cancel, lost capture, blur,
   * when it turns latching or disabled, and when it unmounts.
   */
  let { label, top, caption, lit, hint, disabled = false, latching, split = false, onHold, onToggle, onStep }: {
    label: string;
    top?: string | undefined;
    caption: string;
    lit: boolean;
    hint: string;
    disabled?: boolean;
    latching: boolean;
    split?: boolean;
    onHold: (pressed: boolean, source: string) => void;
    onToggle: () => void;
    onStep: (axis: 'x' | 'y', delta: number) => void;
  } = $props();
  /** Travel per step, in CSS px, and before a press counts as a drag. */
  const STEP_PX = 24;
  const SLOP = 6;
  let held = $state<string | null>(null);
  let drag: { id: number; x: number; y: number; axis: 'x' | 'y' | null; steps: number } | null = null;

  function let_go() {
    const source = held;
    held = null;
    if (source) onHold(false, source);
  }
  $effect(() => { if ((latching || disabled) && held) let_go(); });
  $effect(() => () => let_go());

  function down(event: PointerEvent) {
    if (event.button !== 0 || disabled) return;
    try { (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId); } catch { /* pointer gone */ }
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY, axis: null, steps: 0 };
    if (!latching) { held = `pointer:${event.pointerId}`; onHold(true, held); }
  }
  function move(event: PointerEvent) {
    if (!drag || drag.id !== event.pointerId) return;
    const dx = event.clientX - drag.x;
    const dy = drag.y - event.clientY;
    if (!drag.axis) {
      if (Math.max(Math.abs(dx), Math.abs(dy)) < SLOP) return;
      drag.axis = split && Math.abs(dx) > Math.abs(dy) ? 'x' : 'y';
    }
    const travel = drag.axis === 'x' ? dx : split ? dy : Math.abs(dx) > Math.abs(dy) ? dx : dy;
    const steps = Math.round(travel / STEP_PX);
    if (steps !== drag.steps) { onStep(drag.axis, steps - drag.steps); drag.steps = steps; }
  }
  function up(event: PointerEvent) {
    if (!drag || drag.id !== event.pointerId) { if (held === `pointer:${event.pointerId}`) let_go(); return; }
    const tapped = !drag.axis && event.type === 'pointerup';
    drag = null;
    if (held) let_go();
    else if (tapped && latching) onToggle();
  }
  function key(event: KeyboardEvent) {
    const steps: Record<string, ['x' | 'y', number]> = {
      ArrowUp: ['y', 1], ArrowDown: ['y', -1], ArrowRight: [split ? 'x' : 'y', 1], ArrowLeft: [split ? 'x' : 'y', -1],
    };
    const step = steps[event.key];
    if (step) { event.preventDefault(); event.stopPropagation(); onStep(...step); return; }
    if (event.key !== ' ' && event.key !== 'Enter') return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return;
    if (latching) onToggle();
    else { held = 'button-key'; onHold(true, held); }
  }
</script>

<div class="cx-perf">
  {#if top}<span class="cx-perf-top" aria-hidden="true">{top}</span>{/if}
  <button type="button" class="gb-text-key" {disabled} aria-pressed={lit} aria-label={`${label}${top ? ` ${top}` : ''} ${caption}`} title={hint} data-wheel-keys
    onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onlostpointercapture={up}
    onblur={() => { if (held === 'button-key') let_go(); }} onkeydown={key}
    onkeyup={(event) => { if ((event.key === ' ' || event.key === 'Enter') && held === 'button-key') let_go(); }}>{label}</button>
  <span class="cx-perf-caption" aria-hidden="true">{caption}</span>
</div>
