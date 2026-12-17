<script lang="ts" module>
  export interface Item {
    label: string;
    keys?: string;
    disabled?: boolean;
    run: () => void;
  }
</script>

<script lang="ts">
  import { tick } from "svelte";

  let menu = $state<{ x: number; y: number; items: Item[] } | null>(null);
  let box = $state<HTMLDivElement>();
  let opener: HTMLElement | null = null;

  /** Opens the menu at the pointer, instead of the one of the webview. */
  export async function show(event: MouseEvent, items: Item[], anchor?: "above" | "below") {
    event.preventDefault();
    event.stopPropagation();
    opener = event.currentTarget as HTMLElement;
    const rect = anchor && opener.getBoundingClientRect();
    menu = {
      x: rect ? rect.left : event.clientX,
      y: rect ? rect.bottom + 4 : event.clientY,
      items,
    };
    await tick();
    if (!menu || !box) return;
    if (rect && anchor === "above") menu.y = Math.max(4, rect.top - box.offsetHeight - 4);
    // Keep the menu inside the window.
    menu.x = Math.min(menu.x, window.innerWidth - box.offsetWidth - 4);
    menu.y = Math.min(menu.y, window.innerHeight - box.offsetHeight - 4);
    box.querySelector<HTMLButtonElement>("button:enabled")?.focus();
  }

  export function close() {
    menu = null;
  }

  function choose(item: Item) {
    menu = null;
    item.run();
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      menu = null;
      opener?.focus();
      return;
    }
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (!step || !box) return;
    event.preventDefault();
    const buttons = [...box.querySelectorAll<HTMLButtonElement>("button:enabled")];
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
    buttons[(index + step + buttons.length) % buttons.length]?.focus();
  }
</script>

<!-- A click anywhere else closes the menu. -->
<svelte:window
  onpointerdown={(event) => {
    if (menu && !box?.contains(event.target as Node)) menu = null;
  }}
  onblur={close}
  onresize={close}
/>

{#if menu}
  <div
    class="menu"
    role="menu"
    tabindex="-1"
    bind:this={box}
    style:left="{menu.x}px"
    style:top="{menu.y}px"
    onkeydown={keydown}
    oncontextmenu={(event) => event.preventDefault()}
  >
    {#each menu.items as item (item.label)}
      <button role="menuitem" disabled={item.disabled} onclick={() => choose(item)}>
        <span>{item.label}</span>
        {#if item.keys}<span class="keys">{item.keys}</span>{/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .menu {
    position: fixed;
    z-index: 20;
    min-width: 170px;
    max-height: calc(100vh - 8px);
    overflow-y: auto;
    padding: 4px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    background: var(--bg-3);
    box-shadow: var(--shadow);
    user-select: none;
  }
  .menu button {
    display: flex;
    justify-content: space-between;
    gap: 24px;
    width: 100%;
    padding: 5px 10px;
    text-align: left;
    white-space: nowrap;
  }
  .menu button:enabled:hover,
  .menu button:focus-visible {
    background: var(--accent-soft);
  }
  .keys {
    color: var(--muted);
  }
</style>
