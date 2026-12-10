<script lang="ts">
  import type { Group, SongDocument } from '../document';
  import type { Track } from './controls';
  import { BUS_NAMES, members } from './groups';

  /** A group's page in the instrument panel: its name, its tracks, fold and
   * delete. No colour: a group stays black in the mixer. */
  let { song, group, busy, folded, onRename, onSelect, onFold, onEffects, onDelete }: {
    song: SongDocument;
    group: Group;
    busy: boolean;
    folded: boolean;
    onRename: (name: string) => void;
    onSelect: (lane: Track) => void;
    onFold: () => void;
    onEffects: (trigger: HTMLButtonElement) => void;
    /** Ungroups: the tracks stay, loose. */
    onDelete: () => void;
  } = $props();

  const lanes = $derived(members(song, group));
  const bus = $derived(BUS_NAMES[(song.routing.groups ?? []).indexOf(group)] ?? '?');
  let confirming = $state(false);
</script>

{#snippet heading(label: string)}
  <div class="cf-section-head"><span class="cf-label label-11">{label}</span><span class="cf-section-rule" aria-hidden="true"></span></div>
{/snippet}

{#key group.strip.id}
  <section class="st-block" aria-label="Group settings">
    {@render heading('Group')}
    <label class="gb-name-field">Name
      <input value={group.name} maxlength="8" aria-label="Group name" disabled={busy} onchange={(event) => {
        const next = event.currentTarget.value.trim();
        event.currentTarget.value = next || group.name;
        if (next && next !== group.name) onRename(next);
      }} onkeydown={(event) => {
        if (event.key === 'Enter') event.currentTarget.blur();
        if (event.key === 'Escape') { event.currentTarget.value = group.name; event.currentTarget.blur(); }
      }} />
    </label>
    <span class="ui-13">Group bus {bus} → Master · {lanes.length} track{lanes.length === 1 ? '' : 's'}</span>
  </section>
  <section class="st-block" aria-label="Group tracks">
    {@render heading('Tracks')}
    <div class="gb-panel-actions">
      {#each lanes as lane (lane.id)}
        <button type="button" class="gb-text-key" onclick={() => onSelect(lane)}>{lane.name}</button>
      {/each}
    </div>
  </section>
  <section class="st-block" aria-label="Group actions">
    {@render heading('Group actions')}
    <div class="gb-panel-actions">
      <button type="button" class="gb-text-key" aria-expanded={!folded} onclick={onFold}>{folded ? 'Show tracks' : 'Fold group'}</button>
      <button type="button" class="gb-text-key" onclick={(event) => onEffects(event.currentTarget)}>Group effects</button>
    </div>
    <div class="cx-delete-actions" role="group" aria-label="Delete group">
      <button type="button" class="gb-text-key is-red" disabled={busy}
        onclick={() => { if (confirming) { confirming = false; onDelete(); } else confirming = true; }}>{confirming ? 'Confirm delete' : 'Delete group'}</button>
      {#if confirming}<button type="button" class="gb-text-key" onclick={() => { confirming = false; }}>Cancel</button>{/if}
    </div>
    <span class="ui-13">Deleting the group keeps its tracks; undo brings it back.</span>
  </section>
{/key}
