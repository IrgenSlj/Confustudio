<script lang="ts">
  import { onMount } from 'svelte';
  import type { BlockId, DocumentCommand } from '../document';
  import { capture, matches, presetCommand } from '../presets';
  import { presetLibrary } from './preset-library.svelte';
  import { dragSelect } from './drag-select';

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
  const MANAGE = '\u0000manage';
  /** The user's presets for this module, as a list to rename, reorder and delete. */
  let managing = $state(false);
  let renaming = $state<string | null>(null);
  let newName = $state('');
  let deleting = $state<string | null>(null);
  async function commitRename() {
    const id = renaming;
    renaming = null;
    if (id) await presetLibrary.rename(id, newName);
  }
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
        if (event.key === 'Escape') { event.preventDefault(); naming = false; }
      }} />
    <button type="button" class="gb-text-key" disabled={!name.trim()} onclick={() => void save()}>Save</button>
    <button type="button" class="gb-text-key" onclick={() => { naming = false; }}>Cancel</button>
  {:else}
    <!-- Drag up or down to step through the presets like a wheel; a click opens the list. -->
    <select class="cx-preset-select" aria-label={`${label} preset`} disabled={busy} value={current?.id ?? ''} use:dragSelect
      onchange={(event) => {
        const id = event.currentTarget.value;
        // Compact: saving is the list's last entry (no room for a button).
        if (id === SAVE || id === MANAGE) {
          event.currentTarget.value = current?.id ?? '';
          if (id === SAVE) startNaming(); else managing = true;
        } else choose(id);
      }}>
      <option value="" disabled>{current ? current.name : 'Custom sound'}</option>
      {#if sets.factory.length}<optgroup label="Factory">{#each sets.factory as preset (preset.id)}<option value={preset.id}>{preset.name}</option>{/each}</optgroup>{/if}
      {#if sets.user.length}<optgroup label="Yours">{#each sets.user as preset (preset.id)}<option value={preset.id}>{preset.name}</option>{/each}</optgroup>{/if}
      {#if compact}<option value={SAVE} data-action>Save as preset…</option>{/if}
      {#if sets.user.length}<option value={MANAGE} data-action>Manage presets…</option>{/if}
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

{#if managing}
  <div class="cx-preset-manage" role="group" aria-label={`Manage ${label} presets`}>
    <ol>
      {#each sets.user as preset, index (preset.id)}
        <li>
          {#if renaming === preset.id}
            <input class="cx-preset-name" maxlength="40" aria-label={`New name for ${preset.name}`} bind:value={newName} use:focus
              onblur={() => void commitRename()}
              onkeydown={(event) => {
                event.stopPropagation();
                if (event.key === 'Enter') void commitRename();
                if (event.key === 'Escape') { event.preventDefault(); renaming = null; }
              }} />
          {:else}
            <button type="button" class="cx-preset-row" aria-label={`Rename ${preset.name}`} onclick={() => { renaming = preset.id; newName = preset.name; }}>{preset.name}</button>
          {/if}
          <button type="button" class="gb-text-key" aria-label={`Move ${preset.name} up`} disabled={index === 0} onclick={() => void presetLibrary.move(preset.id, -1)}>↑</button>
          <button type="button" class="gb-text-key" aria-label={`Move ${preset.name} down`} disabled={index === sets.user.length - 1} onclick={() => void presetLibrary.move(preset.id, 1)}>↓</button>
          <button type="button" class="gb-text-key" aria-label={deleting === preset.id ? `Confirm: delete ${preset.name}` : `Delete ${preset.name}`}
            onblur={() => { if (deleting === preset.id) deleting = null; }}
            onclick={() => {
              if (deleting !== preset.id) { deleting = preset.id; return; }
              deleting = null;
              void presetLibrary.remove(preset.id).then(() => onNotice?.(`${preset.name.toUpperCase()} DELETED`));
            }}>{deleting === preset.id ? 'Sure?' : '✕'}</button>
        </li>
      {:else}
        <li class="cx-preset-none">No saved presets</li>
      {/each}
    </ol>
    <button type="button" class="gb-text-key" onclick={() => { managing = false; renaming = null; deleting = null; }}>Done</button>
  </div>
{/if}
