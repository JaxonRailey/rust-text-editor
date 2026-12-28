// Settings shared by the editor, the terminal, the chat and the settings view.
// Editor preferences live in `settings.json`; the provider and its key in `config.json`.
import { getConfig, listModels, readFile, settingsPath, telegramSync, writeFile, type Config } from "./api";

export type SettingsTab = "general" | "features" | "instructions" | "providers" | "mcp" | "telegram";

/** The section of the settings in front; the chat panel opens it on the providers. */
export const settingsUi = $state<{ tab: SettingsTab }>({ tab: "general" });

export const prefs = $state({
  fontSize: 14,
  wordWrap: false,
  showWhitespace: true,
  autoSave: false,
  terminalFontSize: 13,
  git: true,
  telegram: true,
  ai: true,
  terminal: true,
  telegramRun: false,
  chatAtStartup: true,
  restoreFolder: true,
  checkUpdates: true,
});

export const settingsFile = $state({ path: "", error: "" });

export const provider = $state<{ config: Config | null; error: string }>({
  config: null,
  error: "",
});

/** Models read from a provider whose own list is empty, by provider id. */
export const catalog = $state({ lists: {} as Record<string, string[]>, loading: false, error: "" });

/** A model is written `provider id::model name`; a model name may hold ":" and "/". */
export const modelRef = (providerId: string, model: string) => `${providerId}::${model}`;

export function splitRef(ref: string) {
  const at = ref.indexOf("::");
  return at < 0 ? null : { provider: ref.slice(0, at), model: ref.slice(at + 2) };
}

/** Every model of every provider, in the order of the providers. */
export function modelOptions(config: Config | null) {
  return (config?.providers ?? []).filter((p) => !p.disabled).flatMap((p) =>
    (p.models.length ? p.models : (catalog.lists[p.id] ?? [])).map((m) => modelRef(p.id, m)),
  );
}

/** The name of the provider of a model reference. */
export function providerName(config: Config | null, ref: string) {
  const id = splitRef(ref)?.provider;
  return config?.providers.find((p) => p.id === id)?.name ?? "";
}

/** Reads the models of the providers that have none stored, all at once. */
export async function loadModels() {
  const config = provider.config;
  if (!config || catalog.loading) return;
  const missing = config.providers.filter((p) => !p.disabled && !p.models.length && !catalog.lists[p.id]);
  if (!missing.length) return;
  catalog.loading = true;
  catalog.error = "";
  const failures: string[] = [];
  await Promise.all(
    missing.map(async (p) => {
      try {
        catalog.lists[p.id] = await listModels(p.id, p.base_url, null);
      } catch (e) {
        failures.push(`${p.name}: ${e}`);
      }
    }),
  );
  catalog.error = failures.join("\n");
  catalog.loading = false;
}

// Name of each preference in the file.
const keys = {
  fontSize: "editor.fontSize",
  wordWrap: "editor.wordWrap",
  showWhitespace: "editor.showWhitespace",
  autoSave: "editor.autoSave",
  terminalFontSize: "terminal.fontSize",
  git: "features.git",
  telegram: "features.telegram",
  ai: "features.ai",
  terminal: "features.terminal",
  telegramRun: "features.telegramRun",
  chatAtStartup: "assistant.openAtStartup",
  restoreFolder: "workspace.restoreFolder",
  checkUpdates: "updates.checkAtStartup",
} as const;

const defaults = { ...prefs };
// Unknown entries of the file are kept when it is written back.
let raw: Record<string, unknown> = {};

export const clampFontSize = (size: number) => Math.min(32, Math.max(8, Math.round(size)));

export async function loadSettings() {
  try {
    settingsFile.path = await settingsPath();
    const parsed = JSON.parse((await readFile(settingsFile.path)).content);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) throw "oggetto mancante";
    raw = parsed;
    for (const name of Object.keys(keys) as (keyof typeof keys)[]) {
      const value = raw[keys[name]];
      const valid = typeof value === typeof defaults[name];
      // A missing or wrong entry goes back to its default.
      const next = valid ? value : defaults[name];
      Object.assign(prefs, {
        [name]: typeof next === "number" ? clampFontSize(next) : next,
      });
    }
    settingsFile.error = "";
  } catch (e) {
    settingsFile.error = `settings.json non valido: ${e instanceof Error ? e.message : e}`;
  }
  await syncTelegram();
}

/** A bot that cannot start or stop does not make the preferences invalid. */
async function syncTelegram() {
  await telegramSync(false).catch((e) => (provider.error = String(e)));
}

// One write at a time: two together could leave the older preferences in the file.
let writing = Promise.resolve();

export function savePrefs() {
  return (writing = writing.then(writePrefs));
}

async function writePrefs() {
  // A file with a mistake is left as it is, for the user to correct.
  if (settingsFile.error || !settingsFile.path) return;
  for (const name of Object.keys(keys) as (keyof typeof keys)[]) raw[keys[name]] = prefs[name];
  try {
    await writeFile(settingsFile.path, JSON.stringify(raw, null, 4) + "\n", null);
  } catch (e) {
    settingsFile.error = `Impostazioni non salvate: ${e}`;
    return;
  }
  // The backend reads the features from the file just written.
  await syncTelegram();
}

export async function loadProvider() {
  try {
    provider.config = await getConfig();
    provider.error = "";
  } catch (e) {
    provider.error = String(e);
  }
}
