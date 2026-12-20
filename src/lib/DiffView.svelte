<script lang="ts">
  // The changes of a file against HEAD: two read-only editors side by side.
  import { Compartment, EditorState, StateEffect, StateField } from "@codemirror/state";
  import { Decoration, EditorView, WidgetType, keymap, type DecorationSet } from "@codemirror/view";
  import { MergeView, getChunks, goToNextChunk, goToPreviousChunk } from "@codemirror/merge";
  import { baseName, gitHeadFile, gitIndexFile, gitRevertLines, gitStageLines, gitStatus, gitUnstageLines, readFile } from "./api";
  import { ask } from "./dialogs.svelte";
  import { editorSetup } from "./editorKeys";
  import { editorTheme } from "./editorTheme";
  import FileIcon from "./FileIcon.svelte";
  import Icon from "./Icon.svelte";
  import { languageFor } from "./languages";
  import { prefs } from "./settings.svelte";

  let {
    repo,
    path,
    from,
    code,
    staged = false,
    version,
    live,
    onopen,
    onstaged,
    onreverted,
  }: {
    /** Root of the repository, as Git reports it. */
    repo: string;
    /** File, relative to the repository, with "/" separators. */
    path: string;
    /** Old path of a renamed file. */
    from: string | null;
    /** True: what is in the index against HEAD. False: the working copy against the index. */
    staged?: boolean;
    /** Porcelain status code of the change. */
    code: string;
    /** Changes when files may have changed on disk. */
    version: number;
    /** Text of the file in an editor tab, which may not be saved yet. */
    live: string | null;
    onopen: (path: string) => void;
    /** Lines of the file went into the index or out of it: the other views must reload. */
    onstaged?: () => void;
    /** Lines or the whole file went back to the old text: tabs must read the disk again. */
    onreverted?: () => void;
  } = $props();

  const absolute = $derived(`${repo}/${path}`.replaceAll("/", "\\"));
  const name = $derived(baseName(path));
  const folder = $derived(path.slice(0, Math.max(0, path.length - name.length - 1)));

  let host: HTMLDivElement;
  let view: MergeView | undefined;
  let message = $state("");
  let chunks = $state(0);
  let loading = $state(true);
  let request = 0;
  /** Status code of the file now, to show what is staged. */
  let current = $state("");
  let staging = $state(false);
  let stageError = $state("");
  /** The status code now; the one the tab was opened with until it is read again. */
  const now = $derived(current || code);
  const gone = $derived(staged ? now[0] === "D" : now[1] === "D");
  /** What the view shows, to update it instead of building it again. */
  let shown: { path: string; head: string; work: string } | null = null;
  /** A new file has no old side, a deleted one no new side: only the other is shown. */
  let only = $state<"added" | "deleted" | null>(null);
  const onlySide = (head: string, work: string) =>
    !head && work ? "added" : head && !work ? "deleted" : null;
  /** The old side (and the index, when it is the new one), read again only when the file or
   *  the version changes. */
  let sides: { key: string; old: Promise<string | null>; added: Promise<string | null> | null } | null = null;

  const unix = (text: string) => text.replace(/\r\n?/g, "\n");

  // Both sides are read-only: the file is edited in its own tab.
  const readOnly = [EditorView.editable.of(false), EditorState.readOnly.of(true)];
  const jumps = keymap.of([
    { key: "F7", run: (v) => goToNextChunk(v) },
    { key: "Shift-F7", run: (v) => goToPreviousChunk(v) },
  ]);
  // The colours of the changes follow the app, not the default ones of the package.
  // The package underlines changed words with a gradient; a tint reads better, and the
  // shorthand `background` (with !important) is what clears the gradient.
  const colours = EditorView.theme({
    "&.cm-merge-a .cm-changedLine, .cm-deletedChunk": { backgroundColor: "var(--del-bg)" },
    "&.cm-merge-b .cm-changedLine, .cm-inlineChangedLine": { backgroundColor: "var(--add-bg)" },
    "&.cm-merge-a .cm-changedText": {
      background: "rgba(239, 116, 119, 0.28) !important",
      borderRadius: "2px",
    },
    "&.cm-merge-b .cm-changedText": {
      background: "rgba(108, 192, 143, 0.28) !important",
      borderRadius: "2px",
    },
    "&.cm-merge-a .cm-changedLineGutter, .cm-deletedLineGutter": { background: "var(--red)" },
    "&.cm-merge-b .cm-changedLineGutter": { background: "var(--green)" },
    ".cm-changeGutter": { width: "4px", paddingLeft: "0" },
    // The row under a block, and the bar of hidden lines: a text at the left, the words that act
    // on the block at the right (stage in blue, ripristina in red, with a bar between).
    ".cm-blockActions, .cm-gapBar": {
      display: "flex",
      alignItems: "center",
      justifyContent: "space-between",
      height: "30px",
      boxSizing: "border-box",
      color: "var(--muted)",
      fontFamily: "var(--font-ui)",
      fontSize: "12px",
      userSelect: "none",
    },
    ".cm-blockActions .left, .cm-gapBar .left": { position: "sticky", left: "52px", whiteSpace: "nowrap" },
    ".cm-blockActions .right, .cm-gapBar .right": {
      position: "sticky",
      right: "16px",
      display: "flex",
      alignItems: "center",
      gap: "8px",
      marginLeft: "24px",
      marginRight: "16px",
      whiteSpace: "nowrap",
    },
    ".cm-blockActions .sep, .cm-gapBar .sep": { color: "var(--faint)" },
    ".cm-blockActions button, .cm-gapBar button": {
      padding: "0",
      border: "none",
      background: "none",
      font: "inherit",
      cursor: "pointer",
    },
    ".cm-blockActions button:hover, .cm-gapBar button:hover": { textDecoration: "underline" },
    ".cm-blockActions button.stage, .cm-gapBar button.stage, .cm-blockActions button.unstage, .cm-gapBar button.unstage": {
      color: "var(--accent)",
    },
    ".cm-blockActions button.revert, .cm-gapBar button.revert": { color: "var(--red)" },
    ".cm-gapBar": {
      background: "var(--bg-2)",
      borderTop: "1px solid var(--line)",
      borderBottom: "1px solid var(--line)",
      cursor: "pointer",
    },
    ".cm-gapBar:hover": { background: "var(--bg-3)" },
    ".cm-insertedLine, .cm-deletedLine, .cm-deletedLine del": { textDecoration: "none" },
    // A caret in a view that cannot be typed in only gets in the way.
    "&.cm-merge-b .cm-cursor": { display: "none !important" },
  });
  const language = new Compartment();

  /** The key of everything but the text in the tab: when it changes, Git is asked again. */
  const fileKey = () => JSON.stringify([repo, path, from, code, staged, version]);

  /** The texts Git holds for the file. In stage: HEAD against the index. Otherwise: the index
   *  against the working copy, which comes from the disk or from the tab. */
  function gitTexts() {
    const key = fileKey();
    if (sides?.key !== key) {
      sides = staged
        ? {
            key,
            old: gitHeadFile(repo, from ?? path),
            added: gitIndexFile(repo, path),
          }
        : { key, old: gitIndexFile(repo, path), added: null };
    }
    return sides;
  }

  /** The text of both sides, or why there is nothing to compare. */
  async function load() {
    const git = gitTexts();
    const [old, work] = await Promise.all([
      git.old,
      git.added ?? (gone ? "" : live !== null ? live : readFile(absolute).then((f) => f.content)),
    ]);
    return { head: unix(old ?? ""), work: unix(work ?? "") };
  }

  /** Replaces only the part that changed, so the scroll position stays. */
  function difference(old: string, text: string) {
    let start = 0;
    while (start < old.length && old[start] === text[start]) start++;
    let end = 0;
    const max = Math.min(old.length, text.length) - start;
    while (end < max && old[old.length - 1 - end] === text[text.length - 1 - end]) end++;
    return { from: start, to: old.length - end, insert: text.slice(start, text.length - end) };
  }

  async function build() {
    const mine = ++request;
    let texts;
    try {
      texts = await load();
    } catch (e) {
      // A failed reading of HEAD is tried again next time, not kept.
      sides = null;
      if (mine !== request) return;
      view?.destroy();
      view = undefined;
      shown = null;
      chunks = 0;
      message = String(e);
      loading = false;
      return;
    }
    if (mine !== request) return;
    // The window regains focus often: the same text needs no new view.
    if (
      view &&
      shown?.path === path &&
      shown.head === texts.head &&
      only === onlySide(texts.head, texts.work)
    ) {
      if (shown.work !== texts.work) {
        // Only the working copy changed, as when typing in its tab: the view is updated.
        view.b.dispatch({ changes: difference(shown.work, texts.work) });
        shown = { ...shown, work: texts.work };
        chunks = getChunks(view.b.state)?.chunks.length ?? 0;
      }
      return;
    }
    const support = await languageFor(name)?.load();
    if (mine !== request) return;
    shown = { path, ...texts };
    const scroll = host.scrollTop;
    view?.destroy();
    only = onlySide(texts.head, texts.work);
    const common = [
      editorSetup,
      editorTheme,
      colours,
      language.of(support ?? []),
      jumps,
    ];
    view = new MergeView({
      a: { doc: texts.head, extensions: [...common, readOnly, blockActions("a")] },
      b: { doc: texts.work, extensions: [...common, readOnly, blockActions("b")] },
      parent: host,
      gutter: true,
      // Words are marked only when a line is partly new; a new file is all new.
      highlightChanges: !only,
    });
    opened = new Set();
    linkScroll(view.a.scrollDOM, view.b.scrollDOM);
    // The actions under the blocks need the blocks the merge has just found.
    view.a.dispatch({ effects: refresh.of(null) });
    view.b.dispatch({ effects: refresh.of(null) });
    message = "";
    loading = false;
    chunks = getChunks(view.b.state)?.chunks.length ?? 0;
    if (scroll) host.scrollTop = scroll;
    else if (chunks) goToNextChunk(view.b);
  }

  /** The two sides scroll sideways together; the box around them already does it up and down. */
  function linkScroll(a: HTMLElement, b: HTMLElement) {
    const follow = (from: HTMLElement, to: HTMLElement) =>
      from.addEventListener("scroll", () => {
        if (to.scrollLeft !== from.scrollLeft) to.scrollLeft = from.scrollLeft;
      });
    follow(a, b);
    follow(b, a);
  }

  /** The status code of the file, read again with each new version. */
  async function readCode() {
    try {
      const all = await gitStatus(repo);
      current = all?.changes.find((c) => c.path === path)?.code ?? "";
    } catch {
      // The panel shows the reason; here the file simply has no staged mark.
    }
  }

  /** Runs one action on a block; the other views reload after it. `ranges` are lines of the new side. */
  async function onBlock(kind: "stage" | "revert" | "unstage", ranges: [number, number][]) {
    if (staging) return;
    stageError = "";
    if (
      kind === "revert" &&
      !(await ask(
        "Ripristinare questo blocco? Le modifiche non in stage di queste righe andranno perse e non si possono recuperare.",
        { title: "Ripristina il blocco", kind: "warning", okLabel: "Ripristina", danger: true },
      ))
    ) {
      return;
    }
    staging = true;
    try {
      // Line numbers are those of the file on disk: unsaved text would not match.
      if (kind !== "unstage" && live !== null && unix((await readFile(absolute)).content) !== unix(live)) {
        stageError = "Il file ha modifiche non salvate: salvalo prima.";
        return;
      }
      if (kind === "stage") await gitStageLines(repo, path, ranges);
      else if (kind === "revert") await gitRevertLines(repo, path, ranges);
      else await gitUnstageLines(repo, path, ranges);
      if (kind === "revert") onreverted?.();
      else onstaged?.();
    } catch (e) {
      stageError = String(e);
    } finally {
      staging = false;
    }
  }

  const refresh = StateEffect.define<null>();

  /** The words that act on a block, as plain text: "stage | ripristina", or only "rimuovi dallo stage". */
  function blockWords(ranges: [number, number][], inStage: boolean) {
    const nodes: Node[] = [];
    const add = (label: string, kind: "stage" | "revert" | "unstage") => {
      const word = document.createElement("button");
      word.type = "button";
      word.textContent = label;
      word.className = kind;
      // The click must not move the selection of the editor, or open the bar it sits in.
      word.addEventListener("mousedown", (event) => event.preventDefault());
      word.addEventListener("click", (event) => {
        event.stopPropagation();
        void onBlock(kind, ranges);
      });
      nodes.push(word);
    };
    if (inStage) add("rimuovi dallo stage", "unstage");
    else {
      add("stage", "stage");
      const bar = document.createElement("span");
      bar.className = "sep";
      bar.textContent = "|";
      nodes.push(bar);
      add("ripristina", "revert");
    }
    return nodes;
  }

  /** The two ends of a bar or row: a text at the left and the words that act on the block at the
   *  right. Both stay in view when a long line is scrolled sideways. */
  function fillBar(outer: HTMLElement, left: string, ranges: [number, number][] | null, inStage: boolean) {
    const text = document.createElement("span");
    text.className = "left";
    text.textContent = left;
    const words = document.createElement("span");
    words.className = "right";
    if (ranges) words.append(...blockWords(ranges, inStage));
    outer.append(text, words);
  }

  const modifiedText = (lines: number) => `${lines} ${lines === 1 ? "riga modificata" : "righe modificate"}`;

  /** A row under a block that has no bar of hidden lines after it. In the new side: the
   *  modified lines and the words; in the old side an empty row of the same height. */
  class BlockRow extends WidgetType {
    ranges: [number, number][] | null;
    changed: number;
    inStage: boolean;
    constructor(ranges: [number, number][] | null, changed: number, inStage: boolean) {
      super();
      this.ranges = ranges;
      this.changed = changed;
      this.inStage = inStage;
    }
    eq(other: BlockRow) {
      return (
        other.inStage === this.inStage &&
        other.changed === this.changed &&
        JSON.stringify(other.ranges) === JSON.stringify(this.ranges)
      );
    }
    toDOM() {
      const row = document.createElement("div");
      row.className = "cm-blockActions";
      fillBar(row, this.ranges ? modifiedText(this.changed) : "", this.ranges, this.inStage);
      return row;
    }
    ignoreEvent() {
      return true;
    }
  }

  /** The bar of hidden unchanged lines. In the new side it also tells how many lines the block
   *  above changed and holds the words that act on it. */
  class GapBar extends WidgetType {
    lines: number;
    gap: number;
    ranges: [number, number][] | null;
    changed: number;
    inStage: boolean;
    constructor(lines: number, gap: number, ranges: [number, number][] | null, changed: number, inStage: boolean) {
      super();
      this.lines = lines;
      this.gap = gap;
      this.ranges = ranges;
      this.changed = changed;
      this.inStage = inStage;
    }
    eq(other: GapBar) {
      return (
        other.lines === this.lines &&
        other.gap === this.gap &&
        other.changed === this.changed &&
        other.inStage === this.inStage &&
        JSON.stringify(other.ranges) === JSON.stringify(this.ranges)
      );
    }
    toDOM() {
      const outer = document.createElement("div");
      outer.className = "cm-gapBar";
      outer.role = "button";
      outer.title = `Mostra ${this.lines} righe invariate`;
      fillBar(outer, this.ranges ? modifiedText(this.changed) : `${this.lines} righe invariate`, this.ranges, this.inStage);
      outer.addEventListener("click", () => expand(this.gap));
      return outer;
    }
    ignoreEvent(event: Event) {
      return event instanceof MouseEvent;
    }
    get estimatedHeight() {
      return 30;
    }
  }

  /** Bars the user opened, by the number of the block above them (-1: before the first). */
  let opened = new Set<number>();
  function expand(gap: number) {
    opened.add(gap);
    view?.a.dispatch({ effects: refresh.of(null) });
    view?.b.dispatch({ effects: refresh.of(null) });
  }

  const MARGIN = 3;
  const MIN_HIDDEN = 8;

  /** What the merge view adds to each side: bars for the unchanged lines (as `collapseUnchanged`
   *  does, but with the buttons of the block above) and a row of buttons under a block that has
   *  no bar after it. */
  function blockActions(side: "a" | "b") {
    return StateField.define<{ chunks: unknown; set: DecorationSet }>({
      create: () => ({ chunks: null, set: Decoration.none }),
      update(value, tr) {
        const info = getChunks(tr.state);
        if (!info || (info.chunks === value.chunks && !tr.docChanged && !tr.effects.some((e) => e.is(refresh)))) {
          return value;
        }
        const doc = tr.state.doc;
        const chunks = info.chunks;
        const bounds = (chunk: (typeof chunks)[number]) =>
          side === "a" ? { from: chunk.fromA, to: chunk.toA, end: chunk.endA } : { from: chunk.fromB, to: chunk.toB, end: chunk.endB };
        const marks: ReturnType<typeof Decoration.replace>["range"] extends (...a: never[]) => infer R ? R[] : never[] = [];
        // Lines of the new side that the buttons of a block act on.
        const rangesOf = (chunk: (typeof chunks)[number]): [number, number][] | null => {
          if (side !== "b") return null;
          const first = doc.lineAt(Math.min(chunk.fromB, doc.length)).number;
          return chunk.toB <= chunk.fromB
            ? [[first - 1, first]]
            : [[first, doc.lineAt(Math.max(chunk.fromB, chunk.toB - 1)).number]];
        };
        // The text of the old side, once the view exists; before that only the own side counts.
        const original = side === "a" ? doc : (view?.a.state.doc ?? doc);
        // Lines a block really changed: the longer of its two sides.
        const changedOf = (chunk: (typeof chunks)[number]) => {
          const count = (d: typeof doc, from: number, to: number) =>
            to > from ? d.lineAt(Math.min(to, d.length) - 1).number - d.lineAt(from).number + 1 : 0;
          return side === "a" ? count(doc, chunk.fromA, chunk.toA) : Math.max(count(doc, chunk.fromB, chunk.toB), count(original, chunk.fromA, chunk.toA));
        };
        let prevLine = 1;
        for (let i = 0; ; i++) {
          const chunk = i < chunks.length ? chunks[i] : null;
          const from = i ? prevLine + MARGIN : 1;
          const to = chunk ? doc.lineAt(bounds(chunk).from).number - 1 - MARGIN : doc.lines;
          const hidden = to - from + 1;
          const bar = hidden >= MIN_HIDDEN && !opened.has(i - 1);
          if (bar) {
            const owner = i ? chunks[i - 1] : null;
            marks.push(
              Decoration.replace({
                widget: new GapBar(hidden, i - 1, owner ? rangesOf(owner) : null, owner ? changedOf(owner) : 0, staged),
                block: true,
              }).range(doc.line(from).from, doc.line(to).to),
            );
          }
          if (i && !bar) {
            // No bar after the block above: its buttons go in a row right under it.
            const owner = chunks[i - 1];
            const b = bounds(owner);
            const empty = b.to <= b.from;
            marks.push(
              Decoration.widget({
                widget: new BlockRow(rangesOf(owner), changedOf(owner), staged),
                block: true,
                side: empty ? -1 : 1,
              }).range(Math.min(empty ? b.from : b.end, doc.length)),
            );
          }
          if (!chunk) break;
          prevLine = doc.lineAt(Math.min(doc.length, bounds(chunk).to)).number;
        }
        return { chunks, set: Decoration.set(marks, true) };
      },
      provide: (field) => EditorView.decorations.from(field, (value) => value.set),
    });
  }

  // Read again when the file, the version on disk or the text in its tab changes.
  // Typing in the tab waits for a pause, and never reads HEAD again.
  let lastKey = "";
  $effect(() => {
    void live;
    const key = fileKey();
    const typing = !!view && key === lastKey;
    lastKey = key;
    const timer = setTimeout(() => {
      void build();
      if (!typing) void readCode();
    }, typing ? 300 : 0);
    return () => clearTimeout(timer);
  });

  $effect(() => () => {
    request++;
    view?.destroy();
  });

  function jump(step: 1 | -1) {
    if (!view) return;
    (step > 0 ? goToNextChunk : goToPreviousChunk)(view.b);
  }
</script>

<div class="diff" style:--editor-font-size="{prefs.fontSize}px">
  <div class="head">
    <FileIcon {name} size={15} />
    <strong>{name}</strong>
    <span class="dir">{folder}</span>
    {#if chunks}
      <span class="count">{chunks} {chunks === 1 ? "blocco" : "blocchi"}</span>
      <button class="icon-btn up" title="Modifica precedente (Shift+F7)" onclick={() => jump(-1)}>
        <Icon name="chevron" size={14} stroke={2} />
      </button>
      <button class="icon-btn down" title="Modifica successiva (F7)" onclick={() => jump(1)}>
        <Icon name="chevron" size={14} stroke={2} />
      </button>
    {/if}
    {#if !gone}
      <button class="icon-btn" title="Apri il file nell'editor" onclick={() => onopen(absolute)}>
        <Icon name="pencil" size={14} />
      </button>
    {/if}
  </div>
  {#if stageError}
    <p class="stage-note bad">{stageError}</p>
  {/if}
  {#if only}
    <div class="sides">
      {#if only === "added"}
        <span class="added">Nuovo file</span>
      {:else}
        <span class="removed">File eliminato</span>
      {/if}
    </div>
  {/if}
  {#if message}
    <p class="message">{message}</p>
  {:else if !loading && !chunks}
    <p class="note">Nessuna differenza nel contenuto.</p>
  {/if}
  <div
    class="merge"
    class:empty={!!message}
    class:added={only === "added"}
    class:deleted={only === "deleted"}
    bind:this={host}
  ></div>
</div>


<style>
  .diff {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    height: 32px;
    padding: 0 8px 0 14px;
    border-bottom: 1px solid var(--line);
  }
  .dir {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
    font-size: 11.5px;
  }
  .count {
    color: var(--muted);
    font-size: 11.5px;
  }
  .stage-note {
    margin: 0;
    padding: 5px 14px;
    border-bottom: 1px solid var(--line);
    background: color-mix(in srgb, var(--green) 10%, var(--bg-1));
    color: var(--text-2);
    font-size: 12px;
  }
  .stage-note.bad {
    background: color-mix(in srgb, var(--red) 12%, var(--bg-1));
    color: var(--red);
  }
  .icon-btn.up :global(svg) {
    transform: rotate(-90deg);
  }
  .icon-btn.down :global(svg) {
    transform: rotate(90deg);
  }
  .sides {
    flex-shrink: 0;
    border-bottom: 1px solid var(--line);
    background: var(--bg-1);
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .sides span {
    padding: 4px 14px;
  }
  .sides .added {
    color: var(--green);
  }
  .sides .removed {
    color: var(--red);
  }
  .message,
  .note {
    margin: 0;
    padding: 12px 14px;
    color: var(--text-2);
  }
  /* Both editors grow to their text: this box scrolls them together. */
  .merge {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .merge.empty {
    display: none;
  }
  .merge :global(.cm-mergeViewEditor + .cm-mergeViewEditor) {
    border-left: 1px solid var(--line-2);
  }
  /* A new file shows its text only; a deleted one shows only what it had. */
  .merge.added :global(.cm-mergeViewEditor:first-child),
  .merge.deleted :global(.cm-mergeViewEditor:last-child) {
    display: none;
  }
  .merge.added :global(.cm-mergeViewEditor + .cm-mergeViewEditor),
  .merge.deleted :global(.cm-mergeViewEditor + .cm-mergeViewEditor) {
    border-left: none;
  }
  .merge :global(.cm-editor.cm-focused) {
    outline: none;
  }
</style>
