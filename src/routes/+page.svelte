<script lang="ts">
  import "@fontsource-variable/fira-code";
  import "../app.css";
  import { onMount, tick, untrack } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import { checkForUpdate } from "$lib/update";
  import ActivityBar, { type View } from "$lib/ActivityBar.svelte";
  import {
    baseName,
    deletePath,
    fileMtimes,
    gitClone,
    liveStart,
    listDir,
    liveStop,
    projectFile,
    readFile,
    replaceFiles,
    replaceText,
    telegramSetRoot,
    telegramStatus,
    type TelegramStatus,
    within,
    writeFile,
    type SearchMatch,
    type SearchRequest,
  } from "$lib/api";
  import ChatPanel, { type FileChange } from "$lib/ChatPanel.svelte";
  import { isSecret } from "$lib/chatContext";
  import Editor, { type Doc } from "$lib/Editor.svelte";
  import { applyEdits } from "$lib/chatEdit";
  import { loadProvider, loadSettings, prefs, settingsFile } from "$lib/settings.svelte";
  import SettingsView from "$lib/SettingsView.svelte";
  import FileIcon from "$lib/FileIcon.svelte";
  import { canFormat } from "$lib/format";
  import { isMarkdown } from "$lib/markdownPreview";
  import Icon from "$lib/Icon.svelte";
  import { chordCommands } from "$lib/editorKeys";
  import { chord } from "$lib/keys";
  import ContextMenu from "$lib/ContextMenu.svelte";
  import Explorer from "$lib/Explorer.svelte";
  import { shortcutGroups } from "$lib/shortcutList";
  import GitGraph from "$lib/GitGraph.svelte";
  import GitPanel from "$lib/GitPanel.svelte";
  import SearchPanel from "$lib/SearchPanel.svelte";
  import TelegramPanel from "$lib/TelegramPanel.svelte";
  import Resizer from "$lib/Resizer.svelte";
  import Terminal from "$lib/Terminal.svelte";

  /** A terminal opened as an editor tab. `path` is a key, not a file. */
  interface TermTab {
    kind: "terminal";
    path: string;
    title: string;
    cwd: string | null;
    exited: boolean;
  }
  /** The commit graph of the open folder, shown as a tab. */
  interface GraphTab {
    kind: "graph";
    path: string;
    title: string;
  }
  /** The settings, shown as a tab. */
  interface SettingsTab {
    kind: "settings";
    path: string;
    title: string;
  }
  type Tab = Doc | TermTab | GraphTab | SettingsTab;
  const isDoc = (tab: Tab): tab is Doc => !("kind" in tab);
  const isTerm = (tab: Tab): tab is TermTab => "kind" in tab && tab.kind === "terminal";
  /** The last open folder, saved between sessions. */
  const FOLDER_KEY = "workspace.folder";
  const GRAPH = "git:graph";
  const SETTINGS = "app:settings";

  let root = $state<string | null>(null);
  let tabs = $state<Tab[]>([]);
  const docs = $derived(tabs.filter(isDoc));
  const terms = $derived(tabs.filter(isTerm));
  const termViews: Record<string, Terminal> = $state({});
  let termCount = 0;
  let activePath = $state<string | null>(null);
  let sidebar = $state<View>("files");
  let changes = $state(0);
  let search = $state<SearchPanel>();
  let explorer = $state<Explorer>();
  let version = $state(0);
  let error = $state("");
  let sidebarHidden = $state(false);
  // Opened after the settings are read, when they ask for it.
  let chatHidden = $state(true);
  const chatOff = $derived(chatHidden || !prefs.ai);

  // Side panel widths in CSS pixels, saved between sessions.
  const ACTIVITY_BAR = 48;
  const MIN_CENTER = 320;
  const LEFT = { min: 180, initial: 260 };
  const RIGHT = { min: 280, initial: 360 };
  const WIDTHS_KEY = "layout.widths";
  const savedWidths = (() => {
    try {
      return JSON.parse(localStorage.getItem(WIDTHS_KEY) ?? "{}");
    } catch {
      return {};
    }
  })();
  let leftWidth = $state<number>(Math.max(LEFT.min, Number(savedWidths.left) || LEFT.initial));
  let rightWidth = $state<number>(Math.max(RIGHT.min, Number(savedWidths.right) || RIGHT.initial));
  let windowWidth = $state(window.innerWidth);
  // A narrow window shrinks the assistant first, then the side panel, down to their minimums.
  // The saved widths stay, and come back when the window grows again.
  const shown = $derived.by(() => {
    let left = sidebarHidden ? 0 : leftWidth;
    let right = chatOff ? 0 : rightWidth;
    let excess = left + right - (windowWidth - ACTIVITY_BAR - MIN_CENTER);
    if (excess > 0 && right) {
      const cut = Math.min(excess, right - RIGHT.min);
      right -= cut;
      excess -= cut;
    }
    if (excess > 0 && left) left -= Math.min(excess, left - LEFT.min);
    return { left, right };
  });
  const shownLeft = $derived(shown.left);
  const shownRight = $derived(shown.right);
  // Each panel may grow only while the editor keeps its minimum width.
  const maxLeft = () => Math.max(LEFT.min, windowWidth - ACTIVITY_BAR - MIN_CENTER - shownRight);
  const maxRight = () => Math.max(RIGHT.min, windowWidth - ACTIVITY_BAR - MIN_CENTER - shownLeft);

  $effect(() => {
    localStorage.setItem(WIDTHS_KEY, JSON.stringify({ left: leftWidth, right: rightWidth }));
  });
  let branch = $state<string | null>(null);
  /** True after Ctrl+K, while waiting for the second key. */
  let pending = $state(false);
  let editor = $state<Editor>();
  let leftPane: HTMLElement;
  let zoom = 1;
  const closed: string[] = [];
  // Most recently used tabs first, for Ctrl+Tab.
  let recent: string[] = [];
  let cycle = 0;

  const activeTab = $derived(tabs.find((t) => t.path === activePath) ?? null);
  /** The active file; null when no tab, a terminal or the graph is active. */
  const active = $derived(activeTab && isDoc(activeTab) ? activeTab : null);
  const dirty = (tab: Tab) => isDoc(tab) && tab.content !== tab.saved;
  const settingsOpen = $derived(tabs.some((t) => t.path === SETTINGS));
  // The editor stays mounted while another kind of tab is in front, so it keeps the undo history.
  let lastDoc = $state<Doc | null>(null);
  $effect(() => {
    if (active) lastDoc = active;
  });
  const editorDoc = $derived(active ?? (lastDoc && docs.includes(lastDoc) ? lastDoc : docs[0]));

  /** Folders and file name of the active file, relative to the open folder. */
  const crumbs = $derived.by(() => {
    if (!active) return [];
    let path = active.path;
    if (root && path.startsWith(root)) path = path.slice(root.length);
    return path.split(/[\\/]/).filter(Boolean);
  });

  const titles = {
    files: "Esplora risorse",
    search: "Cerca",
    git: "Controllo sorgente",
    telegram: "Telegram",
  };

  let telegram = $state<TelegramStatus>({ state: "off", bot: null, code: null, message: null });
  $effect(() => void telegramSetRoot(root));

  /** Telegram changed files: refresh the panels and the open tabs without unsaved work. */
  async function syncFromDisk() {
    version++;
    for (const doc of [...docs]) {
      let file;
      try {
        file = await readFile(doc.path);
      } catch {
        // Deleted, moved or renamed: a tab with unsaved text stays.
        if (!dirty(doc)) removeTab(doc);
        continue;
      }
      if (file.mtime === doc.mtime || dirty(doc)) continue;
      showDiskText(doc, file);
    }
  }

  function showDiskText(doc: Doc, file: { content: string; mtime: number }) {
    doc.eol = file.content.includes("\r\n") ? "\r\n" : "\n";
    doc.content = doc.saved = file.content.replace(/\r\n?/g, "\n");
    doc.mtime = file.mtime;
    editor?.reload(doc);
    if (doc.path === settingsFile.path) void loadSettings();
  }

  let reloading = false;

  /**
   * Shows the changes other programs made to open files. Tabs with unsaved text stay:
   * saving them asks first. A missing file is left alone, as some programs replace files.
   */
  async function reloadChanged() {
    if (reloading || !docs.length) return;
    reloading = true;
    try {
      const open = [...docs];
      const before = open.map((d) => d.mtime);
      const times = await fileMtimes(open.map((d) => d.path));
      let changed = false;
      for (const [i, doc] of open.entries()) {
        if (times[i] === null || times[i] === before[i] || dirty(doc)) continue;
        let file;
        try {
          file = await readFile(doc.path);
        } catch {
          continue;
        }
        // Saved or edited while the file was being read.
        if (doc.mtime !== before[i] || dirty(doc)) continue;
        showDiskText(doc, file);
        changed = true;
      }
      if (changed) version++;
    } finally {
      reloading = false;
    }
  }

  function openSettings() {
    if (!settingsOpen) tabs.push({ kind: "settings", path: SETTINGS, title: "Impostazioni" });
    activate(SETTINGS);
  }

  const openDoc = (path: string) =>
    docs.find((d) => d.path.toLowerCase() === path.toLowerCase());

  /** Edits written by the assistant. The files are opened, changed and not saved. */
  async function applyAiEdit(changes: FileChange[]) {
    // Everything is checked first: one edit that does not fit changes nothing.
    const plan = [];
    for (const change of changes) {
      let { path } = change;
      let exists = true;
      if (!path) {
        if (!change.root) throw new Error(`${change.name}: nessun progetto aperto.`);
        if (isSecret(change.name)) throw new Error(`${change.name} è escluso dall'assistente.`);
        ({ path, exists } = await projectFile(change.root, change.name, false));
      }
      const content =
        openDoc(path)?.content ??
        (exists ? (await readFile(path)).content.replace(/\r\n?/g, "\n") : "");
      applyEdits(content, change.edits);
      plan.push({ ...change, path, exists });
    }
    // The user may be typing the next question: the focus stays where it is.
    const focused = document.activeElement;
    for (const item of plan) {
      if (!item.exists) await projectFile(item.root!, item.name, true);
      await openFile(openDoc(item.path)?.path ?? item.path);
      const doc = openDoc(item.path);
      if (!doc) throw new Error(`${item.name}: il file non si può aprire.`);
      activate(doc.path);
      await tick();
      editor?.apply(doc.path, applyEdits(doc.content, item.edits));
    }
    version++;
    await tick();
    if (focused instanceof HTMLElement && focused !== document.body) focused.focus();
  }

  /** Files whose unsaved text the project search reads instead of the disk. */
  const unsaved = $derived(docs.filter(dirty).map(({ path, content }) => ({ path, content })));

  /**
   * Replaces in the listed files of the project search. Open files change in the editor,
   * and are saved if they had no unsaved text; the others are written to disk.
   * Returns what happened, or "" when the user says no.
   */
  async function replaceInProject(
    request: SearchRequest,
    replacement: string,
    files: string[],
    summary: string,
  ) {
    const closed = files.filter((path) => !openDoc(path));
    const warning = closed.length
      ? "\n\nI file non aperti vengono salvati subito: Ctrl+Z non li ripristina."
      : "";
    if (!(await ask(`${summary}${warning}`, { title: "Sostituisci nei file", kind: "warning" }))) {
      return "";
    }
    let count = 0;
    let changed = 0;
    const failed: string[] = [];
    for (const path of files) {
      const doc = openDoc(path);
      if (!doc) continue;
      const before = doc.content;
      const done = await replaceText(before, request, replacement);
      // Typed in the meantime: left alone.
      if (doc.content !== before) failed.push(path);
      else if (done.count && done.content !== before) {
        const wasClean = !dirty(doc);
        editor?.edit(doc, done.content);
        if (wasClean) await save(doc);
        count += done.count;
        changed++;
      }
    }
    if (closed.length) {
      const written = await replaceFiles(request, closed, replacement);
      count += written.count;
      changed += written.files;
      failed.push(...written.failed);
    }
    version++;
    const done = count === 1 ? "Sostituita 1 corrispondenza" : `Sostituite ${count} corrispondenze`;
    const result = `${done} in ${changed} file.`;
    return failed.length ? `${result} Non modificati: ${failed.map(baseName).join(", ")}.` : result;
  }

  /** True while files are dragged over the window. */
  let dropping = $state(false);

  /** Files dropped from outside are opened; a folder becomes the project. */
  async function openDropped(paths: string[]) {
    const failures: string[] = [];
    let folderOpened = false;
    for (const path of paths) {
      const isFolder = await listDir(path).then(
        () => true,
        () => false,
      );
      if (!isFolder) {
        await openFile(path);
        if (error) failures.push(error);
      } else if (!folderOpened) {
        folderOpened = true;
        setRoot(path);
        await showSidebar("files");
      }
    }
    error = failures.join("\n");
  }

  /** The "Clona repository" field of the welcome screen. */
  let cloneOpen = $state(false);
  let cloneUrl = $state("");
  let cloning = $state(false);
  let cloneInput = $state<HTMLInputElement>();

  async function toggleClone() {
    cloneOpen = !cloneOpen;
    await tick();
    cloneInput?.focus();
  }

  async function cloneRepository(event: SubmitEvent) {
    event.preventDefault();
    const url = cloneUrl.trim();
    if (!url || cloning) return;
    const parent = await open({ directory: true, title: "Cartella in cui clonare" });
    if (!parent) return;
    error = "";
    cloning = true;
    try {
      setRoot(await gitClone(url, parent));
      cloneOpen = false;
      cloneUrl = "";
      await showSidebar("files");
    } catch (e) {
      error = `Clonazione fallita: ${e}`;
    } finally {
      cloning = false;
    }
  }

  async function openFolder() {
    const picked = await open({ directory: true, title: "Apri cartella" });
    if (picked) setRoot(picked);
  }

  /** Port of the running live server. */
  let livePort = $state<number | null>(null);
  let liveBusy = false;

  async function toggleLive() {
    if (liveBusy || !root) return;
    liveBusy = true;
    error = "";
    try {
      if (livePort) {
        await liveStop();
        livePort = null;
      } else {
        const page = active && /\.html?$/i.test(active.path) ? active.path : null;
        const folder = root;
        const port = await liveStart(folder, page);
        // The folder may have changed while the server was starting.
        if (root === folder) livePort = port;
        else await liveStop();
      }
    } catch (e) {
      error = `Live server: ${e}`;
    } finally {
      liveBusy = false;
    }
  }

  function setRoot(folder: string | null) {
    if (livePort && folder !== root) {
      livePort = null;
      void liveStop();
    }
    root = folder;
    if (folder) localStorage.setItem(FOLDER_KEY, folder);
    else localStorage.removeItem(FOLDER_KEY);
    changes = 0;
    branch = null;
  }

  /** Opens the folder of the last session, unless it is gone. */
  async function restoreFolder() {
    const folder = localStorage.getItem(FOLDER_KEY);
    if (!folder || !prefs.restoreFolder) return;
    const found = await listDir(folder).then(
      () => true,
      () => false,
    );
    // A folder opened in the meantime stays.
    if (found && !root) setRoot(folder);
  }

  async function pickFile() {
    const picked = await open({ title: "Apri file" });
    if (picked) await openFile(picked);
  }

  async function openFile(path: string) {
    error = "";
    if (!tabs.some((d) => d.path === path)) {
      try {
        const { content, mtime } = await readFile(path);
        const eol = content.includes("\r\n") ? "\r\n" : "\n";
        const text = content.replace(/\r\n?/g, "\n");
        // A second click may have opened the file while this one was reading.
        if (!tabs.some((d) => d.path === path)) {
          tabs.push({ path, content: text, saved: text, eol, mtime });
        }
      } catch (e) {
        error = `${baseName(path)}: ${e}`;
        return;
      }
    }
    activate(path);
  }

  function activate(path: string) {
    activePath = path;
    recent = [path, ...recent.filter((p) => p !== path)];
    if (terms.some((t) => t.path === path)) void tick().then(() => termViews[path]?.focus());
    else if (docs.some((d) => d.path === path)) void tick().then(() => editor?.focus());
  }

  function openGraph() {
    if (!prefs.git) return;
    if (!tabs.some((t) => t.path === GRAPH)) {
      tabs.push({ kind: "graph", path: GRAPH, title: "Grafo Git" });
    }
    activate(GRAPH);
  }

  /** Unsaved text survives a branch change, but no longer matches the files. */
  async function confirmSwitch() {
    return (
      !docs.some(dirty) ||
      (await ask("Ci sono file non salvati. Cambiare branch lasciandoli aperti?", { kind: "warning" }))
    );
  }

  function newTerminal() {
    if (!prefs.terminal) return;
    termCount++;
    const path = `terminal:${termCount}`;
    tabs.push({
      kind: "terminal",
      path,
      title: termCount > 1 ? `Terminale ${termCount}` : "Terminale",
      cwd: root,
      exited: false,
    });
    activate(path);
  }

  /**
   * Opens a terminal, or shows the last one used.
   * When a terminal is already in front, goes back to the previous tab.
   */
  function toggleTerminal() {
    if (activeTab && isTerm(activeTab)) {
      const back = recent.find((p) => p !== activePath && !terms.some((t) => t.path === p));
      // With no file open, the welcome screen comes back; the terminal keeps running.
      if (back) activate(back);
      else activePath = null;
      return;
    }
    const last = recent.find((p) => terms.some((t) => t.path === p)) ?? terms.at(-1)?.path;
    if (last) activate(last);
    else newTerminal();
  }

  async function save(doc: Doc, force = false) {
    const text = doc.content;
    try {
      doc.mtime = await writeFile(
        doc.path,
        text.replaceAll("\n", doc.eol),
        force ? null : doc.mtime,
      );
      doc.saved = text;
      error = "";
      version++;
      if (doc.path === settingsFile.path) await loadSettings();
    } catch (e) {
      if (e !== "CHANGED") {
        error = `Salvataggio fallito: ${e}`;
      } else if (
        await ask("Il file è cambiato sul disco. Sovrascriverlo?", { kind: "warning" })
      ) {
        await save(doc, true);
      }
    }
  }

  /** Closes a tab. Closing a terminal ends its shell. */
  async function close(tab: Tab) {
    if (
      dirty(tab) &&
      !(await ask(`Chiudere ${baseName(tab.path)} senza salvare?`, { kind: "warning" }))
    ) {
      return;
    }
    if (isDoc(tab) && tabs.includes(tab)) closed.push(tab.path);
    removeTab(tab);
  }

  function removeTab(tab: Tab) {
    const index = tabs.indexOf(tab);
    // A second Ctrl+W may arrive while the question is still open.
    if (index < 0) return;
    tabs.splice(index, 1);
    recent = recent.filter((p) => p !== tab.path);
    if (activePath !== tab.path) return;
    const next = tabs[Math.min(index, tabs.length - 1)];
    if (next) activate(next.path);
    else activePath = null;
  }

  /** A file or folder got a new path: open tabs follow it. */
  function renamed(from: string, to: string) {
    const map = (path: string) => (within(path, from) ? to + path.slice(from.length) : path);
    editor?.rename(map);
    for (const doc of docs) doc.path = map(doc.path);
    if (activePath) activePath = map(activePath);
    recent = recent.map(map);
    closed.splice(0, closed.length, ...closed.map(map));
  }

  async function remove(path: string, isDir: boolean) {
    const inside = () => docs.filter((d) => within(d.path, path));
    const lost = inside().some(dirty) ? " Le modifiche non salvate andranno perse." : "";
    const what = isDir ? `la cartella ${baseName(path)} e il suo contenuto` : baseName(path);
    if (!(await ask(`Spostare ${what} nel Cestino?${lost}`, { kind: "warning" }))) return;
    try {
      await deletePath(path);
    } catch (e) {
      error = `${baseName(path)}: ${e}`;
      return;
    }
    // An open tab would bring the file back at the next save.
    for (const doc of inside()) removeTab(doc);
    version++;
  }

  async function format(doc: Doc) {
    if (!canFormat(doc.path)) {
      error = `${baseName(doc.path)}: la formattazione non è disponibile per questo tipo di file.`;
      return;
    }
    error = "";
    try {
      await editor?.format();
    } catch (e) {
      // Prettier adds a code frame after the first line.
      const message = String(e instanceof Error ? e.message : e).split("\n")[0];
      error = `${baseName(doc.path)}: ${message}`;
    }
  }

  async function newItem(folder: boolean) {
    await showSidebar("files");
    if (folder) explorer?.newFolder();
    else explorer?.newFile();
  }

  /** Closes one tab after the other, so unsaved files ask one at a time. */
  async function closeAll(keep?: Tab) {
    for (const tab of [...tabs]) if (tab !== keep) await close(tab);
    if (keep && tabs.includes(keep)) activate(keep.path);
  }

  let tabMenu: ContextMenu;

  function showTabMenu(event: MouseEvent, tab: Tab) {
    void tabMenu.show(event, [
      { label: "Chiudi", keys: "Ctrl+W", run: () => void close(tab) },
      { label: "Chiudi le altre", disabled: tabs.length < 2, run: () => void closeAll(tab) },
      { label: "Chiudi tutte", keys: "Ctrl+K Ctrl+W", run: () => void closeAll() },
    ]);
  }

  async function saveAll() {
    for (const doc of docs.filter(dirty)) await save(doc);
  }

  async function reopen() {
    let path: string | undefined;
    while ((path = closed.pop())) {
      if (tabs.some((d) => d.path === path)) continue;
      await openFile(path);
      return;
    }
  }

  /** Index of the tab `step` places away from the active one, wrapping around. */
  const neighbour = (step: number) =>
    (tabs.findIndex((d) => d.path === activePath) + step + tabs.length) % tabs.length;

  function moveTab(step: number) {
    const from = tabs.findIndex((d) => d.path === activePath);
    const to = from + step;
    if (from < 0 || to < 0 || to >= tabs.length) return;
    const [tab] = tabs.splice(from, 1);
    tabs.splice(to, 0, tab);
  }

  /** Ctrl+Tab walks the recently used tabs until Ctrl is released. */
  function cycleTabs(step: number) {
    if (recent.length < 2) return;
    cycle = (cycle + step + recent.length) % recent.length;
    activePath = recent[cycle];
  }

  function keyup(event: KeyboardEvent) {
    if (event.key !== "Control" || !cycle) return;
    cycle = 0;
    if (activePath) activate(activePath);
  }

  const available = $derived({ git: prefs.git, telegram: prefs.telegram });

  // A feature turned off takes its view and its tabs away.
  $effect(() => {
    if (!prefs.git) {
      changes = 0;
      branch = null;
      const graph = tabs.find((t) => t.path === GRAPH);
      if (graph) untrack(() => removeTab(graph));
    }
    if ((sidebar === "git" && !prefs.git) || (sidebar === "telegram" && !prefs.telegram)) {
      sidebar = "files";
    }
  });

  async function showSidebar(view: View, text = "", replacing = false) {
    if ((view === "git" && !prefs.git) || (view === "telegram" && !prefs.telegram)) return;
    sidebar = view;
    sidebarHidden = false;
    await tick();
    if (view === "search") search?.focus(text, replacing);
    else {
      leftPane
        .querySelector<HTMLElement>(view === "files" ? ".row" : ".git textarea")
        ?.focus();
    }
  }

  /** A click on the icon of the open view closes the side bar. */
  function selectView(view: View) {
    if (!sidebarHidden && sidebar === view) sidebarHidden = true;
    else showSidebar(view);
  }

  async function openMatch(path: string, match: SearchMatch) {
    await openFile(path);
    await tick();
    if (activePath === path) editor?.reveal(match.line, match.column, match.length);
  }

  async function setZoom(value: number) {
    zoom = Math.min(3, Math.max(0.5, value));
    await getCurrentWebview().setZoom(zoom);
  }

  async function toggleFullscreen() {
    const window = getCurrentWindow();
    await window.setFullscreen(!(await window.isFullscreen()));
  }

  const withActive = (run: (doc: Doc) => void) => () => active && run(active);
  const withActiveTab = (run: (tab: Tab) => void) => () => activeTab && run(activeTab);

  const shortcuts: Record<string, () => unknown> = {
    "ctrl+s": withActive(save),
    "ctrl+o": pickFile,
    "shift+alt+f": withActive(format),
    "ctrl+w": withActiveTab(close),
    "ctrl+f4": withActiveTab(close),
    "ctrl+shift+t": reopen,
    "ctrl+pageup": () => tabs.length && activate(tabs[neighbour(-1)].path),
    "ctrl+pagedown": () => tabs.length && activate(tabs[neighbour(1)].path),
    "ctrl+shift+pageup": () => moveTab(-1),
    "ctrl+shift+pagedown": () => moveTab(1),
    "ctrl+tab": () => cycleTabs(1),
    "ctrl+shift+tab": () => cycleTabs(-1),
    "ctrl+,": openSettings,
    "ctrl+b": () => (sidebarHidden = !sidebarHidden),
    "ctrl+alt+b": () => (chatHidden = !chatHidden),
    "ctrl+`": toggleTerminal,
    "ctrl+shift+`": newTerminal,
    "ctrl+shift+e": () => showSidebar("files"),
    // The selection becomes the query, as in VS Code.
    "ctrl+shift+f": () => showSidebar("search", active ? editor?.selection() : ""),
    "ctrl+shift+h": () => showSidebar("search", active ? editor?.selection() : "", true),
    "ctrl+shift+g": () => showSidebar("git"),
    "ctrl+0": () => showSidebar(sidebar),
    "ctrl+1": () => editor?.focus(),
    "alt+z": () => active && editor?.toggleWrap(),
    "ctrl+=": () => setZoom(zoom + 0.1),
    "ctrl+shift+=": () => setZoom(zoom + 0.1),
    "ctrl+numpadadd": () => setZoom(zoom + 0.1),
    "ctrl+-": () => setZoom(zoom - 0.1),
    "ctrl+numpadsubtract": () => setZoom(zoom - 0.1),
    "ctrl+numpad0": () => setZoom(1),
    f11: toggleFullscreen,
  };

  /** Second key of the Ctrl+K chords that act on the app. */
  const chords: Record<string, () => unknown> = {
    s: saveAll,
    w: () => closeAll(),
    "ctrl+w": () => closeAll(),
    "ctrl+o": openFolder,
    f: async () => {
      await closeAll();
      if (!tabs.length) setRoot(null);
    },
    p: withActive((doc) => navigator.clipboard.writeText(doc.path)),
  };

  // Runs in the capture phase, so it sees keys before the editor does.
  function keydown(event: KeyboardEvent) {
    const name = chord(event);
    if (!name) return;
    // Only for Markdown: elsewhere Ctrl+Shift+V keeps its meaning (paste in the terminal).
    if (!pending && name === "ctrl+shift+v" && active && isMarkdown(active.path)) {
      event.preventDefault();
      event.stopPropagation();
      active.preview = !active.preview;
      return;
    }
    let run: (() => unknown) | undefined;
    if (pending) {
      // The second key is consumed even when it means nothing.
      pending = false;
      const command = chordCommands[name];
      run = chords[name] ?? (command && editor?.hasFocus() ? () => editor?.run(command) : () => {});
    } else if (name === "ctrl+k") {
      run = () => (pending = true);
    } else {
      run = shortcuts[name];
    }
    if (!run) return;
    event.preventDefault();
    event.stopPropagation();
    run();
  }

  onMount(() => {
    void loadSettings().then(() => {
      chatHidden = !prefs.chatAtStartup;
      // A development build must not replace itself.
      if (prefs.checkUpdates && !import.meta.env.DEV) void checkForUpdate(() => docs.some(dirty));
      return restoreFolder();
    });
    void loadProvider();
    const poll = setInterval(() => void reloadChanged(), 1500);
    const listeners = [
      listen<TelegramStatus>("telegram-status", ({ payload }) => (telegram = payload)),
      listen("telegram-changed", () => void syncFromDisk()),
    ];
    // Read after listening, so no change falls in between.
    void listeners[0].then(async () => (telegram = await telegramStatus()));
    const unlistenDrop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      // A drag that began inside the app carries no paths.
      if (payload.type === "enter") dropping = payload.paths.length > 0;
      else if (payload.type === "leave") dropping = false;
      else if (payload.type === "drop") {
        dropping = false;
        void openDropped(payload.paths);
      }
    });
    const unlisten = getCurrentWindow().onCloseRequested(async (event) => {
      if (
        docs.some(dirty) &&
        !(await ask("Ci sono file non salvati. Uscire comunque?", { kind: "warning" }))
      ) {
        event.preventDefault();
      }
    });
    return () => {
      clearInterval(poll);
      for (const listener of [unlisten, unlistenDrop, ...listeners]) void listener.then((stop) => stop());
    };
  });
</script>

<!-- Changes made outside the app show up when the window regains focus. -->
<svelte:window
  bind:innerWidth={windowWidth}
  onkeydowncapture={keydown}
  onkeyup={keyup}
  onfocus={() => (version++, void reloadChanged())}
  onblur={() => (pending = false)}
/>

<main
  class:no-sidebar={sidebarHidden}
  class:no-chat={chatOff}
  style:grid-template-columns="{ACTIVITY_BAR}px {shownLeft}px minmax(0, 1fr) {shownRight}px"
>
  <ActivityBar
    view={sidebar}
    hidden={sidebarHidden}
    {changes}
    telegram={telegram.state}
    onselect={selectView}
    settings={activePath === SETTINGS}
    onsettings={openSettings}
    {available}
  />

  <aside class="left" bind:this={leftPane}>
    <Resizer
      bind:width={leftWidth}
      edge="right"
      min={LEFT.min}
      max={maxLeft}
      initial={LEFT.initial}
      label="Larghezza del pannello laterale"
    />
    <header>
      <span class="title">{titles[sidebar]}</span>
      <div class="header-actions">
        {#if root && sidebar === "files"}
          <button class="icon-btn" title="Nuovo file" onclick={() => newItem(false)}>
            <Icon name="file-plus" size={15} />
          </button>
          <button class="icon-btn" title="Nuova cartella" onclick={() => newItem(true)}>
            <Icon name="plus" size={15} />
          </button>
        {/if}
        <button class="icon-btn" title="Apri cartella (Ctrl+K Ctrl+O)" onclick={openFolder}>
          <Icon name="folder-plus" size={15} />
        </button>
      </div>
    </header>
    <div class="scroll">
      <div hidden={sidebar !== "telegram"}>
        <TelegramPanel status={telegram} />
      </div>
      {#if !root}
        <div class="empty" hidden={sidebar === "telegram"}>
          <strong>Nessuna cartella aperta</strong>
          <span class="muted">Apri una cartella per esplorare i file, cercare e usare Git.</span>
          <button class="btn primary" onclick={openFolder}>
            <Icon name="folder-plus" size={14} stroke={2} /> Apri cartella
          </button>
        </div>
      {:else}
        {#key root}
          <div hidden={sidebar !== "files"}>
            <div class="root" title={root}>
              <Icon name="chevron" size={12} stroke={2} />
              <span>{baseName(root)}</span>
            </div>
            <Explorer
              bind:this={explorer}
              {root}
              {version}
              active={activePath}
              onopen={openFile}
              onrenamed={renamed}
              ondelete={remove}
              onchanged={() => version++}
              onerror={(message) => (error = message)}
            />
          </div>
          <div hidden={sidebar !== "search"}>
            <SearchPanel
              bind:this={search}
              {root}
              {version}
              unsaved={sidebar === "search" && !sidebarHidden ? unsaved : []}
              onopen={openMatch}
              onreplace={replaceInProject}
            />
          </div>
          {#if prefs.git}
            <div hidden={sidebar !== "git"}>
              <GitPanel
                {root}
                {version}
                oncount={(count) => (changes = count)}
                onbranch={(name) => (branch = name)}
                onchanged={() => void syncFromDisk()}
                onbeforeswitch={confirmSwitch}
                ongraph={openGraph}
              />
            </div>
          {/if}
        {/key}
      {/if}
    </div>
  </aside>

  <section class="center">
    <div class="tabbar">
      <div class="tabs" role="tablist">
        {#each tabs as tab (tab.path)}
          <div
            class="tab"
            class:on={tab.path === activePath}
            class:dirty={dirty(tab)}
            class:exited={isTerm(tab) && tab.exited}
            role="tab"
            aria-selected={tab.path === activePath}
            tabindex="-1"
            onauxclick={(event) => event.button === 1 && close(tab)}
            oncontextmenu={(event) => showTabMenu(event, tab)}
          >
            {#if tab.path === GRAPH}
              <button class="tab-main" title="Grafo dei commit" onclick={() => activate(tab.path)}>
                <Icon name="graph" size={15} />
                <span class="tab-name">Grafo Git</span>
              </button>
            {:else if tab.path === SETTINGS}
              <button class="tab-main" title="Impostazioni (Ctrl+,)" onclick={() => activate(tab.path)}>
                <Icon name="settings" size={15} />
                <span class="tab-name">Impostazioni</span>
              </button>
            {:else if isTerm(tab)}
              <button class="tab-main" title={tab.cwd ?? tab.title} onclick={() => activate(tab.path)}>
                <Icon name="terminal" size={15} />
                <span class="tab-name">{tab.title}</span>
              </button>
            {:else}
              <button class="tab-main" title={tab.path} onclick={() => activate(tab.path)}>
                <FileIcon name={baseName(tab.path)} size={15} />
                <span class="tab-name">{baseName(tab.path)}</span>
              </button>
            {/if}
            <button
              class="tab-close"
              title={isTerm(tab)
                ? "Chiudi il terminale (Ctrl+W)"
                : dirty(tab)
                  ? "Non salvato — chiudi (Ctrl+W)"
                  : "Chiudi (Ctrl+W)"}
              onclick={() => close(tab)}
            >
              <span class="dot"></span>
              <Icon name="close" size={13} stroke={2} />
            </button>
          </div>
        {/each}
        <div class="tabs-fill"></div>
      </div>
      <!-- Layout toggles, always visible, as in the title bar of VS Code. -->
      <div class="layout" role="toolbar" aria-label="Layout">
        <button
          class="icon-btn"
          class:on={!sidebarHidden}
          aria-pressed={!sidebarHidden}
          title={sidebarHidden ? "Mostra la barra laterale (Ctrl+B)" : "Nascondi la barra laterale (Ctrl+B)"}
          onclick={() => (sidebarHidden = !sidebarHidden)}
        >
          <Icon name="sidebar" size={15} />
        </button>
        <button
          class="icon-btn"
          hidden={!prefs.terminal && !terms.length}
          class:on={!!activeTab && isTerm(activeTab)}
          aria-pressed={!!activeTab && isTerm(activeTab)}
          title={terms.length ? "Mostra/nascondi il terminale (Ctrl+`)" : "Apri un terminale (Ctrl+`)"}
          onclick={toggleTerminal}
        >
          <Icon name="terminal" size={15} />
        </button>
        <button
          class="icon-btn"
          hidden={!prefs.ai}
          class:on={!chatHidden}
          aria-pressed={!chatHidden}
          title={chatHidden ? "Mostra l'assistente (Ctrl+Alt+B)" : "Nascondi l'assistente (Ctrl+Alt+B)"}
          onclick={() => (chatHidden = !chatHidden)}
        >
          <Icon name="chat-panel" size={15} />
        </button>
      </div>
    </div>
    {#if tabs.length}
      {#if active}
        <div class="crumbs" title={active.path}>
          {#each crumbs as crumb, i}
            {#if i}<span class="sep"><Icon name="chevron" size={10} stroke={2} /></span>{/if}
            {#if i === crumbs.length - 1}
              <span class="crumb last"><FileIcon name={crumb} size={13} />{crumb}</span>
            {:else}
              <span class="crumb">{crumb}</span>
            {/if}
          {/each}
          {#if isMarkdown(active.path)}
            {@const doc = active}
            <div class="modes" role="group" aria-label="Modalità Markdown">
              <button
                class:on={!doc.preview}
                aria-pressed={!doc.preview}
                title="Testo Markdown (Ctrl+Shift+V)"
                onclick={() => (doc.preview = false)}>Editor</button
              >
              <button
                class:on={doc.preview}
                aria-pressed={!!doc.preview}
                title="Markdown formattato e modificabile (Ctrl+Shift+V)"
                onclick={() => (doc.preview = true)}>Anteprima</button
              >
            </div>
          {/if}
        </div>
      {/if}
    {/if}
    {#if error}
      <div class="error banner">
        <Icon name="alert" size={14} />
        <span>{error}</span>
        <button class="icon-btn" title="Chiudi" onclick={() => (error = "")}><Icon name="close" size={13} /></button>
      </div>
    {/if}
    <div class="body">
      <!-- Terminals stay mounted while hidden, so the shell and its scrollback survive. -->
      {#each terms as term (term.path)}
        <div class="term" hidden={term.path !== activePath}>
          <Terminal bind:this={termViews[term.path]} cwd={term.cwd} onexit={() => (term.exited = true)} />
        </div>
      {/each}
      {#if editorDoc}
        <div class="file" hidden={!active}>
          <Editor bind:this={editor} doc={editorDoc} open={docs.map((d) => d.path)} />
        </div>
      {/if}
      <!-- Mounted while its tab is open, so a form being filled in is not lost. -->
      {#if settingsOpen}
        <div class="file" hidden={activePath !== SETTINGS}>
          <SettingsView onopen={openFile} {telegram} />
        </div>
      {/if}
      {#if activePath === GRAPH}
        {#if root}
          {#key root}
            <GitGraph
              {root}
              {version}
              onbeforeswitch={confirmSwitch}
              onchanged={() => void syncFromDisk()}
            />
          {/key}
        {:else}
          <p class="no-graph muted">Apri una cartella per vedere il grafo dei commit.</p>
        {/if}
      {:else if !activeTab}
        <div class="welcome">
          <div class="intro">
            <h1>Text Editor</h1>
            <div class="start">
              <button class="link" onclick={openFolder}>
                <Icon name="folder-plus" size={15} /> Apri cartella…
              </button>
              <button class="link" onclick={pickFile}>
                <Icon name="file" size={15} /> Apri file…
              </button>
              {#if prefs.git}
                <button class="link" aria-expanded={cloneOpen} onclick={toggleClone}>
                  <Icon name="branch" size={15} /> Clona repository…
                </button>
              {/if}
            </div>
            {#if cloneOpen && prefs.git}
              <form class="clone" onsubmit={cloneRepository}>
                <input
                  bind:this={cloneInput}
                  bind:value={cloneUrl}
                  spellcheck="false"
                  aria-label="Indirizzo del repository"
                  placeholder="https://… oppure git@…"
                  disabled={cloning}
                  onkeydown={(event) => event.key === "Escape" && (cloneOpen = false)}
                />
                <button class="btn primary" disabled={cloning || !cloneUrl.trim()}>
                  {cloning ? "Clonazione in corso…" : "Scegli la cartella e clona"}
                </button>
              </form>
            {/if}
            <h2>Scorciatoie</h2>
            <div class="groups">
              {#each shortcutGroups as [group, entries] (group)}
                <section>
                  <h3>{group}</h3>
                  <dl>
                    {#each entries as [label, keys] (label)}
                      <dt>{label}</dt>
                      <dd>
                        {#each keys.split(" · ") as alternative, i}
                          {#if i}<span class="or">·</span>{/if}
                          {#each alternative.split(" ") as combo}<kbd>{combo}</kbd>{/each}
                        {/each}
                      </dd>
                    {/each}
                  </dl>
                </section>
              {/each}
            </div>
            <p class="note">
              Tastiera italiana: <kbd>Ctrl+/</kbd> è <kbd>Ctrl+ù</kbd>, <kbd>Ctrl+[</kbd> è
              <kbd>Ctrl+'</kbd>, <kbd>Ctrl+]</kbd> è <kbd>Ctrl+ì</kbd>, <kbd>Ctrl+=</kbd> è
              <kbd>Ctrl++</kbd>, <kbd>Ctrl+`</kbd> è <kbd>Ctrl+ò</kbd>.
            </p>
          </div>
        </div>
      {/if}
    </div>
  </section>

  <aside class="right">
    <Resizer
      bind:width={rightWidth}
      edge="left"
      min={RIGHT.min}
      max={maxRight}
      initial={RIGHT.initial}
      label="Larghezza dell'assistente"
    />
    {#if prefs.ai}
      <ChatPanel file={active} {docs} {root} onedit={applyAiEdit} onsettings={openSettings} />
    {/if}
  </aside>

  {#if dropping}
    <div class="drop-hint"><span>Rilascia per aprire</span></div>
  {/if}

  <ContextMenu bind:this={tabMenu} />

  <footer class="status">
    <div class="group">
      {#if branch}
        <button class="item" title="Controllo sorgente (Ctrl+Shift+G)" onclick={() => showSidebar("git")}>
          <Icon name="branch" size={13} />
          {branch}
          {#if changes}<span class="changes">{changes}</span>{/if}
        </button>
      {:else if root}
        <span class="item muted"><Icon name="folder" size={13} /> {baseName(root)}</span>
      {/if}
      {#if pending}
        <span class="item chord"><Icon name="keyboard" size={13} /> Ctrl+K: in attesa del secondo tasto…</span>
      {/if}
    </div>
    <div class="group">
      {#if root}
        <button
          class="item"
          class:live={livePort}
          title={livePort
            ? `Ferma il server su http://127.0.0.1:${livePort}`
            : "Avvia un server con ricarica automatica sulla cartella aperta"}
          onclick={toggleLive}
        >
          <Icon name={livePort ? "stop" : "broadcast"} size={13} />
          {livePort ? `Porta ${livePort}` : "Avvia server"}
        </button>
      {/if}
      {#if active}
        <button
          class="item"
          title={canFormat(active.path)
            ? "Formatta il file (Shift+Alt+F)"
            : "Formattazione non disponibile per questo tipo di file"}
          disabled={!canFormat(active.path)}
          onclick={withActive(format)}
        >
          <Icon name="check" size={13} /> Formatta
        </button>
      {/if}
      <button
        class="item"
        hidden={!prefs.ai}
        class:on={!chatHidden}
        title={chatHidden ? "Mostra l'assistente (Ctrl+Alt+B)" : "Nascondi l'assistente (Ctrl+Alt+B)"}
        onclick={() => (chatHidden = !chatHidden)}
      >
        <Icon name="panel" size={13} /> Assistente
      </button>
    </div>
  </footer>
</main>

<style>
  main {
    display: grid;
    grid-template-rows: minmax(0, 1fr) 26px;
    grid-template-areas:
      "bar left center right"
      "status status status status";
    height: 100vh;
    background: var(--bg-0);
  }
  .no-sidebar .left,
  .no-chat .right {
    display: none;
  }
  main > :global(nav) {
    grid-area: bar;
  }
  .left {
    grid-area: left;
  }
  .center {
    grid-area: center;
  }
  .right {
    grid-area: right;
  }

  aside,
  section {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  aside {
    position: relative;
    background: var(--bg-1);
  }
  /* Flat panels, divided by 1px lines, as in a classic IDE. */
  .left {
    border-right: 1px solid var(--line);
  }
  .right {
    border-left: 1px solid var(--line);
  }
  .center {
    background: var(--bg-2);
  }

  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    height: 38px;
    padding: 0 8px 0 14px;
    flex-shrink: 0;
    user-select: none;
  }
  .header-actions {
    display: flex;
    flex-shrink: 0;
  }
  header .title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .scroll {
    flex: 1;
    overflow: auto;
    user-select: none;
  }
  .root {
    display: flex;
    align-items: center;
    gap: 4px;
    height: 28px;
    padding: 0 10px;
    color: var(--text);
    font-size: 11.5px;
    font-weight: 700;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .root :global(svg) {
    transform: rotate(90deg);
    color: var(--muted);
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    padding: 40px 22px;
    text-align: center;
    line-height: 1.5;
  }
  .empty strong {
    font-weight: 600;
  }
  .empty .btn {
    margin-top: 8px;
  }
  /* Tabs */
  .tabbar {
    display: flex;
    flex-shrink: 0;
    height: 38px;
    background: var(--bg-1);
  }
  .layout {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 8px;
    border-bottom: 1px solid var(--line);
    border-left: 1px solid var(--line);
  }
  .layout .icon-btn {
    color: var(--muted);
  }
  .layout .icon-btn.on {
    color: var(--text);
  }
  .tabs {
    display: flex;
    flex: 1;
    min-width: 0;
    height: 38px;
    overflow-x: auto;
    overflow-y: hidden;
    background: var(--bg-1);
    user-select: none;
  }
  .tabs::-webkit-scrollbar {
    height: 3px;
  }
  .tabs::-webkit-scrollbar-thumb {
    border: none;
  }
  .tabs-fill {
    flex: 1;
    border-bottom: 1px solid var(--line);
  }
  .tab {
    position: relative;
    display: flex;
    align-items: center;
    flex-shrink: 0;
    max-width: 220px;
    padding-right: 6px;
    border-right: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    color: var(--muted);
    white-space: nowrap;
    transition:
      background-color var(--fast),
      color var(--fast);
  }
  .tab:hover {
    background: var(--bg-2);
    color: var(--text-2);
  }
  .tab.on {
    background: var(--bg-2);
    color: var(--text);
    border-bottom-color: transparent;
  }
  .tab.on::before {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: var(--accent);
  }
  .tab-main {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
    height: 100%;
    padding: 0 6px 0 12px;
    border-radius: 0;
  }
  .tab-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tab.dirty .tab-name {
    font-style: italic;
  }
  .tab.exited .tab-name {
    color: var(--faint);
  }
  .tab-close {
    position: relative;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-sm);
    color: var(--muted);
  }
  .tab-close :global(svg) {
    opacity: 0;
  }
  .tab.on .tab-close :global(svg),
  .tab:hover .tab-close :global(svg) {
    opacity: 1;
  }
  .tab-close:hover {
    background: var(--bg-4);
    color: var(--text);
  }
  .dot {
    position: absolute;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--text-2);
    opacity: 0;
  }
  /* A changed file shows a dot, which becomes the close button on hover. */
  .tab.dirty .dot {
    opacity: 1;
  }
  .tab.dirty .tab-close :global(svg) {
    opacity: 0;
  }
  .tab.dirty .tab-close:hover .dot {
    opacity: 0;
  }
  .tab.dirty .tab-close:hover :global(svg) {
    opacity: 1;
  }

  .crumbs {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-shrink: 0;
    height: 26px;
    padding: 0 16px;
    overflow: hidden;
    color: var(--muted);
    font-size: 12px;
    white-space: nowrap;
    user-select: none;
  }
  .modes {
    display: flex;
    flex-shrink: 0;
    margin-left: auto;
    border: 1px solid var(--line-2);
    border-radius: var(--radius);
  }
  .modes button {
    height: 20px;
    padding: 0 10px;
    border-radius: var(--radius-sm);
    font-size: 11.5px;
  }
  .modes button.on {
    background: var(--accent-soft);
    color: var(--text);
  }
  .crumb {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .crumb.last {
    color: var(--text-2);
  }
  .sep {
    display: grid;
    color: var(--faint);
    margin: 0 2px;
  }

  .banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px 6px 14px;
    background: var(--del-bg);
    border-bottom: 1px solid var(--line-2);
  }
  .banner span {
    flex: 1;
  }
  .body {
    flex: 1;
    min-height: 0;
  }
  .term,
  .file {
    height: 100%;
  }
  .no-graph {
    margin: 0;
    padding: 24px;
  }

  /* Welcome screen: a plain start page, left aligned. */
  .welcome {
    height: 100%;
    padding: 6vh 32px 32px;
    overflow: auto;
    background: var(--bg-2);
    user-select: none;
  }
  .intro {
    max-width: 920px;
    margin: 0 auto;
  }
  h1 {
    margin: 0 0 16px;
    color: var(--text);
    font-size: 22px;
    font-weight: 500;
  }
  .start {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 28px;
  }
  h2 {
    margin: 28px 0 4px;
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
  h3 {
    margin: 14px 0 6px;
    color: var(--text);
    font-size: 12px;
    font-weight: 600;
  }
  .link {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    color: var(--accent);
    white-space: nowrap;
  }
  .link:hover {
    color: var(--text);
  }
  .clone {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 10px;
  }
  .clone input {
    flex: 1;
    min-width: 200px;
  }
  .groups {
    columns: 340px;
    column-gap: 40px;
  }
  .groups section {
    break-inside: avoid;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 5px 12px;
    margin: 0;
    font-size: 12px;
  }
  dt {
    color: var(--text-2);
    line-height: 20px;
  }
  dd {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 3px;
    max-width: 210px;
    margin: 0;
  }
  .or {
    color: var(--faint);
  }
  .note {
    margin: 20px 0 0;
    color: var(--muted);
    font-size: 12px;
    line-height: 2.2;
  }

  .drop-hint {
    position: fixed;
    inset: 6px;
    z-index: 40;
    display: grid;
    place-items: center;
    pointer-events: none;
    border: 2px dashed var(--accent);
    border-radius: var(--radius-xl);
    background: var(--accent-softer);
  }
  .drop-hint span {
    padding: 8px 18px;
    border-radius: var(--radius-lg);
    background: var(--bg-3);
    font-size: 14px;
  }

  /* Status bar */
  .status {
    grid-area: status;
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 0 8px;
    background: var(--bg-0);
    border-top: 1px solid var(--line);
    color: var(--muted);
    font-size: 11.5px;
    user-select: none;
    overflow: hidden;
  }
  .group {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
  }
  .item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 20px;
    padding: 0 7px;
    border-radius: var(--radius-sm);
    white-space: nowrap;
  }
  button.item:disabled {
    opacity: 0.45;
    cursor: default;
  }
  button.item:enabled:hover {
    background: var(--bg-3);
    color: var(--text);
  }
  button.item.on {
    color: var(--text-2);
  }
  .changes {
    padding: 0 5px;
    border-radius: 7px;
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 10.5px;
    font-weight: 600;
    line-height: 14px;
  }
  button.item.live {
    color: var(--green);
  }
  .chord {
    color: var(--text);
    background: var(--accent-soft);
  }
</style>
