<script lang="ts">
  let { label, pressed, hint, disabled = false, onHold, onDrag }: {
    label: string;
    pressed?: boolean;
    hint?: string;
    disabled?: boolean;
    onHold: (pressed: boolean, source: string) => void;
    /** Pointer travel in CSS px since the press, while it is held. */
    onDrag?: (dx: number, dy: number) => void;
  } = $props();
  let active = $state(false);
  let origin: { id: number; x: number; y: number } | null = null;

  function hold(value: boolean, source: string) {
    active = value;
    onHold(value, source);
  }

  function pointerRelease(event: PointerEvent) {
    if (origin?.id === event.pointerId) origin = null;
    hold(false, `pointer:${event.pointerId}`);
  }
</script>

<button type="button" class="gb-text-key" style:touch-action={onDrag ? 'none' : undefined} {disabled} aria-pressed={pressed ?? active} title={hint}
  onpointerdown={(event) => {
    if (event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    origin = { id: event.pointerId, x: event.clientX, y: event.clientY };
    hold(true, `pointer:${event.pointerId}`);
  }}
  onpointermove={(event) => {
    if (onDrag && origin?.id === event.pointerId) onDrag(event.clientX - origin.x, event.clientY - origin.y);
  }}
  onpointerup={pointerRelease} onpointercancel={pointerRelease} onlostpointercapture={pointerRelease}
  onblur={() => hold(false, 'button-key')}
  onkeydown={(event) => {
    if (event.key !== ' ' && event.key !== 'Enter') return;
    event.preventDefault();
    event.stopPropagation();
    if (!event.repeat) hold(true, 'button-key');
  }}
  onkeyup={(event) => {
    if (event.key === ' ' || event.key === 'Enter') hold(false, 'button-key');
  }}>{label}</button>
