// Signed updates. The plugin rejects a package whose signature does not match
// the public key in tauri.conf.json.
import { ask, message } from "./dialogs.svelte";
import { check } from "@tauri-apps/plugin-updater";

/** `hasUnsaved` is asked at install time: on Windows the installer closes the app. */
export async function checkForUpdate(hasUnsaved: () => boolean) {
  // Offline, or no release published yet: the editor works as usual.
  const update = await check({ timeout: 30000 }).catch(() => null);
  if (!update) return;
  const title = "Aggiornamento";
  const accepted = await ask(
    `È disponibile la versione ${update.version}. Installarla ora? L'app si chiude e i terminali vengono terminati.`,
    { title, okLabel: "Installa", cancelLabel: "Più tardi" },
  );
  if (!accepted) return;
  if (hasUnsaved()) {
    await message("Salva i file aperti, poi riavvia l'app per aggiornare.", {
      title,
    });
    return;
  }
  await update
    .downloadAndInstall()
    .catch((e) =>
      message(`Aggiornamento non riuscito: ${e}`, { title, kind: "error" }),
    );
}
