<script lang="ts">
  import { columnsOf, segments } from './groups';
  import Segments from './Segments.svelte';
  import { light, toneOf } from './controls';
  import { sectionPattern } from '../clock';
  import type { ArrangementRow, SongDocument } from '../document';
  import type { SongEntry } from '../store';

  /**
   * Song mode. The arrangement is a chain of sections, drawn as blocks that
   * lock together along the top; a section's width is its length. Below, the
   * selected section sets each track's pattern on a tile directly above that
   * track's key, so a section can pair the drums' fill with the bass's
   * verse. The pinned column above the bus keys edits the section itself.
   * Every change is one Rust `setArrangement`, so undo is exact.
   */
  let { song, pattern, columns, playing, arrangementMode, at, library, songId, saveStatus, canRetrySave, canUndo, canRedo, busy, theme, hints, wavProgress, wavReady,
    onArrangement, onArrangementMode, onSwitchSong, onNewSong, onImportSong, onExportSong, onRetrySave, onWav, onHistory, onTheme, onHints, onSettings, onSelectTrack, folded, scroller = $bindable() }: {
    song: SongDocument;
    /** Folded groups: their tracks' tiles are hidden with their keys. */
    folded: ReadonlySet<number>;
    /** The pattern being edited: what a new section starts on. */
    pattern: number;
    columns: { width: number; gap: number };
    playing: boolean;
    arrangementMode: boolean;
    /** Where song mode is playing, when it is. */
    at: { index: number; progress: number } | undefined;
    library: SongEntry[];
    songId: string;
    saveStatus: string;
    canRetrySave: boolean;
    canUndo: boolean;
    canRedo: boolean;
    busy: boolean;
    theme: 'studio' | 'stage';
    hints: boolean;
    onArrangement: (rows: ArrangementRow[]) => void;
    onArrangementMode: (on: boolean) => void;
    onSwitchSong: (id: string) => void;
    onNewSong: () => void;
    onImportSong: (file: File) => void;
    onExportSong: () => void;
    onRetrySave: () => void;
    wavProgress: number | null;
    wavReady: boolean;
    onWav: () => void;
    onHistory: (redo: boolean) => void;
    onTheme: () => void;
    onHints: () => void;
    /** Opens the settings dialog (the yellow nut opens it too). */
    onSettings?: () => void;
    onSelectTrack: (id: number) => void;
    /** The tile rail, scrolled together with the track keys. */
    scroller?: HTMLElement | undefined;
  } = $props();

  const PATTERNS = 16;
  const MAX_BARS = 64;
  const MAX_ROWS = 64;
  let projectFile: HTMLInputElement;
  let selected = $state(0);
  const rows = $derived(song.arrangement);
  const index = $derived(Math.min(selected, Math.max(0, rows.length - 1)));
  const row = $derived(rows[index]);
  const totalBars = $derived(rows.reduce((sum, r) => sum + r.bars, 0));
  const label = (p: number) => `A${String(p + 1).padStart(2, '0')}`;

  function commit(next: ArrangementRow[], select = index) {
    selected = Math.max(0, Math.min(select, next.length - 1));
    onArrangement(next);
  }

  function edit(patch: (r: ArrangementRow) => ArrangementRow) {
    if (row) commit(rows.map((r, i) => (i === index ? patch(r) : r)));
  }

  function add() {
    if (rows.length >= MAX_ROWS) return;
    const fresh: ArrangementRow = row ? { ...row, lanes: { ...row.lanes } } : { pattern, bars: 4 };
    commit([...rows.slice(0, index + 1), fresh, ...rows.slice(index + 1)], rows.length ? index + 1 : 0);
  }

  function remove() {
    if (row) commit(rows.filter((_, i) => i !== index), index - (index === rows.length - 1 ? 1 : 0));
  }

  function move(by: number) {
    const to = index + by;
    if (!row || to < 0 || to >= rows.length) return;
    const next = [...rows];
    [next[index], next[to]] = [next[to]!, next[index]!];
    commit(next, to);
  }

  /** Base pattern for the section: tracks that follow it move with it. */
  function setBase(p: number) {
    edit((r) => {
      const base = (p + PATTERNS) % PATTERNS;
      const lanes = Object.fromEntries(Object.entries(r.lanes ?? {}).filter(([, v]) => v !== base));
      return { pattern: base, bars: r.bars, ...(Object.keys(lanes).length ? { lanes } : {}) };
    });
  }

  function setLane(track: number, p: number) {
    edit((r) => {
      const value = (p + PATTERNS) % PATTERNS;
      const lanes = { ...r.lanes };
      if (value === r.pattern) delete lanes[String(track)];
      else lanes[String(track)] = value;
      return { pattern: r.pattern, bars: r.bars, ...(Object.keys(lanes).length ? { lanes } : {}) };
    });
  }

  /** Tile drag: up or right picks a later pattern, like a knob. */
  let drag: { pointer: number; track: number; x: number; y: number; start: number; moved: boolean } | null = null;
  function down(event: PointerEvent, track: number, p: number) {
    if (event.button !== 0) return;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { pointer: event.pointerId, track, x: event.clientX, y: event.clientY, start: p, moved: false };
  }
  function slide(event: PointerEvent) {
    if (drag?.pointer !== event.pointerId) return;
    const steps = Math.trunc((event.clientX - drag.x + drag.y - event.clientY) / 18);
    if (!steps && !drag.moved) return;
    drag.moved = true;
    const next = Math.max(0, Math.min(PATTERNS - 1, drag.start + steps));
    if (row && sectionPattern(row, drag.track) !== next) setLane(drag.track, next);
  }
  function up(event: PointerEvent, track: number, p: number) {
    if (drag?.pointer !== event.pointerId) return;
    if (!drag.moved && p < PATTERNS - 1) setLane(track, p + 1);
    drag = null;
  }

  function keys(event: KeyboardEvent, track: number, p: number) {
    const by = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
    if (by === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    setLane(track, Math.max(0, Math.min(PATTERNS - 1, p + by)));
  }

  function steps(track: SongDocument['tracks'][number], p: number) {
    const lane = track.patterns[p] ?? [];
    const columns = Math.min(16, track.length);
    return Array.from({ length: columns }, (_, i) => lane.slice(
      Math.floor(i * track.length / columns), Math.floor((i + 1) * track.length / columns),
    ).some(Boolean));
  }
  // Group keys take a column in the rail; keep the tiles under their tracks.
  const layout = $derived(columnsOf(segments(song, folded)));
</script>

<div class="cx-song-area" style:--col={`${columns.width}px`} style:--col-gap={`${columns.gap}px`}>
  <div class="cx-song-tools" role="group" aria-label="Project">
    <button type="button" class="cx-song-mode" aria-pressed={arrangementMode} disabled={!rows.length}
      title="Play the sections in order instead of looping the current pattern" onclick={() => onArrangementMode(!arrangementMode)}>
      <i class="cf-button-led" aria-hidden="true"></i><span>Song mode</span>
    </button>
    <label class="cx-song-pick cf-screen">
      <span class="cf-doto">SONG</span>
      <select aria-label="Song" value={songId} disabled={busy} onchange={(event) => onSwitchSong(event.currentTarget.value)}>
        {#each library as entry (entry.id)}<option value={entry.id}>{entry.name}</option>{/each}
      </select>
    </label>
    <button type="button" class="cx-len-step is-word" disabled={busy} onclick={onNewSong}>New song</button>
    <button type="button" class="cx-len-step is-word" disabled={busy} onclick={() => projectFile.click()}>Import song</button>
    <button type="button" class="cx-len-step is-word" disabled={busy} onclick={onExportSong}>Export song</button>
    <button type="button" class="cx-len-step is-word" disabled={!wavReady && wavProgress === null && (busy || !rows.length)}
      title="Render the arrangement as 24-bit WAV with a four-second tail" onclick={onWav}>
      {wavReady ? 'Download WAV' : wavProgress === null ? 'Export WAV' : `Cancel ${wavProgress}%`}
    </button>
    <input type="file" accept=".json,.confu-project,application/json" hidden aria-label="Song file" bind:this={projectFile}
      onchange={(event) => {
        const file = event.currentTarget.files?.[0];
        event.currentTarget.value = '';
        if (file) onImportSong(file);
      }} />
    <output class="cx-save label-11" aria-live="polite">{saveStatus}</output>
    {#if canRetrySave}
      <button type="button" class="cx-len-step is-word" onclick={onRetrySave}>Retry save</button>
    {/if}
    <span class="cx-song-spacer"></span>
    <button type="button" class="cx-len-step is-word" disabled={!canUndo || busy} onclick={() => onHistory(false)}>Undo</button>
    <button type="button" class="cx-len-step is-word" disabled={!canRedo || busy} onclick={() => onHistory(true)}>Redo</button>
    <button type="button" class="cx-len-step is-word" aria-pressed={theme === 'stage'} onclick={onTheme}>Stage</button>
    <button type="button" class="cx-len-step is-word" aria-pressed={hints} onclick={onHints}>Keys</button>
    {#if onSettings}<button type="button" class="cx-len-step is-word" aria-haspopup="dialog" aria-label="Open settings" onclick={onSettings}>Settings</button>{/if}
  </div>

  <div class="cx-timeline" data-wheel-x role="listbox" aria-label="Sections" aria-orientation="horizontal">
    {#each rows as r, i (i)}
      {@const now = playing && arrangementMode && at?.index === i}
      <button type="button" class="cx-section" role="option" aria-selected={i === index} class:is-now={now}
        style:--bars={r.bars} style:--progress={now ? at?.progress ?? 0 : 0}
        aria-label={`Section ${i + 1}: ${label(r.pattern)}${r.lanes && Object.keys(r.lanes).length ? ' with track changes' : ''}, ${r.bars} bars`}
        onclick={() => { selected = i; }}>
        <span class="cx-section-num value-11">{String(i + 1).padStart(2, '0')}</span>
        <span class="cx-section-pattern value-13">{label(r.pattern)}{r.lanes && Object.keys(r.lanes).length ? '+' : ''}</span>
        <span class="cx-section-bars label-11">{r.bars} bar{r.bars > 1 ? 's' : ''}</span>
        <i class="cx-section-progress" aria-hidden="true"></i>
      </button>
    {/each}
    <button type="button" class="cx-section is-add" aria-label="Add section" disabled={rows.length >= MAX_ROWS} onclick={add}>+</button>
    <span class="cx-timeline-total cf-doto" aria-label={`${totalBars} bars in all`}>{totalBars} BARS</span>
  </div>

  {#if row}
    <div class="cx-song-grid">
      <section class="cx-song-lanes" bind:this={scroller} aria-label={`Section ${index + 1} patterns`} style:--lanes={layout.length}>
        {#each layout as column (column.kind === 'group' ? `g${column.group.strip.id}` : column.lane.id)}
          {#if column.kind === 'group'}<div class="cx-tile is-group-gap" aria-hidden="true"></div>{:else}
          {@const track = column.lane}
          {@const p = sectionPattern(row, track.id)}
          {@const own = p !== row.pattern}
          <div class="cx-tile" class:is-own={own} style:--cf-led={light(toneOf(track))}>
            <button type="button" class="cx-tile-step" aria-label={`${track.name}: next pattern`} disabled={p >= PATTERNS - 1} onclick={() => setLane(track.id, p + 1)}>▲</button>
            <div class="cx-tile-face cf-screen" role="slider" tabindex="0" data-gesture aria-label={`${track.name} pattern in section ${index + 1}`}
              aria-valuemin={1} aria-valuemax={PATTERNS} aria-valuenow={p + 1} aria-valuetext={label(p)}
              onpointerdown={(event) => down(event, track.id, p)} onpointermove={slide} onpointerup={(event) => up(event, track.id, p)}
              onpointercancel={() => { drag = null; }} onkeydown={(event) => keys(event, track.id, p)}
              ondblclick={() => { setLane(track.id, row.pattern); onSelectTrack(track.id); }}>
              <i class="cx-tile-led" aria-hidden="true"></i>
              <Segments value={String(p + 1).padStart(2, '0')} kind={7} height={30} digits={2} />
              <span class="cx-tile-steps" aria-hidden="true">{#each steps(track, p) as on, s (s)}<b class:is-on={on}></b>{/each}</span>
            </div>
            <button type="button" class="cx-tile-step" aria-label={`${track.name}: previous pattern`} disabled={p <= 0} onclick={() => setLane(track.id, p - 1)}>▼</button>
          </div>
          {/if}
        {/each}
      </section>
      <section class="cx-section-edit" aria-label={`Section ${index + 1}`}>
        <div class="cx-section-screen cf-screen">
          <span class="cf-doto">SECTION {String(index + 1).padStart(2, '0')} / {String(rows.length).padStart(2, '0')}</span>
          <Segments value={label(row.pattern)} kind={14} height={30} digits={3} align="left" />
        </div>
        <div class="cx-section-row" role="group" aria-label="Default pattern" title="Tracks with their own pattern keep it">
          <button type="button" class="cx-len-step" aria-label="Every track: previous pattern" onclick={() => setBase(row.pattern - 1)}>−</button>
          <span class="label-11">Default</span>
          <button type="button" class="cx-len-step" aria-label="Every track: next pattern" onclick={() => setBase(row.pattern + 1)}>+</button>
        </div>
        <div class="cx-section-row" role="group" aria-label="Length">
          <button type="button" class="cx-len-step" aria-label="One bar shorter" disabled={row.bars <= 1} onclick={() => edit((r) => ({ ...r, bars: r.bars - 1 }))}>−</button>
          <span class="value-13" aria-label={`${row.bars} bars`}>{row.bars}<small class="label-11"> bar</small></span>
          <button type="button" class="cx-len-step" aria-label="One bar longer" disabled={row.bars >= MAX_BARS} onclick={() => edit((r) => ({ ...r, bars: r.bars + 1 }))}>+</button>
        </div>
        <div class="cx-section-row" role="group" aria-label="Order">
          <button type="button" class="cx-len-step" aria-label="Move section earlier" disabled={index === 0} onclick={() => move(-1)}>◀</button>
          <button type="button" class="cx-len-step is-word" onclick={add} disabled={rows.length >= MAX_ROWS}>Copy</button>
          <button type="button" class="cx-len-step" aria-label="Move section later" disabled={index === rows.length - 1} onclick={() => move(1)}>▶</button>
        </div>
        <button type="button" class="cx-len-step is-word is-danger" onclick={remove}>Delete section</button>
      </section>
    </div>
  {:else}
    <div class="cx-song-empty">
      <p class="ui-13">A song is a chain of sections. Each one plays a pattern on every track, or a different one per track, for a number of bars.</p>
      <button type="button" class="cx-len-step is-word" onclick={add}>Start with {label(pattern)}</button>
    </div>
  {/if}
</div>
