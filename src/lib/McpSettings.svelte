<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { onMount } from "svelte";
  import { EditorState } from "@codemirror/state";
  import { EditorView } from "@codemirror/view";
  import { mcpLoad, mcpSave, mcpStart, mcpStatus, type McpStatus } from "./api";
  import { editorSetup } from "./editorKeys";
  import { editorTheme } from "./editorTheme";
  import Icon from "./Icon.svelte";
  import { languageFor } from "./languages";
  import Toggle from "./Toggle.svelte";

  let { onopen }: { onopen: (path: string) => void } = $props();

  let path = $state("");
  let text = $state("");
  let saved = $state("");
  let error = $state("");
  let busy = $state(false);
  let servers = $state<McpStatus[]>([]);
  // Names of the servers that are starting, and of those whose tools are listed.
  let starting = $state<string[]>([]);
  let open = $state<string[]>([]);

  let host: HTMLDivElement;
  let view: EditorView | undefined;

  // Why the text is not JSON, or null when it is. Empty until the file is read.
  const invalid = $derived.by(() => {
    if (!text) return null;
    try {
      JSON.parse(text.replace(/^\uFEFF/, ""));
      return null;
    } catch (e) {
      return e instanceof Error ? e.message : String(e);
    }
  });

  /** Only the arrows that fold a node, and no empty space below the text. */
  const compact = EditorView.theme({
    "&": { height: "100%" },
    ".cm-content": { padding: "8px 0" },
    // CodeMirror shows every gutter with "!important".
    ".cm-gutters .cm-lineNumbers": { display: "none !important" },
  });

  async function load() {
    error = "";
    try {
      const file = await mcpLoad();
      path = file.path;
      saved = file.text;
      await show(file.text);
      servers = await mcpStatus();
    } catch (e) {
      error = String(e);
    }
  }

  /** Puts a file in the editor, with a new history: undo must not bring back the old one. */
  async function show(content: string) {
    // CodeMirror counts every line break as one "\n".
    const json = await languageFor("mcp.json")?.load();
    const state = EditorState.create({
      doc: content,
      extensions: [
        editorSetup,
        editorTheme,
        compact,
        json ?? [],
        EditorView.contentAttributes.of({ "aria-label": "Contenuto di mcp.json" }),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) text = update.state.doc.toString();
        }),
      ],
    });
    if (!host) return;
    if (view) view.setState(state);
    else view = new EditorView({ state, parent: host });
    text = saved = state.doc.toString();
  }

  onMount(() => {
    void load();
    return () => view?.destroy();
  });

  /** Runs one action with the buttons off and its error shown. */
  async function run(action: () => Promise<void>) {
    error = "";
    busy = true;
    try {
      await action();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function write(content: string) {
    await mcpSave(content);
    saved = content;
    servers = await mcpStatus();
  }

  /** Writes the file indented with two spaces, and shows it that way. */
  const save = () =>
    run(async () => {
      const content = JSON.stringify(JSON.parse(text.replace(/^\uFEFF/, "")), null, 2);
      await write(content);
      // A change, not a new state: Ctrl+Z still goes back.
      view?.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: content } });
    });

  /** Turns a server on or off in the file, which is written again with two spaces. */
  const setEnabled = (name: string, enabled: boolean) =>
    run(async () => {
      // From the disk: the file may have been changed in its own tab.
      const file = JSON.parse((await mcpLoad()).text.replace(/^\uFEFF/, ""));
      const server = (file.mcpServers ?? file)[name];
      if (enabled) delete server.disabled;
      else server.disabled = true;
      const content = JSON.stringify(file, null, 2);
      await write(content);
      await show(content);
    });

  async function start(name: string) {
    error = "";
    starting = [...starting, name];
    try {
      const status = await mcpStart(name);
      servers = servers.map((server) => (server.name === name ? status : server));
    } catch (e) {
      error = String(e);
    } finally {
      starting = starting.filter((other) => other !== name);
    }
  }

  const toggleTools = (name: string) =>
    (open = open.includes(name) ? open.filter((other) => other !== name) : [...open, name]);
</script>

<h2>Server MCP</h2>

<section>
  {#if !servers.length}
    <p class="muted">Nessun server. Aggiungine uno nella configurazione qui sotto.</p>
  {/if}
  {#each servers as server (server.name)}
    {@const loading = starting.includes(server.name)}
    <div class="server">
      <div class="row">
        <span
          class="dot"
          class:on={server.running}
          class:failed={!!server.error}
          title={server.disabled ? "Spento" : server.error ? "Errore" : server.running ? "Avviato" : "Non avviato"}
        ></span>
        <span class="info">
          <strong title={server.name}>{server.name}</strong>
          {#if loading}
            <span class="muted">Avvio…</span>
          {:else if server.tools.length}
            <button
              type="button"
              class="tools"
              aria-expanded={open.includes(server.name)}
              onclick={() => toggleTools(server.name)}
            >
              {server.tools.length} {server.tools.length === 1 ? "strumento" : "strumenti"}
              <span class="arrow" class:down={open.includes(server.name)}>
                <Icon name="chevron" size={12} />
              </span>
            </button>
          {/if}
        </span>
        {#if !server.disabled}
          {@const again = server.running || !!server.error}
          <button
            type="button"
            class="icon"
            title={again ? "Riavvia" : "Avvia"}
            aria-label="{again ? 'Riavvia' : 'Avvia'} {server.name}"
            disabled={busy || loading || text !== saved}
            onclick={() => start(server.name)}
          >
            <Icon name={again ? "refresh" : "play"} size={15} />
          </button>
        {/if}
        <Toggle
          checked={!server.disabled}
          label="Usa {server.name}"
          disabled={busy || loading || text !== saved}
          onchange={(on) => setEnabled(server.name, on)}
        />
      </div>
      {#if server.error}<p class="error">{server.error}<CopyButton text={server.error} /></p>{/if}
      {#if open.includes(server.name) && server.tools.length}
        <ul>
          {#each server.tools as tool (tool)}<li>{tool}</li>{/each}
        </ul>
      {/if}
    </div>
  {/each}
</section>

<section>
  <h3>Configurazione</h3>
  <div
    class="json"
    class:valid={text && !invalid}
    class:invalid={!!invalid}
    bind:this={host}
  ></div>
  {#if invalid}
    <p class="error" role="status">JSON non valido: {invalid}</p>
  {/if}
  {#if error}<p class="error">{error}<CopyButton text={error} /></p>{/if}
  <div class="buttons">
    <button class="btn" type="button" disabled={!path} onclick={() => onopen(path)}>
      <Icon name="file" size={14} /> Apri mcp.json
    </button>
    <button class="btn" type="button" disabled={busy} onclick={load}>
      <Icon name="refresh" size={14} /> Ricarica
    </button>
    <button
      class="btn primary"
      type="button"
      disabled={busy || !!invalid || text === saved}
      onclick={save}>Salva</button
    >
  </div>
</section>

<style>
  h2 {
    margin: 22px 0 10px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--line-2);
    font-size: 13px;
    font-weight: 600;
  }
  section {
    margin-bottom: 18px;
  }
  h3 {
    margin: 0 0 8px;
    font-size: 13px;
    font-weight: 600;
  }
  p {
    margin: 0 0 8px;
  }
  .muted {
    color: var(--text-2);
  }
  .server {
    padding: 8px 0;
  }
  .server + .server {
    border-top: 1px solid var(--line);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  /* The number of tools goes under the name when both do not fit. */
  .info {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    column-gap: 10px;
    min-width: 0;
  }
  .info strong {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dot {
    flex-shrink: 0;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--muted);
  }
  .dot.on {
    background: var(--green);
  }
  .dot.failed {
    background: var(--red);
  }
  .tools,
  .icon {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 3px;
    border: 0;
    border-radius: 5px;
    background: none;
  }
  .tools {
    color: var(--accent);
  }
  .icon {
    color: var(--text-2);
  }
  .icon:hover:not(:disabled) {
    background: var(--bg-4);
    color: var(--text);
  }
  .icon:disabled {
    opacity: 0.45;
  }
  .arrow {
    display: inline-flex;
  }
  .arrow.down {
    transform: rotate(90deg);
  }
  .server .error {
    margin: 6px 0 0;
    overflow-wrap: anywhere;
    font-size: 12.5px;
  }
  ul {
    margin: 8px 0 0;
    padding-left: 18px;
    color: var(--text-2);
    overflow-wrap: anywhere;
    font-size: 12.5px;
  }
  .json {
    height: 320px;
    min-height: 120px;
    overflow: hidden;
    resize: vertical;
    margin-bottom: 8px;
    border: 1px solid var(--line-2);
    border-radius: var(--radius);
  }
  .json.valid {
    border-color: var(--green);
  }
  .json.invalid {
    border-color: var(--red);
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
