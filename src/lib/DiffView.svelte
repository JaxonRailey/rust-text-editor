<script lang="ts">
  // The changes of a file against HEAD: two read-only editors side by side.
  import { Compartment, EditorState } from "@codemirror/state";
  import { EditorView, keymap } from "@codemirror/view";
  import { MergeView, getChunks, goToNextChunk, goToPreviousChunk } from "@codemirror/merge";
  import { baseName, gitHeadFile, readFile } from "./api";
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
    version,
    live,
    onopen,
  }: {
    /** Root of the repository, as Git reports it. */
    repo: string;
    /** File, relative to the repository, with "/" separators. */
    path: string;
    /** Old path of a renamed file. */
    from: string | null;
    /** Porcelain status code of the change. */
    code: string;
    /** Changes when files may have changed on disk. */
    version: number;
    /** Text of the file in an editor tab, which may not be saved yet. */
    live: string | null;
    onopen: (path: string) => void;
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
  let shown = "";

  const unix = (text: string) => text.replace(/\r\n?/g, "\n");

  // Both sides are read-only: the file is edited in its own tab.
  const readOnly = [EditorView.editable.of(false), EditorState.readOnly.of(true)];
  const jumps = keymap.of([
    { key: "F7", run: (v) => goToNextChunk(v) },
    { key: "Shift-F7", run: (v) => goToPreviousChunk(v) },
  ]);
  // The colours of the changes follow the app, not the default ones of the package.
  const colours = EditorView.theme({
    "&.cm-merge-a .cm-changedLine, .cm-deletedChunk": { backgroundColor: "var(--del-bg)" },
    "&.cm-merge-b .cm-changedLine, .cm-inlineChangedLine": { backgroundColor: "var(--add-bg)" },
    "&.cm-merge-a .cm-changedText": { backgroundColor: "rgba(239, 116, 119, 0.3)" },
    "&.cm-merge-b .cm-changedText": { backgroundColor: "rgba(108, 192, 143, 0.3)" },
    "&.cm-merge-a .cm-changedLineGutter, .cm-deletedLineGutter": { background: "var(--red)" },
    "&.cm-merge-b .cm-changedLineGutter": { background: "var(--green)" },
    ".cm-insertedLine, .cm-deletedLine, .cm-deletedLine del": { textDecoration: "none" },
  });
  const language = new Compartment();

  /** The text of both sides, or why there is nothing to compare. */
  async function load() {
    const deleted = code.includes("D");
    const [head, work] = await Promise.all([
      code === "??" ? null : gitHeadFile(repo, from ?? path),
      deleted ? "" : live !== null ? live : readFile(absolute).then((f) => f.content),
    ]);
    return { head: unix(head ?? ""), work: unix(work) };
  }

  async function build() {
    const mine = ++request;
    let texts;
    try {
      texts = await load();
    } catch (e) {
      if (mine !== request) return;
      view?.destroy();
      view = undefined;
      shown = "";
      chunks = 0;
      message = String(e);
      loading = false;
      return;
    }
    if (mine !== request) return;
    // The window regains focus often: the same text needs no new view.
    const key = JSON.stringify([path, texts.head, texts.work]);
    if (view && key === shown) return;
    const support = await languageFor(name)?.load();
    if (mine !== request) return;
    shown = key;
    const scroll = host.scrollTop;
    view?.destroy();
    const common = [editorSetup, editorTheme, colours, language.of(support ?? []), readOnly, jumps];
    view = new MergeView({
      a: { doc: texts.head, extensions: common },
      b: { doc: texts.work, extensions: common },
      parent: host,
      gutter: true,
      highlightChanges: true,
    });
    message = "";
    loading = false;
    chunks = getChunks(view.b.state)?.chunks.length ?? 0;
    if (scroll) host.scrollTop = scroll;
    else if (chunks) goToNextChunk(view.b);
  }

  // Read again when the file, the version on disk or the text in its tab changes.
  $effect(() => {
    void [repo, path, from, code, version, live];
    void build();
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
    {#if !code.includes("D")}
      <button class="icon-btn" title="Apri il file nell'editor" onclick={() => onopen(absolute)}>
        <Icon name="pencil" size={14} />
      </button>
    {/if}
  </div>
  <div class="sides"><span>HEAD</span><span>Albero di lavoro</span></div>
  {#if message}
    <p class="message">{message}</p>
  {:else if !loading && !chunks}
    <p class="note">Nessuna differenza nel contenuto.</p>
  {/if}
  <div class="merge" class:empty={!!message} bind:this={host}></div>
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
  .icon-btn.up :global(svg) {
    transform: rotate(-90deg);
  }
  .icon-btn.down :global(svg) {
    transform: rotate(90deg);
  }
  .sides {
    display: grid;
    grid-template-columns: 1fr 1fr;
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
  .sides span + span {
    border-left: 1px solid var(--line-2);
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
  .merge :global(.cm-editor.cm-focused) {
    outline: none;
  }
</style>
