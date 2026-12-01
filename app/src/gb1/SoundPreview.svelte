<script lang="ts">
  import type { BlocksWorkspace } from '../blocks/workspace';
  import type { BlockId, SoundPreviewKind } from '../document';
  import type { ControlModel } from './controls';

  /** The sound graphic for a touched control, drawn from curves the Rust
   * modules compute from the block's current params: the synth filter at
   * rest and at its envelope peak, the amplifier envelope of a held note,
   * or one drum voice's decay. `controls` only re-triggers the request. */
  let { workspace, block, kind, voice = 0, live = 0, controls }: {
    workspace: BlocksWorkspace;
    block: BlockId;
    kind: SoundPreviewKind;
    voice?: number;
    /** The filter's cutoff as it sounds now, envelope included (0 = silent). */
    live?: number;
    controls: ControlModel[];
  } = $props();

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
  const levelY = (level: number) => H - 4 - Math.max(0, Math.min(1, level)) * (H - 10);

  const curves = $derived.by(() => {
    void controls.map((control) => control.normal).join();
    try {
      if (kind === 'filter') {
        const { rest, peak } = workspace.soundPreview(block, 'filter', POINTS);
        return { main: toPath(rest, dbY), ghost: toPath(peak, dbY), seconds: 0 };
      }
      const { levels, seconds } = workspace.soundPreview(block, kind, POINTS, voice);
      return { main: toPath(levels, levelY), ghost: '', seconds };
    } catch {
      return null;
    }
  });
  const liveX = $derived(kind === 'filter' && live >= 20 ? (Math.log10(live / 20) / 3) * W : null);
  const title = $derived(kind === 'filter' ? 'Filter' : kind === 'amp' ? 'Envelope' : 'Voice');
  /** Gridlines: 100 Hz, 1 kHz, 10 kHz for the filter; quarters of the span otherwise. */
  const grid = $derived(kind === 'filter'
    ? [100, 1000, 10000].map((f) => (Math.log10(f / 20) / 3) * W)
    : [1, 2, 3].map((q) => (q / 4) * W));
  const span = $derived(curves && curves.seconds < 1 ? `${Math.round(curves.seconds * 1000)} ms` : `${curves?.seconds} s`);
</script>

<figure class="cx-sound-preview" aria-label={`${title} preview`}>
  <figcaption>{title}{kind === 'filter' ? ' · dashed at envelope peak' : curves ? ` · ${span}` : ''}</figcaption>
  <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
    {#each grid as x (x)}<line x1={x} x2={x} y1="0" y2={H} class="cx-preview-grid" />{/each}
    {#if kind === 'filter'}<line x1="0" x2={W} y1={dbY(0)} y2={dbY(0)} class="cx-preview-grid" />{/if}
    {#if curves}
      {#if curves.ghost}<path d={curves.ghost} class="cx-preview-trace is-ghost" />{/if}
      <path d={curves.main} class="cx-preview-trace" />
    {/if}
    {#if liveX !== null}<line x1={liveX} x2={liveX} y1="0" y2={H} class="cx-preview-live" />{/if}
  </svg>
</figure>
