<!-- A dialog with a few fields: names, addresses, or one choice from a list. -->
<script lang="ts" module>
  export interface Field {
    label: string;
    placeholder?: string;
    /** The text to start from, or the value of the option chosen at first. */
    value?: string;
    /** True when it can be left empty. */
    optional?: boolean;
    /** True when the starting text cannot be confirmed as it is. */
    change?: boolean;
    /** With options the field is a list to choose from. */
    options?: { value: string; label: string; note?: string }[];
  }

  export interface Form {
    title: string;
    text?: string;
    /** Text of the button that confirms, and while the work goes on. */
    action: string;
    working: string;
    fields: Field[];
    /** Receives one value for each field. The dialog stays open until its owner closes it. */
    submit: (values: string[]) => void;
  }
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import CopyButton from "./CopyButton.svelte";
  import { dialogs } from "./dialogs.svelte";

  let {
    form,
    busy,
    error,
    oncancel,
    onstop = null,
  }: {
    form: Form;
    busy: boolean;
    error: string;
    oncancel: () => void;
    /** Stops the work in progress; null when there is nothing to stop. */
    onstop?: (() => void) | null;
  } = $props();

  // The fields start from the request and then belong to the user.
  let values = $state(untrack(() => form.fields.map((f) => f.value ?? "")));
  let box: HTMLDivElement;

  const ready = $derived(
    form.fields.every((field, i) => {
      const value = values[i].trim();
      return field.optional || (!!value && !(field.change && value === field.value));
    }),
  );

  onMount(() => {
    let back: Element | null = null;
    // After the menu that opened the dialog has given up the focus.
    const frame = requestAnimationFrame(() => {
      back = document.activeElement;
      const inputs = [...box.querySelectorAll<HTMLInputElement>("input:not([type=radio]), input:checked")];
      const first = inputs.find((input) => !input.value) ?? inputs[0];
      first?.focus();
      if (first?.type === "text") first.select();
    });
    return () => {
      cancelAnimationFrame(frame);
      if (back instanceof HTMLElement && back.isConnected) back.focus();
    };
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!busy && ready) form.submit(values.map((value) => value.trim()));
  }

  function keydown(event: KeyboardEvent) {
    // A question on top of this dialog has the keyboard, and may just have closed.
    if (dialogs.queue.length || event.defaultPrevented) return;
    // Nothing behind the dialog reacts to the keyboard.
    event.stopPropagation();
    if (event.key === "Escape") {
      event.preventDefault();
      if (!busy) oncancel();
    } else if (event.key === "Tab") {
      event.preventDefault();
      const items = [
        ...box.querySelectorAll<HTMLElement>("input:not([type=radio]), input:checked, button:not(:disabled)"),
      ];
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
  <div class="dialog" role="dialog" aria-modal="true" aria-labelledby="form-title" bind:this={box}>
    <form onsubmit={submit}>
      <h2 id="form-title">{form.title}</h2>
      {#if form.text}<p class="text">{form.text}</p>{/if}
      {#each form.fields as field, i (i)}
        {#if field.options}
          <div class="options" role="radiogroup" aria-label={field.label}>
            {#each field.options as option (option.value)}
              <label>
                <input type="radio" name="form-field-{i}" value={option.value} disabled={busy} bind:group={values[i]} />
                <span class="name">{option.label}</span>
                {#if option.note}<span class="note">{option.note}</span>{/if}
              </label>
            {/each}
          </div>
        {:else}
          <label class="field">
            <span>{field.label}</span>
            <input type="text" placeholder={field.placeholder} spellcheck="false" autocomplete="off" readonly={busy} bind:value={values[i]} />
          </label>
        {/if}
      {/each}
      {#if error}<div class="error">{error}<CopyButton text={error} /></div>{/if}
      <div class="actions">
        {#if onstop}
          <button type="button" class="btn ghost" onclick={onstop}>Ferma</button>
        {:else}
          <button type="button" class="btn ghost" disabled={busy} onclick={oncancel}>Annulla</button>
        {/if}
        <button type="submit" class="btn primary" disabled={busy || !ready}>{busy ? form.working : form.action}</button>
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
    width: min(440px, 100%);
    padding: 18px 20px 16px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-xl);
    background: var(--bg-3);
    box-shadow: var(--shadow);
  }
  h2 {
    margin: 0;
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
  }
  .text {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin-top: 14px;
    color: var(--text-2);
    font-size: 12px;
  }
  .field input {
    width: 100%;
    height: 32px;
    background: var(--bg-2);
  }
  .options {
    max-height: min(280px, 45vh);
    margin-top: 14px;
    padding: 4px;
    overflow-y: auto;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    background: var(--bg-2);
  }
  .options label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border-radius: var(--radius);
    font-size: 13px;
  }
  .options label:hover {
    background: var(--bg-4);
  }
  .options label:has(:checked) {
    background: var(--bg-5);
  }
  .options input {
    flex: none;
    width: 14px;
    height: 14px;
    margin: 0;
    padding: 0;
    accent-color: var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .note {
    color: var(--muted);
    font-size: 11.5px;
  }
  .error {
    max-height: 30vh;
    margin-top: 12px;
    overflow-y: auto;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
</style>
