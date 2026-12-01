<script lang="ts">
  let { message, pulse = 0, reduced = false }: { message: string; pulse?: number; reduced?: boolean } = $props();

  let speaker = $state<HTMLButtonElement>();
  let messages = $state(true);
  let lastPulse = 0;

  $effect(() => {
    const animate = !reduced && pulse !== lastPulse;
    lastPulse = pulse;
    if (!speaker || !animate) return;
    const animation = speaker.animate(
      [{ transform: 'scale(1)' }, { transform: 'scale(1.035)' }, { transform: 'scale(1)' }],
      { duration: 140 },
    );
    return () => animation.cancel();
  });
</script>

<button type="button" class="gb-grille" bind:this={speaker} aria-pressed={messages} aria-label="Speaker messages"
  title={messages ? 'Hide speaker messages' : 'Show speaker messages'} onclick={() => { messages = !messages; }}>
  {#if messages}
    <span class="gb-grille-leds" aria-hidden="true">
      {#key message}
        <span class="gb-grille-message">{message}</span>
      {/key}
    </span>
  {/if}
</button>
