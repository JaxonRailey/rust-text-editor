<script lang="ts">
  import { onMount } from "svelte";
  import FileIcon from "./FileIcon.svelte";
  import type { Tree } from "./tree";

  let {
    tree,
    depth,
    initial = "",
    folder = false,
  }: { tree: Tree; depth: number; initial?: string; folder?: boolean } = $props();

  // The field starts from the old name; a tree reload must not overwrite what is typed.
  // svelte-ignore state_referenced_locally
  let name = $state(initial);
  let input: HTMLInputElement;

  onMount(() => {
    input.focus();
    // As in VS Code, the extension stays out of the selection.
    const dot = name.lastIndexOf(".");
    input.setSelectionRange(0, dot > 0 && !folder ? dot : name.length);
  });

  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter") tree.submit(name);
    else if (event.key === "Escape") tree.cancel();
  }
</script>

<div class="line" style:padding-left="{depth * 24 + 28}px">
  <FileIcon {name} dir={folder} />
  <input
    bind:this={input}
    bind:value={name}
    aria-label={folder ? "Nome della cartella" : "Nome del file"}
    spellcheck="false"
    onkeydown={keydown}
    onblur={() => tree.cancel()}
  />
</div>
{#if tree.nameError}
  <div class="error" style:padding-left="{depth * 24 + 28}px">{tree.nameError}</div>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding-right: 10px;
  }
  input {
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 4px;
    border: 1px solid var(--accent);
    border-radius: var(--radius-sm);
    outline: none;
    background: var(--bg-0);
    color: var(--text);
    font: inherit;
  }
  .error {
    padding-block: 2px;
    padding-right: 10px;
    font-size: 12px;
  }
</style>
