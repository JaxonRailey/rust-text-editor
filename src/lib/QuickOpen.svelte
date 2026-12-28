<!-- "Open by name" (Ctrl+P): a box over the editor with the files of the project. -->
<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { onMount, tick } from "svelte";
  import { projectFiles } from "./api";
  import FileIcon from "./FileIcon.svelte";
  import { findFiles, parseQuery } from "./quickOpen";

  let {
    root,
    recent,
    onpick,
    onclose,
  }: {
    root: string;
    /** Files used in this session, the last one first: paths in the project, with "/". */
    recent: string[];
    onpick: (path: string, line: number | null) => void;
    onclose: () => void;
  } = $props();

  let text = $state("");
  let files = $state.raw<string[] | null>(null);
  let failed = $state("");
  let active = $state(0);
  let field: HTMLInputElement;
  let list = $state<HTMLDivElement>();

  const query = $derived(parseQuery(text));
  // The recent files are there at once, before the project has been read.
  const found = $derived(findFiles(files ?? recent, query.words, recent));

  onMount(() => {
    const opener = document.activeElement;
    let open = true;
    field.focus();
    projectFiles(root).then(
      (all) => open && (files = all),
      (e) => open && (failed = String(e)),
    );
    return () => {
      open = false;
      // A chosen file takes the focus by itself.
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  });

  function pick(path: string | undefined) {
    if (!path) return;
    const { line } = query;
    onclose();
    onpick(path, line);
  }

  function keydown(event: KeyboardEvent) {
    if (event.isComposing) return;
    const last = found.length - 1;
    const moves: Record<string, number> = {
      ArrowDown: active >= last ? 0 : active + 1,
      ArrowUp: active <= 0 ? last : active - 1,
      PageDown: Math.min(last, active + 10),
      PageUp: Math.max(0, active - 10),
    };
    if (event.key === "Escape") onclose();
    else if (event.key === "Enter") pick(found[active]);
    else if (event.key in moves) {
      active = Math.max(0, moves[event.key]);
      void tick().then(() => list?.children[active]?.scrollIntoView({ block: "nearest" }));
    } else if (event.key !== "Tab") return;
    // Tab stays here: nothing behind the box takes the focus.
    event.preventDefault();
  }

  const nameOf = (path: string) => path.slice(path.lastIndexOf("/") + 1);
  const folderOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="behind" onpointerdown={(event) => event.target === event.currentTarget && onclose()}>
  <div class="box" role="dialog" aria-modal="true" aria-label="Apri un file per nome">
    <input
      bind:this={field}
      bind:value={text}
      placeholder="Nome del file, anche con la riga: main.rs:20"
      spellcheck="false"
      role="combobox"
      aria-label="Nome del file"
      aria-expanded="true"
      aria-controls="quick-open-list"
      aria-activedescendant={found.length ? `quick-open-${active}` : undefined}
      oninput={() => (active = 0)}
      onkeydown={keydown}
    />
    <div class="list" id="quick-open-list" role="listbox" aria-label="File" bind:this={list}>
      {#each found as path, i (path)}
        <!-- The keys are handled in the text field, which keeps the focus. -->
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div
          class="item"
          class:active={i === active}
          id="quick-open-{i}"
          role="option"
          tabindex="-1"
          aria-selected={i === active}
          title={path}
          onpointerdown={(event) => event.preventDefault()}
          onclick={() => pick(path)}
        >
          <FileIcon name={nameOf(path)} size={15} />
          <span class="name">{nameOf(path)}</span>
          <span class="folder">{folderOf(path)}</span>
        </div>
      {/each}
    </div>
    {#if failed}
      <p data-error class="note">{failed}<CopyButton text={failed} /></p>
    {:else if !found.length}
      <p class="note">{files ? "Nessun file con questo nome." : "Lettura dei file…"}</p>
    {/if}
  </div>
</div>

<style>
  .behind {
    position: fixed;
    inset: 0;
    z-index: 50;
  }
  .box {
    width: min(620px, calc(100vw - 48px));
    margin: 44px auto 0;
    padding: 8px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    background: var(--bg-3);
    box-shadow: var(--shadow);
  }
  input {
    width: 100%;
  }
  .list {
    max-height: min(420px, 60vh);
    margin-top: 6px;
    overflow-y: auto;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 8px;
    border-radius: var(--radius);
    cursor: pointer;
    white-space: nowrap;
    user-select: none;
  }
  .item:hover {
    background: var(--bg-4);
  }
  .item.active {
    background: var(--accent-soft);
  }
  .folder {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 12px;
  }
  .note {
    margin: 8px;
    color: var(--muted);
  }
</style>
