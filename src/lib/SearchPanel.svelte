<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { searchFiles, type SearchMatch, type SearchRequest, type SearchResults } from "./api";
  import FileIcon from "./FileIcon.svelte";
  import Icon from "./Icon.svelte";

  /** Splits a relative path into the file name and its folder. */
  function split(relative: string) {
    const cut = Math.max(relative.lastIndexOf("/"), relative.lastIndexOf("\\"));
    return { name: relative.slice(cut + 1), dir: relative.slice(0, Math.max(cut, 0)) };
  }

  let {
    root,
    version,
    unsaved,
    onopen,
    onreplace,
  }: {
    root: string;
    version: number;
    unsaved: { path: string; content: string }[];
    onopen: (path: string, match: SearchMatch) => void;
    onreplace: (
      request: SearchRequest,
      replacement: string,
      files: string[],
      summary: string,
    ) => Promise<string>;
  } = $props();

  let query = $state("");
  let matchCase = $state(false);
  let wholeWord = $state(false);
  let regex = $state(false);
  let results = $state<SearchResults | null>(null);
  let collapsed = $state<string[]>([]);
  let error = $state("");
  let busy = $state(false);
  let replacing = $state(false);
  let replacement = $state("");
  let outcome = $state("");
  let working = $state(false);
  /** The query the listed results answer. */
  let listed = $state<SearchRequest | null>(null);
  let field: HTMLInputElement;
  let replaceField = $state<HTMLInputElement>();
  let latest = 0;

  /** Focuses the field, optionally with a new query or on the replacement. */
  export function focus(text = "", replace = false) {
    if (text) query = text;
    if (replace) replacing = true;
    // The new value and the replace field appear after this tick.
    setTimeout(() => {
      const target = replace && query ? replaceField : field;
      target?.focus();
      target?.select();
    });
  }

  // A message about the last replacement holds only for that query.
  $effect(() => {
    void [root, query, matchCase, wholeWord, regex];
    outcome = "";
  });

  // Searches again when the query, the options or the files change.
  $effect(() => {
    void version;
    const request = { root, query, options: { matchCase, wholeWord, regex } };
    const open = unsaved;
    const id = ++latest;
    busy = !!query;
    // An empty field needs no search: nothing is sent to the backend.
    if (!query) {
      results = null;
      listed = request;
      error = "";
      return;
    }
    const timer = setTimeout(async () => {
      try {
        const found = await searchFiles(request, open);
        // A newer search has started meanwhile.
        if (id !== latest) return;
        results = request.query ? found : null;
        listed = request;
        error = "";
      } catch (e) {
        if (id !== latest) return;
        results = null;
        error = String(e);
      }
      busy = false;
    }, 250);
    return () => clearTimeout(timer);
  });

  async function replace(paths: string[], matches: number) {
    if (!listed || busy || working) return;
    const what = paths.length === 1 ? "1 file" : `${paths.length} file`;
    const scope = results?.truncated
      ? `Sostituire tutte le corrispondenze in ${what}? L'elenco è troncato: altri file possono restare.`
      : `Sostituire ${matches === 1 ? "1 corrispondenza" : `${matches} corrispondenze`} in ${what}?`;
    working = true;
    try {
      outcome = await onreplace(listed, replacement, paths, scope);
    } catch (e) {
      outcome = `Sostituzione fallita: ${e}`;
    } finally {
      working = false;
    }
  }

  function toggle(path: string) {
    collapsed = collapsed.includes(path)
      ? collapsed.filter((p) => p !== path)
      : [...collapsed, path];
  }

  function keydown(event: KeyboardEvent) {
    if (!event.altKey || event.ctrlKey) return;
    const key = event.key.toLowerCase();
    if (key === "c") matchCase = !matchCase;
    else if (key === "w") wholeWord = !wholeWord;
    else if (key === "r") regex = !regex;
    else return;
    event.preventDefault();
  }
</script>

<div class="search">
  <div class="fields">
    <button
      class="expand"
      class:open={replacing}
      title="Sostituisci nei file (Ctrl+Shift+H)"
      aria-expanded={replacing}
      onclick={() => (replacing = !replacing)}
    >
      <Icon name="chevron" size={12} stroke={2} />
    </button>
    <div class="inputs">
  <div class="query">
    <span class="lens"><Icon name="search" size={14} /></span>
    <input
      bind:this={field}
      bind:value={query}
      onkeydown={keydown}
      placeholder="Cerca nei file"
      spellcheck="false"
    />
    <div class="toggles">
      <button
        class="toggle"
        class:on={matchCase}
        title="Maiuscole/minuscole (Alt+C)"
        aria-pressed={matchCase}
        onclick={() => (matchCase = !matchCase)}>Aa</button
      >
      <button
        class="toggle word"
        class:on={wholeWord}
        title="Parola intera (Alt+W)"
        aria-pressed={wholeWord}
        onclick={() => (wholeWord = !wholeWord)}>ab</button
      >
      <button
        class="toggle"
        class:on={regex}
        title="Espressione regolare (Alt+R)"
        aria-pressed={regex}
        onclick={() => (regex = !regex)}>.*</button
      >
    </div>
  </div>
      {#if replacing}
        <div class="replace">
          <input
            bind:this={replaceField}
            bind:value={replacement}
            onkeydown={keydown}
            placeholder="Sostituisci con"
            spellcheck="false"
          />
          <button
            class="btn"
            title="Sostituisci in tutti i file elencati"
            disabled={busy || working || !results?.total}
            onclick={() =>
              replace(
                results!.files.map((f) => f.path),
                results!.total,
              )}>Tutto</button
          >
        </div>
      {/if}
    </div>
  </div>
  {#if outcome}
    <div class="summary outcome" role="status">{outcome}</div>
  {/if}

  {#if error}
    <div class="error summary">{error}<CopyButton text={error} /></div>
  {:else if busy}
    <div class="muted summary"><span class="spinner"></span>Ricerca…</div>
  {:else if results}
    <div class="muted summary">
      <strong>{results.total}</strong> risultati in <strong>{results.files.length}</strong> file
      {#if results.truncated}· elenco troncato{/if}
    </div>
  {:else}
    <div class="hint muted">
      <Icon name="search" size={28} stroke={1.2} />
      <span>Scrivi per cercare in tutti i file della cartella.</span>
    </div>
  {/if}

  {#each results?.files ?? [] as file (file.path)}
    {@const parts = split(file.relative)}
    <div class="row">
    <button class="file" title={file.path} onclick={() => toggle(file.path)}>
      <span class="chevron" class:open={!collapsed.includes(file.path)}>
        <Icon name="chevron" size={12} stroke={2} />
      </span>
      <FileIcon name={parts.name} />
      <span class="name">{parts.name}</span>
      <span class="dir">{parts.dir}</span>
      <span class="count">{file.matches.length}</span>
    </button>
    {#if replacing}
      <button
        class="one"
        title="Sostituisci in questo file"
        disabled={busy || working}
        onclick={() => replace([file.path], file.matches.length)}
      >
        <Icon name="check" size={13} stroke={2} />
      </button>
    {/if}
    </div>
    {#if !collapsed.includes(file.path)}
      {#each file.matches as match}
        <button class="match" title="Riga {match.line}" onclick={() => onopen(file.path, match)}>
          {match.before}<mark>{match.hit}</mark>{match.after}
        </button>
      {/each}
    {/if}
  {/each}
</div>

<style>
  .search {
    display: flex;
    flex-direction: column;
    padding: 4px 0 12px;
  }
  .fields {
    display: flex;
    gap: 2px;
    margin: 0 10px 6px 2px;
  }
  .expand {
    display: grid;
    place-items: center;
    width: 16px;
    flex-shrink: 0;
    padding: 0;
    color: var(--muted);
  }
  .expand:hover {
    background: var(--bg-3);
    color: var(--text);
  }
  .expand.open :global(svg) {
    transform: rotate(90deg);
  }
  .inputs {
    display: flex;
    flex: 1;
    min-width: 0;
    flex-direction: column;
    gap: 5px;
  }
  .query {
    position: relative;
    display: flex;
    align-items: center;
  }
  .replace {
    display: flex;
    gap: 5px;
  }
  .replace input {
    padding: 0 9px;
  }
  .outcome {
    line-height: 1.5;
    color: var(--text-2);
  }
  .row {
    display: flex;
    flex-shrink: 0;
  }
  .row:hover {
    background: var(--bg-3);
  }
  .one {
    flex-shrink: 0;
    width: 24px;
    padding: 0;
    color: var(--muted);
  }
  .one:hover {
    color: var(--text);
    background: var(--bg-4);
  }
  .lens {
    position: absolute;
    left: 9px;
    display: grid;
    color: var(--muted);
    pointer-events: none;
  }
  input {
    flex: 1;
    min-width: 0;
    height: 30px;
    padding-left: 30px;
    padding-right: 82px;
  }
  .toggles {
    position: absolute;
    right: 4px;
    display: flex;
    gap: 1px;
  }
  .toggle {
    width: 24px;
    height: 22px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    color: var(--muted);
    font-family: var(--font-mono);
    font-size: 11.5px;
  }
  .toggle:hover {
    color: var(--text);
    background: var(--bg-4);
  }
  .toggle.on {
    color: var(--text);
    background: var(--accent-soft);
    border-color: var(--accent-line);
  }
  .word {
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .summary {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 14px 6px;
    font-size: 12px;
  }
  .summary strong {
    color: var(--text-2);
    font-weight: 600;
  }
  .hint {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 32px 24px;
    text-align: center;
    line-height: 1.5;
    color: var(--muted);
  }
  .spinner {
    width: 11px;
    height: 11px;
    margin-right: 4px;
    border: 1.5px solid var(--line-3);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .file,
  .match {
    display: flex;
    align-items: center;
    width: 100%;
    text-align: left;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    border-radius: 0;
    /* A flex column would otherwise squash the rows. */
    flex-shrink: 0;
  }
  .file {
    gap: 6px;
    height: 26px;
    padding: 0 10px 0 8px;
    color: var(--text);
  }
  .file:hover,
  .match:hover {
    background: var(--bg-3);
  }
  .chevron {
    display: grid;
    place-items: center;
    width: 14px;
    color: var(--muted);
    transition: transform 150ms var(--ease);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  .name {
    flex-shrink: 0;
  }
  .dir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 11.5px;
  }
  .count {
    min-width: 18px;
    padding: 0 6px;
    border-radius: 9px;
    background: var(--bg-4);
    color: var(--text-2);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 16px;
    text-align: center;
  }
  .match {
    display: block;
    height: 24px;
    padding-left: 50px;
    padding-right: 10px;
    line-height: 24px;
    white-space: pre;
    text-overflow: ellipsis;
    color: var(--text-2);
    font-family: var(--font-mono);
    font-size: 12px;
  }
  mark {
    background: rgba(243, 205, 114, 0.22);
    outline: 1px solid rgba(243, 205, 114, 0.4);
    border-radius: 2px;
    color: var(--text);
  }
</style>
