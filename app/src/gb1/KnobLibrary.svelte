<script lang="ts">
  import KnobArtwork from './KnobArtwork.svelte';
  import { dialOf, factoryCaps, KNOB_MARKS, MAX_IMPORTED, readKnob, shareKnob, type KnobPreferences } from './knob-library';
  import { knobDevices } from './knob-devices';

  let { preferences, labels, onChange }: {
    preferences: KnobPreferences;
    labels: string[];
    onChange: (preferences: KnobPreferences) => void;
  } = $props();

  let dialog: HTMLDialogElement;
  let input: HTMLInputElement;
  /** The device being dressed (the box, a synth or a pedal) and its knob. */
  const devices = $derived(knobDevices(labels));
  let deviceIndex = $state(0);
  const device = $derived(devices[deviceIndex] ?? devices[0]!);
  let slot = $state(0);
  const knob = $derived(device.knobs[slot] ?? device.knobs[0]);
  let message = $state('');
  let busy = $state(false);
  const caps = $derived([...factoryCaps, ...preferences.imported]);
  /** The cap on the chosen knob ('factory' when none is set). */
  const current = $derived(device.id === 'studio' ? preferences.slots[slot] ?? 'factory'
    : preferences.devices?.[device.id]?.[knob?.key ?? ''] ?? 'factory');
  const selected = $derived(preferences.imported.find((cap) => cap.id === current));
  let deviceRail = $state<HTMLDivElement>();

  function pickDevice(index: number) {
    deviceIndex = (index + devices.length) % devices.length;
    slot = 0;
    message = '';
    deviceRail?.querySelectorAll('button')[deviceIndex]?.scrollIntoView({ block: 'nearest', inline: 'center' });
  }

  /** Preferences with the chosen knob wearing `id`. */
  function withCap(id: string): KnobPreferences {
    if (device.id === 'studio') return { ...preferences, slots: preferences.slots.map((value, i) => i === slot ? id : value) };
    const key = knob?.key;
    if (!key) return preferences;
    const { [key]: _, ...rest } = preferences.devices?.[device.id] ?? {};
    const knobs = id === 'factory' ? rest : { ...rest, [key]: id };
    return { ...preferences, devices: { ...preferences.devices, [device.id]: knobs } };
  }

  export function show() {
    message = '';
    if (!dialog.open) dialog.showModal();
  }

  function apply(id: string) {
    onChange(withCap(id));
    message = `${device.name} ${knob?.label ?? ''} uses ${caps.find((cap) => cap.id === id)?.name ?? 'Factory'}.`;
  }

  async function importCap(event: Event) {
    const picker = event.currentTarget as HTMLInputElement;
    const file = picker.files?.[0];
    picker.value = '';
    if (!file || busy || preferences.imported.length >= MAX_IMPORTED) return;
    busy = true;
    message = '';
    try {
      const imported = await readKnob(file);
      const existing = preferences.imported.find((cap) => cap.name === imported.name && cap.art === imported.art);
      const cap = existing ?? imported;
      const next = withCap(cap.id);
      onChange({ ...next, imported: existing ? preferences.imported : [...preferences.imported, cap] });
      message = `${cap.name} applied to ${device.name} ${knob?.label ?? ''}.`;
    } catch (error) {
      message = error instanceof Error ? error.message : 'The knob design could not be imported.';
    } finally { busy = false; }
  }

  function remove() {
    const cap = selected;
    if (!cap) return;
    const devices = Object.fromEntries(Object.entries(preferences.devices ?? {}).map(([module, knobs]) =>
      [module, Object.fromEntries(Object.entries(knobs).filter(([, id]) => id !== cap.id))]));
    onChange({
      slots: preferences.slots.map((id) => id === cap.id ? 'factory' : id),
      imported: preferences.imported.filter((candidate) => candidate.id !== cap.id),
      devices,
    });
    message = `${cap.name} removed from your library.`;
  }
</script>

<dialog bind:this={dialog} aria-labelledby="cx-knob-library-title">
  <header>
    <h2 id="cx-knob-library-title">Knob library</h2>
    <form method="dialog"><button class="gb-text-key" aria-label="Close knob library">Close</button></form>
  </header>

  <!-- Which device to dress: the box, any synth or any pedal, wherever it sits. -->
  <div class="devices">
    <button type="button" class="gb-text-key arrow" aria-label="Previous device" onclick={() => pickDevice(deviceIndex - 1)}>‹</button>
    <div class="device-rail" role="group" aria-label="Devices" bind:this={deviceRail}>
      {#each devices as entry, i (entry.id)}
        <button type="button" class="gb-text-key" aria-pressed={i === deviceIndex} onclick={() => pickDevice(i)}>{entry.name}</button>
      {/each}
    </div>
    <button type="button" class="gb-text-key arrow" aria-label="Next device" onclick={() => pickDevice(deviceIndex + 1)}>›</button>
  </div>

  <div class="slots" role="group" aria-label="Knob slots">
    {#each device.knobs as entry, i (entry.key)}
      <button type="button" class="gb-text-key" aria-pressed={i === slot}
        aria-label={device.id === 'studio' ? `Knob ${i + 1}${entry.label ? `, ${entry.label}` : ''}` : `${device.name} ${entry.label}`}
        onclick={() => { slot = i; message = ''; }}>{#if device.id === 'studio'}<strong>{KNOB_MARKS[i]}</strong>{/if}<span>{entry.label || '—'}</span></button>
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
        aria-pressed={current === cap.id} onclick={() => apply(cap.id)}>
        <span class="swatch" aria-hidden="true">
          {#if cap.kind === 'art'}
            <KnobArtwork {cap} value={0.5} preview />
          {:else if dialOf(cap)}
            <span class="cf-face-cap is-skin" data-dial={dialOf(cap)}><span class="cf-face-dial"><i></i></span></span>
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
  .slots { grid-template-columns: repeat(auto-fill, minmax(92px, 1fr)); }
  .slots span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 100%; }
  .devices { display: grid; grid-template-columns: 44px minmax(0, 1fr) 44px; gap: 6px; margin-top: 16px; }
  .devices .arrow { font-size: 22px; padding: 0; }
  .device-rail { display: flex; gap: 6px; overflow-x: auto; scrollbar-width: none; scroll-snap-type: x mandatory; }
  .device-rail button { flex: none; scroll-snap-align: center; min-height: 44px; padding-inline: 12px; white-space: nowrap; }
  .slots button { display: grid; justify-items: center; align-content: center; gap: 4px; padding-inline: 3px; min-height: 48px; }
  .slots strong { font-size: 18px; }
  .gallery { grid-template-columns: repeat(auto-fill, minmax(112px, 1fr)); }
  .gallery button { display: grid; justify-items: center; align-content: center; padding: 5px 5px 9px; gap: 2px; min-height: 96px; }
  .swatch { display: block; position: relative; width: 64px; height: 64px; --cf-angle: 0deg; --cf-cap: var(--ink-900); }
  .swatch .wing { inset: 23%; }
  footer { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; }
  output { flex-basis: 100%; min-height: 1.2em; font-size: 13px; }
</style>
