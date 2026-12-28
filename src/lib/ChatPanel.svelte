<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { onMount, tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import {
    baseName,
    chatCancel,
    chatSend,
    folderFiles,
    listCommands,
    mcpApprove,
    readContext,
    telegramAiReply,
    type ChatCommand,
    type ChatMessage,
  } from "./api";
  import {
    atWord,
    expandCommands,
    findPills,
    isSkill,
    matchCommands,
    matchPaths,
    pathChoices,
    slashWord,
    splitPills,
    summary,
    type PathChoice,
  } from "./chatCommands";
  import { buildContext } from "./chatContext";
  import { byFile, parseAnswer, type Edit } from "./chatEdit";
  import Dropdown from "./Dropdown.svelte";
  import FileIcon from "./FileIcon.svelte";
  import Icon from "./Icon.svelte";
  import { onLanguageLoaded, renderMarkdown } from "./markdown";
  import {
    catalog,
    loadModels,
    modelOptions,
    prefs,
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
    onattention,
  }: {
    file: OpenFile | null;
    docs: OpenFile[];
    root: string | null;
    /** Changes files. Throws, and changes nothing, when an edit does not fit. */
    onedit: (changes: FileChange[]) => Promise<void>;
    onsettings: () => void;
    /** The panel needs the user: it must be on screen. */
    onattention: () => void;
  } = $props();

  let messages = $state<ChatMessage[]>([]);
  let input = $state("");
  // What went with a question, by its position in `messages`.
  let sent = $state<Record<number, string>>({});
  // What the user typed when a question used commands, by its position in `messages`.
  // The message itself holds the commands' text, which is what the model receives.
  let typed = $state<Record<number, string>>({});
  // The commands and skills, read each time the "/" menu opens.
  let commands = $state<ChatCommand[]>([]);
  let caret = $state(0);
  let active = $state(0);
  // The menu was closed with Esc and stays closed until the "/" word changes.
  let dismissed = $state(false);
  const word = $derived(slashWord(input, caret));
  const choices = $derived(word ? matchCommands(commands, word.query) : []);
  const menu = $derived(
    !!word && !dismissed && (choices.length > 0 || (!word.query && !commands.length)),
  );
  const slashing = $derived(word !== null);
  $effect(() => {
    if (!slashing) {
      dismissed = false;
      return;
    }
    listCommands(root).then(
      (found) => (commands = found),
      () => (commands = []),
    );
  });
  // The files and folders offered after an "@", read each time the "@" menu opens.
  let projectPaths = $state<PathChoice[]>([]);
  const atw = $derived(slashing ? null : atWord(input, caret));
  const files = $derived(atw ? matchPaths(projectPaths, atw.query) : []);
  const atMenu = $derived(!!atw && !dismissed && files.length > 0);
  // A boolean changes only when the menu opens or closes, not at each letter.
  const atOpen = $derived(!!atw);
  $effect(() => {
    if (!atOpen) return;
    const folder = root;
    if (!folder) return void (projectPaths = []);
    let stale = false;
    folderFiles(folder).then(
      (found) => !stale && (projectPaths = pathChoices(found.map((f) => f.relative))),
      () => !stale && (projectPaths = []),
    );
    return () => (stale = true);
  });
  // One list for the open menu: commands after a "/", files and folders after an "@".
  const count = $derived(atMenu ? files.length : choices.length);
  const open = $derived(menu || atMenu);
  // The row under the caret keys stays in view when the list scrolls.
  $effect(() => {
    void active;
    if (open) void tick().then(() => document.querySelector(".commands .command.active")?.scrollIntoView({ block: "nearest" }));
  });
  // Commands and files named in the text are drawn as pills, so both lists are read as soon
  // as the text holds a "/" or an "@" word, once for each project.
  let pillsFor = $state<string | null>(null);
  $effect(() => {
    const folder = root;
    if (pillsFor === (folder ?? "") || !/(^|\s)[@/]\S/.test(input)) return;
    pillsFor = folder ?? "";
    listCommands(folder).then((found) => (commands = found), () => {});
    if (folder) folderFiles(folder).then(
      (found) => (projectPaths = pathChoices(found.map((f) => f.relative))),
      () => {},
    );
  });
  const fileSet = $derived(new Set(projectPaths.filter((p) => !p.dir).map((p) => p.path.toLowerCase())));
  const pills = $derived(findPills(input, commands, fileSet));
  const parts = $derived(splitPills(input, pills));
  let mirror: HTMLDivElement;
  // The drawn text must wrap where the field wraps: it gives up the width of the field's
  // scrollbar, when it has one, and follows its scrolling.
  function syncScroll() {
    if (!mirror || !field) return;
    mirror.style.paddingRight = `${14 + field.offsetWidth - field.clientWidth}px`;
    mirror.scrollTop = field.scrollTop;
  }
  $effect(() => {
    void input;
    void tick().then(syncScroll);
  });
  let busy = $state(false);
  // A tool call of an MCP server that waits for the user.
  let confirm = $state<ToolCall | null>(null);

  function decide(answer: "once" | "always" | "no") {
    if (!confirm) return;
    const { call } = confirm;
    confirm = null;
    mcpApprove(call, answer).catch((e) => (error = String(e)));
  }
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
    note: string | null;
    confirm: ToolCall | null;
    done: boolean;
  }

  interface ToolCall {
    call: number;
    server: string;
    tool: string;
    arguments: string;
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
      if (payload.note) {
        // Under the question, with what else went with it.
        const at = messages.length - 2;
        sent[at] = [sent[at], payload.note].filter(Boolean).join(" · ");
      }
      if (payload.confirm) {
        confirm = payload.confirm;
        onattention();
        scrollIfFollowing(true);
      }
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
        else if (payload.error && answered && parseAnswer(messages[index].content).edits.length) {
          results[index] = { ok: false, text: "Nessun file modificato: la risposta è incompleta." };
        }
        report(payload.error ?? empty, answered);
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
        text: `Modificato: ${[...files.keys()].join(", ")}. Ctrl+Z annulla. Da salvare${prefs.autoSave ? ": il salvataggio automatico aspetta il tuo Ctrl+S" : ""}.`,
      };
    } catch (e) {
      const reason = e instanceof Error ? e.message : String(e);
      results[index] = { ok: false, text: `Nessun file modificato. ${reason}` };
    }
  }

  /** Sends the outcome of a question from Telegram back to the phone. After a failure,
   *  `answered` tells that a part of the answer had arrived: it goes too. */
  function report(failure: string | null, answered = false) {
    if (remote === null) return;
    const id = remote;
    remote = null;
    if (failure && !answered) return void telegramAiReply(id, null, failure);
    const last = messages.length - 1;
    const answer = parseAnswer(messages[last]?.content ?? "").display.trim();
    const text = [answer, results[last]?.text, failure].filter(Boolean).join("\n\n");
    void telegramAiReply(id, text, null);
  }

  function reset() {
    dropBuffer();
    messages = [];
    sent = {};
    typed = {};
    results = {};
    error = "";
  }

  function finish() {
    busy = false;
    confirm = null;
    // Drop an answer that never started.
    if (messages.at(-1)?.role === "assistant" && !messages.at(-1)?.content) messages.pop();
  }

  /** Sends the typed question, or the one that came from Telegram (`via` is its id). */
  async function send(question?: string, via?: number) {
    const written = (question ?? input.trim()).trim();
    if (!written || busy) return;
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
    const id = (requestId = Date.now());
    try {
      // "/name" stands for the command of .agents/commands, or for the skill, with that name.
      let text = written;
      if (written.includes("/")) {
        const expanded = expandCommands(written, await listCommands(folder).catch(() => []));
        // Stopped, or a new chat, while the commands were being read.
        if (id !== requestId || !busy) return;
        if (expanded) text = expanded;
      }
      const history: ChatMessage[] = [...$state.snapshot(messages), { role: "user", content: text }];
      messages = [...history, { role: "assistant", content: "" }];
      scrollIfFollowing(true);
      if (text !== written) typed[history.length - 1] = written;
      if (via !== undefined) sent[history.length - 1] = "Da Telegram";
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
      await chatSend(id, history, context?.text ?? null, model, folder, via !== undefined);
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

  /** Puts the chosen command in place of the "/word" being typed. */
  function pick(command: ChatCommand) {
    if (!word) return;
    const tail = input.slice(caret);
    const text = `/${command.name}${tail.startsWith(" ") ? "" : " "}`;
    input = input.slice(0, word.start) + text + tail;
    caret = word.start + text.length;
    void tick().then(() => {
      field.focus();
      field.setSelectionRange(caret, caret);
    });
  }

  /** Puts the chosen path in place of the "@word": a file ends it, a folder opens its list. */
  function pickPath(choice: PathChoice) {
    if (!atw) return;
    const tail = input.slice(caret);
    const text = choice.dir ? `@${choice.path}/` : `@${choice.path}${tail.startsWith(" ") ? "" : " "}`;
    input = input.slice(0, atw.start) + text + tail;
    caret = atw.start + text.length;
    active = 0;
    void tick().then(() => {
      field.focus();
      field.setSelectionRange(caret, caret);
    });
  }

  function moveCaret() {
    caret = field.selectionStart;
  }

  function keydown(event: KeyboardEvent) {
    // A pill goes whole: Backspace right after it, Delete right before it.
    if ((event.key === "Backspace" || event.key === "Delete") && !event.isComposing) {
      const at = field.selectionStart;
      if (at === field.selectionEnd) {
        const hit = pills.find((p) => (event.key === "Backspace" ? p.end === at : p.start === at));
        if (hit) {
          event.preventDefault();
          input = input.slice(0, hit.start) + input.slice(hit.end);
          caret = hit.start;
          void tick().then(() => field.setSelectionRange(caret, caret));
          return;
        }
      }
    }
    if (open && count) {
      const last = count - 1;
      const at = Math.min(active, last);
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        active = event.key === "ArrowDown" ? (at === last ? 0 : at + 1) : at === 0 ? last : at - 1;
        return;
      }
      if ((event.key === "Enter" && !event.shiftKey && !event.isComposing) || event.key === "Tab") {
        event.preventDefault();
        if (atMenu) pickPath(files[at]);
        else pick(choices[at]);
        return;
      }
    }
    if (open && event.key === "Escape") {
      event.preventDefault();
      dismissed = true;
      return;
    }
    if (event.key === "Enter" && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      void send();
    } else if (event.key === "Escape" && busy) {
      event.preventDefault();
      void stop();
    } else if (event.key === "ArrowUp" && !input) {
      // Brings back the last question, to correct or repeat it.
      const at = messages.findLastIndex((m) => m.role === "user");
      if (at < 0) return;
      event.preventDefault();
      input = typed[at] ?? messages[at].content;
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
        <div class="message user">{typed[i] ?? message.content}</div>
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

  {#if confirm}
    <div class="confirm" role="alertdialog" aria-label="Conferma dello strumento">
      <div>
        L'assistente vuole usare <strong>{confirm.tool}</strong> del server
        <strong>{confirm.server}</strong>.
      </div>
      <pre>{confirm.arguments}</pre>
      <div class="choices">
        <button class="btn" onclick={() => decide("no")}>Rifiuta</button>
        <button class="btn" onclick={() => decide("always")}>Consenti sempre</button>
        <button class="btn primary" onclick={() => decide("once")}>Consenti</button>
      </div>
    </div>
  {/if}

  {#if error || provider.error}<div class="error banner"><Icon name="alert" size={14} /> <span>{error || provider.error}</span><CopyButton text={error || provider.error || ""} /></div>{/if}

  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="composer" class:busy onmousedown={focusField}>
    {#if atMenu}
      <div class="commands" role="listbox" aria-label="File e cartelle">
        {#each files as choice, n (choice.path + (choice.dir ? "/" : ""))}
          {@const at = choice.path.lastIndexOf("/")}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="command"
            class:active={n === Math.min(active, files.length - 1)}
            role="option"
            tabindex="-1"
            aria-selected={n === Math.min(active, files.length - 1)}
            onmousedown={(e) => {
              e.preventDefault();
              pickPath(choice);
            }}
            onmousemove={() => (active = n)}
          >
            <FileIcon name={choice.path.slice(at + 1)} dir={choice.dir} size={15} />
            <span class="name">{choice.path.slice(at + 1)}{choice.dir ? "/" : ""}</span>
            <span class="desc">{at < 0 ? "" : choice.path.slice(0, at)}</span>
          </div>
        {/each}
      </div>
    {:else if menu}
      <div class="commands" role="listbox" aria-label="Commands">
        {#each choices as command, n (command.name)}
          {#if n === 0 || isSkill(command) !== isSkill(choices[n - 1])}
            <div class="group" role="presentation">{isSkill(command) ? "Skill" : "Comandi"}</div>
          {/if}
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="command"
            class:active={n === Math.min(active, choices.length - 1)}
            role="option"
            tabindex="-1"
            aria-selected={n === Math.min(active, choices.length - 1)}
            onmousedown={(e) => {
              e.preventDefault();
              pick(command);
            }}
            onmousemove={() => (active = n)}
          >
            <span class="name">/{command.name}</span>
            <span class="desc">{summary(command)}</span>
          </div>
        {:else}
          <div class="command none">Nessun comando o skill: usa .agents/commands o .agents/skills</div>
        {/each}
      </div>
    {/if}
    <div class="input">
    <div class="mirror" bind:this={mirror} aria-hidden="true">{#each parts as part}{#if part.kind}<span class="pill pill-{part.kind}">{part.text}</span>{:else}{part.text}{/if}{/each}{input.endsWith("\n") ? " " : ""}</div>
    <textarea
      bind:this={field}
      rows="1"
      aria-label="Domanda per l'assistente"
      placeholder={messages.length ? "Scrivi un seguito…" : "Chiedi qualcosa sul codice…"}
      bind:value={input}
      onkeydown={keydown}
      oninput={() => {
        active = 0;
        dismissed = false;
        moveCaret();
      }}
      onkeyup={moveCaret}
      onclick={moveCaret}
      onscroll={syncScroll}
    ></textarea>
    </div>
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
    position: relative;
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
  .confirm {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 0 12px 8px;
    padding: 10px 12px;
    border: 1px solid var(--accent-line);
    border-radius: var(--radius-lg);
    background: var(--bg-2);
    overflow-wrap: anywhere;
    font-size: 13px;
  }
  .confirm pre {
    max-height: 160px;
    margin: 0;
    overflow: auto;
    white-space: pre-wrap;
    color: var(--text-2);
    font-size: 12px;
  }
  .choices {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 6px;
  }
  .commands {
    position: absolute;
    left: -1px;
    right: -1px;
    bottom: calc(100% + 6px);
    z-index: 5;
    max-height: 240px;
    overflow: auto;
    padding: 4px;
    border: 1px solid var(--line-3);
    border-radius: var(--radius-lg);
    background: var(--bg-2);
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.35);
    cursor: default;
  }
  .command {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 5px 8px;
    border-radius: var(--radius);
    /* Keeps the row reached with the arrows out from under the group label. */
    scroll-margin-top: 28px;
  }
  .command.active {
    background: var(--bg-3);
  }
  .command {
    align-items: center;
  }
  .command .name {
    flex-shrink: 0;
    color: var(--text);
  }
  .command .desc {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 12px;
  }
  .command.none {
    color: var(--muted);
  }
  /* The label stays on top while its group scrolls under it. */
  .group {
    position: sticky;
    top: -4px;
    z-index: 1;
    padding: 6px 8px 3px;
    background: var(--bg-2);
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .group:not(:first-child) {
    margin-top: 4px;
    border-top: 1px solid var(--line-3);
  }
  .composer:hover {
    border-color: var(--line-3);
  }
  .composer:focus-within {
    border-color: var(--accent-line);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .input {
    position: relative;
  }
  /* The text as drawn: the same box as the field, under it, with the pills painted. */
  .mirror {
    position: absolute;
    inset: 0;
    overflow: hidden;
    padding: 12px 14px 4px;
    font: inherit;
    line-height: 1.6;
    white-space: pre-wrap;
    overflow-wrap: break-word;
    color: var(--text);
    pointer-events: none;
  }
  .mirror .pill {
    box-decoration-break: clone;
    border-radius: 6px;
    box-shadow: 0 0 0 2px var(--accent-soft);
    background: var(--accent-soft);
    color: var(--accent);
  }
  .mirror .pill-file {
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--cyan) 16%, transparent);
    background: color-mix(in srgb, var(--cyan) 16%, transparent);
    color: var(--cyan);
  }
  .composer textarea {
    position: relative;
    color: transparent;
    caret-color: var(--text);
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
