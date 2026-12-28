<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { ask } from "./dialogs.svelte";
  import { SvelteSet } from "svelte/reactivity";
  import {
    baseName,
    createDir,
    createFile,
    duplicateFile,
    listDir,
    movePath,
    renamePath,
    revealPath,
    within,
    type Entry,
  } from "./api";
  import { sharedStatus } from "./gitStatus";
  import { prefs } from "./settings.svelte";
  import ContextMenu, { type Item } from "./ContextMenu.svelte";
  import NameInput from "./NameInput.svelte";
  import type { Editing, Tree } from "./tree";
  import TreeNode from "./TreeNode.svelte";

  let {
    root,
    active,
    version,
    onopen,
    onrenamed,
    renameproblem,
    ondelete,
    onchanged,
    onerror,
    onshare,
  }: {
    root: string;
    active: string | null;
    version: number;
    onopen: (path: string, focus?: boolean) => void;
    onrenamed: (from: string, to: string) => void;
    /** Why a path cannot change, or null when it can. Asked before touching the disk. */
    renameproblem: (from: string, to: string) => string | null;
    ondelete: (path: string, isDir: boolean) => void;
    onchanged: () => void;
    onerror: (message: string) => void;
    /** Sends a file to the phone; absent without a paired chat. */
    onshare?: (path: string) => void;
  } = $props();

  let entries = $state<Entry[]>([]);
  let error = $state("");
  let editing = $state<Editing | null>(null);
  let nameError = $state("");
  let busy = false;
  const expanded = new SvelteSet<string>();
  let dragged: Entry | null = null;
  let dropDir = $state<string | null>(null);

  let menu: ContextMenu;

  /** Colour of the files Git sees as changed, and of the folders that hold them. */
  let marks = $state<Map<string, string>>(new Map());
  const key = (path: string) => path.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const rank: Record<string, number> = { modified: 3, added: 2, renamed: 1, deleted: 0 };
  let reading = 0;
  $effect(() => {
    const dir = root;
    const turn = ++reading;
    if (!prefs.git) return void (marks = new Map());
    sharedStatus(dir, version).then(
      (status) => {
        if (turn !== reading) return;
        const next = new Map<string, string>();
        const top = key(dir);
        for (const change of status?.changes ?? []) {
          const code = change.code;
          const letter = code === "??" ? "?" : (code[1] !== " " ? code[1] : code[0]);
          const kind =
            letter === "?" || letter === "A" ? "added" : letter === "D" ? "deleted" : letter === "R" || letter === "C" ? "renamed" : "modified";
          let path = key(`${status!.root}/${change.path}`);
          next.set(path, kind);
          // The folders above take the strongest colour of what they hold.
          const up = kind === "deleted" ? "modified" : kind;
          while (path.length > top.length) {
            path = path.slice(0, Math.max(path.lastIndexOf("/"), 0));
            if (path.length <= top.length) break;
            const old = next.get(path);
            if (!old || rank[up] > rank[old]) next.set(path, up);
          }
        }
        marks = next;
      },
      () => turn === reading && (marks = new Map()),
    );
  });
  const markOf = (path: string) => marks.get(key(path)) ?? null;

  $effect(() => {
    void version;
    listDir(root).then(
      (list) => ((entries = list), (error = "")),
      (e) => (error = String(e)),
    );
  });

  // The row last clicked or focused, or else the file in front: new items go in its folder.
  let selected = $state<{ path: string; dir: boolean } | null>(null);
  $effect(() => {
    if (active && within(active, root)) selected = { path: active, dir: false };
  });
  const targetDir = () => {
    if (!selected) return root;
    const dir = selected.dir ? selected.path : parent(selected.path);
    return within(dir, root) ? dir : root;
  };

  /** Shows the field for a new file, in the folder of the selected row unless told otherwise. */
  export function newFile(dir = targetDir()) {
    nameError = "";
    editing = { kind: "create", dir, folder: false };
  }

  export function newFolder(dir = targetDir()) {
    nameError = "";
    editing = { kind: "create", dir, folder: true };
  }

  /** Open folders stay open under their new path. */
  function moved(from: string, to: string) {
    // The selection follows the renamed or moved row.
    if (selected && within(selected.path, from)) {
      selected = { ...selected, path: to + selected.path.slice(from.length) };
    }
    for (const path of [...expanded]) {
      if (!within(path, from)) continue;
      expanded.delete(path);
      expanded.add(to + path.slice(from.length));
    }
    onrenamed(from, to);
    onchanged();
  }

  function rename(path: string) {
    nameError = "";
    editing = { kind: "rename", path };
  }

  async function duplicate(path: string) {
    try {
      await duplicateFile(path);
      onchanged();
    } catch (e) {
      onerror(`${baseName(path)}: ${e}`);
    }
  }

  async function submit(name: string) {
    const target = editing;
    if (!target || busy) return;
    if (target.kind === "rename" && name === baseName(target.path)) return void (editing = null);
    busy = true;
    try {
      if (target.kind === "rename") {
        const problem = renameproblem(target.path, `${parent(target.path)}\\${name}`);
        if (problem) throw problem;
        moved(target.path, await renamePath(target.path, name));
      } else if (target.folder) {
        await createDir(target.dir, name);
        onchanged();
      } else {
        const path = await createFile(target.dir, name);
        onchanged();
        onopen(path);
      }
      // The user may have started another name in the meantime.
      if (editing === target) editing = null;
    } catch (e) {
      nameError = String(e);
    } finally {
      busy = false;
    }
  }

  /** The folder that holds a path. */
  const parent = (path: string) => path.slice(0, path.length - baseName(path).length - 1);

  async function reveal(entry: Entry) {
    try {
      await revealPath(entry.path);
    } catch (e) {
      onerror(`${entry.name}: ${e}`);
    }
  }

  async function copyPath(entry: Entry) {
    try {
      await navigator.clipboard.writeText(entry.path);
    } catch (e) {
      onerror(`${entry.name}: ${e}`);
    }
  }

  function showMenu(event: MouseEvent, entry: Entry | null) {
    // On a file, new items go next to it.
    const dir = !entry ? root : entry.is_dir ? entry.path : parent(entry.path);
    const items: Item[] = [
      { label: "Nuovo file", run: () => newFile(dir) },
      { label: "Nuova cartella", run: () => newFolder(dir) },
    ];
    if (entry) {
      items.push({ label: "Rinomina", keys: "F2", run: () => rename(entry.path) });
      if (!entry.is_dir) items.push({ label: "Duplica", run: () => void duplicate(entry.path) });
      // Files go with Canc only; folders keep the menu entry.
      if (entry.is_dir) {
        items.push({ label: "Elimina", keys: "Canc", run: () => ondelete(entry.path, entry.is_dir) });
      }
      if (onshare && !entry.is_dir) {
        items.push({ label: "Invia a Telegram", run: () => onshare(entry.path) });
      }
      items.push(
        { label: "Mostra in Esplora file", run: () => void reveal(entry) },
        { label: "Copia percorso", run: () => void copyPath(entry) },
      );
    }
    void menu.show(event, items);
  }

  /** The folder a drop on `entry` would use, or null when the move makes no sense. */
  function dropTarget(entry: { path: string; is_dir: boolean } | null) {
    if (!dragged) return null;
    const dir = !entry ? root : entry.is_dir ? entry.path : parent(entry.path);
    if (parent(dragged.path).toLowerCase() === dir.toLowerCase()) return null;
    return within(dir, dragged.path) ? null : dir;
  }

  // Where the press began; a drag starts only after a few pixels.
  let press: { entry: Entry; x: number; y: number } | null = null;
  let ghost = $state<{ name: string; x: number; y: number } | null>(null);
  let host: HTMLDivElement;

  function pointerMove(event: PointerEvent) {
    if (!press) return;
    const { clientX: x, clientY: y } = event;
    if (!dragged) {
      if (Math.hypot(x - press.x, y - press.y) < 5) return;
      dragged = press.entry;
      menu.close();
    }
    ghost = { name: dragged.name, x, y };
    const under = document.elementFromPoint(x, y);
    const row = under?.closest<HTMLElement>("[data-path]");
    dropDir =
      !under || !host.contains(under)
        ? null
        : dropTarget(row ? { path: row.dataset.path!, is_dir: row.dataset.dir === "true" } : null);
  }

  function endDrag() {
    press = dragged = dropDir = ghost = null;
  }

  async function pointerUp() {
    const item = dragged;
    const dir = dropDir;
    endDrag();
    if (!item) return;
    // The release must not also count as a click on the row.
    const swallow = (event: Event) => event.stopPropagation();
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, { capture: true }));
    if (dir === null) return;
    const question = `Spostare "${item.name}" nella cartella "${baseName(dir)}"?`;
    if (!(await ask(question, { kind: "warning" }))) return;
    try {
      const problem = renameproblem(item.path, `${dir.replace(/\\+$/, "")}\\${item.name}`);
      if (problem) throw problem;
      const to = await movePath(item.path, dir);
      if (dir !== root) expanded.add(dir);
      moved(item.path, to);
    } catch (e) {
      onerror(`${item.name}: ${e}`);
    }
  }

  const tree: Tree = {
    expanded,
    get dropDir() {
      return dropDir;
    },
    get selected() {
      return selected?.path ?? null;
    },
    select(entry) {
      selected = { path: entry.path, dir: entry.is_dir };
    },
    dragStart(event, entry) {
      if (event.button === 0) press = { entry, x: event.clientX, y: event.clientY };
    },
    get editing() {
      return editing;
    },
    get nameError() {
      return nameError;
    },
    submit,
    cancel: () => (editing = null),
    menu: showMenu,
    // Only the focused row reacts, so Delete in the editor never reaches a file.
    key(event, entry) {
      if (event.ctrlKey || event.altKey || event.shiftKey) return;
      if (event.key === "F2") rename(entry.path);
      else if (event.key === "Delete") ondelete(entry.path, entry.is_dir);
      else return;
      event.preventDefault();
    },
  };
</script>

<svelte:window
  onpointermove={pointerMove}
  onpointerup={pointerUp}
  onpointercancel={endDrag}
  onblur={endDrag}
  onkeydown={(event) => event.key === "Escape" && endDrag()}
/>

<div
  bind:this={host}
  class="files"
  class:drop={dropDir === root}
  role="group"
  aria-label="File"
  oncontextmenu={(event) => showMenu(event, null)}
>
  {#if error}<div class="error">{error}<CopyButton text={error} /></div>{/if}
  {#if editing?.kind === "create" && editing.dir === root}
    <NameInput {tree} depth={0} folder={editing.folder} />
  {/if}
  {#each entries as entry (entry.path)}
    <TreeNode {entry} depth={0} {active} {version} {tree} {markOf} {onopen} />
  {/each}
</div>

{#if ghost}
  <div class="ghost" style:left="{ghost.x + 12}px" style:top="{ghost.y + 8}px">{ghost.name}</div>
{/if}

<ContextMenu bind:this={menu} />

<style>
  /* The free space below the tree takes drops into the open folder. */
  .files {
    padding-bottom: 48px;
  }
  .ghost {
    position: fixed;
    z-index: 30;
    pointer-events: none;
    padding: 3px 10px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius);
    background: var(--bg-3);
    color: var(--text);
    font-size: 12px;
  }
  .files.drop {
    background: var(--accent-softer);
  }
</style>
