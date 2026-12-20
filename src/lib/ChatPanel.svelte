<script lang="ts">
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import {
    baseName,
    chatCancel,
    chatSend,
    folderFiles,
    readContext,
    telegramAiReply,
    type ChatMessage,
  } from "./api";
  import { buildContext } from "./chatContext";
  import { byFile, parseAnswer, type Edit } from "./chatEdit";
  import Dropdown from "./Dropdown.svelte";
  import Icon from "./Icon.svelte";
  import { onLanguageLoaded, renderMarkdown } from "./markdown";
  import {
    catalog,
    loadModels,
    modelOptions,
    provider,
    providerName,
    splitRef,
  } from "./settings.svelte";

  /** The edits of one file: its path when it was sent, else its name in the project. */
  export interface FileChange {
    name: string;
    path: string | null;
    root: string | null;
    edits: Edit[];
  }
  interface OpenFile {
    path: string;
    content: string;
  }
  let {
    file,
    docs,
    root,
    onedit,
    onsettings,
  }: {
    file: OpenFile | null;
    docs: OpenFile[];
    root: string | null;
    /** Changes files. Throws, and changes nothing, when an edit does not fit. */
    onedit: (changes: FileChange[]) => Promise<void>;
    onsettings: () => void;
  } = $props();

  let messages = $state<ChatMessage[]>([]);
  let input = $state("");
  // What went with a question, by its position in `messages`.
  let sent = $state<Record<number, string>>({});
  let busy = $state(false);
  let error = $state("");
  const config = $derived(provider.config);
  // The model picked for this chat; empty means the default one.
  let picked = $state("");
  const model = $derived(picked || config?.model || "");
  // What the running request saw, to know which files its edits mean.
  let target: { paths: Map<string, string>; current: string | null; root: string | null } | null =
    null;
  // Outcome of the edits of an answer, by its position in `messages`.
  let results = $state<Record<number, { ok: boolean; text: string }>>({});
  let list: HTMLDivElement;
  let requestId = 0;
  // Id of the Telegram "/ai" question being answered: its outcome goes back to the phone.
  let remote: number | null = null;
  // Bumped when a code language finishes loading, to colour blocks already shown.
  let languagesLoaded = $state(0);

  interface ChatEvent {
    id: number;
    delta: string | null;
    error: string | null;
    done: boolean;
  }

  // Text received and not shown yet: the answer is drawn again at most every 50 ms,
  // because each drawing renders all its Markdown and colours all its code.
  let buffer = "";
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** True when the list is scrolled to the end: only then it follows the new text. */
  const atEnd = () => list.scrollHeight - list.scrollTop - list.clientHeight < 48;

  function scrollIfFollowing(follow: boolean) {
    if (follow) void tick().then(() => (list.scrollTop = list.scrollHeight));
  }

  /** Adds the text received so far to the answer. */
  function flush() {
    clearTimeout(timer);
    timer = undefined;
    if (!buffer) return;
    const follow = atEnd();
    const last = messages.at(-1);
    if (last?.role === "assistant") last.content += buffer;
    buffer = "";
    scrollIfFollowing(follow);
  }

  function dropBuffer() {
    clearTimeout(timer);
    timer = undefined;
    buffer = "";
  }

  onMount(() => {
    const unlisten = listen<ChatEvent>("chat-event", async ({ payload }) => {
      // Events of a cancelled request arrive with an old id.
      if (payload.id !== requestId || !busy) return;
      if (payload.delta) {
        buffer += payload.delta;
        timer ??= setTimeout(flush, 50);
      }
      if (payload.error) error = payload.error;
      if (payload.done) {
        flush();
        const follow = atEnd();
        const index = messages.length - 1;
        // Without text there is nothing to apply: the edits must never come from the question.
        const answered = messages[index]?.role === "assistant" && !!messages[index].content;
        const edited = payload.error || !answered ? null : target;
        const empty = !payload.error && !answered ? "Il provider ha dato una risposta vuota." : null;
        if (empty) error = empty;
        finish();
        if (edited) await applyAnswer(edited, index);
        report(payload.error ?? empty);
        scrollIfFollowing(follow);
      }
    });
    // A "/ai" from the phone is a question typed in this panel.
    const unlistenAsk = listen<{ id: number; text: string }>("telegram-ai", ({ payload }) => {
      if (busy) {
        void telegramAiReply(payload.id, null, "L'assistente sta già rispondendo nell'IDE: riprova tra poco.");
      } else {
        void send(payload.text, payload.id);
      }
    });
    const unlistenNew = listen("telegram-ai-new", () => {
      if (!busy) reset();
    });
    const unlistenCancel = listen<number>("telegram-ai-cancel", ({ payload }) => {
      if (payload === remote) void stop();
    });
    const stopLanguages = onLanguageLoaded(() => languagesLoaded++);
    return () => {
      dropBuffer();
      stopLanguages();
      // The panel goes away when AI support is turned off.
      if (busy) {
        void chatCancel();
        report("L'assistente è stato chiuso nell'IDE.");
      }
      for (const done of [unlisten, unlistenAsk, unlistenNew, unlistenCancel]) {
        void done.then((stop) => stop());
      }
    };
  });

  function render(content: string, _languages: number) {
    return renderMarkdown(parseAnswer(content).display);
  }

  async function applyAnswer(seen: NonNullable<typeof target>, index: number) {
    const { edits, incomplete } = parseAnswer(messages[index]?.content ?? "");
    if (!edits.length && !incomplete) return;
    try {
      if (incomplete) throw new Error("La risposta è incompleta.");
      const files = byFile(edits, seen.current);
      await onedit(
        [...files].map(([name, edits]) => ({
          name,
          path: seen.paths.get(name) ?? null,
          root: seen.root,
          edits,
        })),
      );
      results[index] = {
        ok: true,
        text: `Modificato: ${[...files.keys()].join(", ")}. Ctrl+Z annulla. Da salvare.`,
      };
    } catch (e) {
      const reason = e instanceof Error ? e.message : String(e);
      results[index] = { ok: false, text: `Nessun file modificato. ${reason}` };
    }
  }

  /** Sends the outcome of a question from Telegram back to the phone. */
  function report(failure: string | null) {
    if (remote === null) return;
    const id = remote;
    remote = null;
    if (failure) return void telegramAiReply(id, null, failure);
    const last = messages.length - 1;
    const answer = parseAnswer(messages[last]?.content ?? "").display.trim();
    const text = [answer, results[last]?.text].filter(Boolean).join("\n\n");
    void telegramAiReply(id, text, null);
  }

  function reset() {
    dropBuffer();
    messages = [];
    sent = {};
    results = {};
    error = "";
  }

  function finish() {
    busy = false;
    // Drop an answer that never started.
    if (messages.at(-1)?.role === "assistant" && !messages.at(-1)?.content) messages.pop();
  }

  /** Sends the typed question, or the one that came from Telegram (`via` is its id). */
  async function send(question?: string, via?: number) {
    const text = (question ?? input.trim()).trim();
    if (!text || busy) return;
    const history: ChatMessage[] = [...$state.snapshot(messages), { role: "user", content: text }];
    error = "";
    busy = true;
    dropBuffer();
    // A question from the phone leaves what is being typed here alone.
    if (via === undefined) input = "";
    remote = via ?? null;
    target = null;
    // Fixed now: the user may switch tab while the answer arrives.
    const current = file;
    const folder = root;
    messages = [...history, { role: "assistant", content: "" }];
    scrollIfFollowing(true);
    if (via !== undefined) sent[history.length - 1] = "Da Telegram";
    const id = (requestId = Date.now());
    try {
      const asked = history.filter((m) => m.role === "user").map((m) => m.content);
      const reader = { list: folderFiles, read: readContext };
      const context = await buildContext(current, docs, folder, reader, asked);
      // Stopped, or a new chat, while the folder was being read.
      if (id !== requestId || !busy) return;
      if (context) {
        sent[history.length - 1] = [via !== undefined ? "Da Telegram" : "", context.summary]
          .filter(Boolean)
          .join(" · ");
        const name = [...context.paths].find(([, path]) => path === current?.path)?.[0] ?? null;
        target = { paths: context.paths, current: name, root: folder };
      }
      await chatSend(id, history, context?.text ?? null, model);
    } catch (e) {
      if (id !== requestId) return;
      error = String(e);
      finish();
      report(error);
    }
  }

  async function stop() {
    await chatCancel();
    // What arrived before the stop stays visible.
    flush();
    finish();
    report("Risposta interrotta nell'IDE.");
  }

  // A link click would replace the whole app page in the webview.
  function blockLinks(event: MouseEvent) {
    if ((event.target as HTMLElement).closest("a")) event.preventDefault();
  }

  function clickMessages(event: MouseEvent) {
    blockLinks(event);
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button.copy");
    const code = button?.closest(".code-block")?.querySelector("pre code");
    if (!button || !code) return;
    navigator.clipboard.writeText(code.textContent ?? "").then(
      () => {
        button.textContent = "Copiato";
        button.classList.add("done");
        setTimeout(() => {
          button.textContent = "Copia";
          button.classList.remove("done");
        }, 1500);
      },
      (e) => (error = String(e)),
    );
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      void send();
    } else if (event.key === "Escape" && busy) {
      event.preventDefault();
      void stop();
    } else if (event.key === "ArrowUp" && !input) {
      // Brings back the last question, to correct or repeat it.
      const last = messages.findLast((m) => m.role === "user");
      if (!last) return;
      event.preventDefault();
      input = last.content;
    }
  }

  let field: HTMLTextAreaElement;

  // A click on the empty parts of the box goes to the text field.
  function focusField(event: MouseEvent) {
    if ((event.target as HTMLElement).closest("button, textarea, .dropdown")) return;
    event.preventDefault();
    field.focus();
  }
</script>

<div class="chat">
  <div class="head">
    <span class="title">
      Assistente
    </span>
    <span class="actions">
      <button
        class="icon-btn"
        title="Nuova chat"
        disabled={busy}
        onclick={reset}
        ><Icon name="plus" size={15} /></button
      >
      <button class="icon-btn" title="Impostazioni dell'assistente (Ctrl+,)" onclick={onsettings}>
        <Icon name="settings" size={15} />
      </button>
    </span>
  </div>

  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="messages" bind:this={list} onclick={clickMessages} onauxclick={blockLinks}>
    {#each messages as message, i}
      {#if message.role === "user"}
        <div class="message user">{message.content}</div>
        {#if sent[i]}<div class="sent">{sent[i]}</div>{/if}
      {:else}
        <div class="message assistant">
          {#if message.content}
            <div class="text md">{@html render(message.content, languagesLoaded)}</div>
          {:else if busy && i === messages.length - 1}
            <div class="text"><span class="typing"><i></i><i></i><i></i></span></div>
          {:else}
            <div class="text">…</div>
          {/if}
        </div>
        {#if results[i]}
          <div class="result" class:failed={!results[i].ok}>
            <Icon name={results[i].ok ? "check" : "alert"} size={13} />
            <span>{results[i].text}</span>
          </div>
        {/if}
      {/if}
    {:else}
      <p class="hint">
        Chiedi una spiegazione o una modifica. L'assistente legge AGENTS.md e i file che nomini, e può modificare i file del progetto.
      </p>
      {#if config && !config.model}
        <button class="btn" onclick={onsettings}>Configura il provider</button>
      {/if}
    {/each}
  </div>

  {#if error || provider.error}<div class="error banner"><Icon name="alert" size={14} /> <span>{error || provider.error}</span></div>{/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="composer" class:busy onmousedown={focusField}>
    <textarea
      bind:this={field}
      rows="1"
      aria-label="Domanda per l'assistente"
      placeholder={messages.length ? "Scrivi un seguito…" : "Chiedi qualcosa sul codice…"}
      bind:value={input}
      onkeydown={keydown}
    ></textarea>
    <div class="bottom">
      <div class="model">
        <Dropdown
          label="Modello"
          value={model}
          options={modelOptions(config)}
          group={(ref) => providerName(config, ref)}
          display={(ref) => `${splitRef(ref)?.model ?? ref} · ${providerName(config, ref) || "?"}`}
          itemName={(ref) => splitRef(ref)?.model ?? ref}
          onchange={(next) => (picked = next)}
          onopen={loadModels}
          note={catalog.loading ? "Lettura dei modelli…" : catalog.error}
          above
        />
      </div>
      {#if busy}
        <button class="send stop" title="Ferma (Esc)" onclick={stop}><Icon name="stop" size={12} stroke={2.4} /></button>
      {:else}
        <button class="send" title="Invia (Invio)" onclick={() => send()} disabled={!input.trim()}>
          <Icon name="send" size={15} stroke={2.2} />
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .chat {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    height: 38px;
    padding: 0 8px 0 14px;
    flex-shrink: 0;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-weight: 600;
  }
  .actions {
    display: flex;
    gap: 2px;
  }

  .messages {
    flex: 1;
    overflow: auto;
    min-height: 0;
    padding: 8px 14px 16px;
    user-select: text;
  }
  .message {
    overflow-wrap: anywhere;
    line-height: 1.7;
    margin-bottom: 16px;
  }
  .message.user {
    white-space: pre-wrap;
    width: fit-content;
    max-width: 88%;
    margin-left: auto;
    padding: 7px 11px;
    border-radius: var(--radius-lg);
    background: var(--bg-3);
  }
  .text {
    min-width: 0;
    color: var(--text);
  }

  /* Markdown answers. Rendered with {@html}, so the rules must be global under .md. */
  .md > :global(:first-child) {
    margin-top: 0;
  }
  .md > :global(:last-child) {
    margin-bottom: 0;
  }
  .md :global(p),
  .md :global(ul),
  .md :global(ol),
  .md :global(pre),
  .md :global(blockquote),
  .md :global(table) {
    margin: 0 0 10px;
  }
  .md :global(h1),
  .md :global(h2),
  .md :global(h3),
  .md :global(h4),
  .md :global(h5),
  .md :global(h6) {
    margin: 16px 0 8px;
    font-weight: 600;
    line-height: 1.35;
  }
  .md :global(h1) {
    font-size: 1.3em;
  }
  .md :global(h2) {
    font-size: 1.18em;
  }
  .md :global(h3) {
    font-size: 1.06em;
  }
  .md :global(h4),
  .md :global(h5),
  .md :global(h6) {
    font-size: 1em;
    color: var(--text-2);
  }
  .md :global(ul),
  .md :global(ol) {
    padding-left: 22px;
  }
  .md :global(li) {
    margin: 2px 0;
  }
  .md :global(li > p) {
    margin: 0;
  }
  .md :global(li > ul),
  .md :global(li > ol) {
    margin: 2px 0;
  }
  .md :global(code) {
    font-family: var(--font-mono);
    font-size: 0.92em;
    padding: 1px 5px;
    border-radius: var(--radius-sm);
    background: var(--bg-3);
  }
  .md :global(.code-block) {
    margin: 0 0 10px;
    border: 1px solid var(--line-2);
    border-radius: var(--radius);
    background: var(--bg-2);
    overflow: hidden;
  }
  .md :global(.code-head) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    height: 26px;
    padding: 0 4px 0 12px;
    border-bottom: 1px solid var(--line-2);
    color: var(--muted);
    font-size: 11px;
  }
  .md :global(.copy) {
    height: 20px;
    padding: 0 8px;
    border-radius: var(--radius-sm);
    color: var(--muted);
    font-size: 11px;
  }
  .md :global(.copy:hover) {
    background: var(--bg-3);
    color: var(--text);
  }
  .md :global(.copy.done) {
    color: var(--accent);
  }
  .md :global(pre) {
    overflow-x: auto;
    padding: 10px 12px;
    line-height: 1.6;
  }
  .md :global(.code-block pre) {
    margin: 0;
  }
  .md :global(pre code) {
    padding: 0;
    background: none;
    font-size: 12.5px;
    white-space: pre;
    overflow-wrap: normal;
  }
  .md :global(blockquote) {
    padding: 0 0 0 12px;
    border-left: 2px solid var(--line-3);
    color: var(--text-2);
  }
  .md :global(a) {
    color: var(--accent);
    text-decoration: none;
    cursor: default;
  }
  .md :global(a:hover) {
    text-decoration: underline;
  }
  .md :global(hr) {
    margin: 14px 0;
    border: none;
    border-top: 1px solid var(--line-2);
  }
  .md :global(table) {
    display: block;
    overflow-x: auto;
    border-collapse: collapse;
    font-size: 12.5px;
  }
  .md :global(th),
  .md :global(td) {
    padding: 4px 10px;
    border: 1px solid var(--line-2);
    text-align: left;
  }
  .md :global(th) {
    background: var(--bg-2);
    font-weight: 600;
  }
  .typing {
    display: inline-flex;
    gap: 4px;
    padding: 8px 0;
  }
  .typing i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--muted);
    animation: blink 1.1s infinite ease-in-out;
  }
  .typing i:nth-child(2) {
    animation-delay: 0.15s;
  }
  .typing i:nth-child(3) {
    animation-delay: 0.3s;
  }

  .hint {
    margin: 0;
    padding: 4px 0;
    color: var(--muted);
    line-height: 1.5;
  }

  .banner {
    display: flex;
    gap: 6px;
    align-items: flex-start;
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
    min-height: calc(2lh + 16px);
    max-height: 33vh;
    padding: 12px 14px 4px;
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
    padding: 6px 8px 8px;
  }
  .model {
    min-width: 0;
    max-width: 75%;
  }
  .model :global(.toggle) {
    height: 30px;
    padding: 0 10px 0 12px;
    border-color: transparent;
    border-radius: 15px;
    background: transparent;
    color: var(--text-2);
    font-size: 12px;
  }
  .model :global(.toggle:hover) {
    background: var(--bg-3);
    color: var(--text);
  }
  .result {
    display: flex;
    gap: 6px;
    margin: -8px 0 16px;
    color: var(--green);
    font-size: 11.5px;
  }
  .result.failed {
    color: var(--error);
  }
  .sent {
    margin: -12px 0 16px;
    color: var(--muted);
    font-size: 11px;
    text-align: right;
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
  .send.stop {
    background: var(--bg-5);
    color: var(--text);
  }

  @keyframes blink {
    0%,
    80%,
    100% {
      opacity: 0.25;
      transform: scale(0.8);
    }
    40% {
      opacity: 1;
      transform: scale(1);
    }
  }
</style>
