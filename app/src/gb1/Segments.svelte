<script lang="ts">
  import design from './design/segments.json';

  let { value, height, digits = 0, kind = 7, align = 'right' }: {
    value: string; height: number; digits?: number; kind?: 7 | 14; align?: 'left' | 'right';
  } = $props();

  const geometry = $derived(design[kind].geometry);
  const glyphs = $derived(design[kind].glyphs as Record<string, string>);
  const cells = $derived.by(() => {
    const cells: { char: string; dot: boolean }[] = [];
    for (const char of value.toUpperCase()) {
      if (char === '.' && cells.length && !cells.at(-1)?.dot) cells.at(-1)!.dot = true;
      else cells.push({ char: char === '.' ? ' ' : char, dot: char === '.' });
    }
    const pad = Array.from({ length: Math.max(0, digits - cells.length) }, () => ({ char: ' ', dot: false }));
    return align === 'left' ? [...cells, ...pad] : [...pad, ...cells];
  });
  const advance = $derived(geometry.W + 22);
  const width = $derived(Math.max(1, cells.length * advance - 8));
</script>

<span class="cf-seg" style:width={`${width * height / 100}px`} style:height={`${height}px`} role="img" aria-label={value}>
  {#each [false, true] as lit (lit)}
    <svg class={lit ? 'cf-seg-lit' : 'cf-seg-ghost'} viewBox={`0 0 ${width} 100`} width={width * height / 100} {height} aria-hidden="true">
      {#each cells as cell, index (index)}
        <g transform={`translate(${advance * index} 0)`}>
          {#each Object.entries(geometry.path) as [segment, path] (segment)}
            {#if !lit || (glyphs[cell.char] ?? '').split(kind === 7 ? '' : ' ').includes(segment)}
              <path d={path} />
            {/if}
          {/each}
          {#if !lit || cell.dot}
            <circle cx={geometry.dp[0]} cy={geometry.dp[1]} r={geometry.dp[2]} />
          {/if}
        </g>
      {/each}
    </svg>
  {/each}
</span>
