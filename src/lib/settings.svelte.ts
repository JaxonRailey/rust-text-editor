// Settings shared by the editor, the terminal, the chat and the settings view.
// Editor preferences live in `settings.json`; the provider and its key in `config.json`.
import { getConfig, listModels, readFile, settingsPath, telegramSync, writeFile, type Config } from "./api";

export const prefs = $state({
  fontSize: 14,
  wordWrap: false,
  showWhitespace: true,
  terminalFontSize: 13,
  git: true,
  telegram: true,
  ai: true,
  terminal: true,
  chatAtStartup: true,
  restoreFolder: true,
  checkUpdates: true,
});

export const settingsFile = $state({ path: "", error: "" });

export const provider = $state<{ config: Config | null; error: string }>({
  config: null,
  error: "",
});

/** Models offered by the provider, read once for each address. */
export const catalog = $state({ base: "", list: [] as string[], loading: false, error: "" });

export async function loadModels() {
  const base = provider.config?.base_url;
  if (!base || catalog.loading || (catalog.base === base && catalog.list.length)) return;
  catalog.loading = true;
  catalog.error = "";
  try {
    catalog.list = await listModels(base, null);
    catalog.base = base;
  } catch (e) {
    catalog.list = [];
    catalog.error = String(e);
  } finally {
    catalog.loading = false;
  }
}

// Name of each preference in the file.
const keys = {
  fontSize: "editor.fontSize",
  wordWrap: "editor.wordWrap",
  showWhitespace: "editor.showWhitespace",
  terminalFontSize: "terminal.fontSize",
  git: "features.git",
  telegram: "features.telegram",
  ai: "features.ai",
  terminal: "features.terminal",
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

export async function savePrefs() {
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
