// Every shortcut of the app, for the welcome screen.
// Each entry is [what it does, keys]. A space separates the two parts of a chord;
// " · " separates alternative keys.
export const shortcutGroups: [string, [string, string][]][] = [
  [
    "File",
    [
      ["Apri file", "Ctrl+O"],
      ["Apri un file del progetto per nome", "Ctrl+P"],
      ["Apri cartella", "Ctrl+K Ctrl+O"],
      ["Chiudi cartella", "Ctrl+K F"],
      ["Salva", "Ctrl+S"],
      ["Salva tutti", "Ctrl+K S"],
    ],
  ],
  [
    "Schede",
    [
      ["Chiudi scheda", "Ctrl+W · Ctrl+F4"],
      ["Chiudi tutte", "Ctrl+K Ctrl+W"],
      ["Riapri scheda chiusa", "Ctrl+Shift+T"],
      ["Scheda usata di recente", "Ctrl+Tab · Ctrl+Shift+Tab"],
      ["Precedente / successiva", "Ctrl+PagSu · Ctrl+PagGiù"],
      ["Sposta scheda", "Ctrl+Shift+PagSu · Ctrl+Shift+PagGiù"],
      ["Dividi a destra", "Ctrl+\\"],
      ["Copia il percorso", "Ctrl+K P"],
    ],
  ],
  [
    "Vista",
    [
      ["Impostazioni", "Ctrl+,"],
      ["Barra laterale", "Ctrl+B"],
      ["Assistente", "Ctrl+Alt+B"],
      ["Terminale", "Ctrl+`"],
      ["Nuovo terminale", "Ctrl+Shift+`"],
      ["Esplora risorse", "Ctrl+Shift+E"],
      ["Cerca nei file", "Ctrl+Shift+F"],
      ["Sostituisci nei file", "Ctrl+Shift+H"],
      ["Controllo sorgente", "Ctrl+Shift+G"],
      ["Vai al pannello laterale", "Ctrl+0"],
      ["Vai al pannello sinistro", "Ctrl+1"],
      ["Vai al pannello destro", "Ctrl+2"],
      ["A capo automatico", "Alt+Z"],
      ["Ingrandisci / riduci", "Ctrl+= · Ctrl+-"],
      ["Zoom normale", "Ctrl+Num0"],
      ["Schermo intero", "F11"],
    ],
  ],
  [
    "Ricerca nel file",
    [
      ["Cerca", "Ctrl+F"],
      ["Sostituisci", "Ctrl+H"],
      ["Risultato successivo", "F3"],
      ["Vai alla riga", "Ctrl+G"],
      ["Maiuscole / parola / regex", "Alt+C · Alt+W · Alt+R"],
      ["Seleziona i risultati", "Alt+Invio"],
    ],
  ],
  [
    "Righe",
    [
      ["Sposta riga", "Alt+Su · Alt+Giù"],
      ["Copia riga", "Shift+Alt+Su · Shift+Alt+Giù"],
      ["Elimina riga", "Ctrl+Shift+K"],
      ["Nuova riga sotto", "Ctrl+Invio"],
      ["Nuova riga sopra", "Ctrl+Shift+Invio"],
      ["Aumenta / riduci rientro", "Ctrl+] · Ctrl+["],
    ],
  ],
  [
    "Selezione",
    [
      ["Seleziona riga", "Ctrl+L"],
      ["Prossima occorrenza", "Ctrl+D"],
      ["Tutte le occorrenze", "Ctrl+Shift+L · Ctrl+F2"],
      ["Annulla selezione", "Ctrl+U"],
      ["Cursori a fine riga", "Shift+Alt+I"],
      ["Allarga / restringi", "Shift+Alt+Destra · Shift+Alt+Sinistra"],
      ["Cursore sopra / sotto", "Ctrl+Alt+Su · Ctrl+Alt+Giù"],
      ["Aggiungi cursore", "Alt+clic"],
    ],
  ],
  [
    "Codice",
    [
      ["Formatta il file", "Shift+Alt+F"],
      ["Markdown e SVG: anteprima", "Ctrl+Shift+V"],
      ["Commenta riga", "Ctrl+/"],
      ["Commento a blocco", "Shift+Alt+A"],
      ["Commenta / decommenta", "Ctrl+K Ctrl+C · Ctrl+K Ctrl+U"],
      ["Togli spazi finali", "Ctrl+K Ctrl+X"],
      ["Vai alla parentesi", "Ctrl+Shift+\\"],
      ["Suggerimenti", "Ctrl+Spazio"],
    ],
  ],
  [
    "Blocchi",
    [
      ["Chiudi / apri blocco", "Ctrl+Shift+[ · Ctrl+Shift+]"],
      ["Apri o chiudi", "Ctrl+K Ctrl+L"],
      ["Chiudi tutti", "Ctrl+K Ctrl+0"],
      ["Apri tutti", "Ctrl+K Ctrl+J"],
    ],
  ],
  [
    "Chat",
    [
      ["Invia la domanda", "Invio"],
      ["A capo", "Shift+Invio"],
      ["Ferma la risposta", "Esc"],
      ["Ripeti l'ultima domanda (campo vuoto)", "Su"],
    ],
  ],
  [
    "Explorer, Git e terminale",
    [
      ["Rinomina file o cartella", "F2"],
      ["Elimina file o cartella", "Canc"],
      ["Commit (nel messaggio)", "Ctrl+Invio"],
      ["Modifica successiva (diff)", "F7 · Shift+F7"],
      ["Copia la selezione (terminale)", "Ctrl+C"],
    ],
  ],
];
