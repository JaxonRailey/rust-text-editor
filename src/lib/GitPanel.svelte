<script lang="ts">
  import {
    gitBranches,
    gitCommit,
    gitDiscard,
    gitStage,
    gitUnstagePaths,
    gitCreateBranch,
    gitSwitch,
    gitInit,
    gitPull,
    gitPush,
    gitStatus,
    type Change,
    type GitStatus,
  } from "./api";
  import { ask } from "./dialogs.svelte";
  import BranchName from "./BranchName.svelte";
  import ContextMenu from "./ContextMenu.svelte";
  import FileIcon from "./FileIcon.svelte";
  import { changeTree, type ChangeNode } from "./gitView";
  import Icon from "./Icon.svelte";

  let {
    root,
    version,
    oncount,
    onbranch,
    onchanged,
    onindex,
    onbeforeswitch,
    ongraph,
    ondiff,
    diffPath = null,
    diffStaged = false,
  }: {
    root: string;
    version: number;
    oncount: (changes: number) => void;
    /** Current branch, or null outside a repository. */
    onbranch?: (branch: string | null) => void;
    /** Files or history changed: the explorer, the tabs and the graph must reload. */
    onchanged?: () => void;
    /** Files went into or out of the index: the open diffs must mark their lines again. */
    onindex?: () => void;
    /** Asked before changing branch; false cancels. */
    onbeforeswitch?: () => Promise<boolean>;
    ongraph?: () => void;
    /** Opens the changes of a file in the editor, side by side. */
    ondiff?: (repo: string, change: Change, staged: boolean) => void;
    /** Path of the change whose diff is in front. */
    diffPath?: string | null;
    /** True when that diff is the one of the staged changes. */
    diffStaged?: boolean;
  } = $props();

  let status = $state<GitStatus | null>(null);
  let loaded = $state(false);
  let collapsed = $state<string[]>([]);
  let message = $state("");
  let error = $state("");
  let busy = $state(false);
  /** Operation in progress, shown while busy. */
  let running = $state("");
  /** Why the last reading of the status failed; it goes away at the next good one. */
  let loadError = $state("");
  const shownError = $derived(error || loadError);
  let reading = 0;

  async function refresh() {
    const mine = ++reading;
    try {
      const next = await gitStatus(root);
      // An older reading that ends late must not replace a newer one.
      if (mine !== reading) return;
      status = next;
      loadError = "";
    } catch (e) {
      if (mine !== reading) return;
      loadError = String(e);
    }
    loaded = true;
  }

  $effect(() => {
    void version;
    void root;
    refresh();
  });

  $effect(() => oncount(status?.changes.length ?? 0));
  $effect(() => onbranch?.(status?.branch ?? null));

  /** Porcelain codes of the files with a merge conflict. */
  const CONFLICTS = new Set(["DD", "AU", "UD", "UA", "DU", "AA", "UU"]);

  const labels: Record<string, [string, string, string]> = {
    M: ["M", "modified", "Modificato"],
    A: ["A", "added", "Aggiunto"],
    D: ["D", "deleted", "Eliminato"],
    R: ["R", "renamed", "Rinominato"],
    C: ["C", "renamed", "Copiato"],
    U: ["!", "deleted", "In conflitto"],
    "?": ["U", "added", "Non tracciato"],
  };

  /** Letter, colour class and description of a porcelain status code. */
  function badge(code: string) {
    const key = CONFLICTS.has(code) ? "U" : (code.trim()[0] ?? "M");
    return labels[key] ?? [code.trim(), "modified", code];
  }

  /** True when the index differs from HEAD for the file. */
  const inIndex = (c: Change) => !CONFLICTS.has(c.code) && "MARCD".includes(c.code[0]);
  /** True when the working copy differs from the index, or the file is new or in conflict. */
  const inTree = (c: Change) => c.code === "??" || CONFLICTS.has(c.code) || c.code[1] !== " ";
  const stagedChanges = $derived(status?.changes.filter(inIndex) ?? []);
  const unstagedChanges = $derived(status?.changes.filter(inTree) ?? []);
  const stagedTree = $derived(changeTree(stagedChanges));
  const unstagedTree = $derived(changeTree(unstagedChanges));

  /** The code to show for a file in a section: what the index or the working copy has. */
  const sideCode = (c: Change, staged: boolean) =>
    c.code === "??" || CONFLICTS.has(c.code) ? c.code : staged ? `${c.code[0]} ` : ` ${c.code[1]}`;

  const pathsOf = (changes: Change[]) =>
    changes.flatMap((c) => (c.orig_path ? [c.path, c.orig_path] : [c.path]));

  /** Puts files in the index, or takes them out. */
  function move(changes: Change[], toIndex: boolean) {
    if (!status || !changes.length) return;
    const repo = status.root;
    const paths = pathsOf(changes);
    return run(
      toIndex ? "Stage in corso…" : "Rimozione dallo stage…",
      async () => {
        await (toIndex ? gitStage(repo, paths) : gitUnstagePaths(repo, paths));
        onindex?.();
      },
    );
  }

  /** Throws away the changes of the working copy, after asking: it cannot be undone. */
  async function discard(changes: Change[], what: string) {
    if (!status || !changes.length) return;
    const repo = status.root;
    const fresh = changes.filter((c) => c.code === "??").length;
    const text =
      `Scartare le modifiche a ${what}? Non si può annullare.` +
      (fresh ? ` ${fresh === 1 ? "Il file nuovo verrà eliminato" : `I ${fresh} file nuovi verranno eliminati`}.` : "");
    if (!(await ask(text, { title: "Scarta le modifiche", okLabel: "Scarta", cancelLabel: "Annulla", kind: "warning" }))) return;
    const paths = changes.map((c) => c.path);
    await run("Scarto le modifiche…", async () => {
      await gitDiscard(repo, paths);
      onchanged?.();
      onindex?.();
    });
  }

  function toggleCollapse(path: string) {
    collapsed = collapsed.includes(path)
      ? collapsed.filter((p) => p !== path)
      : [...collapsed, path];
  }

  let branchMenu: ContextMenu;
  /** True while the name of a new branch is being typed. */
  let naming = $state(false);

  async function showBranches(event: MouseEvent) {
    if (!status) return;
    const repo = status.root;
    // The event loses its target after the await.
    const button = event.currentTarget;
    let list;
    try {
      list = await gitBranches(repo);
    } catch (e) {
      error = String(e);
      return;
    }
    Object.defineProperty(event, "currentTarget", { value: button, configurable: true });
    void branchMenu.show(event, [
      { label: "Nuovo branch…", run: () => (naming = true) },
      ...list.map((b) => ({
        label: b.remote ? `${b.name} (remoto)` : b.name,
        keys: b.current ? "attuale" : undefined,
        disabled: b.current,
        run: () => void switchTo(b.name, b.remote),
      })),
    ], "below");
  }

  async function switchTo(name: string, remote: boolean) {
    if (!status || (onbeforeswitch && !(await onbeforeswitch()))) return;
    const repo = status.root;
    await run("Cambio di branch…", () => gitSwitch(repo, name, remote), true);
  }

  async function createBranch(name: string) {
    naming = false;
    if (!status) return;
    const repo = status.root;
    await run("Creazione del branch…", () => gitCreateBranch(repo, name, null), true);
  }

  function showDiff(change: Change, staged: boolean) {
    if (status) ondiff?.(status.root, change, staged);
  }

  function commit() {
    if (!status) return;
    const repo = status.root;
    return run("Commit in corso…", async () => {
      await gitCommit(repo, message);
      message = "";
    }, true);
  }

  /** Runs one Git operation at a time, then reloads the status. */
  async function run(label: string, action: () => Promise<void>, filesChanged = false) {
    if (busy) return;
    busy = true;
    running = label;
    try {
      await action();
      error = "";
      if (filesChanged) onchanged?.();
    } catch (e) {
      error = String(e);
    }
    await refresh();
    busy = false;
    running = "";
  }

  const init = () => run("Inizializzazione…", () => gitInit(root), true);
  const push = () => status && run("Push in corso…", () => gitPush(status!.root), true);
  const pull = () => status && run("Pull in corso…", () => gitPull(status!.root), true);

</script>

{#snippet node(item: ChangeNode, depth: number, staged: boolean)}
  {#if item.kind === "dir"}
    {@const key = `${staged ? "s" : "u"}:${item.path}`}
    {@const open = !collapsed.includes(key)}
    <div
      class="row"
      style:padding-left="{depth * 24 + 6}px"
      style:background-size="{depth * 24}px 100%"
    >
      <button
        class="path"
        title={open ? "Chiudi la cartella" : "Apri la cartella"}
        aria-label="{open ? 'Chiudi' : 'Apri'} la cartella {item.path}"
        aria-expanded={open}
        onclick={() => toggleCollapse(key)}
      >
        <span class="chevron" class:open><Icon name="chevron" size={12} stroke={2} /></span>
        <FileIcon name={item.name} dir {open} />
        <span class="name">{item.name}</span>
      </button>
      {#if !staged}
        <button
          class="act danger"
          title="Scarta le modifiche della cartella"
          aria-label="Scarta le modifiche di {item.path}"
          disabled={busy}
          onclick={() => discard(item.changes, `la cartella ${item.name}`)}
        >
          <Icon name="undo" size={14} stroke={2} />
        </button>
      {/if}
      <button
        class="act"
        title={staged ? "Rimuovi tutta la cartella dallo stage" : "Metti in stage tutta la cartella"}
        aria-label="{staged ? 'Rimuovi dallo stage' : 'Metti in stage'} {item.path}"
        disabled={busy}
        onclick={() => move(item.changes, !staged)}
      >
        <Icon name={staged ? "minus" : "plus"} size={14} stroke={2} />
      </button>
      <span class="code"></span>
    </div>
    {#if open}
      {#each item.children as child (child.kind === "dir" ? `d:${child.path}` : `f:${child.change.path}`)}
        {@render node(child, depth + 1, staged)}
      {/each}
    {/if}
  {:else}
    {@const change = item.change}
    {@const [letter, kind, label] = badge(sideCode(change, staged))}
    <div
      class="row"
      class:active={diffPath === change.path && diffStaged === staged}
      style:padding-left="{depth * 24 + 6}px"
      style:background-size="{depth * 24}px 100%"
    >
      <button
        class="path"
        title="{change.path} — {staged ? 'mostra le modifiche in stage' : 'mostra le modifiche non in stage'}"
        onclick={() => showDiff(change, staged)}
      >
        <span class="chevron"></span>
        <FileIcon name={item.name} />
        <span class="name {kind}" class:struck={kind === "deleted"}>{item.name}</span>
      </button>
      {#if !staged}
        <button
          class="act danger"
          title="Scarta le modifiche"
          aria-label="Scarta le modifiche di {change.path}"
          disabled={busy}
          onclick={() => discard([change], item.name)}
        >
          <Icon name="undo" size={14} stroke={2} />
        </button>
      {/if}
      <button
        class="act"
        title={staged ? "Rimuovi dallo stage" : "Metti in stage"}
        aria-label="{staged ? 'Rimuovi dallo stage' : 'Metti in stage'} {change.path}"
        disabled={busy}
        onclick={() => move([change], !staged)}
      >
        <Icon name={staged ? "minus" : "plus"} size={14} stroke={2} />
      </button>
      <span class="code {kind}" title={label}>{letter}</span>
    </div>
  {/if}
{/snippet}

<div class="git">
  {#if status}
    <div class="branch">
      <button
        class="branch-name"
        title={status.upstream
          ? `${status.branch} → ${status.upstream}. Cambia o crea un branch`
          : `${status.branch}. Cambia o crea un branch`}
        disabled={busy}
        onclick={showBranches}
      >
        <Icon name="branch" size={14} />
        <span>{status.branch}</span>
        <span class="down"><Icon name="chevron" size={11} stroke={2} /></span>
      </button>
      <button class="icon-btn" title="Apri il grafo dei commit" onclick={() => ongraph?.()}>
        <Icon name="graph" size={14} />
      </button>
      <button
        class="icon-btn sync"
        title={status.upstream
          ? `Pull da ${status.upstream}${status.behind ? ` (${status.behind} da ricevere)` : ""}`
          : "Pull: nessun ramo remoto collegato"}
        disabled={busy || !status.upstream}
        onclick={pull}
      >
        <Icon name="arrow-down" size={14} />{#if status.behind}<span>{status.behind}</span>{/if}
      </button>
      <button
        class="icon-btn sync"
        title={status.upstream
          ? `Push su ${status.upstream}${status.ahead ? ` (${status.ahead} da inviare)` : ""}`
          : status.has_remote
            ? "Push: crea il ramo sul remote e lo collega"
            : "Push: nessun remote configurato"}
        disabled={busy || !status.has_remote}
        onclick={push}
      >
        <Icon name="arrow-up" size={14} />{#if status.ahead}<span>{status.ahead}</span>{/if}
      </button>
      <button class="icon-btn" title="Aggiorna" disabled={busy} onclick={() => { error = ""; refresh(); }}>
        <Icon name="refresh" size={14} />
      </button>
    </div>
    {#if naming}
      <div class="naming"><BranchName onsubmit={createBranch} oncancel={() => (naming = false)} /></div>
    {/if}
    {#if running}<div class="running">{running}</div>{/if}
    <div class="composer">
      <textarea
        rows="3"
        placeholder="Messaggio di commit"
        bind:value={message}
        onkeydown={(event) => {
          if (event.ctrlKey && event.key === "Enter" && !busy && message.trim() && stagedChanges.length) {
            commit();
          }
        }}></textarea>
      <button
        class="btn primary commit"
        disabled={busy || !message.trim() || !stagedChanges.length}
        onclick={commit}
      >
        <Icon name="check" size={14} stroke={2.2} />
        Commit{stagedChanges.length ? ` di ${stagedChanges.length} file` : ""}
        <kbd>Ctrl+Invio</kbd>
      </button>
    </div>
    {#if stagedChanges.length}
      <div class="section">
        <span>In stage</span>
        <span class="head-actions">
          <button
            class="act shown"
            title="Rimuovi tutto dallo stage"
            aria-label="Rimuovi tutto dallo stage"
            disabled={busy}
            onclick={() => move(stagedChanges, false)}
          >
            <Icon name="minus" size={14} stroke={2} />
          </button>
          <span class="count">{stagedChanges.length}</span>
        </span>
      </div>
      <div class="list">
        {#each stagedTree as item (item.kind === "dir" ? `d:${item.path}` : `f:${item.change.path}`)}
          {@render node(item, 0, true)}
        {/each}
      </div>
    {/if}
    <div class="section">
      <span>Modifiche</span>
      <span class="head-actions">
        {#if unstagedChanges.length}
          <button
            class="act shown danger"
            title="Scarta tutte le modifiche"
            aria-label="Scarta tutte le modifiche"
            disabled={busy}
            onclick={() => discard(unstagedChanges, "tutti i file")}
          >
            <Icon name="undo" size={14} stroke={2} />
          </button>
          <button
            class="act shown"
            title="Metti in stage tutto"
            aria-label="Metti in stage tutto"
            disabled={busy}
            onclick={() => move(unstagedChanges, true)}
          >
            <Icon name="plus" size={14} stroke={2} />
          </button>
        {/if}
        <span class="count">{unstagedChanges.length}</span>
      </span>
    </div>
    <div class="list">
      {#each unstagedTree as item (item.kind === "dir" ? `d:${item.path}` : `f:${item.change.path}`)}
        {@render node(item, 0, false)}
      {:else}
        <div class="empty">
          <Icon name="check" size={28} stroke={1.3} />
          <span>
            {stagedChanges.length
              ? "Tutte le modifiche sono in stage."
              : "Nessuna modifica. L'albero di lavoro è pulito."}
          </span>
        </div>
      {/each}
    </div>
  {:else if loaded && !shownError}
    <div class="empty">
      <Icon name="git" size={30} stroke={1.2} />
      <span>La cartella non è un repository Git.</span>
      <button class="btn primary" disabled={busy} onclick={init}>
        <Icon name="plus" size={14} stroke={2} />
        Inizializza repository
      </button>
    </div>
  {/if}
  {#if shownError}<div class="error">{shownError}</div>{/if}
</div>

<ContextMenu bind:this={branchMenu} />

<style>
  .git {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 0 12px;
  }
  .branch {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 10px;
    padding: 2px;
    /* In a narrow panel the buttons go under the name. */
    flex-wrap: wrap;
    justify-content: flex-end;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-2);
    color: var(--accent);
  }
  .branch-name {
    flex: 1 1 120px;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
  }
  .branch-name:hover:not(:disabled) {
    background: var(--bg-4);
  }
  .branch-name span:not(.down) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 600;
  }
  .down {
    display: grid;
    color: var(--muted);
    transform: rotate(90deg);
  }
  .naming {
    margin: 0 10px;
  }
  .composer {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0 10px;
  }
  textarea {
    resize: vertical;
    min-height: 64px;
    line-height: 1.45;
  }
  .commit {
    height: 30px;
  }
  .sync {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: auto;
    min-width: 26px;
    gap: 2px;
    padding: 0 5px;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .running {
    margin: 0 14px;
    color: var(--muted);
    font-size: 11.5px;
  }
  .commit kbd {
    margin-left: auto;
    background: rgba(255, 255, 255, 0.14);
    border-color: rgba(255, 255, 255, 0.12);
    color: var(--on-accent);
    font-size: 10px;
  }
  .section {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 4px;
    padding: 0 14px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .count {
    min-width: 18px;
    padding: 0 6px;
    border-radius: 9px;
    background: var(--bg-4);
    color: var(--text-2);
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
    letter-spacing: 0;
  }
  /* Same look as the file explorer: 24px per level, with indent guides. */
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding-right: 12px;
    color: var(--text-2);
    background-image: repeating-linear-gradient(
      to right,
      transparent 0 13px,
      var(--line-2) 13px 14px,
      transparent 14px 24px
    );
    background-repeat: no-repeat;
  }
  .row:hover {
    background-color: var(--bg-3);
    color: var(--text);
  }
  .row.active {
    background-color: var(--accent-soft);
    color: var(--text);
  }
  /* The + or − of a row shows when the pointer is over it. */
  .act {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 20px;
    height: 20px;
    border-radius: var(--radius);
    color: var(--muted);
    opacity: 0;
  }
  .row:hover .act,
  .act:focus-visible,
  .act.shown {
    opacity: 1;
  }
  .act:hover:not(:disabled) {
    background: var(--bg-5);
    color: var(--text);
  }
  .act.danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--red) 16%, transparent);
    color: var(--red);
  }
  .head-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .path {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    text-align: left;
    white-space: nowrap;
    border-radius: 0;
  }
  .chevron {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    color: var(--muted);
    transition: transform 150ms var(--ease);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .struck {
    text-decoration: line-through;
    text-decoration-color: var(--red);
  }
  .dir {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 11.5px;
  }
  .code {
    width: 14px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 700;
    text-align: center;
  }
  .modified {
    color: var(--yellow);
  }
  .added {
    color: var(--green);
  }
  .deleted {
    color: var(--red);
  }
  .renamed {
    color: var(--cyan);
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 28px 24px;
    color: var(--muted);
    text-align: center;
    line-height: 1.5;
  }
  .error {
    padding: 0 14px;
  }
</style>
