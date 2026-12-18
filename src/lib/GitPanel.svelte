<script lang="ts">
  import {
    gitBranches,
    gitCommit,
    gitCreateBranch,
    gitSwitch,
    gitInit,
    gitPull,
    gitPush,
    gitStatus,
    type Change,
    type GitStatus,
  } from "./api";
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
    onbeforeswitch,
    ongraph,
    ondiff,
    diffPath = null,
  }: {
    root: string;
    version: number;
    oncount: (changes: number) => void;
    /** Current branch, or null outside a repository. */
    onbranch?: (branch: string | null) => void;
    /** Files or history changed: the explorer, the tabs and the graph must reload. */
    onchanged?: () => void;
    /** Asked before changing branch; false cancels. */
    onbeforeswitch?: () => Promise<boolean>;
    ongraph?: () => void;
    /** Opens the changes of a file in the editor, side by side. */
    ondiff?: (repo: string, change: Change) => void;
    /** Path of the change whose diff is in front. */
    diffPath?: string | null;
  } = $props();

  let status = $state<GitStatus | null>(null);
  let loaded = $state(false);
  let excluded = $state<string[]>([]);
  let collapsed = $state<string[]>([]);
  let message = $state("");
  let error = $state("");
  let busy = $state(false);
  /** Operation in progress, shown while busy. */
  let running = $state("");
  async function refresh() {
    try {
      status = await gitStatus(root);
    } catch (e) {
      error = String(e);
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
    const key = code.trim()[0] ?? "M";
    return labels[key] ?? [code.trim(), "modified", code];
  }

  const tree = $derived(changeTree(status?.changes ?? []));
  const selected = $derived(status?.changes.filter((c) => !excluded.includes(c.path)) ?? []);

  function toggle(path: string) {
    excluded = excluded.includes(path)
      ? excluded.filter((p) => p !== path)
      : [...excluded, path];
  }

  /** A folder checkbox includes or excludes every change inside it. */
  function toggleFolder(changes: Change[]) {
    const paths = changes.map((c) => c.path);
    const allIn = paths.every((p) => !excluded.includes(p));
    excluded = allIn
      ? [...new Set([...excluded, ...paths])]
      : excluded.filter((p) => !paths.includes(p));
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

  function showDiff(change: Change) {
    if (status) ondiff?.(status.root, change);
  }

  function commit() {
    if (!status) return;
    const repo = status.root;
    const paths = selected.flatMap((c) => (c.orig_path ? [c.path, c.orig_path] : [c.path]));
    return run("Commit in corso…", async () => {
      await gitCommit(repo, paths, message);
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

  /** Sets the "some selected" state, which exists only as a DOM property. */
  function indeterminate(el: HTMLInputElement, value: boolean) {
    el.indeterminate = value;
    return { update: (next: boolean) => (el.indeterminate = next) };
  }
</script>

{#snippet node(item: ChangeNode, depth: number)}
  {#if item.kind === "dir"}
    {@const open = !collapsed.includes(item.path)}
    {@const inCount = item.changes.filter((c) => !excluded.includes(c.path)).length}
    <div class="row" style:padding-left="{depth * 24 + 6}px" style:background-size="{depth * 24}px 100%">
      <button class="path" title={item.path} onclick={() => toggleCollapse(item.path)}>
        <span class="chevron" class:open><Icon name="chevron" size={12} stroke={2} /></span>
        <FileIcon name={item.name} dir {open} />
        <span class="name">{item.name}</span>
      </button>
      <input
        type="checkbox"
        checked={inCount === item.changes.length}
        use:indeterminate={inCount > 0 && inCount < item.changes.length}
        onchange={() => toggleFolder(item.changes)}
        aria-label="Includi la cartella {item.path}"
      />
      <span class="code"></span>
    </div>
    {#if open}
      {#each item.children as child (child.kind === "dir" ? `d:${child.path}` : `f:${child.change.path}`)}
        {@render node(child, depth + 1)}
      {/each}
    {/if}
  {:else}
    {@const change = item.change}
    {@const [letter, kind, label] = badge(change.code)}
    <div
      class="row"
      class:excluded={excluded.includes(change.path)}
      class:active={diffPath === change.path}
      style:padding-left="{depth * 24 + 6}px"
      style:background-size="{depth * 24}px 100%"
    >
      <button class="path" title="{change.path} — mostra le differenze" onclick={() => showDiff(change)}>
        <span class="chevron"></span>
        <FileIcon name={item.name} />
        <span class="name {kind}" class:struck={kind === "deleted"}>{item.name}</span>
      </button>
      <input
        type="checkbox"
        checked={!excluded.includes(change.path)}
        onchange={() => toggle(change.path)}
        aria-label="Includi {change.path}"
      />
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
          if (event.ctrlKey && event.key === "Enter" && !busy && message.trim() && selected.length) {
            commit();
          }
        }}></textarea>
      <button
        class="btn primary commit"
        disabled={busy || !message.trim() || !selected.length}
        onclick={commit}
      >
        <Icon name="check" size={14} stroke={2.2} />
        Commit{selected.length ? ` di ${selected.length} file` : ""}
        <kbd>Ctrl+Invio</kbd>
      </button>
    </div>
    <div class="section">
      <span>Modifiche</span>
      <span class="count">{status.changes.length}</span>
    </div>
    <div class="list">
      {#each tree as item (item.kind === "dir" ? `d:${item.path}` : `f:${item.change.path}`)}
        {@render node(item, 0)}
      {:else}
        <div class="empty">
          <Icon name="check" size={28} stroke={1.3} />
          <span>Nessuna modifica. L'albero di lavoro è pulito.</span>
        </div>
      {/each}
    </div>
  {:else if loaded && !error}
    <div class="empty">
      <Icon name="git" size={30} stroke={1.2} />
      <span>La cartella non è un repository Git.</span>
      <button class="btn primary" disabled={busy} onclick={init}>
        <Icon name="plus" size={14} stroke={2} />
        Inizializza repository
      </button>
    </div>
  {/if}
  {#if error}<div class="error">{error}</div>{/if}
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
  .row.excluded .path {
    opacity: 0.45;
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
