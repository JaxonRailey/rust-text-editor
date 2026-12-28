<script lang="ts">
  import "@fontsource-variable/fira-code";
  import "../app.css";
  import { flushSync, onMount, tick, untrack } from "svelte";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen } from "@tauri-apps/api/event";
  import { open } from "@tauri-apps/plugin-dialog";
  import Dialog from "$lib/Dialog.svelte";
  import { ask, dialogs } from "$lib/dialogs.svelte";
  import { checkForUpdate } from "$lib/update";
  import CopyButton from "$lib/CopyButton.svelte";
  import ActivityBar, { type View } from "$lib/ActivityBar.svelte";
  import {
    baseName,
    deletePath,
    fileMtimes,
    gitCancel,
    gitClone,
    gitOpenWeb,
    type RemotePage,
    liveStart,
    listDir,
    liveStop,
    openPage,
    projectFile,
    readFile,
    recoveryLoad,
    recoverySave,
    takeLaunchPaths,
    type Draft,
    type Encoding,
    replaceFiles,
    replaceText,
    telegramSetRoot,
    telegramSendFile,
    telegramStatus,
    type TelegramStatus,
    watchFolder,
    within,
    writeFile,
    type Change,
    type Commit,
    type SearchMatch,
    type SearchRequest,
  } from "$lib/api";
  import ChatPanel, { type FileChange } from "$lib/ChatPanel.svelte";
  import { isSecret } from "$lib/chatContext";
  import Editor, { type Doc } from "$lib/Editor.svelte";
  import { applyEdits } from "$lib/chatEdit";
  import { loadProvider, loadSettings, prefs, settingsFile, settingsUi } from "$lib/settings.svelte";
  import SettingsView from "$lib/SettingsView.svelte";
  import FileIcon from "$lib/FileIcon.svelte";
  import { canFormat } from "$lib/format";
  import { isConflict } from "$lib/gitView";
  import { watchErrors } from "$lib/errorLog";
  import QuickOpen from "$lib/QuickOpen.svelte";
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
  import DiffView from "$lib/DiffView.svelte";
  import TelegramPanel from "$lib/TelegramPanel.svelte";
  import TelegramChat from "$lib/TelegramChat.svelte";
  import Resizer from "$lib/Resizer.svelte";
  import Terminal from "$lib/Terminal.svelte";
  import ImageView, { isImageFile } from "$lib/ImageView.svelte";
  import SvgPreview, { isSvg } from "$lib/SvgPreview.svelte";
  import BrowserView from "$lib/BrowserView.svelte";
  import { livePage } from "$lib/address";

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
  /** The changes of a file, not committed yet or of a commit, shown as a tab. */
  interface DiffTab {
    kind: "diff";
    path: string;
    title: string;
    repo: string;
    /** File path in the repository, with "/" separators. */
    rel: string;
    from: string | null;
    code: string;
    /** True: the staged changes (HEAD against the index). */
    staged: boolean;
    /** The commit the changes belong to; null for those not committed yet. */
    commit: { hash: string; parent: string | null } | null;
  }
  /** An image file, shown as a preview. `path` is the file. */
  interface ImageTab {
    kind: "image";
    path: string;
    title: string;
  }
  /** A web page in a frame: the one of the live server, or any address. */
  interface BrowserTab {
    kind: "browser";
    path: string;
    title: string;
    /** The address to load; "" shows an empty page. */
    url: string;
    /** Grows at each load, so the same address can load again. */
    loads: number;
  }
  type Tab = Doc | TermTab | GraphTab | SettingsTab | DiffTab | ImageTab | BrowserTab;
  const isDoc = (tab: Tab): tab is Doc => !("kind" in tab);
  const isDiff = (tab: Tab): tab is DiffTab => "kind" in tab && tab.kind === "diff";
  const isTerm = (tab: Tab): tab is TermTab => "kind" in tab && tab.kind === "terminal";
  const isPic = (tab: Tab): tab is ImageTab => "kind" in tab && tab.kind === "image";
  const isBrowser = (tab: Tab): tab is BrowserTab => "kind" in tab && tab.kind === "browser";
  /** The last open folder, saved between sessions. */
  const FOLDER_KEY = "workspace.folder";
  /** The files open when the app closed, restored with the folder. */
  const TABS_KEY = "workspace.tabs";
  const GRAPH = "git:graph";
  const SETTINGS = "app:settings";
  const BROWSER = "app:browser";

  let root = $state<string | null>(null);
  let tabs = $state<Tab[]>([]);
  const docs = $derived(tabs.filter(isDoc));
  const terms = $derived(tabs.filter(isTerm));
  const diffs = $derived(tabs.filter(isDiff));
  const pics = $derived(tabs.filter(isPic));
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

  // The split view keeps a proportion, not a width: it holds when the editor area changes size.
  const MIN_PANE = 140;
  const HALF = 0.5;
  /** Share of the editor area taken by the left pane, from 0 to 1. */
  let splitRatio = $state<number>(savedWidths.split > 0 && savedWidths.split < 1 ? savedWidths.split : HALF);
  let bodyWidth = $state(0);
  // The same limits as `--divider` in the styles.
  const minPane = $derived(Math.min(MIN_PANE, bodyWidth / 2));
  const maxPane = () => bodyWidth - minPane;
  const splitWidth = $derived(Math.round(Math.max(minPane, Math.min(maxPane(), bodyWidth * splitRatio))));

  $effect(() => {
    localStorage.setItem(WIDTHS_KEY, JSON.stringify({ left: leftWidth, right: rightWidth, split: splitRatio }));
  });
  let branch = $state<string | null>(null);
  /** Page of the remote repository, shown in the status bar. */
  let remote = $state<RemotePage | null>(null);
  /** True after Ctrl+K, while waiting for the second key. */
  let pending = $state(false);
  let editor = $state<Editor>();
  /** The tab shown in the right pane of the split view: a file, a terminal or the browser. */
  let splitPath = $state<string | null>(null);
  let splitEditor = $state<Editor>();
  /** True while the right pane has the focus: the shortcuts act on its tab. */
  let splitFocused = $state(false);
  /** Files, terminals and the browser can stay side by side; the other tabs take the whole width. */
  const canSplit = (tab: Tab | null | undefined) => !!tab && (isDoc(tab) || isTerm(tab) || isBrowser(tab));
  const splitDoc = $derived(docs.find((d) => d.path === splitPath) ?? null);
  const focusedTab = () => (splitFocused && splitOn ? splitTab : activeTab);
  const focusedDoc = () => (splitFocused && splitOn && splitDoc ? splitDoc : active);
  const focusedEditor = () => (splitFocused && splitOn && splitDoc ? splitEditor : editor);
  /** A terminal or the browser in the right pane. It exists once, so it cannot be on the left too. */
  const onRight = (path: string) => splitOn && path === splitPath && !splitDoc;

  function openSplit(path: string) {
    if (canSplit(tabs.find((t) => t.path === path))) splitPath = path;
  }

  function closeSplit() {
    splitPath = null;
    splitFocused = false;
  }

  /** Puts a tab in the right pane. */
  function placeRight(tab: Tab) {
    if (onRight(tab.path)) return;
    if (!canSplit(activeTab) || (!isDoc(tab) && tab.path === activePath)) {
      // The left pane takes the tab of the right one, or the last one used.
      const other =
        (splitPath !== tab.path && splitPath) ||
        recent.find((p) => p !== tab.path && canSplit(tabs.find((t) => t.path === p)));
      if (other) {
        splitPath = tab.path;
        activate(other);
      } else {
        // Nothing to put beside it: a file is shown twice, a terminal gets a new one.
        activate(tab.path);
        if (isTerm(tab)) splitTerminal();
        else if (isDoc(tab)) openSplit(tab.path);
        return;
      }
    } else openSplit(tab.path);
    focusRight();
  }

  /** Puts a tab in the left pane; one that was on the right changes place with the one there. */
  function placeLeft(tab: Tab) {
    const before = activeTab;
    if (onRight(tab.path)) splitPath = before?.path ?? null;
    // With no split yet, the tab in front goes to the right.
    else if (!splitPath && before && before.path !== tab.path) openSplit(before.path);
    activate(tab.path);
  }

  /** Opens a new terminal in the right pane. */
  function splitTerminal() {
    const path = addTerminal();
    if (path) splitPath = path;
  }

  /** A file is shown twice, a terminal gets a new one beside it, the browser goes to the right. */
  function toggleSplit() {
    if (splitOn) closeSplit();
    else if (activeTab && isTerm(activeTab)) splitTerminal();
    else if (activeTab && isBrowser(activeTab)) placeRight(activeTab);
    else if (active) openSplit(active.path);
  }

  function focusTab(path: string, right: boolean) {
    splitFocused = right;
    void tick().then(() => {
      if (docs.some((d) => d.path === path)) (right ? splitEditor : editor)?.focus();
      else if (terms.some((t) => t.path === path)) termViews[path]?.focus();
      else bodyEl.querySelector<HTMLElement>(".browser input")?.focus();
    });
  }

  function focusLeft() {
    if (activeTab && canSplit(activeTab)) focusTab(activeTab.path, false);
  }

  function focusRight() {
    if (splitOn && splitPath) focusTab(splitPath, true);
  }

  /**
   * A tab being dragged. `to` is the gap where it would land (0..tabs.length). Over the
   * editor, `zone` tells which side would take the file, to split the view.
   */
  interface TabDrag {
    from: number;
    to: number;
    /** Pointer position, and where on the tab it was grabbed. */
    x: number;
    y: number;
    grabX: number;
    grabY: number;
    width: number;
    /** Position of every tab when the drag began, relative to the scrolled strip. */
    rects: { left: number; width: number }[];
    zone: "left" | "right" | null;
  }
  let tabDrag = $state<TabDrag | null>(null);
  let tabPress: { index: number; x: number; y: number } | null = null;
  let tabsEl: HTMLDivElement;
  let bodyEl: HTMLDivElement;
  /** A see-through copy of the tab, following the pointer. */
  let ghostEl: HTMLElement | null = null;
  /** Beyond this distance from the strip (px) a tab can leave it, to split the view. */
  const LEAVE_STRIP = 48;

  function makeGhost(tabEl: HTMLElement, rect: DOMRect) {
    const el = tabEl.cloneNode(true) as HTMLElement;
    el.removeAttribute("role");
    el.classList.remove("dragging", "on");
    Object.assign(el.style, {
      position: "fixed",
      left: `${rect.left}px`,
      top: `${rect.top}px`,
      width: `${rect.width}px`,
      height: `${rect.height}px`,
      margin: "0",
      transform: "none",
      transition: "none",
      zIndex: "60",
      opacity: "0.65",
      background: "var(--bg-3, var(--bg-2))",
      border: "1px solid var(--line-2)",
      boxShadow: "0 4px 14px rgba(0, 0, 0, 0.4)",
      pointerEvents: "none",
    });
    document.body.appendChild(el);
    ghostEl = el;
  }

  function dropGhost() {
    ghostEl?.remove();
    ghostEl = null;
  }

  function tabDown(event: PointerEvent, index: number) {
    if (event.button !== 0 || (event.target as HTMLElement).closest(".tab-close")) return;
    tabPress = { index, x: event.clientX, y: event.clientY };
  }

  /** The gap nearest to a position of the strip, as it was when the drag began. */
  function gapAt(drag: TabDrag, x: number) {
    const i = drag.rects.findIndex((r) => x < r.left + r.width / 2);
    return i < 0 ? drag.rects.length : i;
  }

  /** How far a tab slides to leave room for the dragged one. */
  function tabShift(i: number) {
    if (!tabDrag || i === tabDrag.from) return undefined;
    const { from, to, width } = tabDrag;
    if (i > from && i < to) return `translateX(${-width}px)`;
    if (i < from && i >= to) return `translateX(${width}px)`;
    return undefined;
  }

  const inside = (box: DOMRect, x: number, y: number, margin = 0) =>
    x >= box.left - margin && x <= box.right + margin && y >= box.top - margin && y <= box.bottom + margin;

  function tabMove(event: PointerEvent) {
    if (!tabPress) return;
    const box = tabsEl.getBoundingClientRect();
    if (!tabDrag) {
      if (Math.hypot(event.clientX - tabPress.x, event.clientY - tabPress.y) < 5) return;
      const els = [...tabsEl.querySelectorAll<HTMLElement>(".tab")];
      const mine = els[tabPress.index].getBoundingClientRect();
      tabDrag = {
        from: tabPress.index,
        to: tabPress.index,
        x: event.clientX,
        y: event.clientY,
        grabX: tabPress.x - mine.left,
        grabY: tabPress.y - mine.top,
        width: mine.width,
        rects: els.map((el) => {
          const r = el.getBoundingClientRect();
          return { left: r.left - box.left + tabsEl.scrollLeft, width: r.width };
        }),
        zone: null,
      };
      makeGhost(els[tabPress.index], mine);
    }
    tabDrag.x = event.clientX;
    tabDrag.y = event.clientY;
    // Near the ends the strip scrolls, to reach tabs that are out of view.
    if (event.clientX < box.left + 24) tabsEl.scrollLeft -= 12;
    else if (event.clientX > box.right - 24) tabsEl.scrollLeft += 12;
    const body = bodyEl.getBoundingClientRect();
    const free = canSplit(tabs[tabDrag.from]) && !inside(box, event.clientX, event.clientY, LEAVE_STRIP);
    if (ghostEl) {
      const slot = tabDrag.rects[tabDrag.from];
      if (free) {
        ghostEl.style.left = `${event.clientX - tabDrag.grabX}px`;
        ghostEl.style.top = `${event.clientY - tabDrag.grabY}px`;
      } else {
        // On the rail: it only slides along the strip.
        const left = event.clientX - tabDrag.grabX;
        ghostEl.style.left = `${Math.min(Math.max(left, box.left), Math.max(box.left, box.right - slot.width))}px`;
        ghostEl.style.top = `${box.top}px`;
      }
    }
    if (!free) {
      tabDrag.zone = null;
      tabDrag.to = gapAt(tabDrag, event.clientX - box.left + tabsEl.scrollLeft);
    } else if (inside(body, event.clientX, event.clientY)) {
      tabDrag.zone = event.clientX < body.left + splitWidth ? "left" : "right";
      tabDrag.to = tabDrag.from;
    } else {
      tabDrag.zone = null;
      tabDrag.to = tabDrag.from;
    }
  }

  function tabCancel() {
    dropGhost();
    tabPress = null;
    tabDrag = null;
  }

  /** Over the strip the wheel moves the tabs sideways, to reach those out of view. */
  function tabWheel(event: WheelEvent) {
    // Ctrl is for the zoom; a sideways gesture already scrolls the strip by itself.
    if (event.ctrlKey || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) return;
    if (tabsEl.scrollWidth <= tabsEl.clientWidth) return;
    event.preventDefault();
    // Some mice count in lines, not in pixels.
    tabsEl.scrollLeft += event.deltaMode === WheelEvent.DOM_DELTA_LINE ? event.deltaY * 33 : event.deltaY;
  }

  /** A tab dropped on a side of the editor goes to that pane. */
  function dropOnEditor(tab: Tab, zone: "left" | "right") {
    if (!canSplit(tab)) return;
    if (zone === "right") placeRight(tab);
    else placeLeft(tab);
  }

  function tabUp() {
    const drag = tabDrag;
    const tab = drag ? tabs[drag.from] : undefined;
    tabCancel();
    if (!drag || !tab) return;
    // The release must not also count as a click on a tab.
    const swallow = (event: Event) => event.stopPropagation();
    window.addEventListener("click", swallow, { capture: true, once: true });
    setTimeout(() => window.removeEventListener("click", swallow, { capture: true }));
    if (drag.zone) return dropOnEditor(tab, drag.zone);
    const to = drag.to > drag.from ? drag.to - 1 : drag.to;
    if (to === drag.from) return;
    tabs.splice(drag.from, 1);
    tabs.splice(to, 0, tab);
  }
  let leftPane: HTMLElement;
  let zoom = 1;
  const closed: string[] = [];
  // Most recently used tabs first, for Ctrl+Tab.
  let recent: string[] = [];
  let cycle = 0;

  const activeTab = $derived(tabs.find((t) => t.path === activePath) ?? null);
  /** The active file; null when no tab, a terminal or the graph is active. */
  const active = $derived(activeTab && isDoc(activeTab) ? activeTab : null);
  const splitTab = $derived(tabs.find((t) => t.path === splitPath) ?? null);
  /** Both panes are visible. A tab that takes the whole width hides the right one for a while. */
  const splitOn = $derived(
    !!splitTab && canSplit(activeTab) && (isDoc(splitTab) || splitTab.path !== activePath),
  );
  /** The file in view: the one on the left, or the one beside a terminal or the browser. */
  const shownDoc = $derived(active ?? (splitOn ? splitDoc : null));
  /** The SVG shown live beside the editor; not in the split view, where the room is short. */
  const svgDoc = $derived(active && isSvg(active.path) && !active.svgHidden && !splitOn ? active : null);
  const dirty = (tab: Tab) => isDoc(tab) && tab.content !== tab.saved;
  const graphOpen = $derived(tabs.some((t) => t.path === GRAPH));
  const settingsOpen = $derived(tabs.some((t) => t.path === SETTINGS));
  const browserTab = $derived(tabs.find(isBrowser) ?? null);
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

  // One request after the other, or an old folder could stay watched. A folder that cannot be
  // watched is read again when the window comes back in front.
  let watching = Promise.resolve();
  $effect(() => {
    const folder = root;
    watching = watching.then(() => watchFolder(folder).catch(() => {}));
  });

  const paired = $derived(prefs.telegram && telegram.state === "connected");

  /** Sends a file of the explorer to the phone: the saved version, not the tab. */
  async function shareFile(path: string) {
    const tab = docs.find((d) => d.path === path);
    const unsaved = "Il file ha modifiche non salvate: parte la versione su disco. Inviare?";
    if (tab && dirty(tab) && !(await ask(unsaved, { kind: "warning" }))) return;
    error = "";
    showSidebar("telegram");
    try {
      await telegramSendFile(path);
    } catch (e) {
      error = String(e);
    }
  }

  /** Telegram changed files: refresh the panels and the open tabs without unsaved work. */
  async function syncFromDisk() {
    version++;
    const open = [...docs];
    // The dates first: only the files that changed are read.
    const times = await fileMtimes(open.map((d) => d.path)).catch(() => open.map(() => null));
    for (const [i, doc] of open.entries()) {
      if (times[i] === doc.mtime) continue;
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

  function showDiskText(doc: Doc, file: { content: string; mtime: number; encoding: Encoding }) {
    doc.encoding = file.encoding;
    doc.eol = file.content.includes("\r\n") ? "\r\n" : "\n";
    doc.content = doc.saved = file.content.replace(/\r\n?/g, "\n");
    doc.mtime = file.mtime;
    editor?.reload(doc);
    splitEditor?.reload(doc);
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

  /** The chat panel sends the user to the providers. */
  function openProviders() {
    settingsUi.tab = "providers";
    openSettings();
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
      // The user reads the change before it reaches the disk.
      doc.review = true;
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
  /** Folder that receives the clone in progress. */
  let cloneParent = "";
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
    cloneParent = parent;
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

  /** The page to show first: the HTML file in front, or the index of the folder. */
  const frontPage = () => (active && /\.html?$/i.test(active.path) ? active.path : null);

  /** Starts the server, or stops it when it runs. With `browser` the default browser opens too. */
  async function switchLive(page: string | null, browser: boolean) {
    if (liveBusy || !root) return;
    liveBusy = true;
    error = "";
    try {
      if (livePort) {
        await liveStop();
        livePort = null;
      } else {
        const folder = root;
        const port = await liveStart(folder, page, browser);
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

  const toggleLive = () => switchLive(frontPage(), true);

  /** Opens the browser tab on the page of the project, or shows the one already open. */
  async function openBrowser() {
    const page = frontPage();
    const fresh = !browserTab;
    if (fresh) tabs.push({ kind: "browser", path: BROWSER, title: "Browser", url: "", loads: 0 });
    activate(BROWSER);
    if (fresh) await showProject(page);
  }

  function browse(url: string) {
    if (!browserTab) return;
    browserTab.url = url;
    browserTab.loads++;
  }

  /** Shows a page of the open folder in the browser tab, starting the server if needed. */
  async function showProject(page: string | null = null) {
    const folder = root;
    if (!folder) return;
    if (!livePort) await switchLive(page, false);
    if (livePort && root === folder) browse(livePage(livePort, folder, page));
  }

  function setRoot(folder: string | null) {
    // The panels of the open folder stay as they are, and only read it again.
    if (folder && root && samePath(folder, root)) {
      quickOpen = false;
      version++;
      return;
    }
    if (livePort && folder !== root) {
      // The next folder may get the same port: the tab would show a page of the old one.
      if (browserTab?.url.startsWith(livePage(livePort, "", null))) removeTab(browserTab);
      livePort = null;
      void liveStop();
    }
    root = folder;
    // The box lists the files of the folder before.
    quickOpen = false;
    if (folder) localStorage.setItem(FOLDER_KEY, folder);
    else localStorage.removeItem(FOLDER_KEY);
    changes = 0;
    branch = null;
    remote = null;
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

  let tabsRestored = false;

  // The open files are saved at each change, once the old ones are back.
  $effect(() => {
    const files = tabs.filter((t) => isDoc(t) || isPic(t)).map((t) => t.path);
    const saved = {
      root,
      files,
      active: activePath && files.includes(activePath) ? activePath : null,
      // Terminals and the browser do not come back.
      split: splitPath && files.includes(splitPath) ? splitPath : null,
    };
    if (tabsRestored) localStorage.setItem(TABS_KEY, JSON.stringify(saved));
  });

  /** Reopens the files of the last session, if its folder is the one now open. */
  async function restoreTabs() {
    try {
      const raw = localStorage.getItem(TABS_KEY);
      // Text opened in the meantime stays alone.
      if (!raw || !prefs.restoreFolder || tabs.length) return;
      const saved = JSON.parse(raw) as {
        root: string | null;
        files: string[];
        active: string | null;
        split: string | null;
      };
      if ((saved.root ?? null) !== root) return;
      for (const path of saved.files) await openFile(path, false);
      if (saved.split) openSplit(saved.split);
      const last = saved.active ?? saved.files.at(-1);
      if (last && tabs.some((t) => t.path === last)) activate(last);
      // A file moved or deleted since then is skipped without a message.
      error = "";
    } catch {
      // A damaged save is ignored: the app starts empty.
    } finally {
      tabsRestored = true;
    }
  }

  async function pickFile() {
    const picked = await open({ title: "Apri file" });
    if (picked) await openFile(picked);
  }

  async function openFile(path: string, focus = true) {
    error = "";
    if (isImageFile(path)) {
      if (!tabs.some((t) => t.path === path)) {
        tabs.push({ kind: "image", path, title: baseName(path) });
      }
      activate(path, focus);
      return;
    }
    if (!tabs.some((d) => d.path === path)) {
      try {
        const { content, mtime, encoding } = await readFile(path);
        const eol = content.includes("\r\n") ? "\r\n" : "\n";
        const text = content.replace(/\r\n?/g, "\n");
        // A second click may have opened the file while this one was reading.
        if (!tabs.some((d) => d.path === path)) {
          tabs.push({ path, content: text, saved: text, eol, mtime, encoding });
        }
      } catch (e) {
        error = `${baseName(path)}: ${e}`;
        return;
      }
    }
    activate(path, focus);
  }

  function activate(path: string, focus = true) {
    recent = [path, ...recent.filter((p) => p !== path)];
    // Already in view on the right: it stays there.
    if (onRight(path)) {
      if (focus) focusRight();
      return;
    }
    activePath = path;
    splitFocused = false;
    if (terms.some((t) => t.path === path)) void tick().then(() => termViews[path]?.focus());
    else if (focus && docs.some((d) => d.path === path)) void tick().then(() => editor?.focus());
  }

  function openGraph() {
    if (!prefs.git) return;
    if (!tabs.some((t) => t.path === GRAPH)) {
      tabs.push({ kind: "graph", path: GRAPH, title: "Grafo Git" });
    }
    activate(GRAPH);
  }

  /** Unsaved text survives a branch change or a merge, but no longer matches the files. */
  async function confirmSwitch(action = "Fare lo switch") {
    return (
      !docs.some(dirty) ||
      (await ask(`Ci sono file non salvati. ${action} lasciandoli aperti?`, { kind: "warning" }))
    );
  }

  /** Opens the changes of a file in a tab, or shows the one already open. */
  async function openDiff(repo: string, change: Change, staged: boolean) {
    // A conflict is solved in the file. Without the file there is only the diff.
    if (isConflict(change.code)) {
      const file = `${repo}/${change.path}`.replaceAll("/", "\\");
      const [time] = await fileMtimes([file]).catch(() => [null]);
      if (time !== null) return openFile(openDoc(file)?.path ?? file);
    }
    const path = `diff:${repo}|${staged ? "s" : "u"}|${change.path}`;
    if (!tabs.some((t) => t.path === path)) {
      tabs.push({
        kind: "diff",
        path,
        title: `${baseName(change.path)} (${staged ? "stage" : "diff"})`,
        repo,
        rel: change.path,
        from: change.orig_path,
        code: change.code,
        staged,
        commit: null,
      });
    }
    activate(path);
  }

  /** Opens what a commit changed in a file, or shows the tab already open. */
  function openCommitDiff(repo: string, commit: Commit, change: Change) {
    const path = `diff:${repo}|${commit.hash}|${change.path}`;
    if (!tabs.some((t) => t.path === path)) {
      tabs.push({
        kind: "diff",
        path,
        title: `${baseName(change.path)} (${commit.hash.slice(0, 7)})`,
        repo,
        rel: change.path,
        from: change.orig_path,
        code: change.code,
        staged: false,
        commit: { hash: commit.hash, parent: commit.parents[0] ?? null },
      });
    }
    activate(path);
  }

  function diffTitle(tab: DiffTab) {
    if (tab.commit) return `${tab.rel} — modifiche del commit ${tab.commit.hash.slice(0, 7)}`;
    return tab.staged
      ? `${tab.rel} — modifiche in stage (HEAD e indice)`
      : `${tab.rel} — modifiche non in stage (indice e albero di lavoro)`;
  }

  /** The open tab of a file of the repository. */
  const repoDoc = (repo: string, rel: string) => docs.find((d) => samePath(d.path, `${repo}/${rel}`));

  /** The unsaved text of a file open in the editor, which the diff compares. */
  function liveText(repo: string, rel: string) {
    return repoDoc(repo, rel)?.content ?? null;
  }

  /** Adds the tab of a new terminal and returns its key. */
  function addTerminal() {
    if (!prefs.terminal) return null;
    termCount++;
    const path = `terminal:${termCount}`;
    tabs.push({
      kind: "terminal",
      path,
      title: termCount > 1 ? `Terminale ${termCount}` : "Terminale",
      cwd: root,
      exited: false,
    });
    return path;
  }

  function newTerminal() {
    const path = addTerminal();
    if (path) activate(path);
  }

  /**
   * Opens a terminal, or shows the last one used.
   * When a terminal is already in front, goes back to the previous tab.
   */
  function toggleTerminal() {
    const front = focusedTab();
    const leftTerm = !!activeTab && isTerm(activeTab);
    // From a terminal beside another tab, back to that tab.
    if (front && isTerm(front) && !leftTerm) return focusLeft();
    if (front && isTerm(front)) {
      const back = recent.find((p) => p !== activePath && !onRight(p) && !terms.some((t) => t.path === p));
      // With no file open, the welcome screen comes back; the terminal keeps running.
      if (back) activate(back);
      else activePath = null;
      return;
    }
    const last = recent.find((p) => terms.some((t) => t.path === p)) ?? terms.at(-1)?.path;
    if (last) activate(last);
    else newTerminal();
  }

  // One write at a time for each file: two together would report a false change.
  const saving = new WeakMap<Doc, Promise<void>>();

  /** `auto` is the automatic save: it never asks, and never brings a file back. */
  function save(doc: Doc, auto = false) {
    const next = (saving.get(doc) ?? Promise.resolve()).then(() => write(doc, auto));
    saving.set(doc, next.catch(() => {}));
    return next;
  }

  async function write(doc: Doc, auto: boolean, force = false): Promise<void> {
    if (auto) {
      const [time] = await fileMtimes([doc.path]);
      // Saved, closed or deleted in the meantime.
      if (time === null || !tabs.includes(doc) || !dirty(doc) || doc.review) return;
    }
    const text = doc.content;
    const name = baseName(doc.path);
    try {
      doc.mtime = await writeFile(
        doc.path,
        text.replaceAll("\n", doc.eol),
        force ? null : doc.mtime,
        doc.encoding,
      );
      doc.saved = text;
      // The assistant may have changed the file again during the write: that part still waits.
      if (!auto && doc.content === text) doc.review = false;
      if (!auto) error = "";
      version++;
      if (doc.path === settingsFile.path) await loadSettings();
    } catch (e) {
      if (e === "CHANGED") {
        if (auto) error = `${name}: cambiato sul disco, non salvato in automatico.`;
        else if (
          await ask("Il file è cambiato sul disco. Sovrascriverlo?", {
            title: "File modificato",
            kind: "warning",
            okLabel: "Sovrascrivi",
            danger: true,
          })
        ) {
          await write(doc, false, true);
        }
      } else if (e === "UNENCODABLE") {
        if (auto) error = `${name}: ha caratteri fuori da Windows-1252. Salva con Ctrl+S.`;
        else if (
          await ask(`${name} è in Windows-1252, che non ha tutti i caratteri scritti. Salvarlo in UTF-8?`, {
            title: "Codifica del file",
            kind: "warning",
            okLabel: "Salva in UTF-8",
          })
        ) {
          doc.encoding = "utf-8";
          await write(doc, false, force);
        }
      } else {
        error = `Salvataggio fallito: ${e}`;
      }
    }
  }

  /** The preferences are not saved halfway: a broken JSON turns the features off. */
  const samePath = (a: string, b: string) =>
    a.replaceAll("/", "\\").toLowerCase() === b.replaceAll("/", "\\").toLowerCase();

  // A change of the assistant that was undone or replaced needs no reading any more.
  $effect(() => {
    for (const doc of docs) if (doc.review && !dirty(doc)) doc.review = false;
  });

  // Automatic save, one second after the last change. Files changed by the assistant wait
  // for the user to save them.
  $effect(() => {
    if (!prefs.autoSave) return;
    const waiting = docs.filter((d) => dirty(d) && !d.review && !samePath(d.path, settingsFile.path));
    if (!waiting.length) return;
    const timer = setTimeout(() => untrack(() => waiting.forEach((d) => void save(d, true))), 1000);
    return () => clearTimeout(timer);
  });

  /** Drafts are written only after the old ones are back, or they would be lost. */
  let draftsReady = $state(false);
  let draftQueue = Promise.resolve(true);

  const currentDrafts = (): Draft[] =>
    docs
      .filter(dirty)
      .map(({ path, content, eol, mtime, encoding, review }) => ({ path, content, eol, mtime, encoding, review: !!review }));

  /** False when they could not be written. */
  function storeDrafts(drafts: Draft[]) {
    draftQueue = draftQueue.then(() =>
      recoverySave(drafts).then(
        () => true,
        (e) => {
          error = `Bozze non salvate: ${e}`;
          return false;
        },
      ),
    );
    return draftQueue;
  }

  $effect(() => {
    if (!draftsReady) return;
    const drafts = currentDrafts();
    const timer = setTimeout(() => void storeDrafts(drafts), 1000);
    return () => clearTimeout(timer);
  });

  /** Brings back the unsaved text of the last time, whatever folder is open. */
  async function restoreDrafts() {
    // The tab in front stays the one of the last session.
    const front = activePath;
    try {
      for (const draft of await recoveryLoad()) {
        await openFile(draft.path, false);
        // A file that is gone still gets its tab: saving creates it again.
        if (!openDoc(draft.path)) tabs.push({ ...draft, content: "", saved: "" });
        const doc = openDoc(draft.path)!;
        const disk = doc.content;
        doc.content = draft.content;
        // The old date stays with the old text, so a change on disk is noticed.
        if (draft.content !== disk) {
          doc.mtime = draft.mtime;
          doc.eol = draft.eol;
          doc.encoding = draft.encoding;
          doc.review = draft.review;
        }
        editor?.reload(doc);
        splitEditor?.reload(doc);
        activate(doc.path, false);
      }
      if (front) activate(front, false);
      error = "";
      draftsReady = true;
    } catch (e) {
      error = String(e);
      // A damaged file is set aside: a second reading finds nothing, and writing is safe.
      draftsReady = await recoveryLoad().then(
        (left) => !left.length,
        () => false,
      );
    }
  }

  /** True once the last session is back: what comes from outside opens after it. */
  let started = false;

  async function openLaunched() {
    const paths = await takeLaunchPaths();
    if (!paths.length) return;
    const before = error;
    // A file already open keeps its tab, however its path is written.
    await openDropped(paths.map((path) => openDoc(path)?.path ?? path));
    error = [before, error].filter(Boolean).join("\n");
  }

  async function restoreSession() {
    await restoreFolder();
    await restoreTabs();
    await restoreDrafts();
    started = true;
    await openLaunched();
  }

  /** Closes a tab. Closing a terminal ends its shell. */
  async function close(tab: Tab) {
    if (
      dirty(tab) &&
      !(await ask(`Chiudere ${baseName(tab.path)} senza salvare?`, {
          title: "Modifiche non salvate",
          kind: "warning",
          okLabel: "Chiudi",
          danger: true,
        }))
    ) {
      return;
    }
    if (isDoc(tab) && tabs.includes(tab)) closed.push(tab.path);
    const wasRight = splitOn && splitFocused && tab.path === splitPath;
    removeTab(tab);
    if (wasRight) focusLeft();
  }

  function removeTab(tab: Tab) {
    const index = tabs.indexOf(tab);
    // A second Ctrl+W may arrive while the question is still open.
    if (index < 0) return;
    tabs.splice(index, 1);
    if (tab.path === splitPath) closeSplit();
    recent = recent.filter((p) => p !== tab.path);
    if (activePath !== tab.path) return;
    // The terminal or the browser on the right stays there while another tab can take the left.
    const free = tabs.filter((t) => t.path !== splitPath || isDoc(t));
    const next = free.find((t) => tabs.indexOf(t) >= index) ?? free.at(-1) ?? tabs[0];
    if (next && next.path === splitPath && !isDoc(next)) closeSplit();
    if (next) activate(next.path);
    else activePath = null;
  }

  /** Tabs left open on files that are gone, whose paths a rename or a move is about to take. */
  const replacedTabs = (from: string, to: string) =>
    tabs.filter(
      (t) =>
        (isDoc(t) || isPic(t)) &&
        !within(t.path, from) &&
        tabs.some((o) => within(o.path, from) && samePath(to + o.path.slice(from.length), t.path)),
    );

  /** Why a file or folder cannot get a new path, or null when it can. */
  function renameProblem(from: string, to: string) {
    const lost = replacedTabs(from, to).find(dirty);
    return lost ? `${baseName(lost.path)} è aperto con modifiche non salvate: salvalo o chiudi la scheda.` : null;
  }

  /** A file or folder got a new path: open tabs follow it. */
  function renamed(from: string, to: string) {
    const gone = replacedTabs(from, to);
    if (gone.length) {
      for (const tab of gone) removeTab(tab);
      // The editors must leave the old file before another one takes its path.
      flushSync();
    }
    const map = (path: string) => (within(path, from) ? to + path.slice(from.length) : path);
    editor?.rename(map);
    splitEditor?.rename(map);
    if (splitPath) splitPath = map(splitPath);
    for (const doc of docs) doc.path = map(doc.path);
    for (const pic of pics) pic.path = map(pic.path);
    if (activePath) activePath = map(activePath);
    recent = recent.map(map);
    closed.splice(0, closed.length, ...closed.map(map));
  }

  async function remove(path: string, isDir: boolean) {
    const inside = () => docs.filter((d) => within(d.path, path));
    const lost = inside().some(dirty) ? " Le modifiche non salvate andranno perse." : "";
    const what = isDir ? `la cartella ${baseName(path)} e il suo contenuto` : baseName(path);
    if (!(await ask(`Spostare ${what} nel Cestino?${lost}`, {
        title: "Elimina",
        kind: "warning",
        okLabel: "Sposta nel Cestino",
        danger: true,
      }))) return;
    try {
      await deletePath(path);
    } catch (e) {
      error = `${baseName(path)}: ${e}`;
      return;
    }
    // An open tab would bring the file back at the next save.
    for (const doc of inside()) removeTab(doc);
    for (const pic of pics.filter((p) => within(p.path, path))) removeTab(pic);
    version++;
  }

  async function format(doc: Doc) {
    if (!canFormat(doc.path)) {
      error = `${baseName(doc.path)}: la formattazione non è disponibile per questo tipo di file.`;
      return;
    }
    error = "";
    try {
      const note = await (splitFocused && splitDoc?.path === doc.path ? splitEditor : editor)?.format();
      if (note) error = note;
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

  function errorMenu(event: MouseEvent) {
    const box = (event.target as Element | null)?.closest?.<HTMLElement>(".error, [data-error]");
    if (!box) return;
    const selection = getSelection();
    const picked = selection && box.contains(selection.anchorNode) ? selection.toString() : "";
    const text = picked || box.innerText.trim();
    const all = box.id === "dialog-text" ? "Copia il testo" : "Copia l'errore";
    void tabMenu.show(event, [
      { label: picked ? "Copia la selezione" : all, run: () => void navigator.clipboard.writeText(text) },
    ]);
  }

  function showTabMenu(event: MouseEvent, tab: Tab) {
    // The browser alone has nothing to stay beside.
    const pair = !isBrowser(tab) || tabs.some((t) => t.path !== tab.path && canSplit(t));
    void tabMenu.show(event, [
      { label: "Chiudi", keys: "Ctrl+W", run: () => void close(tab) },
      ...(canSplit(tab) && pair
        ? [
            splitOn && splitPath === tab.path
              ? { label: "Chiudi la divisione", keys: "Ctrl+\\", run: closeSplit }
              : { label: "Dividi a destra", run: () => placeRight(tab) },
          ]
        : []),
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
  const neighbour = (step: number) => {
    let i = tabs.findIndex((d) => d.path === activePath);
    // A tab that is only on the right is skipped, or the walk would stop there.
    do i = (i + step + tabs.length) % tabs.length;
    while (onRight(tabs[i].path));
    return i;
  };

  function moveTab(step: number) {
    const from = tabs.findIndex((d) => d.path === activePath);
    const to = from + step;
    if (from < 0 || to < 0 || to >= tabs.length) return;
    const [tab] = tabs.splice(from, 1);
    tabs.splice(to, 0, tab);
  }

  /** Ctrl+Tab walks the recently used tabs until Ctrl is released. */
  function cycleTabs(step: number) {
    const left = recent.filter((p) => !onRight(p));
    if (left.length < 2) return;
    cycle = (cycle + step + left.length) % left.length;
    activePath = left[cycle];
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
      remote = null;
      const graph = tabs.find((t) => t.path === GRAPH);
      if (graph) untrack(() => removeTab(graph));
      for (const tab of diffs) untrack(() => removeTab(tab));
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

  /** "Open by name", over the editor. */
  let quickOpen = $state(false);
  const recentFiles = $derived.by(() => {
    const folder = root;
    if (!folder) return [];
    // The file in front is the last one the user wants to go to.
    const files = recent.filter((p) => p !== activePath && within(p, folder));
    return files.map((p) => p.slice(folder.length).replace(/^[\\/]+/, "").replaceAll("\\", "/"));
  });

  async function openNamed(relative: string, line: number | null) {
    if (!root) return;
    const path = `${root.replace(/[\\/]+$/, "")}\\${relative.replaceAll("/", "\\")}`;
    const known = tabs.find((t) => samePath(t.path, path))?.path ?? path;
    await openFile(known);
    if (!line) return;
    await tick();
    if (activePath === known) editor?.reveal(line, 0, 0);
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
  /** The text selected in the pane that has the focus. */
  const selectedText = () => (focusedDoc() && focusedEditor()?.selection()) || "";
  const withFocusedTab = (run: (tab: Tab) => void) => () => {
    const tab = focusedTab();
    if (tab) run(tab);
  };

  const shortcuts: Record<string, () => unknown> = {
    "ctrl+s": () => {
      const doc = focusedDoc();
      if (doc) void save(doc);
    },
    "ctrl+\\": toggleSplit,
    "ctrl+o": pickFile,
    // Without a folder there are no names to choose from.
    "ctrl+p": () => (root ? (quickOpen = true) : pickFile()),
    "shift+alt+f": () => {
      const doc = focusedDoc();
      if (doc) void format(doc);
    },
    "ctrl+w": withFocusedTab(close),
    "ctrl+f4": withFocusedTab(close),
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
    "ctrl+shift+f": () => showSidebar("search", selectedText()),
    "ctrl+shift+h": () => showSidebar("search", selectedText(), true),
    "ctrl+shift+g": () => showSidebar("git"),
    "ctrl+0": () => showSidebar(sidebar),
    "ctrl+1": focusLeft,
    "ctrl+2": focusRight,
    "alt+z": () => focusedDoc() && focusedEditor()?.toggleWrap(),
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
    p: () => {
      const doc = focusedDoc();
      if (doc) void navigator.clipboard.writeText(doc.path);
    },
  };

  // Runs in the capture phase, so it sees keys before the editor does.
  function keydown(event: KeyboardEvent) {
    // A dialog has its own keys, and nothing behind it reacts.
    if (dialogs.queue.length) return;
    const name = chord(event);
    if (!name) return;
    // The box has its own keys, and nothing behind it reacts.
    if (quickOpen) {
      const others = ["ctrl+k", "ctrl+f", "ctrl+h", "ctrl+g", "f3", "shift+f3"];
      if (name in shortcuts || others.includes(name)) event.preventDefault();
      return;
    }
    // Only for SVG: elsewhere Ctrl+Shift+V keeps its meaning (paste in the terminal).
    if (!pending && name === "ctrl+shift+v" && active && isSvg(active.path) && !splitOn) {
      event.preventDefault();
      event.stopPropagation();
      active.svgHidden = !active.svgHidden;
      return;
    }
    // Only for Markdown: elsewhere Ctrl+Shift+V keeps its meaning (paste in the terminal).
    const front = focusedTab();
    if (!pending && name === "ctrl+shift+v" && front && isDoc(front) && isMarkdown(front.path)) {
      event.preventDefault();
      event.stopPropagation();
      front.preview = !front.preview;
      return;
    }
    let run: (() => unknown) | undefined;
    if (pending) {
      // The second key is consumed even when it means nothing.
      pending = false;
      const command = chordCommands[name];
      const focused = [editor, splitEditor].find((e) => e?.hasFocus());
      run = chords[name] ?? (command && focused ? () => focused.run(command) : () => {});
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
    // The menu of the webview would give away what the app is: only its own menus open.
    // The handlers of the menus run before this one and ask for their menu themselves.
    const noNativeMenu = (event: MouseEvent) => event.preventDefault();
    window.addEventListener("contextmenu", noNativeMenu);
    // Before the menus of the views: on an error the right button copies it.
    window.addEventListener("contextmenu", errorMenu, true);
    const stopErrors = watchErrors();
    void loadSettings().then(() => {
      chatHidden = !prefs.chatAtStartup;
      // A development build must not replace itself.
      if (prefs.checkUpdates && !import.meta.env.DEV) void checkForUpdate(() => docs.some(dirty));
      return restoreSession();
    });
    void loadProvider();
    const poll = setInterval(() => void reloadChanged(), 1500);
    const listeners = [
      listen<TelegramStatus>("telegram-status", ({ payload }) => (telegram = payload)),
      listen("telegram-changed", () => void syncFromDisk()),
      // A command in the terminal, or another program, changed the open folder.
      listen<string>("folder-changed", ({ payload }) => {
        if (payload !== root) return;
        version++;
        void reloadChanged();
      }),
      listen("launch-paths", () => started && void openLaunched()),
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
      // With the drafts on disk there is nothing to ask: the text comes back.
      if (draftsReady && (await storeDrafts(currentDrafts()))) return;
      if (
        docs.some(dirty) &&
        !(await ask("Ci sono file non salvati. Uscire comunque?", {
          title: "Modifiche non salvate",
          kind: "warning",
          okLabel: "Esci",
          danger: true,
        }))
      ) {
        event.preventDefault();
      }
    });
    return () => {
      window.removeEventListener("contextmenu", noNativeMenu);
      window.removeEventListener("contextmenu", errorMenu, true);
      clearInterval(poll);
      stopErrors();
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
  onblur={() => {
    pending = false;
    tabCancel();
    // A click in a web page gives no other sign of the focus.
    const frame = document.activeElement;
    if (frame instanceof HTMLIFrameElement) splitFocused = !!frame.closest(".pane-right");
  }}
  onpointermove={tabMove}
  onpointerup={tabUp}
  onpointercancel={tabCancel}
  onkeydown={(event) => event.key === "Escape" && tabCancel()}
/>

{#if quickOpen && root}
  <QuickOpen {root} recent={recentFiles} onpick={openNamed} onclose={() => (quickOpen = false)} />
{/if}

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
    graph={activePath === GRAPH}
    repository={branch !== null}
    ongraph={openGraph}
    settings={activePath === SETTINGS}
    onsettings={openSettings}
    {available}
    terminals={terms.length}
    onterminal={prefs.terminal ? newTerminal : undefined}
    browser={activePath === BROWSER || onRight(BROWSER)}
    onbrowser={openBrowser}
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
        <button class="icon-btn" title="Apri cartella (Ctrl+K Ctrl+O)" onclick={openFolder}>
          <Icon name="folder-open" size={15} />
        </button>
      </div>
    </header>
    <div class="scroll">
      <div class="telegram" hidden={sidebar !== "telegram"}>
        {#if paired}
          <TelegramChat status={telegram} {root} onopen={openFile} />
        {:else}
          <TelegramPanel status={telegram} />
        {/if}
      </div>
      {#if !root}
        <div class="empty" hidden={sidebar === "telegram"}>
          <strong>Nessuna cartella aperta</strong>
          <span class="muted">Apri una cartella per esplorare i file, cercare e usare Git.</span>
          <button class="btn primary" onclick={openFolder}>
            <Icon name="folder-open" size={14} stroke={2} /> Apri cartella
          </button>
        </div>
      {:else}
        {#key root}
          <div hidden={sidebar !== "files"}>
            <div class="root" title={root}>
              <Icon name="chevron" size={12} stroke={2} />
              <span class="root-name">{baseName(root)}</span>
              <div class="root-actions">
                <button class="icon-btn" title="Nuovo file" onclick={() => newItem(false)}>
                  <Icon name="file-plus" size={15} />
                </button>
                <button class="icon-btn" title="Nuova cartella" onclick={() => newItem(true)}>
                  <Icon name="folder-plus" size={15} />
                </button>
              </div>
            </div>
            <Explorer
              bind:this={explorer}
              {root}
              {version}
              active={activePath}
              onopen={openFile}
              onrenamed={renamed}
              renameproblem={renameProblem}
              ondelete={remove}
              onchanged={() => version++}
              onerror={(message) => (error = message)}
              onshare={paired ? shareFile : undefined}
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
                onremote={(page) => (remote = page)}
                onchanged={() => void syncFromDisk()}
                onindex={() => version++}
                onbeforeswitch={confirmSwitch}
                ondiff={openDiff}
                isunsaved={(repo, path) => {
                  const doc = repoDoc(repo, path);
                  return !!doc && dirty(doc);
                }}
                diffPath={activeTab && isDiff(activeTab) && !activeTab.commit ? activeTab.rel : null}
                diffStaged={activeTab && isDiff(activeTab) ? activeTab.staged : false}
              />
            </div>
          {/if}
        {/key}
      {/if}
    </div>
  </aside>

  <section class="center">
    <div class="tabbar">
      <div class="tabs" role="tablist" bind:this={tabsEl} onwheel={tabWheel}>
        {#each tabs as tab, i (tab.path)}
          <div
            class="tab"
            class:on={tab.path === activePath}
            class:beside={splitOn && tab.path === splitPath}
            class:dirty={dirty(tab)}
            class:exited={isTerm(tab) && tab.exited}
            class:term={isTerm(tab)}
            class:web={isBrowser(tab)}
            class:dragging={tabDrag?.from === i}
            style:transform={tabShift(i)}
            onpointerdown={(event) => tabDown(event, i)}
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
            {:else if isBrowser(tab)}
              <button class="tab-main" title={tab.url || "Browser"} onclick={() => activate(tab.path)}>
                <Icon name="globe" size={15} />
                <span class="tab-name">Browser</span>
              </button>
            {:else if isDiff(tab)}
              <button class="tab-main" title={diffTitle(tab)} onclick={() => activate(tab.path)}>
                <Icon name="git" size={15} />
                <span class="tab-name">{tab.title}</span>
              </button>
            {:else if isPic(tab)}
              <button class="tab-main" title={tab.path} onclick={() => activate(tab.path)}>
                <FileIcon name={baseName(tab.path)} size={15} />
                <span class="tab-name">{tab.title}</span>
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
          hidden={!tabs.some(canSplit)}
          class:on={splitOn}
          aria-pressed={splitOn}
          title={splitOn ? "Chiudi la divisione (Ctrl+\\)" : "Dividi a destra (Ctrl+\\)"}
          onclick={toggleSplit}
        >
          <Icon name="split" size={15} />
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
{#snippet crumbBar(doc0: Doc)}
        <div class="crumbs" title={doc0.path}>
          {#each crumbs as crumb, i}
            {#if i}<span class="sep"><Icon name="chevron" size={10} stroke={2} /></span>{/if}
            {#if i === crumbs.length - 1}
              <span class="crumb last"><FileIcon name={crumb} size={13} />{crumb}</span>
            {:else}
              <span class="crumb">{crumb}</span>
            {/if}
          {/each}
          {#if isSvg(doc0.path) && !splitOn}
            {@const doc = doc0}
            <div class="modes" role="group" aria-label="Anteprima SVG">
              <button
                class:on={!doc.svgHidden}
                aria-pressed={!doc.svgHidden}
                title="Mostra o nascondi l'anteprima dal vivo (Ctrl+Shift+V)"
                onclick={() => (doc.svgHidden = !doc.svgHidden)}>Anteprima</button
              >
            </div>
          {/if}
          {#if isMarkdown(doc0.path)}
            {@const doc = doc0}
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
{/snippet}
    {#if tabs.length}
      {#if active}
        {#if !splitOn}
          {@render crumbBar(active)}
        {/if}
      {/if}
    {/if}
    {#if error}
      <div class="error banner">
        <Icon name="alert" size={14} />
        <span>{error}</span>
        <CopyButton text={error} />
        <button class="icon-btn" title="Chiudi" onclick={() => (error = "")}><Icon name="close" size={13} /></button>
      </div>
    {/if}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="body"
      class:split={splitOn}
      class:tab-drag={tabDrag}
      style:--split="{splitRatio * 100}%"
      style:--min-pane="{MIN_PANE}px"
      bind:this={bodyEl}
      bind:clientWidth={bodyWidth}
      onfocusin={(event) => {
        const target = event.target as Element;
        // The divider belongs to neither pane: the shortcuts keep acting on the last one used.
        if (!target.closest(".divider")) splitFocused = !!target.closest(".pane-right");
      }}
    >
      {#if tabDrag?.zone}
        <div class="drop-zone" class:to-right={tabDrag.zone === "right"}></div>
      {/if}
      {#if splitOn && splitTab}
        <!-- As wide as the left pane, so the handle sits between the two. -->
        <div class="divider">
          <Resizer
            bind:width={() => splitWidth, (width) => bodyWidth && (splitRatio = width / bodyWidth)}
            edge="right"
            min={minPane}
            max={maxPane}
            initial={bodyWidth * HALF}
            label="Larghezza del pannello sinistro"
          />
        </div>
        <div class="pane-head pane-right">
          {#if isTerm(splitTab)}
            <Icon name="terminal" size={14} />
          {:else if isBrowser(splitTab)}
            <Icon name="globe" size={14} />
          {:else}
            <FileIcon name={baseName(splitTab.path)} size={14} />
          {/if}
          <span class="name" title={isDoc(splitTab) ? splitTab.path : undefined}>
            {isDoc(splitTab) ? baseName(splitTab.path) : splitTab.title}
          </span>
          {#if dirty(splitTab)}<span class="unsaved" title="Non salvato"></span>{/if}
          <button class="icon-btn" title="Chiudi la divisione" onclick={closeSplit}>
            <Icon name="close" size={13} />
          </button>
        </div>
      {/if}
      <!-- A view changes side with its style only: moved in the page, a web page would load again. -->
      <!-- Terminals stay mounted while hidden, so the shell and its scrollback survive. -->
      {#each terms as term (term.path)}
        <div class="term" class:pane-right={onRight(term.path)} hidden={term.path !== activePath && !onRight(term.path)}>
          <Terminal bind:this={termViews[term.path]} cwd={term.cwd} onexit={() => (term.exited = true)} />
        </div>
      {/each}
      <!-- Kept mounted while hidden, so the scroll position stays. -->
      {#each diffs as diff (diff.path)}
        <div class="file" hidden={diff.path !== activePath}>
          <DiffView
            repo={diff.repo}
            path={diff.rel}
            from={diff.from}
            code={diff.code}
            staged={diff.staged}
            commit={diff.commit}
            {version}
            live={diff.commit ? null : liveText(diff.repo, diff.rel)}
            onopen={openFile}
            onstaged={() => version++}
            onreverted={() => {
              version++;
              void syncFromDisk();
            }}
          />
        </div>
      {/each}
      {#each pics as pic (pic.path)}
        <div class="file" hidden={pic.path !== activePath}>
          <ImageView path={pic.path} {version} />
        </div>
      {/each}
      {#if editorDoc}
        <div class="file panes" hidden={!active}>
          <div class="pane" class:first={splitOn}>
            {#if splitOn && active}{@render crumbBar(active)}{/if}
            <Editor bind:this={editor} doc={editorDoc} open={docs.map((d) => d.path)} />
          </div>
          {#if svgDoc}
            <div class="pane preview">
              <SvgPreview
                text={svgDoc.content}
                name={baseName(svgDoc.path)}
                onclose={() => (svgDoc.svgHidden = true)}
              />
            </div>
          {/if}
        </div>
      {/if}
      {#if splitDoc}
        <div class="file pane-right" hidden={!splitOn}>
          <Editor bind:this={splitEditor} doc={splitDoc} open={docs.map((d) => d.path)} />
        </div>
      {/if}
      <!-- Mounted while its tab is open, so a form being filled in is not lost. -->
      {#if settingsOpen}
        <div class="file" hidden={activePath !== SETTINGS}>
          <SettingsView onopen={openFile} {telegram} />
        </div>
      {/if}
      <!-- Mounted while its tab is open, so the page is not loaded again. -->
      {#if browserTab}
        <div class="file" class:pane-right={onRight(BROWSER)} hidden={activePath !== BROWSER && !onRight(BROWSER)}>
          <BrowserView
            url={browserTab.url}
            loads={browserTab.loads}
            {livePort}
            onbrowse={browse}
            onproject={root ? () => showProject() : undefined}
            onexternal={(url) => openPage(url).catch((e) => (error = String(e)))}
          />
        </div>
      {/if}
      <!-- Mounted while its tab is open: the open commit and the scroll position stay. -->
      {#if graphOpen}
        <div class="file" hidden={activePath !== GRAPH}>
          {#if root}
            {#key root}
              <GitGraph
                {root}
                {version}
                visible={activePath === GRAPH}
                onbeforeswitch={confirmSwitch}
                onchanged={() => void syncFromDisk()}
                onconflict={() => void showSidebar("git")}
                ondiff={openCommitDiff}
              />
            {/key}
          {:else}
            <p class="no-graph muted">Apri una cartella per vedere il grafo dei commit.</p>
          {/if}
        </div>
      {/if}
      {#if !activeTab}
        <div class="welcome">
          <div class="intro">
            <h1>Text Editor</h1>
            <div class="start">
              <button class="link" onclick={openFolder}>
                <Icon name="folder-open" size={15} /> Apri cartella…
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
                {#if cloning}
                  <button type="button" class="btn ghost" onclick={() => void gitCancel(cloneParent)}>Ferma</button>
                {/if}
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
      <ChatPanel file={shownDoc} {docs} {root} onedit={applyAiEdit} onsettings={openProviders} onattention={() => (chatHidden = false)} />
    {/if}
  </aside>

  {#if dropping}
    <div class="drop-hint"><span>Rilascia per aprire</span></div>
  {/if}

  <ContextMenu bind:this={tabMenu} />
  <Dialog />

  <footer class="status">
    <div class="group">
      {#if branch}
        <button class="item" title="Controllo sorgente (Ctrl+Shift+G)" onclick={() => showSidebar("git")}>
          <Icon name="branch" size={13} />
          {branch}
          {#if changes}<span class="changes">{changes}</span>{/if}
        </button>
        {#if remote && root}
          <button
            class="item remote"
            title="Apri {remote.url} nel browser"
            onclick={() => gitOpenWeb(root!).catch((e) => (error = String(e)))}
          >
            {remote.label}
          </button>
        {/if}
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
  /* The chat fills the panel, with the composer at the bottom. */
  .telegram:not([hidden]) {
    height: 100%;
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
  .root-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .root-actions {
    display: flex;
    gap: 2px;
    flex-shrink: 0;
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
      color var(--fast),
      transform 160ms var(--ease, ease),
      opacity 160ms;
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
  /* The tab in the right pane. */
  .tab.beside:not(.on) {
    color: var(--text-2);
  }
  .tab.beside:not(.on)::before {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: var(--tint, var(--accent));
    opacity: 0.45;
  }
  /* Terminal tabs are green and the browser is light blue, so they stand out from the files. */
  .tab.term {
    --tint: var(--green);
  }
  .tab.web {
    --tint: var(--cyan);
  }
  .tab:is(.term, .web) {
    background: color-mix(in srgb, var(--tint) 7%, var(--bg-1));
  }
  .tab:is(.term, .web):hover,
  .tab:is(.term, .web).on {
    background: color-mix(in srgb, var(--tint) 15%, var(--bg-1));
  }
  .tab:is(.term, .web).on::before {
    background: var(--tint);
  }
  .tab:is(.term, .web) .tab-main :global(.icon) {
    color: var(--tint);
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
    --min-side: min(var(--min-pane), 50%);
    /* Where the left pane ends in the split view. */
    --divider: clamp(var(--min-side), var(--split), 100% - var(--min-side));
    position: relative;
    flex: 1;
    min-height: 0;
  }
  /* A frame would take the pointer away from a tab being dragged. */
  .body.tab-drag :global(iframe) {
    pointer-events: none;
  }
  .term,
  .file {
    height: 100%;
  }
  /* Two panes side by side; the right one has a heading. */
  .body.split {
    display: grid;
    grid-template: 26px minmax(0, 1fr) / var(--divider) minmax(0, 1fr);
  }
  .body.split > :not(.drop-zone) {
    grid-area: 1 / 1 / 3 / 2;
    min-width: 0;
  }
  .body.split > .pane-right:not(.drop-zone) {
    grid-area: 2 / 2 / 3 / 3;
    border-left: 1px solid var(--line-2);
  }
  .body.split > .pane-head.pane-right:not(.drop-zone) {
    grid-area: 1 / 2 / 2 / 3;
  }
  /* Only the handle takes the pointer; the pane below stays usable. */
  .divider {
    position: relative;
    z-index: 10;
    pointer-events: none;
  }
  .divider > :global(.resizer) {
    pointer-events: auto;
  }
  /* The editor, with the picture of an SVG beside it. */
  .panes:not([hidden]) {
    display: flex;
  }
  .pane {
    flex: 1 1 0;
    min-width: 0;
    height: 100%;
  }
  .pane.first {
    display: flex;
    flex-direction: column;
  }
  .pane.first > :global(:last-child) {
    flex: 1;
    min-height: 0;
  }
  .pane-head {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
    height: 26px;
    padding: 0 4px 0 12px;
    border-bottom: 1px solid var(--line);
    color: var(--text-2);
    font-size: 12px;
  }
  .pane-head .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .unsaved {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--text-2);
  }
  /* Reordering tabs: a bar shows where the tab lands. */
  .tab.dragging {
    opacity: 0.3;
  }
  /* Over the editor: the side that would take the file. */
  .drop-zone {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    z-index: 20;
    width: var(--divider);
    border: 2px solid var(--accent-line);
    background: var(--accent-soft);
    pointer-events: none;
    transition:
      left 140ms var(--ease, ease),
      width 140ms var(--ease, ease);
    animation: zone-in 140ms ease-out;
  }
  .drop-zone.to-right {
    left: var(--divider);
    width: calc(100% - var(--divider));
  }
  @keyframes zone-in {
    from {
      opacity: 0;
    }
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
  /* A long owner/repo gives way to the buttons on the right. */
  .remote {
    display: block;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 20px;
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
