<script lang="ts">
  import { tick } from "svelte";
  import { dialogs, type DialogKind } from "./dialogs.svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  const titles: Record<DialogKind, string> = {
    info: "Informazione",
    warning: "Conferma",
    error: "Errore",
  };
  const icons: Record<DialogKind, IconName> = {
    info: "check",
    warning: "alert",
    error: "alert",
  };

  const current = $derived(dialogs.queue[0]);
  const kind = $derived<DialogKind>(current?.danger ? "error" : (current?.kind ?? "info"));

  let box = $state<HTMLDivElement>();
  let opener: HTMLElement | null = null;

  // Focus goes to the dialog, and back to where it was when the last one closes.
  $effect(() => {
    if (!current) return;
    if (!opener && document.activeElement instanceof HTMLElement) opener = document.activeElement;
    void tick().then(() => {
      const buttons = box?.querySelectorAll<HTMLButtonElement>("button");
      if (!buttons?.length) return;
      // A destructive action starts on its safe answer.
      const safe = current.danger && current.confirm ? buttons[0] : buttons[buttons.length - 1];
      safe.focus();
    });
  });

  function answer(ok: boolean) {
    const done = dialogs.queue.shift();
    done?.resolve(ok);
    if (dialogs.queue.length) return;
    const back = opener;
    opener = null;
    if (back?.isConnected) back.focus();
  }

  function keydown(event: KeyboardEvent) {
    if (!current) return;
    // Nothing behind the dialog reacts to the keyboard.
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      answer(false);
    } else if (event.key === "Tab" && box) {
      event.preventDefault();
      const buttons = [...box.querySelectorAll<HTMLButtonElement>("button")];
      const step = event.shiftKey ? -1 : 1;
      const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
      buttons[(index + step + buttons.length) % buttons.length]?.focus();
    } else if (event.key === "Enter" && !(event.target instanceof HTMLButtonElement)) {
      event.preventDefault();
      // As on opening: a click on the text must not turn Enter into a destructive yes.
      answer(!(current.danger && current.confirm));
    }
  }
</script>

<!-- Capture phase: the field behind the dialog never sees the keys. -->
<svelte:window onkeydowncapture={keydown} />

{#if current}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="backdrop" onpointerdown={(event) => event.target === event.currentTarget && current.confirm && answer(false)}>
    <div
      class="dialog {kind}"
      role={current.confirm ? "alertdialog" : "dialog"}
      aria-modal="true"
      aria-labelledby="dialog-title"
      aria-describedby="dialog-text"
      bind:this={box}
    >
      <div class="head">
        <span class="badge"><Icon name={icons[kind]} size={18} stroke={1.8} /></span>
        <h2 id="dialog-title">{current.title ?? titles[current.kind ?? (current.confirm ? "warning" : "info")]}</h2>
      </div>
      <p data-error id="dialog-text">{current.message}</p>
      <div class="actions">
        {#if current.confirm}
          <button class="secondary" onclick={() => answer(false)}>{current.cancelLabel ?? "Annulla"}</button>
        {/if}
        <button class="primary" onclick={() => answer(true)}>{current.okLabel ?? "OK"}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgba(0, 0, 0, 0.5);
    backdrop-filter: blur(2px);
    animation: fade 120ms var(--ease);
  }
  .dialog {
    --tone: var(--accent);
    width: min(420px, 100%);
    padding: 18px 20px 16px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-xl);
    background: var(--bg-3);
    box-shadow: var(--shadow);
    user-select: none;
    animation: pop 160ms var(--ease);
  }
  .dialog.error {
    --tone: var(--red);
  }
  .dialog.warning {
    --tone: var(--yellow);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .badge {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    flex: none;
    border-radius: 50%;
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 16%, transparent);
  }
  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  p {
    margin: 12px 0 0;
    padding-left: 40px;
    max-height: 40vh;
    overflow-y: auto;
    font-size: 13px;
    line-height: 1.5;
    color: var(--text-2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
  .actions button {
    min-width: 76px;
    padding: 6px 14px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    font-size: 13px;
  }
  .actions button:hover {
    background: var(--bg-5);
  }
  .actions button:focus-visible {
    outline: 2px solid var(--accent-line);
    outline-offset: 1px;
  }
  .actions .primary {
    border-color: transparent;
    background: var(--accent);
    color: var(--on-accent);
    font-weight: 500;
  }
  .actions .primary:hover {
    background: var(--accent-strong);
  }
  .error .primary {
    background: var(--red);
    color: #1b1c1f;
  }
  .error .primary:hover {
    background: color-mix(in srgb, var(--red) 85%, white);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.97);
    }
  }
</style>
