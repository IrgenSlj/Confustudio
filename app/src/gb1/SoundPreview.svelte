<script lang="ts">
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { BlockId, SoundPreviewKind } from '../document';
  import { drawMember } from './band';
  import type { ControlModel } from './controls';

  /** The sound graphic for a touched control, drawn from curves the Rust
   * modules compute from the block's current params: the synth filter at
   * rest and at its envelope peak, the amplifier envelope of a held note,
   * or one drum voice's decay. `controls` only re-triggers the request. */
  let { workspace, block, kind, voice = 0, live = 0, controls, member, light = '#fff3e0', calm = false }: {
    workspace: BlocksWorkspace;
    block: BlockId;
    kind: SoundPreviewKind;
    voice?: number;
    /** The filter's cutoff as it sounds now, envelope included (0 = silent). */
    live?: number;
    controls: ControlModel[];
    /** The track's Band member, who peeks up from under the graph. */
    member?: number | undefined;
    light?: string;
    calm?: boolean;
  } = $props();

  let peek = $state<HTMLCanvasElement>();
  /** Where the curve is busiest: the member looks that way. */
  const lookAt = $derived(kind === 'filter' && live >= 20 ? (Math.log10(live / 20) / 3) * 2 - 1 : kind === 'filter' ? 0 : -1);
  $effect(() => {
    const canvas = peek;
    if (!canvas || member === undefined) return;
    const look = lookAt;
    const dpr = devicePixelRatio || 1;
    const width = 64;
    const height = 30;
    canvas.width = width * dpr;
    canvas.height = height * dpr;
    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);
    // Only the top of the head clears the graph's edge.
    drawMember(ctx, member, width / 2, height + 12, 3, light, { look, still: calm }, calm);
  });

  const W = 320;
  const H = 100;
  const POINTS = 96;
  /** Filter range drawn, in dB: +18 (resonant peak) to -48. */
  const TOP_DB = 18;
  const FLOOR_DB = -48;

  const toPath = (values: number[], y: (v: number) => number) => values
    .map((v, i) => `${i ? 'L' : 'M'}${((i / (values.length - 1)) * W).toFixed(1)} ${y(v).toFixed(1)}`)
    .join(' ');
  const dbY = (db: number) => 4 + ((TOP_DB - Math.max(FLOOR_DB, Math.min(TOP_DB, db))) / (TOP_DB - FLOOR_DB)) * (H - 8);
  const levelY = (level: number, max: number) => H - 4 - Math.max(0, Math.min(1, level / max)) * (H - 10);

  /** The curves render the voice through the module's own DSP, so they
   * rerun only when this block's params (or the view) change, and at most
   * every 80 ms while a knob moves; the last change always lands. */
  type Curves = { main: string; ghost?: string; accent?: string; seconds: number; hz?: number } | null;
  let memo: { key: string; value: Curves } | null = null;
  let curves = $state.raw<Curves>(null);
  let lastRun = -Infinity;
  $effect(() => {
    void controls;
    const key = `${block}:${kind}:${voice}:${workspace.parameters(block).map((p) => p.value).join()}`;
    if (memo?.key === key) { curves = memo.value; return; }
    const run = () => {
      lastRun = performance.now();
      const value = compute();
      memo = { key, value };
      curves = value;
    };
    const wait = 80 - (performance.now() - lastRun);
    if (wait <= 0) { run(); return; }
    const timer = setTimeout(run, wait);
    return () => clearTimeout(timer);
  });
  function compute(): Curves {
    try {
      if (kind === 'filter') {
        const { rest, peak, accent } = workspace.soundPreview(block, 'filter', POINTS);
        return { main: toPath(rest, dbY), ghost: toPath(peak, dbY), ...(accent && { accent: toPath(accent, dbY) }), seconds: 0 };
      }
      if (kind === 'chorus') {
        const { hz, left, right } = workspace.soundPreview(block, 'chorus', POINTS);
        const delayY = (ms: number) => levelY(ms, 6);
        return { main: toPath(left, delayY), ghost: toPath(right, delayY), seconds: 0, hz };
      }
      const { levels, seconds } = workspace.soundPreview(block, kind, POINTS, voice);
      const max = Math.max(1, ...levels);
      return { main: toPath(levels, (level) => levelY(level, max)), seconds };
    } catch {
      return null;
    }
  }
  const liveX = $derived(kind === 'filter' && live >= 20 ? (Math.log10(live / 20) / 3) * W : null);
  const title = $derived(kind === 'filter' ? 'Filter' : kind === 'amp' ? 'Envelope' : kind === 'chorus' ? 'Chorus delay' : 'Voice');
  /** Gridlines: 100 Hz, 1 kHz, 10 kHz for the filter; quarters of the span otherwise. */
  const grid = $derived(kind === 'filter'
    ? [100, 1000, 10000].map((f) => (Math.log10(f / 20) / 3) * W)
    : [1, 2, 3].map((q) => (q / 4) * W));
  const span = $derived(curves && curves.seconds < 1 ? `${Math.round(curves.seconds * 1000)} ms` : `${curves?.seconds} s`);
</script>

<figure class="cx-sound-preview" aria-label={`${title} preview`}>
  <figcaption>{title}{kind === 'filter' ? (curves?.accent ? ' · envelope / accent' : ' · dashed at envelope peak') : kind === 'chorus' ? (curves?.hz ? ` · ${Number(curves.hz.toFixed(2))} Hz` : ' · Off') : curves ? ` · ${span}` : ''}</figcaption>
  <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    {#each grid as x (x)}<line x1={x} x2={x} y1="0" y2={H} class="cx-preview-grid" />{/each}
    {#if kind === 'filter'}<line x1="0" x2={W} y1={dbY(0)} y2={dbY(0)} class="cx-preview-grid" />{/if}
    {#if curves}
      {#if curves.ghost}<path d={curves.ghost} class="cx-preview-trace is-ghost" />{/if}
      {#if curves.accent}<path d={curves.accent} class="cx-preview-trace is-accent" />{/if}
      <path d={curves.main} class="cx-preview-trace" />
    {/if}
    {#if liveX !== null}<line x1={liveX} x2={liveX} y1="0" y2={H} class="cx-preview-live" />{/if}
  </svg>
  {#if member !== undefined}<canvas bind:this={peek} class="cx-preview-peek" class:is-left={kind === 'filter'} aria-hidden="true"></canvas>{/if}
</figure>
