<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { listen } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import { ask } from "./dialogs.svelte";
  import { onMount, tick } from "svelte";
  import {
    baseName,
    telegramDisconnect,
    telegramItems,
    telegramSendFile,
    telegramSendText,
    type TelegramItem,
    type TelegramStatus,
  } from "./api";
  import Icon from "./Icon.svelte";
  import { prefs } from "./settings.svelte";

  let {
    status,
    root,
    onopen,
  }: {
    status: TelegramStatus;
    root: string | null;
    onopen: (path: string) => void;
  } = $props();

  // The editor opens text only: these are shown by name.
  const BINARY =
    /\.(png|jpe?g|gif|webp|bmp|heic|mp4|mov|webm|mp3|m4a|ogg|wav|pdf|zip|rar|7z|docx?|xlsx?|pptx?|exe|apk|bin)$/i;
  const clock = new Intl.DateTimeFormat("it-IT", { hour: "2-digit", minute: "2-digit" });

  let items = $state<TelegramItem[]>([]);
  let text = $state("");
  let error = $state("");
  let sending = $state(false);
  let copied = $state(0);
  let list: HTMLDivElement;
  let field: HTMLTextAreaElement;

  function add(more: TelegramItem[]) {
    const known = new Set(items.map((i) => i.id));
    items = [...items, ...more.filter((i) => !known.has(i.id))].sort((a, b) => a.id - b.id);
  }

  onMount(() => {
    const unlisten = listen<TelegramItem>("telegram-item", ({ payload }) => add([payload]));
    // Read after listening, so no item falls in between.
    void unlisten.then(async () => add(await telegramItems()));
    return () => void unlisten.then((stop) => stop());
  });

  // The newest message stays in view.
  $effect(() => {
    void items.length;
    void tick().then(() => (list.scrollTop = list.scrollHeight));
  });

  async function run(action: () => Promise<void>) {
    sending = true;
    error = "";
    try {
      await action();
    } catch (e) {
      error = String(e);
    }
    sending = false;
  }

  async function removeBot() {
    const question =
      "Rimuovere il bot? Si cancellano il token e l'abbinamento con la chat. Per tornare serviranno il token e un nuovo abbinamento.";
    if (await ask(question, { title: "Rimuovere il bot", kind: "warning", okLabel: "Rimuovi", danger: true })) void run(telegramDisconnect);
  }

  function sendText() {
    if (sending || !text.trim()) return;
    void run(async () => {
      const sent = text;
      await telegramSendText(sent);
      // What was typed during the sending stays.
      if (text === sent) text = "";
    });
  }

  async function sendFiles() {
    const paths = await open({ multiple: true, defaultPath: root ?? undefined });
    if (!paths) return;
    void run(async () => {
      for (const path of paths) await telegramSendFile(path);
    });
  }

  function keydown(event: KeyboardEvent) {
    if (event.key !== "Enter" || event.shiftKey || event.isComposing) return;
    event.preventDefault();
    sendText();
  }

  // A click on the empty parts of the box goes to the text field.
  function focusField(event: MouseEvent) {
    if ((event.target as HTMLElement).closest("button, textarea")) return;
    event.preventDefault();
    field.focus();
  }

  async function copy(item: TelegramItem) {
    await navigator.clipboard.writeText(item.text);
    copied = item.id;
    setTimeout(() => copied === item.id && (copied = 0), 1500);
  }
</script>

<div class="telegram">
  <div class="top">
    <span
      class="state"
      title="Connesso. La chat abbinata può modificare i file{prefs.telegramRun ? ' ed eseguire comandi' : ''} su questo PC."
    >
      <span class="dot"></span>
      <span class="name">@{status.bot}</span>
    </span>
    <button
      class="icon-btn"
      title="Rimuovi il bot"
      aria-label="Rimuovi il bot"
      onclick={removeBot}
    >
      <Icon name="trash" size={15} />
    </button>
  </div>

  <div class="messages" bind:this={list}>
    {#each items as item (item.id)}
      <div class="row" class:out={!item.incoming}>
        <div class="bubble">
          {#if item.file}
            {#if BINARY.test(item.file)}
              <span class="chip" title={item.file}>
                <Icon name="file" size={14} />{baseName(item.file)}
              </span>
            {:else}
              <button class="chip" title={item.file} onclick={() => onopen(item.file!)}>
                <Icon name="file" size={14} />{baseName(item.file)}
              </button>
            {/if}
          {/if}
          {#if item.text}<p>{item.text}</p>{/if}
          <span class="meta">
            {#if item.text}
              <button class="copy" onclick={() => copy(item)}>
                {copied === item.id ? "Copiato" : "Copia"}
              </button>
            {/if}
            {clock.format(item.time)}
          </span>
        </div>
      </div>
    {:else}
      <div class="empty">
        <strong>Nessun messaggio</strong>
        <span>
          Scrivi qui sotto, o dal telefono al bot: testo e file passano da un dispositivo all'altro.
        </span>
        <span>I file ricevuti vanno nella cartella <code>telegram</code> del progetto.</span>
        <span class="warning">
          La chat abbinata può modificare i file{prefs.telegramRun ? " ed eseguire comandi" : ""} su questo PC. Proteggi il tuo
          account Telegram.
        </span>
      </div>
    {/each}
  </div>

  {#if error}
    <div class="error banner" role="alert"><Icon name="alert" size={14} /> <span>{error}</span><CopyButton text={error} /></div>
  {/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="composer" onmousedown={focusField}>
    <textarea
      bind:this={field}
      rows="1"
      aria-label="Messaggio per il telefono"
      placeholder="Scrivi al telefono…"
      bind:value={text}
      onkeydown={keydown}
    ></textarea>
    <div class="bottom">
      <button class="icon-btn" title="Invia un file" aria-label="Invia un file" disabled={sending} onclick={sendFiles}>
        <Icon name="paperclip" size={16} />
      </button>
      <button class="send" title="Invia (Invio)" aria-label="Invia" onclick={sendText} disabled={sending || !text.trim()}>
        <Icon name="send" size={15} stroke={2.2} />
      </button>
    </div>
  </div>
</div>

<style>
  .telegram {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
    font-size: 12.5px;
  }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    padding: 4px 8px 8px 14px;
    border-bottom: 1px solid var(--line);
  }
  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-weight: 600;
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dot {
    flex-shrink: 0;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--green);
  }

  .messages {
    display: flex;
    flex-direction: column;
    gap: 6px;
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 12px 12px 8px;
    user-select: text;
  }
  .row {
    display: flex;
    justify-content: flex-start;
  }
  .row.out {
    justify-content: flex-end;
  }
  .bubble {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    min-width: 0;
    max-width: 88%;
    padding: 7px 10px 5px;
    border-radius: 12px 12px 12px 4px;
    background: var(--bg-3);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }
  .out .bubble {
    align-items: flex-end;
    border-radius: 12px 12px 4px 12px;
    background: var(--accent-soft);
  }
  p {
    margin: 0;
    white-space: pre-wrap;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
    padding: 4px 8px;
    border-radius: var(--radius-lg);
    background: rgba(255, 255, 255, 0.06);
    color: var(--text);
    font: inherit;
    text-align: left;
  }
  button.chip {
    cursor: pointer;
  }
  button.chip:hover {
    background: rgba(255, 255, 255, 0.11);
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--muted);
    font-size: 10.5px;
  }
  .copy {
    padding: 0;
    color: var(--muted);
    font-size: 10.5px;
    opacity: 0;
  }
  .bubble:hover .copy,
  .copy:focus-visible {
    opacity: 1;
  }
  .copy:hover {
    color: var(--text);
  }

  .empty {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: auto 0;
    padding: 0 8px;
    color: var(--muted);
    line-height: 1.5;
    text-align: center;
  }
  .empty strong {
    color: var(--text-2);
  }
  .warning {
    margin-top: 8px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
    font-size: 11.5px;
  }

  .banner {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    flex-shrink: 0;
    margin: 0 12px 8px;
    padding: 8px 10px;
    border-radius: var(--radius);
    background: var(--del-bg);
    border: 1px solid var(--line-2);
  }

  .composer {
    flex-shrink: 0;
    margin: 0 12px 12px;
    background: var(--bg-2);
    border: 1px solid var(--line-2);
    border-radius: 12px;
    cursor: text;
    transition:
      border-color var(--fast),
      box-shadow var(--fast);
  }
  .composer:hover {
    border-color: var(--line-3);
  }
  .composer:focus-within {
    border-color: var(--accent-line);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .composer textarea {
    display: block;
    width: 100%;
    resize: none;
    /* Grows with the text, up to a third of the window. */
    field-sizing: content;
    min-height: calc(1lh + 12px);
    max-height: 33vh;
    padding: 10px 14px 2px;
    background: transparent;
    border: none;
    line-height: 1.6;
  }
  .composer textarea:focus {
    outline: none;
    box-shadow: none;
  }
  .bottom {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 4px 8px 8px;
  }
  .send {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: var(--accent-strong);
    color: var(--on-accent);
  }
  .send:hover:not(:disabled) {
    background: var(--accent);
  }
  .send:disabled {
    background: var(--bg-4);
    color: var(--muted);
    opacity: 1;
  }
</style>
