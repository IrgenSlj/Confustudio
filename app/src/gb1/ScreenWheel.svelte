<script lang="ts">
  import Control from './Control.svelte';
  import type { Bank, ControlModel } from './controls';

  /** The screen's slider wheel, on the right for the thumb: a vertical drag
   * changes a slider, a sideways drag (or scroll) turns to the next bank of
   * four, and the carousel strip below turns it too, by tap or drag. The wheel wraps. */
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
    const n = banks.length;
    onTurn(banks[(((index + direction) % n) + n) % n]!.id);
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

  /** Dragging the carousel strip: past half a name, it turns. */
  let rail = $state(0);
  let railStart: number | null = null;
  let railMoved = false;
  function railDown(event: PointerEvent) {
    railStart = event.clientX;
    railMoved = false;
  }
  function railMove(event: PointerEvent) {
    if (railStart === null) return;
    const dx = event.clientX - railStart;
    if (Math.abs(dx) > 6 && !railMoved) {
      railMoved = true;
      (event.currentTarget as Element).setPointerCapture(event.pointerId);
    }
    if (railMoved) rail = dx;
  }
  function railUp() {
    if (railStart === null) return;
    railStart = null;
    if (railMoved && Math.abs(rail) > 30) turnWheel(Math.round(-rail / 72) || (rail < 0 ? 1 : -1));
    rail = 0;
    // The click that follows a drag must not jump to a bank.
    setTimeout(() => { railMoved = false; }, 0);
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
  <!-- The bank carousel: a thin strip under the sliders. Tap a name, or drag
       the strip sideways, to turn the wheel without touching a slider. -->
  <div class="cx-bank-rail" role="tablist" tabindex="-1" aria-label="Slider banks" onscroll={(event) => { event.currentTarget.scrollLeft = 0; }} onpointerdown={railDown} onpointermove={railMove}
    onpointerup={railUp} onpointercancel={railUp}>
    <span class="cx-bank-reel" style:transform={`translateX(calc(${-index} * var(--bank-w) + ${rail}px))`}>
      {#each banks as entry, i (entry.id)}
        <button type="button" role="tab" class="cx-bank-tab" aria-selected={i === index} aria-label={`${entry.name} bank`}
          onclick={() => { if (!railMoved) onTurn(entry.id); }}>{entry.name}</button>
      {/each}
    </span>
  </div>
</div>
