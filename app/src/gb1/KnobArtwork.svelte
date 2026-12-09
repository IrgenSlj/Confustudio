<script lang="ts">
  import type { KnobCap } from './knob-library';

  let { cap, value, preview = false }: { cap: KnobCap & { kind: 'art' }; value: number; preview?: boolean } = $props();
  const angle = $derived(-135 + 270 * value);
  const motion = $derived(cap.motion);
  /** Pip positions (in a 100 box) for faces one to six. */
  const PIPS: [number, number][][] = [
    [[50, 50]],
    [[32, 32], [68, 68]],
    [[30, 30], [50, 50], [70, 70]],
    [[32, 32], [68, 32], [32, 68], [68, 68]],
    [[30, 30], [70, 30], [50, 50], [30, 70], [70, 70]],
    [[32, 28], [68, 28], [32, 50], [68, 50], [32, 72], [68, 72]],
  ];
  /** Scale and lift that put the body's rim on the ring's inner edge
   * (radius 41.9 of a 100 box); the art is 200 units across. */
  const fit = $derived(preview || !cap.body ? null : { scale: 79.6 / cap.body[0], cy: cap.body[1] / 2 });
  const face = $derived(motion?.mode === 'faces' ? Math.round(value * (motion.steps - 1)) : 0);
  /** The open slice: from the knob's minimum to its value, clockwise. */
  const slice = $derived.by(() => {
    if (motion?.mode !== 'cutaway' || value <= 0.002) return '';
    const point = (deg: number, r: number) => {
      const rad = ((deg - 90) * Math.PI) / 180;
      return `${(50 + r * Math.cos(rad)).toFixed(2)} ${(50 + r * Math.sin(rad)).toFixed(2)}`;
    };
    const sweep = 270 * value;
    return `M50 50 L${point(-135, 44)} A44 44 0 ${sweep > 180 ? 1 : 0} 1 ${point(-135 + sweep, 44)} Z`;
  });
</script>

<span class="cx-knob-art" class:is-fit={!!fit} aria-hidden="true"
  style:--fit={fit?.scale} style:--cy={fit ? `${fit.cy}%` : undefined}>
  {#if motion?.mode === 'faces'}
    <!-- The die shows the value as its face; the pips and the lit dots agree. -->
    <svg viewBox="0 0 100 100" class="cx-die" style:--turn={`${-10 + face * 3}deg`}>
      <rect x="9" y="12" width="82" height="82" rx="16" fill="#00000030" />
      <rect x="9" y="7" width="82" height="82" rx="16" fill={motion.body} stroke="#00000022" />
      <rect x="15" y="11" width="70" height="30" rx="12" fill="#ffffff55" />
      {#each PIPS[face] ?? [] as [x, y] (`${x}-${y}`)}<circle cx={x} cy={y - 2} r="7.5" fill={motion.pips} />{/each}
    </svg>
  {:else}
    <img src={cap.art} alt="" draggable="false"
      style:transform={preview || cap.angle === undefined ? undefined : `rotate(${angle - cap.angle}deg)`} />
    {#if motion?.mode === 'cutaway' && !preview}
      <svg viewBox="0 0 100 100" class="cx-cutaway">
        <defs><clipPath id={`cut-${cap.id}`}><path d={slice} /></clipPath></defs>
        <g clip-path={`url(#cut-${cap.id})`}>
          {#each motion.layers as [radius, colour] (radius)}<circle cx="50" cy="50" r={radius * 92} fill={colour} />{/each}
        </g>
      </svg>
    {:else if !preview && cap.angle === undefined}
      <span class="cx-art-pointer" style:transform={`rotate(${angle}deg)`}><i></i></span>
    {/if}
  {/if}
</span>

<style>
  .cx-knob-art { position: absolute; inset: 3%; pointer-events: none; }
  /* Fitted art: the box is the art at --fit × the knob, placed so the
     body's centre (--cy down the art) sits on the knob's centre. */
  .cx-knob-art.is-fit { inset: auto; width: calc(var(--fit) * 100%); height: calc(var(--fit) * 100%);
    left: calc(50% - var(--fit) * 50%); top: calc(50% - var(--fit) * var(--cy)); }
  .cx-knob-art.is-fit img { transform-origin: 50% var(--cy); }
  .cx-knob-art.is-fit .cx-art-pointer { inset: calc(var(--cy) - 33% / var(--fit)) calc(50% - 33% / var(--fit)) calc(100% - var(--cy) - 33% / var(--fit)); }
  img, svg { position: absolute; inset: 0; display: block; width: 100%; height: 100%; object-fit: contain; }
  .cx-die { inset: 10%; width: 80%; height: 80%; transform: rotate(var(--turn)); transition: transform 90ms ease-out; }
  @media (prefers-reduced-motion: reduce) { .cx-die { transition: none; } }
  .cx-art-pointer { position: absolute; inset: 17%; }
  .cx-art-pointer i {
    position: absolute;
    top: 0;
    left: calc(50% - 1.5px);
    width: 3px;
    height: 16%;
    border-radius: 2px;
    background: #fff;
    box-shadow: 0 0 0 1px #171512;
  }
</style>
