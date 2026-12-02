<script lang="ts">
  import Control from './Control.svelte';
  import type { Bank, ControlModel } from './controls';

  /** The screen's slider wheel, on the right for the thumb: a vertical drag
   * changes a slider, a sideways drag (or scroll) turns to the next bank of
   * four, and the dots jump straight to one. The wheel wraps. */
  let { banks, index, controls, marks, linkedControl, onTurn, onChange, onActive }: {
    banks: Bank[];
    /** The bank showing. */
    index: number;
    /** That bank's controls, as the screen shows them (step locks, live values). */
    controls: ControlModel[];
    marks: string;
    linkedControl: string | null;
    onTurn: (id: string) => void;
    onChange: (control: ControlModel, value: number | null) => void;
    onActive: (control: ControlModel, held: boolean) => void;
  } = $props();

  const bank = $derived(banks[index]);
  let swipe = $state(0);
  let settling = $state(false);

  function turnWheel(direction: number) {
    if (banks.length < 2) return;
    onTurn(banks[(index + direction + banks.length) % banks.length]!.id);
  }

  /** A sideways drag on a slider: the bank follows the finger, and past a
   * third of a slider's width it turns to the next one (left) or the
   * previous one (right), sliding in from the far side. */
  function swipeBanks(dx: number, done: boolean) {
    settling = false;
    if (!done) {
      swipe = banks.length > 1 ? dx : dx / 4;
      return;
    }
    const turn = Math.abs(dx) > 36 && banks.length > 1 ? (dx < 0 ? 1 : -1) : 0;
    if (turn) {
      turnWheel(turn);
      swipe = turn * 48;
    }
    requestAnimationFrame(() => {
      settling = true;
      swipe = 0;
    });
  }

  /** Trackpads and mice turn the wheel with a sideways scroll. */
  function wheelBanks(node: HTMLElement) {
    let travel = 0;
    let last = 0;
    const listener = (event: WheelEvent) => {
      if (Math.abs(event.deltaX) <= Math.abs(event.deltaY)) return;
      event.preventDefault();
      if (event.timeStamp - last > 400) travel = 0;
      last = event.timeStamp;
      travel += event.deltaX;
      if (Math.abs(travel) < 60) return;
      turnWheel(travel > 0 ? 1 : -1);
      travel = 0;
      last = event.timeStamp + 250;
    };
    node.addEventListener('wheel', listener, { passive: false });
    return { destroy: () => node.removeEventListener('wheel', listener) };
  }
</script>

<div class="cx-screen-controls" role="group" aria-roledescription="wheel" aria-label={`Screen sliders: ${bank?.name ?? ''}`}
  use:wheelBanks>
  <div class="cx-bank-head">
    <span class="cx-bank-name" aria-live="polite">{bank?.name ?? ''}</span>
    <span class="cx-bank-dots" role="tablist" aria-label="Slider banks">
      {#each banks as entry, i (entry.id)}
        <button type="button" role="tab" class="cx-bank-dot" aria-selected={i === index}
          aria-label={`${entry.name} bank`} onclick={() => onTurn(entry.id)}></button>
      {/each}
    </span>
  </div>
  <div class="cx-screen-sliders" class:is-settling={settling} style:transform={swipe ? `translateX(${swipe}px)` : undefined}
    style:opacity={swipe ? Math.max(0.35, 1 - Math.abs(swipe) / 240) : undefined}>
    {#each controls as control, i (control.id)}
      <div class="cx-slide">
        <span class="cx-slide-mark" aria-hidden="true">{marks[i]}</span>
        <Control {control} phone={false} touchscreen active={linkedControl === control.id} onSwipe={swipeBanks}
          onChange={(value) => onChange(control, value)} onActive={(held) => onActive(control, held)} />
      </div>
    {/each}
  </div>
</div>
