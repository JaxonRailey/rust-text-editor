# Text Editor

Editor di codice per Windows, gratuito e open source, ispirato a VS Code.
È costruito con Tauri 2, Svelte 5 e CodeMirror 6.
È un progetto personale: alcune parti sono provate solo con servizi simulati.

## Funzioni
- Explorer con creazione, rinomina, spostamento ed eliminazione nel Cestino.
- Apertura di un file per nome, ricerca e sostituzione nei file.
- File, terminali e pagine web affiancati.
- Recupero del testo non salvato, anche dopo una chiusura improvvisa, e salvataggio automatico (spento all'inizio).
- File in UTF-8, UTF-16 con BOM e Windows-1252, salvati nella codifica di partenza.
- "Apri con Text Editor" dal tasto destro di Esplora file.
- Git: diff affiancato, grafo, branch, commit, stash, merge, revert, cherry-pick, clone, pull, push, risoluzione dei conflitti e pubblicazione su GitHub.
- Terminale PowerShell integrato.
- Formattazione del codice, con `.prettierrc` e `.editorconfig` del progetto, e anteprima Markdown.
- Live server locale con ricarica automatica, nel browser o in una scheda dell'editor.
- Chat AI con provider compatibili con le API di OpenAI, che può modificare i file del progetto. Supporta skill e server MCP.
- Controllo remoto con un bot Telegram.
- Condivisione di testo e file tra PC e telefono con lo stesso bot.

Git, terminale, AI e Telegram si possono disattivare dalle impostazioni.

## Requisiti
Per usare l'app:
- Windows con WebView2.
- `git` 2.26 o successivo nel PATH, per le funzioni Git.
- GitHub CLI (`gh`), solo per pubblicare un progetto su GitHub.
- `rustfmt`, solo per formattare file Rust.

Per compilare:
- Node.js 20.19 o successivo del ramo 20, oppure 22.12 o successivo.
- pnpm.
- Rust 1.94 o successivo, con gli strumenti di compilazione di Microsoft C++.

## Comandi
```powershell
pnpm install
```
```powershell
pnpm tauri dev
```
```powershell
pnpm check
```
```powershell
pnpm test
```
```powershell
cargo test --manifest-path src-tauri/Cargo.toml
```
```powershell
pnpm tauri build
```

L'installer si trova in `src-tauri/target/release/bundle/nsis/` e non è firmato.

## Release e aggiornamenti firmati
L'app cerca gli aggiornamenti su GitHub all'avvio, e si può disattivare dalle impostazioni.
Installa un aggiornamento solo se la firma corrisponde alla chiave pubblica in `tauri.conf.json`.

Per creare una release, aumenta la versione in `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml` e `package.json`. Poi esegui:
```powershell
powershell -ExecutionPolicy Bypass -File scripts/release.ps1
```

I file da caricare nella release GitHub sono in `release/`.
La chiave privata resta in `%USERPROFILE%\.tauri\` e non va mai nel repository.

La firma protegge gli aggiornamenti. Non è una firma Authenticode: Windows SmartScreen avvisa comunque alla prima installazione.

## Configurazione della chat
Imposta Base URL, chiave API e modello nelle impostazioni (`Ctrl+,`).
`config.example.json` mostra il formato del file.

## Condivisione con Telegram
- Dal PC usa il pannello Telegram, oppure il tasto destro su un file: "Invia a Telegram" (massimo 50 MB).
- Dal telefono invia testo, foto o file al bot (massimo 20 MB).
- I file ricevuti vanno nella cartella `telegram/` del progetto aperto. Aggiungila a `.gitignore` se non va nel repository.
- Per parlare con l'assistente scrivi `/ai domanda`.

## Sicurezza e privacy
- Il testo non salvato è tenuto **in chiaro** sul PC, per recuperarlo al prossimo avvio.
- Gli errori imprevisti finiscono in `errori.log`, nella stessa cartella delle impostazioni. Il file resta sul PC.
- La chiave API e il token Telegram sono salvati **in chiaro** in `%APPDATA%\dev.texteditor.app\config.json`.
- Ogni domanda alla chat invia al provider scelto `AGENTS.md` del progetto, se c'è, e i file che nomini nelle domande. I file con il punto e i nomi noti di chiavi e credenziali non vengono mai inviati.
- Con `/run` la chat Telegram abbinata può eseguire **qualsiasi comando** sul PC. È spento: si accende in Impostazioni, Funzionalità. Proteggi il token e l'account Telegram.

## Scorciatoie
Fonte: <https://code.visualstudio.com/docs/reference/default-keybindings>, letta il 2026-12-16.

- File: `Ctrl+O` apre un file, `Ctrl+P` apre un file del progetto per nome, `Ctrl+K Ctrl+O` apre una cartella, `Ctrl+K F` la chiude.
- Salvataggio: `Ctrl+S`, `Ctrl+K S` (tutti).
- Schede: `Ctrl+W`, `Ctrl+F4`, `Ctrl+K Ctrl+W`, `Ctrl+Shift+T`, `Ctrl+Tab`, `Ctrl+PagSu/PagGiù`, `Ctrl+Shift+PagSu/PagGiù`, `Ctrl+\` (divide a destra), `Ctrl+K P` (copia il percorso).
- Vista: `Ctrl+,` (impostazioni), `Ctrl+B`, `Ctrl+Alt+B` (assistente), ``Ctrl+` `` (terminale), ``Ctrl+Shift+` `` (nuovo terminale), `Ctrl+Shift+F`, `Ctrl+Shift+E`, `Ctrl+Shift+G`, `Ctrl+0`, `Ctrl+1`, `Ctrl+2`, `Alt+Z`, `Ctrl+=`, `Ctrl+-`, `Ctrl+Num0`, `F11`.
- Ricerca: `Ctrl+F`, `Ctrl+H`, `F3`, `Ctrl+G`, `Alt+C/R/W`, `Alt+Invio`.
- Sostituzione nei file: `Ctrl+Shift+H`.
- Righe: `Alt+Su/Giù`, `Shift+Alt+Su/Giù`, `Ctrl+Shift+K`, `Ctrl+Invio`, `Ctrl+Shift+Invio`, `Ctrl+]`, `Ctrl+[`.
- Selezione: `Ctrl+L`, `Ctrl+D`, `Ctrl+Shift+L`, `Ctrl+F2`, `Ctrl+U`, `Shift+Alt+I`, `Shift+Alt+Destra/Sinistra`, `Ctrl+Alt+Su/Giù`, `Alt+clic`.
- Codice: `Shift+Alt+F` (formatta), `Ctrl+Shift+V` (anteprima Markdown), `Ctrl+/`, `Shift+Alt+A`, `Ctrl+K Ctrl+C/U/X`, `Ctrl+Shift+\`, `Ctrl+Spazio`.
- Blocchi: `Ctrl+Shift+[`, `Ctrl+Shift+]`, `Ctrl+K Ctrl+L`, `Ctrl+K Ctrl+0`, `Ctrl+K Ctrl+J`.
- Git: `Ctrl+Invio` nel messaggio esegue il commit.
- Chat: `Invio`, `Shift+Invio`, `Esc` (ferma la risposta), `Su` nel campo vuoto (ultima domanda).

I tasti di punteggiatura usano il codice tasto di Windows.
Con la tastiera italiana cambiano così:
- `Ctrl+/` è `Ctrl+ù`.
- `Ctrl+[` è `Ctrl+'`.
- `Ctrl+]` è `Ctrl+ì`.
- `Ctrl+Shift+[` e `Ctrl+Shift+]` usano gli stessi due tasti con `Shift`.
- `Ctrl+=` è `Ctrl++`.
- ``Ctrl+` `` è `Ctrl+ò`.
- Il 2026-12-17 la pagina citata riportava ``Ctrl+` `` per il terminale; non riportava `Ctrl+Alt+B` né ``Ctrl+Shift+` ``.

## Licenza
[MIT](LICENSE).
