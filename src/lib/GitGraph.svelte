<!-- The commit graph, as an editor tab. -->
<script lang="ts">
  import { gitCreateBranch, gitLog, gitStatus, gitSwitch, type Commit } from "./api";
  import BranchName from "./BranchName.svelte";
  import ContextMenu, { type Item } from "./ContextMenu.svelte";
  import { layout, type Line } from "./graphLayout";
  import Icon from "./Icon.svelte";

  let {
    root,
    version,
    onbeforeswitch,
    onchanged,
  }: {
    root: string;
    version: number;
    onbeforeswitch: () => Promise<boolean>;
    onchanged: () => void;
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
  /** Start of the branch being named. */
  let from = $state<Commit | null>(null);
  let menu: ContextMenu;

  const graph = $derived(layout(commits));

  /** Why the last reading failed; it goes away at the next good one. */
  let loadError = $state("");
  const shownError = $derived(error || loadError);
  let reading = 0;

  async function refresh() {
    const mine = ++reading;
    try {
      const status = await gitStatus(root);
      const found = status?.root ?? null;
      const list = found ? await gitLog(found) : [];
      // An older reading that ends late must not replace a newer one.
      if (mine !== reading) return;
      repo = found;
      commits = list;
      loadError = "";
    } catch (e) {
      if (mine !== reading) return;
      loadError = String(e);
    }
    loaded = true;
  }

  $effect(() => {
    void version;
    void refresh();
  });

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

  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    try {
      await action();
      error = "";
    } catch (e) {
      error = String(e);
    }
    busy = false;
    onchanged();
  }

  async function switchTo(badge: Badge) {
    if (!repo || badge.current || !(await onbeforeswitch())) return;
    const at = repo;
    await run(() => gitSwitch(at, badge.name, badge.kind === "remote"));
  }

  async function create(name: string) {
    const start = from?.hash ?? null;
    from = null;
    if (!repo) return;
    const at = repo;
    await run(() => gitCreateBranch(at, name, start));
  }

  function showMenu(event: MouseEvent, commit: Commit) {
    selected = commit.hash;
    const switches: Item[] = badges(commit.refs)
      .filter((b) => b.kind === "local" || b.kind === "remote")
      .map((b) => ({
        label: `Passa a ${b.name}`,
        disabled: b.current,
        run: () => void switchTo(b),
      }));
    void menu.show(event, [
      ...switches,
      { label: "Crea branch da qui…", run: () => (from = commit) },
      { label: "Copia hash", run: () => void navigator.clipboard.writeText(commit.hash) },
    ]);
  }
</script>

<div class="graph">
  <div class="toolbar">
    <strong>Grafo dei commit</strong>
    <span class="muted">{commits.length} commit</span>
    <span class="hint muted">Tasto destro: branch · Doppio clic su un branch: passa a quel branch</span>
    <button
      class="icon-btn"
      title="Aggiorna"
      disabled={busy}
      onclick={() => ((error = ""), void refresh())}
    >
      <Icon name="refresh" size={14} />
    </button>
  </div>
  {#if from}
    <div class="naming">
      <span class="muted">Nuovo branch da <code>{from.hash.slice(0, 7)}</code></span>
      <BranchName onsubmit={create} oncancel={() => (from = null)} />
    </div>
  {/if}
  {#if shownError}<div class="error message">{shownError}</div>{/if}

  <div class="rows">
    {#each commits as commit, i (commit.hash)}
      {@const row = graph.rows[i]}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div
        class="commit"
        class:on={selected === commit.hash}
        style:height="{ROW}px"
        onclick={() => (selected = commit.hash)}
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
              title={badge.kind === "tag" ? "Tag" : badge.current ? "Branch attuale" : "Doppio clic: passa a questo branch"}
              ondblclick={() => (badge.kind === "local" || badge.kind === "remote") && void switchTo(badge)}
              >{badge.kind === "tag" ? "tag " : ""}{badge.name}</button
            >
          {/each}
          <span class="text" title={commit.subject}>{commit.subject}</span>
        </div>
        <span class="author" title={commit.author}>{commit.author}</span>
        <span class="date">{date.format(commit.time * 1000)}</span>
        <code class="hash">{commit.hash.slice(0, 7)}</code>
      </div>
    {:else}
      {#if loaded && !shownError}
        <p class="message muted">
          {repo ? "Ancora nessun commit." : "La cartella non è un repository Git."}
        </p>
      {/if}
    {/each}
  </div>
</div>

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
  .hint {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    text-align: right;
    font-size: 11.5px;
  }
  .naming {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 480px;
    padding: 10px 16px;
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
    overflow: hidden;
    text-overflow: ellipsis;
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
