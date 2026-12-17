<script lang="ts">
  import { listModels, openConfig, saveConfig, telegramSync, type Config, type TelegramStatus } from "./api";
  import Dropdown from "./Dropdown.svelte";
  import Icon from "./Icon.svelte";
  import TelegramPanel from "./TelegramPanel.svelte";
  import {
    catalog,
    clampFontSize,
    loadProvider,
    loadSettings,
    prefs,
    provider,
    savePrefs,
    settingsFile,
  } from "./settings.svelte";

  let { onopen, telegram }: { onopen: (path: string) => void; telegram: TelegramStatus } = $props();

  const tabs = [
    { id: "general", title: "Generali", icon: "sliders" },
    { id: "features", title: "Funzionalità", icon: "layers" },
    { id: "instructions", title: "Istruzioni", icon: "pencil" },
    { id: "parameters", title: "Parametri", icon: "sparkle" },
    { id: "telegram", title: "Telegram", icon: "telegram" },
  ] as const;
  let tab = $state<(typeof tabs)[number]["id"]>("general");

  const features = [
    ["git", "Supporto Git", "Pannello Git, grafo, ramo nella barra di stato e clonazione."],
    ["telegram", "Supporto Telegram", "Controllo remoto con un bot."],
    ["ai", "Supporto AI", "Pannello dell'assistente."],
    ["terminal", "Supporto terminale", "Nuovi terminali. Quelli già aperti restano."],
    ["chatAtStartup", "Assistente aperto all'avvio", "Mostra il pannello AI quando apri l'IDE."],
    ["restoreFolder", "Riapri l'ultima cartella", "All'avvio apre la cartella dell'ultima volta."],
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

  let form = $state({ base_url: "", model: "", api_key: "", system_prompt: "" });
  let models = $state<string[]>([]);
  let fetching = $state(false);
  let message = $state("");
  let error = $state("");
  let filled = false;

  function fill(config: Config) {
    const { base_url, model, system_prompt } = config;
    form = { base_url, model, api_key: "", system_prompt };
    models = config.models ?? [];
  }

  // Filled once: later changes must not overwrite what the user is typing.
  $effect(() => {
    if (provider.config && !filled) {
      filled = true;
      fill(provider.config);
    }
  });

  function fontSize(name: "fontSize" | "terminalFontSize", event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    if (input.value) prefs[name] = clampFontSize(Number(input.value));
    input.value = String(prefs[name]);
    void savePrefs();
  }

  async function fetchModels() {
    fetching = true;
    error = message = "";
    try {
      models = await listModels(form.base_url, form.api_key || null);
      message = `${models.length} modelli trovati. Premi Salva per tenerli.`;
    } catch (e) {
      error = String(e);
    } finally {
      fetching = false;
    }
  }

  async function store(key: string | null) {
    error = message = "";
    const saved = provider.config;
    if (!saved) return;
    if (!form.model.trim()) {
      error = "Scegli il modello predefinito.";
      return;
    }
    try {
      provider.config = await saveConfig(
        form.base_url,
        form.model,
        $state.snapshot(models),
        key,
        saved.system_prompt,
      );
      // A new key may give a different list.
      catalog.list = [];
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
      provider.config = await saveConfig(
        saved.base_url,
        saved.model,
        saved.models,
        null,
        form.system_prompt,
      );
      message = "Salvato.";
    } catch (e) {
      error = String(e);
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    // An empty key field keeps the stored key.
    void store(form.api_key || null);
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
          aria-selected={tab === item.id}
          onclick={() => ((tab = item.id), (error = message = ""))}
        >
          <Icon name={item.icon} size={18} />
          {item.title}
        </button>
      {/each}
    </div>

    {#if failure}<p class="error">{failure}</p>{/if}
    {#if settingsFile.error}<p class="error">{settingsFile.error}</p>{/if}
    {#if provider.error}<p class="error">{provider.error}</p>{/if}

    {#if tab === "general"}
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
        <span>A capo automatico</span>
        <input
          type="checkbox"
          bind:checked={prefs.wordWrap}
          disabled={!!settingsFile.error}
          onchange={savePrefs}
        />
      </label>
      <label class="row">
        <span>Mostra spazi e tabulazioni</span>
        <input
          type="checkbox"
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
    {:else if tab === "features"}
      <h2>Funzionalità</h2>
      {#each features as [name, title, description] (name)}
        <label class="row">
          <span>{title}<small class="muted">{description}</small></span>
          <input
            type="checkbox"
            bind:checked={prefs[name]}
            disabled={!!settingsFile.error || (name === "chatAtStartup" && !prefs.ai)}
            onchange={savePrefs}
          />
        </label>
      {/each}
    {:else if tab === "instructions"}
      <h2>Istruzioni per l'assistente</h2>
      <form onsubmit={savePrompt}>
        <label>
          System prompt
          <textarea
            rows="12"
            bind:value={form.system_prompt}
            placeholder="Istruzioni inviate con ogni domanda (facoltative)"
          ></textarea>
        </label>
        {#if error}<p class="error">{error}</p>{/if}
        {#if message}<p class="muted">{message}</p>{/if}
        <span class="actions end">
          <button class="btn primary" type="submit">Salva</button>
        </span>
      </form>
    {:else if tab === "parameters"}
      <h2>Provider compatibile OpenAI</h2>
      <form onsubmit={save}>
        <label>Base URL <input bind:value={form.base_url} required spellcheck="false" /></label>
        <label>
          Chiave API
          <input
            type="password"
            autocomplete="off"
            bind:value={form.api_key}
            placeholder={provider.config?.has_key ? "salvata (vuoto = invariata)" : "nessuna"}
          />
        </label>
        <div class="field">
          Modello predefinito
          <div class="models">
            <Dropdown
              label="Modello predefinito"
              value={form.model}
              options={models}
              onchange={(model) => (form.model = model)}
            />
            <button
              class="btn"
              type="button"
              disabled={fetching || !form.base_url.trim()}
              onclick={fetchModels}
            >
              <Icon name="refresh" size={13} />
              {fetching ? "Lettura…" : "Scarica modelli"}
            </button>
          </div>
        </div>
        {#if error}<p class="error">{error}</p>{/if}
        {#if message}<p class="muted">{message}</p>{/if}
        <span class="actions end">
          {#if provider.config?.has_key}
            <button class="btn ghost" type="button" onclick={() => store("")}>
              <Icon name="trash" size={13} /> Rimuovi chiave
            </button>
          {/if}
          <button class="btn primary" type="submit">Salva</button>
        </span>
      </form>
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
    gap: 8px;
  }
  .models :global(.dropdown) {
    flex: 1;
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
