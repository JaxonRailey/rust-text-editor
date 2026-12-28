<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    defaultName,
    busy,
    error,
    onpublish,
    oncancel,
    onstop = null,
  }: {
    defaultName: string;
    busy: boolean;
    error: string;
    onpublish: (name: string, isPrivate: boolean) => void;
    oncancel: () => void;
    /** Stops the publication in progress; null when there is nothing to stop. */
    onstop?: (() => void) | null;
  } = $props();

  // The field starts from the folder name and then belongs to the user.
  let name = $state(untrack(() => defaultName));
  let isPrivate = $state(true);
  let box = $state<HTMLDivElement>();

  /** Focus and selection on opening; focus goes back where it was on closing. */
  function opening(node: HTMLInputElement) {
    const back = document.activeElement;
    node.select();
    return {
      destroy() {
        if (back instanceof HTMLElement && back.isConnected) back.focus();
      },
    };
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!busy && name.trim()) onpublish(name.trim(), isPrivate);
  }

  function keydown(event: KeyboardEvent) {
    // Nothing behind the dialog reacts to the keyboard.
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      if (!busy) oncancel();
    } else if (event.key === "Tab" && box) {
      event.preventDefault();
      const items = [...box.querySelectorAll<HTMLElement>("input, button:not(:disabled)")];
      const step = event.shiftKey ? -1 : 1;
      const index = items.indexOf(document.activeElement as HTMLElement);
      items[(index + step + items.length) % items.length]?.focus();
    }
  }
</script>

<!-- Capture phase: the shortcuts of the window never see the keys. -->
<svelte:window onkeydowncapture={keydown} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" onpointerdown={(event) => event.target === event.currentTarget && !busy && oncancel()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="publish-title" bind:this={box}>
    <form onsubmit={submit}>
      <h2 id="publish-title">Pubblica su GitHub</h2>
      <div class="group">
        <input aria-label="Nome del repository" placeholder="Nome del repository" spellcheck="false" readonly={busy} bind:value={name} use:opening />
        <div class="switch" role="group" aria-label="Visibilità">
          <button type="button" aria-pressed={isPrivate} disabled={busy} onclick={() => (isPrivate = true)}>Privato</button>
          <button type="button" aria-pressed={!isPrivate} disabled={busy} onclick={() => (isPrivate = false)}>Pubblico</button>
        </div>
      </div>
      <p class="hint">
        {isPrivate ? "Lo vedi solo tu e chi inviti." : "Il codice sarà visibile a tutti."}
      </p>
      {#if error}<div class="error">{error}<CopyButton text={error} /></div>{/if}
      <div class="actions">
        {#if onstop}
          <button type="button" class="btn ghost" onclick={onstop}>Ferma</button>
        {:else}
          <button type="button" class="btn ghost" disabled={busy} onclick={oncancel}>Annulla</button>
        {/if}
        <button type="submit" class="btn primary" disabled={busy || !name.trim()}>
          <Icon name="arrow-up" size={14} stroke={2.2} />
          {busy ? "Pubblicazione…" : "Pubblica"}
        </button>
      </div>
    </form>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgba(0, 0, 0, 0.5);
  }
  .dialog {
    width: min(480px, 100%);
    padding: 18px 20px 16px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-xl);
    background: var(--bg-3);
    box-shadow: var(--shadow);
  }
  h2 {
    margin: 0 0 14px;
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  /* The field and the two choices are one control. */
  .group {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    background: var(--bg-2);
  }
  .group:focus-within {
    border-color: var(--accent);
  }
  input {
    flex: 1;
    min-width: 0;
    border: 0;
    background: transparent;
  }
  input:focus {
    /* The border of the group shows the focus. */
    outline: none;
    box-shadow: none;
  }
  .switch {
    display: flex;
    flex: none;
    gap: 2px;
    padding: 2px;
    border-radius: var(--radius);
    background: var(--bg-4);
  }
  .switch button {
    height: 24px;
    padding: 0 10px;
    border-radius: var(--radius);
    color: var(--muted);
    font-size: 12px;
  }
  .switch button[aria-pressed="true"] {
    background: var(--accent-strong);
    color: var(--on-accent);
    font-weight: 600;
  }
  .hint {
    margin: 8px 2px 0;
    color: var(--muted);
    font-size: 11.5px;
  }
  .error {
    max-height: 30vh;
    overflow-y: auto;
    margin-top: 10px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
