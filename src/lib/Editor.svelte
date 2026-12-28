<script lang="ts" module>
  export interface Doc {
    path: string;
    /** Text with "\n" line endings, as CodeMirror keeps it. */
    content: string;
    saved: string;
    eol: "\n" | "\r\n";
    /** How the file is written back. */
    encoding: import("./api").Encoding;
    mtime: number;
    /** Markdown shown formatted instead of as text. */
    preview?: boolean;
    /** The live picture of an SVG is closed. */
    svgHidden?: boolean;
    /** Changed by the assistant: the automatic save waits until the user saves. */
    review?: boolean;
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { isolateHistory } from "@codemirror/commands";
  import { Annotation, Compartment, EditorState, Transaction } from "@codemirror/state";
  import { EditorView, highlightWhitespace, type Command } from "@codemirror/view";
  import { indentUnit } from "@codemirror/language";
  import { editorSetup } from "./editorKeys";
  import { conflictView } from "./conflictView";
  import { indentOf, type ConfigFile } from "./fileStyle";
  import { canFormat, formatText } from "./format";
  import { languageFor } from "./languages";
  import { isMarkdown, markdownPreview } from "./markdownPreview";
  import { editorTheme } from "./editorTheme";
  import { baseName, styleFiles } from "./api";
  import { prefs } from "./settings.svelte";

  let { doc, open }: { doc: Doc; open: string[] } = $props();

  let host: HTMLDivElement;
  let view: EditorView | undefined;
  let current = "";
  let previewing = false;
  // One state per open file keeps undo history and cursor position.
  const states = new Map<string, EditorState>();
  const language = new Compartment();
  const indentation = new Compartment();
  const wrapping = new Compartment();
  const whitespace = new Compartment();
  // Alt+Z changes the wrapping until the setting changes again.
  let wrap = prefs.wordWrap;
  let dots = prefs.showWhitespace;
  /** Marks a change that only copies text the Doc already has: it is not written back. */
  const synced = Annotation.define<boolean>();
  /**
   * The text in the view, whenever it matches its Doc. When the Doc holds this same
   * string, the view needs no change: the comparison costs nothing for the same string.
   */
  let written = "";

  const wrapExtension = () => (wrap ? EditorView.lineWrapping : []);
  const whitespaceExtension = () => (dots ? highlightWhitespace() : []);
  /** Settings a cached state may not have yet. */
  const settings = () => [
    wrapping.reconfigure(wrapExtension()),
    whitespace.reconfigure(whitespaceExtension()),
  ];

  /** The indentation of a file: what its project asks for, or what its text already has. */
  function indentExtension(path: string, text: string, files: ConfigFile[] = []) {
    const { tabs, size } = indentOf(files, path, text, canFormat(path));
    return [indentUnit.of(tabs ? "\t" : " ".repeat(size)), EditorState.tabSize.of(size)];
  }

  /** Reads the style files again each time a file comes in front. */
  async function loadIndent(path: string) {
    const files = await styleFiles(path).catch(() => []);
    if (!view || current !== path) return;
    const text = view.state.doc.toString();
    view.dispatch({ effects: indentation.reconfigure(indentExtension(path, text, files)) });
  }

  /** Runs an editor command from outside, for the Ctrl+K chords. */
  export function run(command: Command) {
    if (view) command(view);
  }

  /** Selects a range given as a 1-based line and a column, and scrolls to it. */
  export function reveal(line: number, column: number, length: number) {
    if (!view) return;
    const { doc } = view.state;
    // The text may have changed since the search.
    const row = doc.line(Math.min(line, doc.lines));
    const anchor = Math.min(row.from + column, row.to);
    view.dispatch({
      selection: { anchor, head: Math.min(anchor + length, row.to) },
      effects: EditorView.scrollIntoView(anchor, { y: "center" }),
    });
    view.focus();
  }

  export function selection() {
    if (!view) return "";
    const { from, to } = view.state.selection.main;
    const text = view.state.sliceDoc(from, to);
    return text.includes("\n") ? "" : text;
  }

  /** Keeps cursor and undo history when open files get a new path. */
  export function rename(map: (path: string) => string) {
    for (const [path, state] of [...states]) {
      if (map(path) === path) continue;
      states.delete(path);
      states.set(map(path), state);
    }
    if (map(current) === current) return;
    current = map(current);
    previewing = previewing && isMarkdown(current);
    loadLanguage(current);
    void loadIndent(current);
  }

  /** Shows the new text of a file that changed on disk. */
  export function reload(target: Doc) {
    if (target.path !== current) {
      states.delete(target.path);
      return;
    }
    if (!view) return;
    view.dispatch({
      changes: difference(view.state.doc.toString(), target.content),
      annotations: synced.of(true),
    });
    written = target.content;
  }

  // Replacing only the changed part keeps cursor, scroll position and folded blocks.
  function difference(old: string, text: string) {
    let from = 0;
    while (from < old.length && old[from] === text[from]) from++;
    let end = 0;
    const max = Math.min(old.length, text.length) - from;
    while (end < max && old[old.length - 1 - end] === text[text.length - 1 - end]) end++;
    return { from, to: old.length - end, insert: text.slice(from, text.length - end) };
  }

  /** Changes the file in front, as one step that Ctrl+Z undoes. */
  export function apply(path: string, text: string) {
    if (!view || path !== current) throw new Error("Il file non è nell'editor.");
    view.dispatch({
      changes: difference(view.state.doc.toString(), text),
      annotations: isolateHistory.of("full"),
      userEvent: "input.ai",
    });
  }

  /** Changes any open file, in front or not, as one step that Ctrl+Z undoes. */
  export function edit(target: Doc, text: string) {
    if (target.path === current) return apply(current, text);
    const state = states.get(target.path) ?? createState(target);
    const changes = difference(state.doc.toString(), text);
    states.set(
      target.path,
      state.update({ changes, annotations: isolateHistory.of("full") }).state,
    );
    target.content = text;
  }

  /** Formats the whole file in one step, so Ctrl+Z undoes it. Returns a note for the user. */
  export async function format(): Promise<string | undefined> {
    if (!view) return;
    const path = current;
    const before = view.state.doc;
    const result = await formatText(path, before.toString(), view.state.selection.main.head);
    // The user may have typed or switched file in the meantime.
    if (!view || current !== path || view.state.doc !== before) return;
    const old = before.toString();
    if (result.text === old) return result.note;
    view.dispatch({
      changes: difference(old, result.text),
      selection: { anchor: result.cursor },
      scrollIntoView: true,
      userEvent: "input.format",
    });
    void loadIndent(path);
    return result.note;
  }

  export function focus() {
    view?.focus();
  }

  export function hasFocus() {
    return !!view?.dom.contains(document.activeElement);
  }

  export function toggleWrap() {
    wrap = !wrap;
    view?.dispatch({ effects: wrapping.reconfigure(wrapExtension()) });
  }

  function createState(target: Doc) {
    return EditorState.create({
      doc: target.content,
      extensions: [
        // Before the setup, whose own indentation is only a default.
        indentation.of(indentExtension(target.path, target.content)),
        editorSetup,
        wrapping.of(wrapExtension()),
        whitespace.of(whitespaceExtension()),
        editorTheme,
        conflictView,
        language.of([]),
        EditorView.updateListener.of((update) => {
          if (!update.docChanged) return;
          // A copy of the Doc's own text: writing it back would only start another round.
          if (update.transactions.some((tr) => tr.annotation(synced))) return;
          written = update.state.doc.toString();
          target.content = written;
        }),
      ],
    });
  }

  const wantsPreview = (target: Doc) => !!target.preview && isMarkdown(target.path);

  /** Sets the language of the file, or the formatted view of a Markdown one. */
  async function loadLanguage(path: string) {
    if (previewing) {
      view?.dispatch({ effects: language.reconfigure(markdownPreview()) });
      return;
    }
    const match = languageFor(baseName(path));
    const support = await match?.load();
    // The user may have switched file while the language was loading.
    // No language clears the one of an old name.
    if (current === path && !previewing) {
      view?.dispatch({ effects: language.reconfigure(support ?? []) });
    }
  }

  function show(target: Doc) {
    if (!view) return;
    const preview = wantsPreview(target);
    if (target.path === current) {
      if (preview === previewing) return;
      // Same file, other mode: text, cursor and undo history stay.
      previewing = preview;
      void loadLanguage(current);
      view.focus();
      return;
    }
    if (current && open.includes(current)) states.set(current, view.state);
    current = target.path;
    previewing = preview;
    // Another view of the same file may have changed it while this one was elsewhere.
    let state = states.get(current);
    if (state && state.doc.toString() !== target.content) {
      state = state.update({
        changes: difference(state.doc.toString(), target.content),
        annotations: Transaction.addToHistory.of(false),
      }).state;
    }
    view.setState(state ?? createState(target));
    written = target.content;
    // A cached state may predate the last Alt+Z or settings change.
    view.dispatch({ effects: settings() });
    loadLanguage(current);
    void loadIndent(current);
    view.focus();
  }

  onMount(() => {
    view = new EditorView({ parent: host });
    show(doc);
    return () => view?.destroy();
  });

  $effect(() => {
    // Forget closed files, so reopening one reads it again.
    for (const path of states.keys()) if (!open.includes(path)) states.delete(path);
    show(doc);
  });

  // The text may change from outside, for example in the other pane of a split view.
  $effect(() => {
    const text = doc.content;
    // The text this editor has just written: the same string, compared at no cost.
    if (!view || doc.path !== current || text === written) return;
    const now = view.state.doc.toString();
    if (now === text) return;
    view.dispatch({
      changes: difference(now, text),
      annotations: [Transaction.addToHistory.of(false), synced.of(true)],
    });
    written = text;
  });

  $effect(() => {
    wrap = prefs.wordWrap;
    dots = prefs.showWhitespace;
    view?.dispatch({ effects: settings() });
  });

  $effect(() => {
    // The editor must measure the lines again after a new font size.
    void prefs.fontSize;
    view?.requestMeasure();
  });
</script>

<div class="editor" bind:this={host} style:--editor-font-size="{prefs.fontSize}px"></div>

<style>
  .editor {
    height: 100%;
    min-height: 0;
  }
  .editor :global(.cm-editor) {
    height: 100%;
  }
  .editor :global(.cm-editor.cm-focused) {
    outline: none;
  }
</style>
