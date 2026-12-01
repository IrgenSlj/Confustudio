<script lang="ts">
  /** Expression stick: vertical bends pitch, horizontal adds modulation,
   * diagonals do both. Springs back to centre on release, like hardware. */
  let { vertical, horizontal, disabled = false, onMove }: {
    vertical: string;
    horizontal: string;
    disabled?: boolean;
    /** x: modulation 0..1 (either side), y: pitch -1..1 (up is positive). */
    onMove: (x: number, y: number) => void;
  } = $props();

  let pad = $state<HTMLDivElement>();
  let x = $state(0);
  let y = $state(0);
  let pointer: number | null = null;
  let keys = new Set<string>();

  function send(nextX: number, nextY: number) {
    x = Math.max(-1, Math.min(1, nextX));
    y = Math.max(-1, Math.min(1, nextY));
    onMove(Math.abs(x), y);
  }

  function track(event: PointerEvent) {
    if (!pad) return;
    const rect = pad.getBoundingClientRect();
    const radius = rect.width / 2;
    let dx = (event.clientX - rect.left - radius) / radius;
    let dy = (rect.top + radius - event.clientY) / radius;
    const length = Math.hypot(dx, dy);
    if (length > 1) { dx /= length; dy /= length; }
    send(dx, dy);
  }

  export function release() {
    pointer = null;
    keys.clear();
    if (x || y) send(0, 0);
  }

  function keyboard(event: KeyboardEvent, down: boolean) {
    if (disabled || !['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (down) keys.add(event.key); else keys.delete(event.key);
    send((keys.has('ArrowRight') ? 1 : 0) - (keys.has('ArrowLeft') ? 1 : 0), (keys.has('ArrowUp') ? 1 : 0) - (keys.has('ArrowDown') ? 1 : 0));
  }
</script>

<div class="cx-stick" class:is-held={x !== 0 || y !== 0} class:is-disabled={disabled}>
  <div class="cx-stick-pad" bind:this={pad} role="slider" tabindex={disabled ? -1 : 0} aria-label={`Expression: ${vertical} and ${horizontal}`}
    aria-valuemin={-100} aria-valuemax={100} aria-valuenow={Math.round(y * 100)} aria-disabled={disabled}
    aria-valuetext={`${vertical} ${Math.round(y * 100)}%, ${horizontal} ${Math.round(Math.abs(x) * 100)}%`}
    onpointerdown={(event) => {
      if (disabled || event.button !== 0) return;
      event.preventDefault();
      event.currentTarget.setPointerCapture(event.pointerId);
      pointer = event.pointerId;
      track(event);
    }}
    onpointermove={(event) => { if (pointer === event.pointerId) track(event); }}
    onpointerup={(event) => { if (pointer === event.pointerId) release(); }}
    onpointercancel={release} onlostpointercapture={release} onblur={release}
    onkeydown={(event) => keyboard(event, true)} onkeyup={(event) => keyboard(event, false)}>
    <i class="cx-stick-cross" aria-hidden="true"></i>
    <span class="cx-stick-axis is-y value-11" aria-hidden="true">{vertical.toUpperCase()}</span>
    <span class="cx-stick-axis is-x value-11" aria-hidden="true">{horizontal.toUpperCase()}</span>
    <span class="cx-stick-cap" aria-hidden="true" style:--sx={x} style:--sy={-y}></span>
  </div>
  <span class="label-11 cf-label">Expression</span>
</div>
