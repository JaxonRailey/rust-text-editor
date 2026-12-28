<!-- The commit graph, as an editor tab. -->
<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { tick } from "svelte";
  import {
    gitCancel,
    gitCherryPick,
    gitCommitChanges,
    gitCommitLines,
    gitCreateBranch,
    gitLog,
    gitMerge,
    gitRenameBranch,
    gitRevert,
    gitStatus,
    gitSwitch,
    type Change,
    type Commit,
    type CommitLines,
    type GitStatus,
  } from "./api";
  import { ask, message } from "./dialogs.svelte";
  import { sharedStatus } from "./gitStatus";
  import ContextMenu, { type Item } from "./ContextMenu.svelte";
  import FileIcon from "./FileIcon.svelte";
  import FormDialog, { type Form } from "./FormDialog.svelte";
  import { changeBadge, groupByFolder, isConflict, renamedNote } from "./gitView";
  import { layout, type Line } from "./graphLayout";
  import Icon from "./Icon.svelte";

  let {
    root,
    version,
    visible,
    onbeforeswitch,
    onchanged,
    onconflict,
    ondiff,
  }: {
    root: string;
    version: number;
    /** False while another tab is in front: the history is read again when it comes back. */
    visible: boolean;
    /** Asked before the files change, with what is about to happen; false cancels. */
    onbeforeswitch: (action?: string) => Promise<boolean>;
    onchanged: () => void;
    /** An operation has stopped half way: it is finished in the Git panel. */
    onconflict: () => void;
    /** Opens what a commit changed in a file. */
    ondiff: (repo: string, commit: Commit, change: Change) => void;
  } = $props();

  const ROW = 30;
  const LANE = 16;
  const COLORS = ["--accent", "--green", "--yellow", "--pink", "--cyan", "--orange", "--red"];
  const color = (lane: number) => `var(${COLORS[lane % COLORS.length]})`;
  const x = (lane: number) => 12 + lane * LANE;

  let commits = $state.raw<Commit[]>([]);
  let repo = $state<string | null>(null);
  let loaded = $state(false);
  let busy = $state(false);
  let error = $state("");
  let selected = $state<string | null>(null);
  /** The dialog that asks for the name of a branch, if one is open. */
  let form = $state.raw<Form | null>(null);

  function openForm(next: Form) {
    error = "";
    form = next;
  }

  /** Operation in progress, shown in the bar. */
  let running = $state("");
  /** Folder of an operation that can be stopped, once it takes more than a moment. */
  let stoppable = $state<string | null>(null);
  /** True when Git has something half way: nothing else can start. */
  let halfWay = $state(false);
  let menu: ContextMenu;
  let rows: HTMLDivElement;

  const graph = $derived(layout(commits));
  /** The commits of the current branch. A child always comes before its parents. */
  const inHead = $derived.by(() => {
    const found = new Set<string>();
    for (const commit of commits) {
      if (commit.refs.some((ref) => ref === "HEAD" || ref.startsWith("HEAD -> "))) found.add(commit.hash);
      if (found.has(commit.hash)) for (const parent of commit.parents) found.add(parent);
    }
    return found;
  });
  const waiting = (status: GitStatus | null) =>
    !!status && (!!status.operation || status.changes.some((c) => isConflict(c.code)));

  /** Why the last reading failed; it goes away at the next good one. */
  let loadError = $state("");
  const shownError = $derived(error || loadError);
  let reading = 0;

  async function refresh() {
    const mine = ++reading;
    try {
      const status = await sharedStatus(root, version);
      const found = status?.root ?? null;
      const list = found ? await gitLog(found) : [];
      // An older reading that ends late must not replace a newer one.
      if (mine !== reading) return;
      repo = found;
      commits = list;
      halfWay = waiting(status);
      loadError = "";
    } catch (e) {
      if (mine !== reading) return;
      loadError = String(e);
    }
    loaded = true;
  }

  $effect(() => {
    void version;
    if (visible) void refresh();
  });

  /** Most files listed at once: the first commit of a project can have thousands. */
  const FILE_LIMIT = 300;
  /** The commit whose files are listed under its row; null files while they are read. */
  let opened = $state.raw<{ hash: string; files: Change[] | null; error: string } | null>(null);
  let allFiles = $state(false);
  /** The lines changed in each file: they arrive after the list. */
  let lines = $state.raw<CommitLines>({});
  /** With more files than these the lines are not counted: it could take minutes. */
  const COUNT_LIMIT = 2000;
  const groups = $derived(groupByFolder(opened?.files ?? [], allFiles ? Infinity : FILE_LIMIT));
  /** The folders closed in the list of the files. */
  let closed = $state.raw<ReadonlySet<string>>(new Set());

  function toggleFolder(path: string) {
    const next = new Set(closed);
    if (!next.delete(path)) next.add(path);
    closed = next;
  }

  /** The file whose changes were opened last. */
  let lastFile = $state("");

  async function toggle(event: MouseEvent, commit: Commit) {
    // The second click of a double click must not close it again.
    if (event.detail > 1 || !repo) return;
    selected = commit.hash;
    // A branch waits for a double click: the rows must not move under it.
    if ((event.target as Element).closest(".badge")) return;
    const row = event.currentTarget as HTMLElement;
    const top = row.getBoundingClientRect().top;
    if (opened?.hash === commit.hash) {
      opened = null;
      return;
    }
    const mine = { hash: commit.hash, files: null, error: "" };
    opened = mine;
    allFiles = false;
    closed = new Set();
    lines = {};
    lastFile = "";
    const at = repo;
    // The list open above has closed: the row stays under the pointer.
    await tick();
    rows.scrollTop += row.getBoundingClientRect().top - top;
    let next;
    try {
      const files = await gitCommitChanges(at, commit.hash, commit.parents[0] ?? null);
      next = { ...mine, files };
    } catch (e) {
      next = { ...mine, error: String(e) };
    }
    // Another row may have been opened while this one was read.
    if (opened !== mine) return;
    opened = next;
    const count = next.files?.length ?? 0;
    if (!count || count > COUNT_LIMIT) return;
    // The list is good without the numbers too.
    const counted = await gitCommitLines(at, commit.hash, commit.parents[0] ?? null).catch(() => null);
    if (counted && opened === next) lines = counted;
  }

  function openFile(commit: Commit, change: Change) {
    if (!repo) return;
    lastFile = change.path;
    ondiff(repo, commit, change);
  }

  const fileName = (path: string) => path.slice(path.lastIndexOf("/") + 1);

  /** "from" at y0 to "to" at y1: straight in a lane, a soft bend between two. */
  function path(line: Line, y0: number, y1: number) {
    const mid = (y0 + y1) / 2;
    return `M${x(line.from)} ${y0}C${x(line.from)} ${mid} ${x(line.to)} ${mid} ${x(line.to)} ${y1}`;
  }

  interface Badge {
    name: string;
    kind: "local" | "remote" | "tag" | "head";
    current: boolean;
  }

  function badges(refs: string[]): Badge[] {
    return refs.flatMap((ref): Badge[] => {
      const current = ref.startsWith("HEAD -> ");
      const name = ref.replace("HEAD -> ", "");
      if (name === "HEAD") return [{ name, kind: "head", current: true }];
      if (name.startsWith("tag: refs/tags/")) return [{ name: name.slice(15), kind: "tag", current }];
      if (name.startsWith("refs/heads/")) return [{ name: name.slice(11), kind: "local", current }];
      if (name.startsWith("refs/remotes/") && !name.endsWith("/HEAD")) {
        return [{ name: name.slice(13), kind: "remote", current }];
      }
      return [];
    });
  }

  const date = new Intl.DateTimeFormat("it-IT", {
    day: "2-digit",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });

  /** With `stopIn`, the folder it works in, the user can stop it: a hook may never end. True when it has worked. */
  async function run(action: () => Promise<void>, label = "", stopIn: string | null = null) {
    if (busy) return false;
    busy = true;
    running = label;
    let done = false;
    const timer = setTimeout(() => (stoppable = stopIn), 1000);
    try {
      await action();
      error = "";
      done = true;
    } catch (e) {
      error = String(e);
      if (repo && waiting(await gitStatus(repo).catch(() => null))) onconflict();
    }
    clearTimeout(timer);
    stoppable = null;
    running = "";
    busy = false;
    onchanged();
    return done;
  }

  async function merge(badge: Badge) {
    if (!repo) return;
    const at = repo;
    if (!(await ask(`Fare il merge di ${badge.name} nel branch attuale?`, { title: "Merge", okLabel: "Merge" }))) return;
    if (!(await onbeforeswitch("Fare il merge"))) return;
    await run(() => gitMerge(at, badge.name, badge.kind === "remote"), "Merge in corso…", at);
  }

  // With an error the dialog stays open and shows it, so the name can be corrected.
  function askRename(old: string) {
    if (!repo) return;
    const at = repo;
    openForm({
      title: "Rinomina branch",
      action: "Rinomina",
      working: "Rinomino…",
      fields: [{ label: "Nuovo nome", value: old, change: true }],
      submit: async ([name]) => {
        let left: string | null = null;
        const done = await run(async () => {
          left = await gitRenameBranch(at, old, name);
        });
        if (!done) return;
        form = null;
        if (left) await message(renamedNote(left), { title: "Branch rinominato" });
      },
    });
  }

  async function revert(commit: Commit) {
    if (!repo) return;
    const at = repo;
    const text = `Fare il revert di “${commit.subject}”? Nasce un nuovo commit che lo annulla. Quello originale resta nella storia.${ofMerge(commit)}`;
    if (!(await ask(text, { title: "Revert", okLabel: "Revert" }))) return;
    if (!(await onbeforeswitch("Fare il revert"))) return;
    await run(() => gitRevert(at, commit.hash), "Revert in corso…", at);
  }

  async function copyHere(commit: Commit) {
    if (!repo) return;
    const at = repo;
    const text = `Fare il cherry-pick di “${commit.subject}” nel branch attuale? Nasce un nuovo commit con le stesse modifiche.${ofMerge(commit)}`;
    if (!(await ask(text, { title: "Cherry-pick", okLabel: "Cherry-pick" }))) return;
    if (!(await onbeforeswitch("Fare il cherry-pick"))) return;
    await run(() => gitCherryPick(at, commit.hash), "Cherry-pick in corso…", at);
  }

  /** A merge counts for what it brought into its first parent, the files listed under it. */
  const ofMerge = (commit: Commit) =>
    commit.parents.length > 1 ? " È un merge: valgono tutte le modifiche che ha portato." : "";

  async function switchTo(badge: Badge) {
    if (!repo || badge.current || !(await onbeforeswitch())) return;
    const at = repo;
    await run(() => gitSwitch(at, badge.name, badge.kind === "remote"));
  }

  function askBranch(commit: Commit) {
    if (!repo) return;
    const at = repo;
    openForm({
      title: "Nuovo branch",
      text: `Parte dal commit ${commit.hash.slice(0, 7)}, “${commit.subject}”.`,
      action: "Crea",
      working: "Creazione…",
      fields: [{ label: "Nome" }],
      submit: async ([name]) => {
        if (await run(() => gitCreateBranch(at, name, commit.hash))) form = null;
      },
    });
  }

  function showMenu(event: MouseEvent, commit: Commit) {
    selected = commit.hash;
    const named = badges(commit.refs).filter((b) => b.kind === "local" || b.kind === "remote");
    const here = inHead.has(commit.hash);
    const branchItems: Item[] = named.flatMap((b) => [
      { label: `Switch a ${b.name}`, disabled: busy || b.current, run: () => void switchTo(b) },
      ...(b.current ? [] : [{ label: `Merge di ${b.name} nel branch attuale…`, disabled: busy || halfWay || here, run: () => void merge(b) }]),
      ...(b.kind === "local" ? [{ label: `Rinomina ${b.name}…`, disabled: busy, run: () => askRename(b.name) }] : []),
    ]);
    void menu.show(event, [
      ...branchItems,
      { label: "Nuovo branch da qui…", disabled: busy, run: () => askBranch(commit) },
      { label: "Revert…", disabled: busy || halfWay || !here, run: () => void revert(commit) },
      { label: "Cherry-pick nel branch attuale…", disabled: busy || halfWay || here, run: () => void copyHere(commit) },
      { label: "Copia hash", run: () => void navigator.clipboard.writeText(commit.hash) },
    ]);
  }
</script>

<div class="graph">
  <div class="toolbar">
    <strong>Grafo dei commit</strong>
    <span class="muted">{commits.length} commit</span>
    <span class="running muted" role="status">{running}</span>
    {#if stoppable}
      <button class="icon-btn" title="Ferma" aria-label="Ferma l'operazione" onclick={() => stoppable && void gitCancel(stoppable)}>
        <Icon name="stop" size={14} stroke={2.2} />
      </button>
    {/if}
    <button
      class="icon-btn"
      title="Aggiorna"
      disabled={busy}
      onclick={() => ((error = ""), void refresh())}
    >
      <Icon name="refresh" size={14} />
    </button>
  </div>
  {#if shownError && !form}<div class="error message">{shownError}<CopyButton text={shownError} /></div>{/if}

  <div class="rows" bind:this={rows}>
    {#each commits as commit, i (commit.hash)}
      {@const row = graph.rows[i]}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="commit"
        class:on={selected === commit.hash}
        style:height="{ROW}px"
        onclick={(event) => void toggle(event, commit)}
        oncontextmenu={(event) => showMenu(event, commit)}
      >
        <svg width={x(graph.width - 1) + 12} height={ROW} aria-hidden="true">
          {#each row.top as line}
            <path d={path(line, 0, ROW / 2)} stroke={color(line.color)} />
          {/each}
          {#each row.bottom as line}
            <path d={path(line, ROW / 2, ROW)} stroke={color(line.color)} />
          {/each}
          <circle
            cx={x(row.lane)}
            cy={ROW / 2}
            r={commit.parents.length > 1 ? 3.5 : 4.5}
            stroke={color(row.lane)}
            fill={commit.parents.length > 1 ? "var(--bg-2)" : color(row.lane)}
          />
        </svg>
        <div class="subject">
          {#each badges(commit.refs) as badge}
            <button
              class="badge {badge.kind}"
              class:current={badge.current}
              style:--lane={color(row.lane)}
              title={badge.kind === "tag" ? "Tag" : badge.current ? "Branch attuale" : "Doppio clic: switch a questo branch"}
              ondblclick={() => (badge.kind === "local" || badge.kind === "remote") && void switchTo(badge)}
              >{badge.kind === "tag" ? "tag " : ""}{badge.name}</button
            >
          {/each}
          <!-- Its click reaches the row; as a button it also works from the keyboard. -->
          <button class="text" title={commit.subject} aria-expanded={opened?.hash === commit.hash}
            >{commit.subject || "(senza messaggio)"}</button
          >
        </div>
        <span class="author" title={commit.author}>{commit.author}</span>
        <span class="date">{date.format(commit.time * 1000)}</span>
        <code class="hash">{commit.hash.slice(0, 7)}</code>
      </div>
      {#if opened?.hash === commit.hash}
        <div class="files" style:padding-left="{x(graph.width - 1) + 30}px">
          <!-- The lines of the graph go on beside the list. -->
          {#each new Map(row.bottom.map((line) => [line.to, line.color])) as [lane, tint] (lane)}
            <span class="lane" style:left="{x(lane) + 4}px" style:background={color(tint)}></span>
          {/each}
          {#if opened.error}
            <p class="error">{opened.error}<CopyButton text={opened.error} /></p>
          {:else if !opened.files}
            <p class="muted">Lettura dei file…</p>
          {:else}
            {#if !opened.files.length}
              <p class="muted">
                Nessun file modificato{commit.parents.length > 1 ? " rispetto al primo genitore" : ""}
              </p>
            {/if}
            {#each groups as group (group.path)}
              {@const open = !closed.has(group.path)}
              {#if group.path}
                <button
                  class="folder"
                  title={open ? "Chiudi la cartella" : "Apri la cartella"}
                  aria-expanded={open}
                  onclick={() => toggleFolder(group.path)}
                >
                  <span class="chevron" class:open><Icon name="chevron" size={12} stroke={2} /></span>
                  <FileIcon name={fileName(group.path)} dir {open} />
                  <span class="name">{group.path}</span>
                </button>
              {/if}
              {#if open}
                <div class:inside={group.path}>
                  {#each group.files as change (change.path)}
                    {@const [letter, kind, label] = changeBadge(change.code)}
                    {@const [added, removed] = lines[change.path] ?? []}
                    <button
                      class="changed"
                      class:on={lastFile === change.path}
                      title="{change.orig_path ? `${change.orig_path} → ` : ''}{change.path} — mostra le modifiche"
                      onclick={() => openFile(commit, change)}
                    >
                      <FileIcon name={fileName(change.path)} />
                      <span class="name" class:struck={kind === "deleted"}>{fileName(change.path)}</span>
                      {#if added}<span class="lines added" title="Righe aggiunte">+{added}</span>{/if}
                      {#if removed}<span class="lines deleted" title="Righe tolte">−{removed}</span>{/if}
                      <span class="code {kind}" title={label}>{letter}</span>
                    </button>
                  {/each}
                </div>
              {/if}
            {/each}
            {#if !allFiles && opened.files.length > FILE_LIMIT}
              <button class="more" onclick={() => (allFiles = true)}>Mostra tutti i {opened.files.length} file</button>
            {/if}
          {/if}
        </div>
      {/if}
    {:else}
      {#if loaded && !shownError}
        <p class="message muted">
          {repo ? "Ancora nessun commit." : "La cartella non è un repository Git."}
        </p>
      {/if}
    {/each}
  </div>
</div>

{#if form}
  <FormDialog
    {form}
    {busy}
    error={shownError}
    oncancel={() => {
      form = null;
      error = "";
    }}
  />
{/if}

<ContextMenu bind:this={menu} />

<style>
  .graph {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--bg-2);
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 10px 6px 16px;
    border-bottom: 1px solid var(--line);
    white-space: nowrap;
    user-select: none;
  }
  .running {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    text-align: right;
    font-size: 11.5px;
  }
  .message {
    margin: 0;
    padding: 10px 16px;
  }
  .rows {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 6px 0 40px;
    user-select: none;
    container-type: inline-size;
    /* `toggle` keeps the row in place by itself. */
    overflow-anchor: none;
  }
  .commit {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 16px 0 4px;
    white-space: nowrap;
  }
  .commit:hover {
    background: var(--bg-3);
  }
  .commit.on {
    background: var(--accent-soft);
  }
  svg {
    flex-shrink: 0;
    fill: none;
    stroke-width: 1.6;
  }
  .subject {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 120px;
    overflow: hidden;
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
  }
  .files {
    position: relative;
    padding: 4px 16px 8px 0;
    background: var(--bg-1);
  }
  .files p {
    margin: 0;
    padding: 2px 6px 4px;
    font-size: 11.5px;
  }
  .lane {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 1.6px;
    transform: translateX(-50%);
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    height: 26px;
    margin-top: 2px;
    padding: 0 6px 0 2px;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
  }
  .folder:hover {
    color: var(--text);
  }
  .chevron {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    transition: transform 150ms var(--ease);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  /* The line goes down from the arrow of the folder. */
  .inside {
    margin-left: 10px;
    padding-left: 12px;
    border-left: 1px solid var(--line-2);
  }
  .changed {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: 24px;
    padding: 0 6px;
    color: var(--text-2);
    text-align: left;
    white-space: nowrap;
  }
  .changed:hover {
    background: var(--bg-3);
    color: var(--text);
  }
  .changed.on {
    background: var(--accent-soft);
    color: var(--text);
  }
  .code {
    flex-shrink: 0;
    width: 14px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 700;
    text-align: center;
  }
  .lines {
    flex-shrink: 0;
    font-family: var(--font-mono);
    font-size: 11.5px;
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
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .struck {
    text-decoration: line-through;
    text-decoration-color: var(--red);
  }
  .more {
    padding: 4px 6px;
    color: var(--accent);
  }
  .more:hover {
    text-decoration: underline;
  }
  .badge {
    flex-shrink: 0;
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 0 7px;
    border: 1px solid var(--lane);
    border-radius: var(--radius-sm);
    color: var(--text);
    font-size: 11px;
    line-height: 17px;
  }
  .badge.remote {
    border-style: dashed;
    color: var(--text-2);
  }
  .badge.tag {
    border-color: var(--line-3);
    color: var(--yellow);
  }
  .badge.current {
    background: var(--accent-soft);
    font-weight: 700;
  }
  .author {
    width: 130px;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text-2);
  }
  .date,
  .hash {
    color: var(--muted);
    font-size: 11.5px;
  }
  .date {
    width: 128px;
  }
  .hash {
    font-family: var(--font-mono);
  }
  /* A narrow tab keeps the room for the messages. */
  @container (max-width: 760px) {
    .hash {
      display: none;
    }
    .author {
      width: 70px;
    }
  }
</style>
