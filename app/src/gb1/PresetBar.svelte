<script lang="ts">
  import { onMount } from 'svelte';
  import type { BlockId, DocumentCommand } from '../document';
  import { capture, matches, presetCommand } from '../presets';
  import { presetLibrary } from './preset-library.svelte';

  /** Pick, save and delete sound presets for one block. Applying a preset is
   * one undo step. `values` are the block's current params. */
  let { block, module, label, values, busy = false, compact = false, onCommand, onNotice }: {
    block: BlockId;
    module: string;
    /** What the presets are for, in the accessible names ("Bass sound"). */
    label: string;
    values: { id: string; value: number; default: number }[];
    busy?: boolean;
    compact?: boolean;
    onCommand: (command: DocumentCommand) => void;
    onNotice?: (message: string) => void;
  } = $props();

  onMount(() => { void presetLibrary.load(); });
  const sets = $derived(presetLibrary.of(module));
  const current = $derived([...sets.user, ...sets.factory].find((preset) => matches(preset, values)));
  let naming = $state(false);
  const SAVE = '\u0000save';
  const focus = (node: HTMLElement) => { node.focus(); };
  function startNaming() {
    naming = true;
    name = current && !current.factory ? current.name : '';
  }
  let confirmDelete = $state(false);
  let name = $state('');

  function choose(id: string) {
    const preset = [...sets.factory, ...sets.user].find((entry) => entry.id === id);
    if (!preset) return;
    onCommand(presetCommand(block, preset));
    onNotice?.(`${preset.name.toUpperCase()} LOADED`);
  }

  async function save() {
    const trimmed = name.trim();
    if (!trimmed) return;
    const existing = sets.user.find((preset) => preset.name.toLowerCase() === trimmed.toLowerCase());
    const preset = capture(module, trimmed, values);
    await presetLibrary.save(existing ? { ...preset, id: existing.id } : preset);
    naming = false;
    name = '';
    onNotice?.(`${trimmed.toUpperCase()} SAVED`);
  }
</script>

<div class="cx-presets" class:is-compact={compact} class:is-naming={naming} role="group" aria-label={`${label} presets`}>
  {#if naming}
    <input class="cx-preset-name" maxlength="40" use:focus placeholder="Preset name" aria-label={`Name for the ${label} preset`} bind:value={name}
      onkeydown={(event) => {
        event.stopPropagation();
        if (event.key === 'Enter') void save();
        if (event.key === 'Escape') naming = false;
      }} />
    <button type="button" class="gb-text-key" disabled={!name.trim()} onclick={() => void save()}>Save</button>
    <button type="button" class="gb-text-key" onclick={() => { naming = false; }}>Cancel</button>
  {:else}
    <select class="cx-preset-select" aria-label={`${label} preset`} disabled={busy} value={current?.id ?? ''}
      onchange={(event) => {
        const id = event.currentTarget.value;
        // Compact: saving is the list's last entry (no room for a button).
        if (id === SAVE) { event.currentTarget.value = current?.id ?? ''; startNaming(); } else choose(id);
      }}>
      <option value="" disabled>{current ? current.name : 'Custom sound'}</option>
      {#if sets.factory.length}<optgroup label="Factory">{#each sets.factory as preset (preset.id)}<option value={preset.id}>{preset.name}</option>{/each}</optgroup>{/if}
      {#if sets.user.length}<optgroup label="Yours">{#each sets.user as preset (preset.id)}<option value={preset.id}>{preset.name}</option>{/each}</optgroup>{/if}
      {#if compact}<option value={SAVE}>Save as preset…</option>{/if}
    </select>
    {#if !compact}
      <button type="button" class="gb-text-key" aria-label={`Save the ${label} as a preset`} disabled={busy} onclick={startNaming}>Save</button>
    {/if}
    {#if current && !current.factory && !compact}
      <button type="button" class="gb-text-key" aria-label={confirmDelete ? `Confirm: delete the ${current.name} preset` : `Delete the ${current.name} preset`}
        onblur={() => { confirmDelete = false; }}
        onclick={() => {
          if (!confirmDelete) { confirmDelete = true; return; }
          confirmDelete = false;
          const gone = current!.name;
          void presetLibrary.remove(current!.id).then(() => onNotice?.(`${gone.toUpperCase()} DELETED`));
        }}>{confirmDelete ? 'Sure?' : 'Delete'}</button>
    {/if}
  {/if}
</div>
