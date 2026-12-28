<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { listDir, type Entry } from "./api";
  import FileIcon from "./FileIcon.svelte";
  import Icon from "./Icon.svelte";
  import NameInput from "./NameInput.svelte";
  import type { Tree } from "./tree";
  import TreeNode from "./TreeNode.svelte";

  let {
    entry,
    depth,
    active,
    version,
    tree,
    markOf,
    onopen,
  }: {
    entry: Entry;
    depth: number;
    active: string | null;
    version: number;
    tree: Tree;
    /** Git colour of a path: modified, added, renamed or deleted. */
    markOf: (path: string) => string | null;
    onopen: (path: string, focus?: boolean) => void;
  } = $props();

  const mark = $derived(markOf(entry.path));
  const expanded = $derived(tree.expanded.has(entry.path));
  let children = $state<Entry[]>([]);
  let error = $state("");

  // Folders load one level at a time, and reload when `version` changes.
  $effect(() => {
    void version;
    if (!expanded) return;
    listDir(entry.path).then(
      (list) => ((children = list), (error = "")),
      (e) => (error = String(e)),
    );
  });

  const renaming = $derived(
    tree.editing?.kind === "rename" && tree.editing.path === entry.path,
  );
  const creating = $derived(tree.editing?.kind === "create" && tree.editing.dir === entry.path);

  // A new item in a closed folder opens it.
  $effect(() => {
    if (creating) tree.expanded.add(entry.path);
  });

  function click() {
    // The row keeps the focus, so Delete and F2 still reach it.
    if (!entry.is_dir) onopen(entry.path, false);
    else if (expanded) tree.expanded.delete(entry.path);
    else tree.expanded.add(entry.path);
  }
</script>

<!-- Each level indents by 24px; the guides sit under the parent chevrons. -->
{#if renaming}
  <NameInput {tree} {depth} initial={entry.name} folder={entry.is_dir} />
{:else}
<button
  class="row"
  class:active={active === entry.path}
  class:selected={tree.selected === entry.path}
  class:modified={mark === "modified"}
  class:added={mark === "added"}
  class:renamed={mark === "renamed"}
  class:deleted={mark === "deleted"}
  class:drop={entry.is_dir && tree.dropDir === entry.path}
  data-path={entry.path}
  data-dir={entry.is_dir}
  onpointerdown={(event) => tree.dragStart(event, entry)}
  style:padding-left="{depth * 24 + 6}px"
  style:background-size="{depth * 24}px 100%"
  title={entry.path}
  onclick={click}
  onfocus={() => tree.select(entry)}
  oncontextmenu={(event) => tree.menu(event, entry)}
  onkeydown={(event) => tree.key(event, entry)}
>
  <span class="chevron" class:open={expanded}>
    {#if entry.is_dir}<Icon name="chevron" size={12} stroke={2} />{/if}
  </span>
  <FileIcon name={entry.name} dir={entry.is_dir} open={expanded} />
  <span class="name">{entry.name}</span>
</button>
{/if}

{#if expanded}
  {#if error}<div class="error" style:padding-left="{depth * 24 + 30}px">{error}<CopyButton text={error} /></div>{/if}
  {#if creating && tree.editing?.kind === "create"}
    <NameInput {tree} depth={depth + 1} folder={tree.editing.folder} />
  {/if}
  {#each children as child (child.path)}
    <TreeNode entry={child} depth={depth + 1} {active} {version} {tree} {markOf} {onopen} />
  {/each}
{/if}

<style>
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: 26px;
    padding-right: 10px;
    border-radius: 0;
    color: var(--text-2);
    text-align: left;
    white-space: nowrap;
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
  .row.selected:not(.active) {
    background-color: var(--bg-3);
  }
  .row.drop {
    background-color: var(--accent-soft);
    outline: 1px solid var(--accent-line);
    outline-offset: -1px;
  }
  .row.modified,
  .row.modified:hover,
  .row.modified.active {
    color: var(--yellow);
  }
  .row.added,
  .row.added:hover,
  .row.added.active {
    color: var(--green);
  }
  .row.renamed,
  .row.renamed:hover,
  .row.renamed.active {
    color: var(--cyan);
  }
  .row.deleted,
  .row.deleted:hover,
  .row.deleted.active {
    color: var(--red);
  }
  .chevron {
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
  .error {
    padding: 2px 10px;
    font-size: 12px;
  }
</style>
