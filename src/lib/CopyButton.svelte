<!-- A small button beside an error, to copy its text. -->
<script lang="ts">
  import Icon from "./Icon.svelte";

  let { text }: { text: string } = $props();

  let done = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy(event: MouseEvent) {
    event.stopPropagation();
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // Another program can hold the clipboard: the button simply does not confirm.
      return;
    }
    done = true;
    clearTimeout(timer);
    timer = setTimeout(() => (done = false), 1500);
  }

  $effect(() => () => clearTimeout(timer));
</script>

<button
  type="button"
  class="copy"
  class:done
  title={done ? "Copiato" : "Copia l'errore"}
  aria-label={done ? "Copiato" : "Copia l'errore"}
  onclick={copy}
>
  <Icon name={done ? "check" : "copy"} size={13} stroke={1.8} />
</button>

<style>
  .copy {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    width: 20px;
    height: 20px;
    margin-left: 4px;
    border-radius: var(--radius);
    color: var(--muted);
    vertical-align: middle;
    user-select: none;
  }
  .copy:hover {
    background: var(--bg-5);
    color: var(--text);
  }
  .copy.done {
    color: var(--green);
  }
</style>
