<script lang="ts">
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    value,
    options,
    onchange,
    label,
    placeholder = "Scegli un modello",
    above = false,
    onopen,
    note = "",
    group,
    display = (value: string) => value,
    itemName = display,
  }: {
    value: string;
    options: string[];
    onchange: (value: string) => void;
    /** Name read by screen readers. */
    label: string;
    placeholder?: string;
    /** Opens upwards, for a button at the bottom of a panel. */
    above?: boolean;
    onopen?: () => void;
    /** Shown under the list, e.g. while it is loading. */
    note?: string;
    /** Heading under which an option is listed; options come in the order of their groups. */
    group?: (value: string) => string;
    /** Text of the closed button. */
    display?: (value: string) => string;
    /** Text of an option in the list. */
    itemName?: (value: string) => string;
  } = $props();

  let open = $state(false);
  let query = $state("");
  let index = $state(0);
  let place = $state("");
  let button: HTMLButtonElement;
  let popup = $state<HTMLDivElement>();
  let field = $state<HTMLInputElement>();

  const filtered = $derived(
    options.filter((o) =>
      `${itemName(o)} ${group?.(o) ?? ""}`.toLowerCase().includes(query.trim().toLowerCase()),
    ),
  );
  // Without groups the typed name can be used as it is; with groups a name alone would
  // not say which provider it belongs to.
  const custom = $derived(
    !group && query.trim() && !options.includes(query.trim()) ? query.trim() : null,
  );
  const entries = $derived(custom ? [...filtered, custom] : filtered);

  async function show() {
    const rect = button.getBoundingClientRect();
    const width = Math.min(Math.max(rect.width, 260), window.innerWidth - 8);
    const left = Math.max(4, Math.min(rect.left, window.innerWidth - width - 4));
    const room = above ? rect.top - 8 : window.innerHeight - rect.bottom - 8;
    place = [
      `left:${left}px`,
      `width:${width}px`,
      `max-height:${Math.min(320, room)}px`,
      above ? `bottom:${window.innerHeight - rect.top + 4}px` : `top:${rect.bottom + 4}px`,
    ].join(";");
    query = "";
    index = Math.max(0, options.indexOf(value));
    open = true;
    onopen?.();
    await tick();
    field?.focus();
    reveal();
  }

  function hide() {
    open = false;
  }

  function choose(next: string) {
    hide();
    button.focus();
    onchange(next);
  }

  function reveal() {
    popup?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }

  async function keydown(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      hide();
      button.focus();
    } else if (event.key === "Enter") {
      event.preventDefault();
      if (entries[index]) choose(entries[index]);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!entries.length) return;
      const step = event.key === "ArrowDown" ? 1 : -1;
      index = (index + step + entries.length) % entries.length;
      await tick();
      reveal();
    } else if (event.key === "Tab") {
      hide();
    }
  }
</script>

<svelte:window
  onpointerdown={(event) => {
    const target = event.target as Node;
    if (open && !popup?.contains(target) && !button.contains(target)) hide();
  }}
  onblur={hide}
  onresize={hide}
/>

<div class="dropdown">
  <button
    bind:this={button}
    type="button"
    class="toggle"
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-label={label}
    title={value ? display(value) : placeholder}
    onclick={() => (open ? hide() : show())}
  >
    <span class:muted={!value}>{value ? display(value) : placeholder}</span>
    <span class="down"><Icon name="chevron" size={11} stroke={2} /></span>
  </button>

  {#if open}
    <div class="popup" bind:this={popup} style={place}>
      <input
        bind:this={field}
        bind:value={query}
        oninput={() => (index = 0)}
        onkeydown={keydown}
        spellcheck="false"
        aria-label="Filtra i modelli"
        placeholder="Filtra o scrivi un nome…"
      />
      <div class="list" role="listbox" aria-label={label}>
        {#each entries as entry, i (entry)}
          {#if group && entry !== custom && (i === 0 || group(entries[i - 1]) !== group(entry))}
            <span class="heading">{group(entry) || "Altri"}</span>
          {/if}
          <button
            type="button"
            role="option"
            aria-selected={i === index}
            tabindex="-1"
            onclick={() => choose(entry)}
            onpointerenter={() => (index = i)}
          >
            <span class="name">{entry === custom ? `Usa «${entry}»` : itemName(entry)}</span>
            {#if entry === value}<Icon name="check" size={13} />{/if}
          </button>
        {:else}
          {#if !note}<span class="empty muted">Nessun modello. Scrivi il nome.</span>{/if}
        {/each}
      </div>
      {#if note}<span class="empty muted">{note}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .dropdown {
    min-width: 0;
  }
  .toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    height: 28px;
    padding: 0 9px;
    border: 1px solid var(--line-2);
    background: var(--bg-3);
    color: var(--text);
  }
  .toggle:hover {
    border-color: var(--line-3);
  }
  .toggle span:first-child,
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .down {
    display: grid;
    transform: rotate(90deg);
    color: var(--muted);
  }
  .popup {
    position: fixed;
    z-index: 20;
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 4px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    background: var(--bg-3);
    box-shadow: var(--shadow);
    user-select: none;
    cursor: default;
  }
  .popup input {
    flex-shrink: 0;
    background: var(--bg-1);
  }
  .list {
    overflow-y: auto;
    min-height: 0;
  }
  .list button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    width: 100%;
    padding: 5px 10px;
    text-align: left;
    color: var(--text);
  }
  .list button[aria-selected="true"] {
    background: var(--accent-soft);
  }
  .empty {
    display: block;
    padding: 5px 10px;
  }
  .heading {
    display: block;
    padding: 6px 10px 2px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
</style>
