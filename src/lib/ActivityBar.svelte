<script lang="ts" module>
  export type View = "files" | "search" | "git" | "telegram";
</script>

<script lang="ts">
  import type { TelegramStatus } from "./api";
  import Icon from "./Icon.svelte";

  let {
    view,
    hidden,
    changes,
    telegram,
    onselect,
    graph,
    repository,
    ongraph,
    settings,
    onsettings,
    available,
    terminals,
    onterminal,
    browser,
    onbrowser,
  }: {
    view: View;
    /** True when the side bar is closed. */
    hidden: boolean;
    /** Number of Git changes, shown as a badge. */
    changes: number;
    /** Connection state of the Telegram remote control. */
    telegram: TelegramStatus["state"];
    onselect: (view: View) => void;
    /** True when the tab of the commit graph is in front. */
    graph: boolean;
    /** True when the open folder is in a Git repository: without one there is no graph. */
    repository: boolean;
    ongraph: () => void;
    /** True when the settings tab is in front. */
    settings: boolean;
    onsettings: () => void;
    /** False for the views of a feature that is turned off. */
    available: Partial<Record<View, boolean>>;
    /** Number of open terminals, shown as a badge. */
    terminals: number;
    /** Opens a new terminal tab; absent when terminals are turned off. */
    onterminal?: () => void;
    /** True when the browser tab is in front. */
    browser: boolean;
    onbrowser: () => void;
  } = $props();

  const items: { id: View; title: string }[] = [
    { id: "files", title: "Esplora risorse (Ctrl+Shift+E)" },
    { id: "search", title: "Cerca (Ctrl+Shift+F)" },
    { id: "git", title: "Controllo del codice sorgente (Ctrl+Shift+G)" },
    { id: "telegram", title: "Controllo remoto Telegram" },
  ];

  const connection = $derived(
    {
      off: "non collegato",
      connecting: "connessione in corso",
      pairing: "in attesa di abbinamento",
      connected: "connesso",
      error: "non connesso",
    }[telegram],
  );
</script>

<nav class="bar">
  {#each items.filter((item) => available[item.id] !== false) as item (item.id)}
    <button
      class:on={!hidden && view === item.id}
      title={item.id === "telegram" ? `${item.title}: ${connection}` : item.title}
      aria-label={item.id === "telegram" ? `${item.title}: ${connection}` : item.title}
      data-view={item.id}
      onclick={() => onselect(item.id)}
    >
      <Icon name={item.id} size={22} stroke={1.5} />
      {#if item.id === "git" && changes}
        <span class="badge">{changes > 99 ? "99+" : changes}</span>
      {/if}
      {#if item.id === "telegram"}
        <span class="state" data-state={telegram}></span>
      {/if}
    </button>
    {#if item.id === "git"}
      <button
        class:on={graph}
        title={repository ? "Grafo dei commit" : "Grafo dei commit: la cartella non è un repository Git"}
        aria-label="Grafo dei commit"
        data-view="graph"
        disabled={!repository}
        onclick={ongraph}
      >
        <Icon name="graph" size={22} stroke={1.5} />
      </button>
    {/if}
  {/each}
  {#if onterminal}
    <button
      title="Nuovo terminale (Ctrl+Maiusc+`)"
      aria-label={terminals ? `Nuovo terminale, ${terminals} aperti` : "Nuovo terminale"}
      data-view="terminal"
      onclick={onterminal}
    >
      <Icon name="terminal" size={22} stroke={1.5} />
      {#if terminals}
        <span class="badge">{terminals > 99 ? "99+" : terminals}</span>
      {/if}
    </button>
  {/if}
  <button
    class:on={browser}
    title="Browser: la pagina del progetto o un indirizzo web"
    aria-label="Browser"
    data-view="browser"
    onclick={onbrowser}
  >
    <Icon name="globe" size={22} stroke={1.5} />
  </button>
  <button
    class="gear"
    class:on={settings}
    title="Impostazioni (Ctrl+,)"
    aria-label="Impostazioni"
    onclick={onsettings}
  >
    <Icon name="settings" size={22} stroke={1.5} />
  </button>
</nav>

<style>
  .bar {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 4px 0;
    background: var(--bg-0);
    user-select: none;
  }
  button {
    position: relative;
    display: grid;
    place-items: center;
    width: 48px;
    height: 44px;
    border-radius: 0;
    color: var(--muted);
  }
  button:hover:not(:disabled) {
    color: var(--text);
  }
  button.on {
    color: var(--text);
  }
  /* Indicator pill on the left edge of the active view. */
  button::before {
    content: "";
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 2px;
    background: var(--accent);
    opacity: 0;
  }
  button.on::before {
    opacity: 1;
  }
  .gear {
    margin-top: auto;
  }
  .state {
    position: absolute;
    right: 9px;
    bottom: 8px;
    width: 10px;
    height: 10px;
    border: 2px solid var(--bg-0);
    border-radius: 50%;
    background: var(--muted);
  }
  .state[data-state="connecting"],
  .state[data-state="pairing"] {
    background: #f3cd72;
  }
  .state[data-state="connected"] {
    background: #6cc08f;
  }
  .state[data-state="error"] {
    background: #ef7477;
  }
  .badge {
    position: absolute;
    right: 7px;
    top: 7px;
    min-width: 16px;
    padding: 0 4px;
    border-radius: 8px;
    background: var(--accent-strong);
    color: var(--on-accent);
    font-size: 9.5px;
    font-weight: 700;
    line-height: 16px;
    text-align: center;
  }
</style>
