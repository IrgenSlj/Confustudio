<script lang="ts">
  import type { ControlModel } from './controls';

  let { kind, controls }: { kind: 'filter' | 'amp'; controls: ControlModel[] } = $props();
  const value = (param: string, fallback: number) =>
    controls.find((control) => control.id.endsWith(`:${param}`))?.normal ?? fallback;

  const filter = $derived.by(() => {
    const cutoff = value('cutoff', 0.5);
    const resonance = value('resonance', 0);
    return Array.from({ length: 65 }, (_, i) => {
      const x = i / 64;
      const distance = x - cutoff;
      const lowPass = 1 / (1 + Math.exp(-distance * 18));
      const peak = Math.exp(-((distance + 0.025) ** 2) / 0.003) * resonance;
      return `${(x * 320).toFixed(1)},${(40 + lowPass * 53 - peak * 27).toFixed(1)}`;
    }).join(' ');
  });

  const envelope = $derived.by(() => {
    const attack = 10 + value('attack', 0) * 80;
    const decay = attack + 20 + value('decay', 0) * 75;
    const sustain = 94 - value('sustain', 0.5) * 76;
    const release = 210 + value('release', 0) * 105;
    return `0,94 ${attack},18 ${decay},${sustain} 209,${sustain} ${release},94 320,94`;
  });
</script>

<figure class="cx-sound-preview" aria-label={kind === 'filter' ? 'Filter preview' : 'Envelope preview'}>
  <figcaption>{kind === 'filter' ? 'Filter preview' : 'Envelope preview'}</figcaption>
  <svg viewBox="0 0 320 100" preserveAspectRatio="none" aria-hidden="true">
    <path d="M0 25H320 M0 50H320 M0 75H320 M80 0V100 M160 0V100 M240 0V100" class="cx-preview-grid" />
    <polyline points={kind === 'filter' ? filter : envelope} class="cx-preview-trace" />
  </svg>
</figure>
