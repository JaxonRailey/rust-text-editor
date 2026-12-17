<script lang="ts">
  import { tick } from "svelte";
  import {
    gitBranches,
    gitCommit,
    gitCreateBranch,
    gitSwitch,
    gitDiff,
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
  import { changeTree, sideBySide, type ChangeNode, type DiffRow } from "./gitView";
  import Icon from "./Icon.svelte";

  let {
    root,
    version,
    oncount,
    onbranch,
    onchanged,
    onbeforeswitch,
    ongraph,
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
  let diff = $state<{ path: string; text: string } | null>(null);
  /** Row under the diff cursor: it is marked in both columns. */
  let cursor = $state<number | null>(null);
  let leftPane = $state<HTMLDivElement>();
  let rightPane = $state<HTMLDivElement>();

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

  function split(path: string) {
    const cut = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
    return { name: path.slice(cut + 1), dir: path.slice(0, Math.max(cut, 0)) };
  }

  const tree = $derived(changeTree(status?.changes ?? []));
  const rows = $derived<DiffRow[] | null>(diff ? sideBySide(diff.text) : null);
  /** Indexes of the rows that start a block of changes. */
  const blocks = $derived.by(() => {
    const out: number[] = [];
    rows?.forEach((row, i) => {
      const changed = (r: DiffRow | undefined) =>
        r?.type === "line" && (r.left?.kind !== "same" || r.right?.kind !== "same");
      if (changed(row) && !changed(rows[i - 1])) out.push(i);
    });
    return out;
  });

  const stats = $derived.by(() => {
    let add = 0;
    let del = 0;
    for (const row of rows ?? []) {
      if (row.type !== "line") continue;
      if (row.left?.kind === "del") del++;
      if (row.right?.kind === "add") add++;
    }
    return { add, del };
  });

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
    diff = null;
    await run("Cambio di branch…", () => gitSwitch(repo, name, remote), true);
  }

  async function createBranch(name: string) {
    naming = false;
    if (!status) return;
    const repo = status.root;
    await run("Creazione del branch…", () => gitCreateBranch(repo, name, null), true);
  }

  async function showDiff(change: Change) {
    if (!status) return;
    try {
      const text = await gitDiff(status.root, change.path, change.code === "??");
      diff = { path: change.path, text: text || "Nessuna differenza nel contenuto." };
      cursor = null;
      await tick();
      if (blocks.length) moveTo(blocks[0], "center");
    } catch (e) {
      error = String(e);
    }
  }

  function commit() {
    if (!status) return;
    const repo = status.root;
    const paths = selected.flatMap((c) => (c.orig_path ? [c.path, c.orig_path] : [c.path]));
    return run("Commit in corso…", async () => {
      await gitCommit(repo, paths, message);
      message = "";
      diff = null;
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

  /** Both columns always show the same rows: each one follows the other. */
  let syncing = false;
  function sync(from: HTMLDivElement | undefined, to: HTMLDivElement | undefined) {
    // The lock stops fractional scroll values (display scaling) from bouncing back.
    if (!from || !to || syncing) return;
    syncing = true;
    to.scrollTop = from.scrollTop;
    to.scrollLeft = from.scrollLeft;
    requestAnimationFrame(() => (syncing = false));
  }

  // Both columns get the width of the longer one, so their scroll ranges match.
  $effect(() => {
    void rows;
    const left = leftPane?.firstElementChild as HTMLElement | null | undefined;
    const right = rightPane?.firstElementChild as HTMLElement | null | undefined;
    if (!left || !right) return;
    left.style.width = right.style.width = "";
    const width = Math.max(left.scrollWidth, right.scrollWidth);
    left.style.width = right.style.width = `${width}px`;
  });

  function moveTo(index: number, block: ScrollLogicalPosition = "nearest") {
    if (!rows?.length) return;
    cursor = Math.max(0, Math.min(rows.length - 1, index));
    const el = leftPane?.querySelector<HTMLElement>(`[data-row="${cursor}"]`);
    if (el && leftPane) {
      const top = el.offsetTop;
      const view = leftPane.clientHeight;
      if (block === "center") leftPane.scrollTop = top - view / 2;
      else if (top < leftPane.scrollTop) leftPane.scrollTop = top;
      else if (top + el.offsetHeight > leftPane.scrollTop + view)
        leftPane.scrollTop = top + el.offsetHeight - view;
      sync(leftPane, rightPane);
    }
  }

  function jump(step: 1 | -1) {
    if (!blocks.length) return;
    const at = cursor ?? -1;
    const next =
      step > 0 ? (blocks.find((b) => b > at) ?? blocks[0]) : (blocks.findLast((b) => b < at) ?? blocks.at(-1)!);
    moveTo(next, "center");
  }

  function diffKeys(event: KeyboardEvent) {
    const page = Math.max(1, Math.floor((leftPane?.clientHeight ?? 400) / 22) - 1);
    const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page };
    if (event.key === "Escape") diff = null;
    else if (event.key === "F7") jump(event.shiftKey ? -1 : 1);
    else if (event.key in moves) moveTo((cursor ?? -1) + moves[event.key]);
    else if (event.key === "Home" && event.ctrlKey) moveTo(0);
    else if (event.key === "End" && event.ctrlKey) moveTo((rows?.length ?? 1) - 1);
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  /** Sets the "some selected" state, which exists only as a DOM property. */
  function indeterminate(el: HTMLInputElement, value: boolean) {
    el.indeterminate = value;
    return { update: (next: boolean) => (el.indeterminate = next) };
  }

  function focusOnMount(el: HTMLElement) {
    el.focus();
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
      class:active={diff?.path === change.path}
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

{#snippet column(side: "left" | "right")}
  {#each rows ?? [] as row, i}
    {#if row.type === "hunk"}
      <div class="drow hunk" data-row={i}><span class="no"></span><span class="text">{side === "left" ? row.text : ""}</span></div>
    {:else}
      {@const cell = side === "left" ? row.left : row.right}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="drow {cell ? cell.kind : 'filler'}"
        class:cursor={cursor === i}
        data-row={i}
        onmousedown={() => (cursor = i)}
      >
        <span class="no">{cell?.no ?? ""}</span><span class="text">{cell?.text ?? ""}</span>
      </div>
    {/if}
  {/each}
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

{#if diff}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={() => (diff = null)}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div
      class="diff"
      role="dialog"
      tabindex="-1"
      aria-label="Differenze di {diff.path}"
      onclick={(e) => e.stopPropagation()}
      onkeydown={diffKeys}
      use:focusOnMount
    >
      <div class="diff-head">
        <FileIcon name={split(diff.path).name} size={18} />
        <strong>{split(diff.path).name}</strong>
        <span class="dir">{split(diff.path).dir}</span>
        <span class="stat plus">+{stats.add}</span>
        <span class="stat minus">−{stats.del}</span>
        {#if blocks.length}
          <span class="blocks">{blocks.length} {blocks.length === 1 ? "blocco" : "blocchi"}</span>
          <button class="icon-btn up" title="Modifica precedente (Shift+F7)" onclick={() => jump(-1)}>
            <Icon name="chevron" size={14} stroke={2} />
          </button>
          <button class="icon-btn down" title="Modifica successiva (F7)" onclick={() => jump(1)}>
            <Icon name="chevron" size={14} stroke={2} />
          </button>
        {/if}
        <button class="icon-btn" title="Chiudi (Esc)" onclick={() => (diff = null)}><Icon name="close" size={15} /></button>
      </div>
      {#if rows}
        <div class="sides">
          <div class="side-head"><span>HEAD</span></div>
          <div class="side-head"><span>Albero di lavoro</span></div>
          <div class="pane" bind:this={leftPane} onscroll={() => sync(leftPane, rightPane)}>
            <div class="rows">{@render column("left")}</div>
          </div>
          <div class="pane" bind:this={rightPane} onscroll={() => sync(rightPane, leftPane)}>
            <div class="rows">{@render column("right")}</div>
          </div>
        </div>
      {:else}
        <div class="message">{diff.text}</div>
      {/if}
    </div>
  </div>
{/if}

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

  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    place-items: center;
    padding: 32px;
    background: rgba(0, 0, 0, 0.5);
  }
  .diff {
    display: flex;
    flex-direction: column;
    width: min(1600px, 100%);
    height: 100%;
    overflow: hidden;
    background: var(--bg-2);
    border: 1px solid var(--line-2);
    border-radius: var(--radius-xl);
    box-shadow: var(--shadow);
  }
  .diff-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 10px 10px 16px;
    border-bottom: 1px solid var(--line);
    background: var(--bg-1);
  }
  .diff-head .dir {
    flex: 1;
  }
  .stat {
    font-family: var(--font-mono);
    font-size: 12px;
    font-weight: 600;
  }
  .stat.plus {
    color: var(--green);
  }
  .stat.minus {
    color: var(--red);
    margin-right: 6px;
  }
  .blocks {
    color: var(--muted);
    font-size: 11.5px;
  }
  .icon-btn.up :global(svg) {
    transform: rotate(-90deg);
  }
  .icon-btn.down :global(svg) {
    transform: rotate(90deg);
  }
  .diff:focus {
    outline: none;
  }
  .message {
    padding: 24px;
    color: var(--text-2);
  }
  /* Two half-width columns; each one scrolls the other. */
  .sides {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    grid-template-rows: auto 1fr;
  }
  .side-head {
    padding: 5px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--bg-1);
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .side-head + .side-head,
  .pane + .pane {
    border-left: 1px solid var(--line-2);
  }
  .pane {
    position: relative;
    overflow: auto;
    padding: 6px 0 40vh;
    font-family: var(--font-mono);
    font-size: 12.5px;
    font-variant-ligatures: contextual;
    user-select: text;
  }
  .rows {
    width: max-content;
    min-width: 100%;
  }
  .drow {
    display: flex;
    height: 22px;
    line-height: 22px;
    white-space: pre;
    color: var(--text-2);
    cursor: text;
  }
  .no {
    position: sticky;
    left: 0;
    flex-shrink: 0;
    width: 52px;
    padding-right: 12px;
    background: var(--bg-2);
    color: var(--faint);
    text-align: right;
    font-variant-numeric: tabular-nums;
    user-select: none;
  }
  .text {
    padding-right: 24px;
  }
  .drow.add {
    background: var(--add-bg);
    color: var(--text);
  }
  .drow.add .no {
    background: #1f2a24;
    color: var(--green);
    box-shadow: inset 3px 0 var(--green);
  }
  .drow.del {
    background: var(--del-bg);
    color: var(--text);
  }
  .drow.del .no {
    background: #2c2123;
    color: var(--red);
    box-shadow: inset 3px 0 var(--red);
  }
  .drow.filler {
    background: repeating-linear-gradient(
      -45deg,
      transparent 0 6px,
      rgba(255, 255, 255, 0.025) 6px 12px
    );
  }
  .drow.hunk {
    background: var(--accent-softer);
    color: var(--accent);
  }
  .drow.hunk .no {
    background: #1c2230;
  }
  .drow:hover {
    outline: 1px solid var(--line-2);
    outline-offset: -1px;
  }
  /* The cursor row is marked in both columns at once. */
  .drow.cursor {
    outline: 1px solid var(--accent-line);
    outline-offset: -1px;
    background-color: var(--accent-softer);
  }
  .drow.cursor .no {
    color: var(--text);
  }
</style>
