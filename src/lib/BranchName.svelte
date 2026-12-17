<!-- Field for the name of a new branch: Enter creates it, Escape cancels. -->
<script lang="ts">
  import { onMount } from "svelte";

  let { onsubmit, oncancel }: { onsubmit: (name: string) => void; oncancel: () => void } = $props();

  let name = $state("");
  let input: HTMLInputElement;

  // After the menu that opened the field has given up the focus.
  onMount(() => void requestAnimationFrame(() => input?.focus()));

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (name.trim()) onsubmit(name.trim());
  }
</script>

<form onsubmit={submit}>
  <input
    bind:this={input}
    bind:value={name}
    spellcheck="false"
    aria-label="Nome del nuovo branch"
    placeholder="Nome del nuovo branch"
    onkeydown={(event) => event.key === "Escape" && oncancel()}
  />
  <button class="btn primary" disabled={!name.trim()}>Crea</button>
  <button class="btn ghost" type="button" onclick={oncancel}>Annulla</button>
</form>

<style>
  form {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  input {
    flex: 1;
    min-width: 140px;
    height: 28px;
  }
</style>
