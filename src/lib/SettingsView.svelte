<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import {
    listModels,
    openConfig,
    saveConfig,
    telegramSync,
    type Config,
    type ProviderInput,
    type TelegramStatus,
  } from "./api";
  import Dropdown from "./Dropdown.svelte";
  import Icon from "./Icon.svelte";
  import TelegramPanel from "./TelegramPanel.svelte";
  import Toggle from "./Toggle.svelte";
  import {
    catalog,
    clampFontSize,
    loadProvider,
    loadSettings,
    modelRef,
    prefs,
    provider,
    savePrefs,
    settingsFile,
    settingsUi,
    splitRef,
    type SettingsTab,
  } from "./settings.svelte";

  import McpSettings from "./McpSettings.svelte";

  let { onopen, telegram }: { onopen: (path: string) => void; telegram: TelegramStatus } = $props();

  const tabs: { id: SettingsTab; title: string; icon: "sliders" | "layers" | "pencil" | "sparkle" | "terminal" | "telegram" }[] = [
    { id: "general", title: "Generali", icon: "sliders" },
    { id: "features", title: "Funzionalità", icon: "layers" },
    { id: "instructions", title: "Istruzioni", icon: "pencil" },
    { id: "providers", title: "Provider", icon: "sparkle" },
    { id: "mcp", title: "MCP", icon: "terminal" },
    { id: "telegram", title: "Telegram", icon: "telegram" },
  ];

  const features = [
    ["git", "Supporto Git", "Pannello Git, grafo, branch nella barra di stato e clonazione."],
    ["telegram", "Supporto Telegram", "Controllo remoto con un bot."],
    ["telegramRun", "Comandi da Telegram", "Con /run la chat abbinata esegue qualsiasi comando su questo PC. Se è spento, /commit e /pull non avviano gli hook di Git. Accendilo solo se ti serve."],
    ["ai", "Supporto AI", "Pannello dell'assistente."],
    ["terminal", "Supporto terminale", "Nuovi terminali. Quelli già aperti restano."],
    ["chatAtStartup", "Assistente aperto all'avvio", "Mostra il pannello AI quando apri l'IDE."],
    ["restoreFolder", "Riapri cartella e file", "All'avvio apre la cartella e i file aperti l'ultima volta. Il testo non salvato torna sempre."],
    ["checkUpdates", "Cerca aggiornamenti all'avvio", "Contatta GitHub e propone la nuova versione firmata."],
  ] as const;

  let failure = $state("");

  async function open(folder: boolean) {
    failure = "";
    await openConfig(folder).catch((e) => (failure = String(e)));
  }

  /** Reads both files again, after a change made outside this view. */
  async function reload() {
    failure = "";
    await loadSettings();
    await loadProvider();
    if (provider.config) fill(provider.config);
    error = message = "";
    await telegramSync(true).catch((e) => (failure = String(e)));
  }

  /** A provider being edited. `removeKey` clears the stored key at the next save. */
  interface ProviderForm {
    id: string;
    name: string;
    base_url: string;
    api_key: string;
    has_key: boolean;
    removeKey: boolean;
    models: string[];
    newModel: string;
    fetching: boolean;
    disabled: boolean;
    /** Accordion open, and key shown in clear. */
    open: boolean;
    showKey: boolean;
  }

  let form = $state({ model: "", system_prompt: "" });
  let providers = $state<ProviderForm[]>([]);
  let message = $state("");
  let error = $state("");
  let filled = false;

  function fill(config: Config) {
    form = { model: config.model, system_prompt: config.system_prompt };
    providers = config.providers.map((p) => ({
      ...p,
      models: [...p.models],
      api_key: "",
      removeKey: false,
      newModel: "",
      fetching: false,
      open: false,
      showKey: false,
    }));
  }

  // Filled once: later changes must not overwrite what the user is typing.
  $effect(() => {
    if (provider.config && !filled) {
      filled = true;
      fill(provider.config);
    }
  });

  /** Every model of the providers in the form, for the default one. */
  const options = $derived(
    providers.filter((p) => !p.disabled).flatMap((p) => p.models.map((m) => modelRef(p.id, m))),
  );
  const nameOf = (ref: string) => providers.find((p) => p.id === splitRef(ref)?.provider)?.name ?? "";

  function addProvider() {
    providers.push({
      id: `p${Math.random().toString(36).slice(2, 8)}`,
      name: "",
      base_url: "https://api.openai.com/v1",
      api_key: "",
      has_key: false,
      removeKey: false,
      models: [],
      newModel: "",
      fetching: false,
      disabled: false,
      open: true,
      showKey: false,
    });
  }

  function setDisabled(p: ProviderForm, off: boolean) {
    p.disabled = off;
    if (off && splitRef(form.model)?.provider === p.id) form.model = "";
  }

  function removeProvider(index: number) {
    const [gone] = providers.splice(index, 1);
    if (splitRef(form.model)?.provider === gone.id) form.model = "";
  }

  function addModel(p: ProviderForm) {
    const name = p.newModel.trim();
    if (name && !p.models.includes(name)) p.models.push(name);
    p.newModel = "";
  }

  function removeModel(p: ProviderForm, name: string) {
    p.models = p.models.filter((m) => m !== name);
    if (form.model === modelRef(p.id, name)) form.model = "";
  }

  async function fetchModels(p: ProviderForm) {
    p.fetching = true;
    error = message = "";
    try {
      p.models = await listModels(p.id, p.base_url, p.api_key || null);
      message = `${p.name || "Provider"}: ${p.models.length} modelli trovati. Premi Salva per tenerli.`;
    } catch (e) {
      error = `${p.name || p.base_url}: ${e}`;
    } finally {
      p.fetching = false;
    }
  }

  function fontSize(name: "fontSize" | "terminalFontSize", event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    if (input.value) prefs[name] = clampFontSize(Number(input.value));
    input.value = String(prefs[name]);
    void savePrefs();
  }

  /** The saved providers as inputs: keys stay as they are. */
  const kept = (config: Config): ProviderInput[] =>
    config.providers.map((p) => ({ ...p, api_key: null, disabled: p.disabled }));

  async function save(event: SubmitEvent) {
    event.preventDefault();
    error = message = "";
    const saved = provider.config;
    if (!saved) return;
    if (options.length && !options.includes(form.model)) {
      error = "Scegli il modello predefinito.";
      return;
    }
    // An empty key field keeps the stored key.
    const inputs: ProviderInput[] = providers.map((p) => ({
      id: p.id,
      name: p.name,
      base_url: p.base_url,
      models: $state.snapshot(p.models),
      api_key: p.removeKey ? "" : p.api_key || null,
      disabled: p.disabled,
    }));
    try {
      provider.config = await saveConfig(inputs, form.model, saved.system_prompt);
      // New keys or models may change what the chat offers.
      catalog.lists = {};
      const prompt = form.system_prompt;
      fill(provider.config);
      form.system_prompt = prompt;
      message = "Salvato.";
    } catch (e) {
      error = String(e);
    }
  }

  async function savePrompt(event: SubmitEvent) {
    event.preventDefault();
    error = message = "";
    const saved = provider.config;
    if (!saved) return;
    try {
      provider.config = await saveConfig(kept(saved), saved.model, form.system_prompt);
      // An empty text goes back to the default one.
      form.system_prompt = provider.config.system_prompt;
      message = "Salvato.";
    } catch (e) {
      error = String(e);
    }
  }

  function restorePrompt() {
    if (!provider.config) return;
    form.system_prompt = provider.config.default_system_prompt;
    error = "";
    message = "Ripristinato. Premi Salva per tenerlo.";
  }
</script>

<div class="settings">
  <div class="page">
    <header>
      <h1><span class="accent"><Icon name="settings" size={22} /></span> Impostazioni</h1>
      <div class="actions">
        <button class="btn" type="button" title="Si apre nel Blocco note" onclick={() => open(false)}>
          <Icon name="file" size={14} /> Apri config.json
        </button>
        <button class="btn" type="button" onclick={() => open(true)}>
          <Icon name="folder" size={14} /> Apri cartella
        </button>
        <button class="btn" type="button" onclick={reload}>
          <Icon name="refresh" size={14} /> Ricarica config.json
        </button>
      </div>
    </header>

    <div class="tabs" role="tablist" aria-label="Sezioni delle impostazioni">
      {#each tabs as item (item.id)}
        <button
          type="button"
          role="tab"
          aria-selected={settingsUi.tab === item.id}
          onclick={() => ((settingsUi.tab = item.id), (error = message = ""))}
        >
          <Icon name={item.icon} size={18} />
          {item.title}
        </button>
      {/each}
    </div>

    {#if failure}<p class="error">{failure}<CopyButton text={failure} /></p>{/if}
    {#if settingsFile.error}<p class="error">{settingsFile.error}<CopyButton text={settingsFile.error} /></p>{/if}
    {#if provider.error}<p class="error">{provider.error}<CopyButton text={provider.error} /></p>{/if}

    {#if settingsUi.tab === "general"}
      <h2>Editor</h2>
      <label class="row">
        <span>Dimensione del carattere</span>
        <input
          type="number"
          min="8"
          max="32"
          value={prefs.fontSize}
          disabled={!!settingsFile.error}
          onchange={(event) => fontSize("fontSize", event)}
        />
      </label>
      <label class="row">
        <span>Salvataggio automatico</span>
        <Toggle bind:checked={prefs.autoSave} disabled={!!settingsFile.error} onchange={savePrefs} />
      </label>
      <label class="row">
        <span>A capo automatico</span>
        <Toggle bind:checked={prefs.wordWrap} disabled={!!settingsFile.error} onchange={savePrefs} />
      </label>
      <label class="row">
        <span>Mostra spazi e tabulazioni</span>
        <Toggle
          bind:checked={prefs.showWhitespace}
          disabled={!!settingsFile.error}
          onchange={savePrefs}
        />
      </label>

      <h2>Terminale</h2>
      <label class="row">
        <span>Dimensione del carattere</span>
        <input
          type="number"
          min="8"
          max="32"
          value={prefs.terminalFontSize}
          disabled={!!settingsFile.error}
          onchange={(event) => fontSize("terminalFontSize", event)}
        />
      </label>

      <h2>File delle preferenze</h2>
      {#if settingsFile.path}
        <p class="path">{settingsFile.path}</p>
        <button class="btn" type="button" onclick={() => onopen(settingsFile.path)}>
          <Icon name="file" size={13} /> Apri settings.json
        </button>
      {/if}
    {:else if settingsUi.tab === "features"}
      <h2>Funzionalità</h2>
      {#each features as [name, title, description] (name)}
        <label class="row">
          <span>{title}<small class="muted">{description}</small></span>
          <Toggle
            bind:checked={prefs[name]}
            disabled={!!settingsFile.error || (name === "chatAtStartup" && !prefs.ai) || (name === "telegramRun" && !prefs.telegram)}
            onchange={savePrefs}
          />
        </label>
      {/each}
    {:else if settingsUi.tab === "instructions"}
      <h2>Istruzioni per l'assistente</h2>
      <form onsubmit={savePrompt}>
        <label>
          <textarea
            rows="12"
            aria-label="Istruzioni per l'assistente"
            bind:value={form.system_prompt}
            placeholder="Istruzioni inviate con ogni domanda"
          ></textarea>
        </label>
        {#if error}<p class="error">{error}<CopyButton text={error} /></p>{/if}
        {#if message}<p class="muted">{message}</p>{/if}
        <span class="actions end">
          <button
            class="btn"
            type="button"
            disabled={form.system_prompt.trim() === provider.config?.default_system_prompt}
            onclick={restorePrompt}
          >
            Ripristina predefinito
          </button>
          <button class="btn primary" type="submit">Salva</button>
        </span>
      </form>
    {:else if settingsUi.tab === "providers"}
      <h2>Provider compatibili OpenAI</h2>
      <form onsubmit={save}>
        {#each providers as p, i (p.id)}
          <section class="card" class:off={p.disabled} aria-label="Provider {p.name || p.base_url}">
            <div class="card-head">
              <button
                class="head-main"
                type="button"
                aria-expanded={p.open}
                onclick={() => (p.open = !p.open)}
              >
                <span class="arrow" class:down={p.open}><Icon name="chevron" size={14} /></span>
                <span class="dot" class:on={!p.disabled}></span>
                <span class="head-info">
                  <strong>{p.name || "Nuovo provider"}</strong>
                  <code title={p.base_url}>{p.base_url}</code>
                </span>
              </button>
              <span class="state">{p.disabled ? "Disattivato" : "Attivo"}</span>
              <Toggle
                checked={!p.disabled}
                label="Usa {p.name || p.base_url}"
                onchange={(on) => setDisabled(p, !on)}
              />
            </div>
            {#if p.open}
            <div class="card-body">
            <label>
              Nome
              <input
                bind:value={p.name}
                spellcheck="false"
                placeholder="Nome (es. OpenAI)"
              />
            </label>
            <label>URL base <input bind:value={p.base_url} required spellcheck="false" /></label>
            <label>
              Chiave API
              <span class="key">
                <input
                  type={p.showKey ? "text" : "password"}
                  autocomplete="off"
                  bind:value={p.api_key}
                  disabled={p.removeKey}
                  placeholder={p.removeKey
                    ? "sarà rimossa al salvataggio"
                    : p.has_key
                      ? "salvata (vuoto = invariata)"
                      : "nessuna"}
                />
                <button class="btn" type="button" onclick={() => (p.showKey = !p.showKey)}>
                  {p.showKey ? "Nascondi" : "Mostra"}
                </button>
              </span>
            </label>
            {#if p.has_key}
              <button class="btn ghost start" type="button" onclick={() => (p.removeKey = !p.removeKey)}>
                <Icon name="trash" size={13} />
                {p.removeKey ? "Mantieni la chiave" : "Rimuovi chiave"}
              </button>
            {/if}
            <div class="field">
              Modelli
              {#if p.models.length}
                <div class="chips">
                  {#each p.models as name (name)}
                    <span class="chip">
                      <span class="chip-name" title={name}>{name}</span>
                      <button
                        type="button"
                        aria-label="Rimuovi {name}"
                        title="Rimuovi dall'elenco"
                        onclick={() => removeModel(p, name)}
                      >
                        <Icon name="close" size={11} stroke={2} />
                      </button>
                    </span>
                  {/each}
                </div>
              {:else}
                <small class="muted">Nessun modello. Scaricali o scrivi un nome.</small>
              {/if}
              <div class="models">
                <input
                  bind:value={p.newModel}
                  spellcheck="false"
                  aria-label="Nuovo modello"
                  placeholder="Aggiungi un modello e premi Invio"
                  onkeydown={(event) => {
                    if (event.key !== "Enter") return;
                    event.preventDefault();
                    addModel(p);
                  }}
                />
                <button
                  class="btn"
                  type="button"
                  disabled={!p.newModel.trim()}
                  onclick={() => addModel(p)}
                >
                  <Icon name="plus" size={13} /> Aggiungi
                </button>
                <button
                  class="btn"
                  type="button"
                  disabled={p.fetching || !p.base_url.trim()}
                  onclick={() => fetchModels(p)}
                >
                  <Icon name="refresh" size={13} />
                  {p.fetching ? "Lettura…" : "Scarica modelli"}
                </button>
              </div>
            </div>
            <div class="card-foot">
              <button class="btn danger" type="button" onclick={() => removeProvider(i)}>
                <Icon name="trash" size={13} /> Rimuovi
              </button>
            </div>
            </div>
            {/if}
          </section>
        {:else}
          <p class="muted">Nessun provider: aggiungine uno per usare l'assistente.</p>
        {/each}
        <button class="btn start" type="button" onclick={addProvider}>
          <Icon name="plus" size={13} /> Aggiungi provider
        </button>
        <div class="field">
          Modello predefinito
          <Dropdown
            label="Modello predefinito"
            value={form.model}
            {options}
            group={nameOf}
            display={(ref) => `${splitRef(ref)?.model ?? ref} · ${nameOf(ref) || "?"}`}
            itemName={(ref) => splitRef(ref)?.model ?? ref}
            onchange={(model) => (form.model = model)}
          />
        </div>
        {#if error}<p class="error">{error}<CopyButton text={error} /></p>{/if}
        {#if message}<p class="muted">{message}</p>{/if}
        <span class="actions end">
          <button class="btn primary" type="submit">Salva</button>
        </span>
      </form>
    {:else if settingsUi.tab === "mcp"}
      <McpSettings {onopen} />
    {:else if prefs.telegram}
      <h2>Controllo remoto Telegram</h2>
      <TelegramPanel status={telegram} />
    {:else}
      <h2>Controllo remoto Telegram</h2>
      <p class="muted">Il supporto Telegram è disattivato. Attivalo in Funzionalità.</p>
    {/if}
  </div>
</div>

<style>
  .settings {
    height: 100%;
    overflow: auto;
    padding: 24px 32px 48px;
  }
  .page {
    max-width: 720px;
    margin: 0 auto;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  .accent {
    display: grid;
    color: var(--accent);
  }
  .tabs {
    display: flex;
    flex-wrap: wrap;
    margin: 16px 0 4px;
    border-bottom: 1px solid var(--line-2);
  }
  .tabs button {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 8px 10px;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    color: var(--muted);
    font-size: 12px;
  }
  .tabs button:hover {
    color: var(--text);
  }
  .tabs button[aria-selected="true"] {
    border-bottom-color: var(--accent);
    color: var(--accent);
  }
  .row span {
    color: var(--text);
    font-size: 13.5px;
  }
  small {
    display: block;
    margin-top: 2px;
    color: var(--text-2);
    font-size: 12.5px;
    line-height: 1.55;
  }
  .page .muted {
    color: var(--text-2);
  }
  h1 {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0;
    font-size: 22px;
    font-weight: 500;
  }
  h2 {
    margin: 22px 0 10px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--line-2);
    font-size: 13px;
    font-weight: 600;
  }
  p {
    margin: 0 0 8px;
  }
  form,
  label,
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  form {
    gap: 12px;
  }
  label,
  .field {
    color: var(--text-2);
    font-size: 13px;
  }
  .row {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    min-height: 34px;
    padding: 6px 0;
  }
  .row input[type="number"] {
    width: 80px;
  }
  .models {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .models input {
    flex: 1 1 180px;
    min-width: 0;
  }
  .models .btn {
    white-space: nowrap;
  }
  .card {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-2);
    border-radius: var(--radius-xl);
    background: var(--bg-2);
  }
  .card-head {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
  }
  .card-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 14px;
    border-top: 1px solid var(--line-2);
  }
  .head-main {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--text);
    text-align: left;
  }
  .arrow {
    display: inline-flex;
    flex-shrink: 0;
    color: var(--muted);
    transition: transform 140ms var(--ease);
  }
  .arrow.down {
    transform: rotate(90deg);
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
  .head-info {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .head-info strong {
    overflow: hidden;
    font-size: 14px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .head-info code {
    overflow: hidden;
    color: var(--text-2);
    font-family: var(--font-mono);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    color: var(--text-2);
    font-size: 12.5px;
  }
  .card.off .head-info {
    opacity: 0.65;
  }
  .key {
    display: flex;
    gap: 8px;
  }
  .key input {
    flex: 1;
    min-width: 0;
  }
  .card-foot {
    display: flex;
    justify-content: flex-end;
    padding-top: 2px;
  }
  .btn.danger {
    color: var(--red);
  }
  .start {
    align-self: flex-start;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    padding: 2px 4px 2px 9px;
    border: 1px solid var(--line-2);
    border-radius: 12px;
    background: var(--bg-3);
    color: var(--text);
    font-size: 12px;
  }
  .chip-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip button {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    color: var(--muted);
  }
  .chip button:hover {
    background: var(--bg-5);
    color: var(--text);
  }
  textarea {
    resize: vertical;
    min-height: 80px;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .end {
    justify-content: flex-end;
  }
  .path {
    overflow-wrap: anywhere;
    font-family: var(--font-mono);
    font-size: 12px;
    user-select: text;
  }
</style>
