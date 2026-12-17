<script lang="ts">
  // Drag handle on the inner edge of a side panel.
  // edge "right": the handle sits on the panel's right edge (left panel).
  // edge "left": the handle sits on the panel's left edge (right panel).
  let {
    width = $bindable(),
    edge,
    min,
    max,
    initial,
    label,
  }: {
    width: number;
    edge: "left" | "right";
    min: number;
    /** Largest width allowed right now. */
    max: () => number;
    /** Width restored by a double click. */
    initial: number;
    label: string;
  } = $props();

  let dragging = $state(false);
  let startX = 0;
  let startWidth = 0;

  // While dragging, the whole window keeps the resize cursor and no text gets selected.
  $effect(() => {
    document.body.classList.toggle("resizing", dragging);
    return () => document.body.classList.remove("resizing");
  });

  const clamp = (value: number) => Math.round(Math.max(min, Math.min(max(), value)));

  function down(event: PointerEvent) {
    if (event.button !== 0) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    dragging = true;
    startX = event.clientX;
    // The shown width can be smaller than the saved one in a narrow window.
    startWidth = (event.currentTarget as HTMLElement).parentElement?.getBoundingClientRect().width ?? width;
  }

  function move(event: PointerEvent) {
    if (!dragging) return;
    const delta = event.clientX - startX;
    width = clamp(startWidth + (edge === "right" ? delta : -delta));
  }

  function up(event: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
  }

  function keydown(event: KeyboardEvent) {
    const step = event.shiftKey ? 50 : 10;
    const grow = edge === "right" ? "ArrowRight" : "ArrowLeft";
    const shrink = edge === "right" ? "ArrowLeft" : "ArrowRight";
    if (event.key === grow) width = clamp(width + step);
    else if (event.key === shrink) width = clamp(width - step);
    else if (event.key === "Home") width = min;
    else if (event.key === "End") width = clamp(Infinity);
    else return;
    event.preventDefault();
  }
</script>

<!-- A focusable separator is an interactive ARIA widget (WAI-ARIA "Window Splitter"). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="resizer {edge}"
  class:dragging
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuenow={width}
  aria-valuemin={min}
  tabindex="0"
  title="Trascina per ridimensionare · doppio clic per ripristinare"
  onpointerdown={down}
  onpointermove={move}
  onpointerup={up}
  onpointercancel={up}
  ondblclick={() => (width = clamp(initial))}
  onkeydown={keydown}
></div>

<style>
  .resizer {
    position: absolute;
    top: 0;
    bottom: 0;
    z-index: 10;
    width: 7px;
    cursor: col-resize;
    touch-action: none;
  }
  .resizer.right {
    right: -4px;
  }
  .resizer.left {
    left: -4px;
  }
  /* A 2px line in the middle of the hit area, shown on hover and while dragging. */
  .resizer::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 2.5px;
    width: 2px;
    background: transparent;
    transition: background-color var(--fast);
  }
  .resizer:hover::after,
  .resizer.dragging::after,
  .resizer:focus-visible::after {
    background: var(--accent);
    transition-delay: 0.15s;
  }
  .resizer.dragging::after {
    transition-delay: 0s;
  }
  .resizer:focus-visible {
    outline: none;
  }
  :global(body.resizing) {
    cursor: col-resize;
    user-select: none;
  }
  :global(body.resizing iframe) {
    pointer-events: none;
  }
</style>
