<script lang="ts">
  import KnobArtwork from './KnobArtwork.svelte';
  import { factoryCaps, KNOB_MARKS, MAX_IMPORTED, readKnob, shareKnob, type KnobPreferences } from './knob-library';

  let { preferences, labels, onChange }: {
    preferences: KnobPreferences;
    labels: string[];
    onChange: (preferences: KnobPreferences) => void;
  } = $props();

  let dialog: HTMLDialogElement;
  let input: HTMLInputElement;
  let slot = $state(0);
  let message = $state('');
  let busy = $state(false);
  const caps = $derived([...factoryCaps, ...preferences.imported]);
  const selected = $derived(preferences.imported.find((cap) => cap.id === preferences.slots[slot]));

  export function show() {
    message = '';
    if (!dialog.open) dialog.showModal();
  }

  function apply(id: string) {
    const slots = preferences.slots.map((value, i) => i === slot ? id : value);
    onChange({ ...preferences, slots });
    message = `Knob ${slot + 1} uses ${caps.find((cap) => cap.id === id)?.name ?? 'Factory'}.`;
  }

  async function importCap(event: Event) {
    const picker = event.currentTarget as HTMLInputElement;
    const file = picker.files?.[0];
    picker.value = '';
    if (!file || busy || preferences.imported.length >= MAX_IMPORTED) return;
    const target = slot;
    busy = true;
    message = '';
    try {
      const imported = await readKnob(file);
      const existing = preferences.imported.find((cap) => cap.name === imported.name && cap.art === imported.art);
      const cap = existing ?? imported;
      const slots = preferences.slots.map((id, i) => i === target ? cap.id : id);
      onChange({ slots, imported: existing ? preferences.imported : [...preferences.imported, cap] });
      message = `${cap.name} applied to knob ${target + 1}.`;
    } catch (error) {
      message = error instanceof Error ? error.message : 'The knob design could not be imported.';
    } finally { busy = false; }
  }

  function remove() {
    const cap = selected;
    if (!cap) return;
    onChange({
      slots: preferences.slots.map((id) => id === cap.id ? 'factory' : id),
      imported: preferences.imported.filter((candidate) => candidate.id !== cap.id),
    });
    message = `${cap.name} removed from your library.`;
  }
</script>

<dialog bind:this={dialog} aria-labelledby="cx-knob-library-title">
  <header>
    <h2 id="cx-knob-library-title">Knob library</h2>
    <form method="dialog"><button class="gb-text-key" aria-label="Close knob library">Close</button></form>
  </header>

  <div class="slots" role="group" aria-label="Knob slots">
    {#each [...KNOB_MARKS] as mark, i (mark)}
      <button type="button" class="gb-text-key" aria-pressed={i === slot}
        aria-label={`Knob ${i + 1}${labels[i] ? `, ${labels[i]}` : ''}`}
        onclick={() => { slot = i; message = ''; }}><strong>{mark}</strong><span>{labels[i] || '—'}</span></button>
    {/each}
  </div>

  <footer>
    <input bind:this={input} type="file" accept=".png,.json,image/png,application/json" hidden onchange={importCap} />
    <button type="button" class="gb-text-key" disabled={busy || preferences.imported.length >= MAX_IMPORTED}
      onclick={() => input.click()}>Import design</button>
    {#if selected}
      <button type="button" class="gb-text-key" onclick={() => { if (selected) shareKnob(selected); }}>Share file</button>
      <button type="button" class="gb-text-key" onclick={remove}>Remove design</button>
    {/if}
    {#if preferences.imported.length >= MAX_IMPORTED}<small>12 imported designs. Remove one to import another.</small>{/if}
    <output aria-live="polite">{message}</output>
  </footer>
  <div class="gallery" role="group" aria-label="Cap designs">
    {#each caps as cap (cap.id)}
      <button type="button" class="gb-text-key" aria-label={cap.name}
        title={cap.kind === 'art' ? [cap.description, cap.author].filter(Boolean).join(' · ') : undefined}
        aria-pressed={preferences.slots[slot] === cap.id} onclick={() => apply(cap.id)}>
        <span class="swatch" aria-hidden="true">
          {#if cap.kind === 'art'}
            <KnobArtwork {cap} value={0.5} preview />
          {:else}
            <span class="cf-knob-cap" class:wing={cap.id === 'wing'}><span class={cap.id === 'wing' ? 'cf-knob-wing' : 'cf-knob-turn'}><span class="cf-knob-ptr"></span></span></span>
          {/if}
        </span>
        <span>{cap.name}</span>
      </button>
    {/each}
  </div>

</dialog>

<style>
  dialog {
    width: min(660px, calc(100vw - 24px));
    max-height: min(780px, calc(100dvh - 24px));
    box-sizing: border-box;
    overflow: auto;
    border: 0;
    border-radius: 12px;
    background: var(--body);
    color: var(--ink);
    box-shadow: var(--shadow-raise);
    padding: 18px;
    font-family: var(--font-label);
  }
  dialog::backdrop { background: #0d0b09aa; }
  header { display: flex; justify-content: space-between; align-items: center; gap: 12px; }
  h2 { margin: 0; font-size: 21px; }
  .slots, .gallery { margin-block: 16px; display: grid; gap: 8px; }
  .slots { grid-template-columns: repeat(6, minmax(0, 1fr)); }
  .slots button { display: grid; justify-items: center; align-content: center; gap: 4px; padding-inline: 3px; min-height: 48px; }
  .slots strong { font-size: 18px; }
  .gallery { grid-template-columns: repeat(auto-fill, minmax(112px, 1fr)); }
  .gallery button { display: grid; justify-items: center; align-content: center; padding: 5px 5px 9px; gap: 2px; min-height: 96px; }
  .swatch { display: block; position: relative; width: 64px; height: 64px; --cf-angle: 0deg; --cf-cap: var(--ink-900); }
  .swatch .wing { inset: 23%; }
  footer { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  output { flex-basis: 100%; min-height: 1.2em; font-size: 13px; }
</style>
