// The editor setup and the VS Code bindings that CodeMirror lacks or binds differently.
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
} from "@codemirror/autocomplete";
import {
  cursorMatchingBracket,
  defaultKeymap,
  history,
  historyKeymap,
  indentLess,
  indentMore,
  lineComment,
  lineUncomment,
  selectLine,
  selectParentSyntax,
  undoSelection,
} from "@codemirror/commands";
import {
  bracketMatching,
  defaultHighlightStyle,
  foldAll,
  foldCode,
  foldGutter,
  foldKeymap,
  getIndentUnit,
  indentOnInput,
  indentUnit,
  syntaxHighlighting,
  unfoldAll,
  unfoldCode,
} from "@codemirror/language";
import { lintKeymap } from "@codemirror/lint";
import { editorHighlight } from "./editorTheme";
import {
  getSearchQuery,
  gotoLine,
  highlightSelectionMatches,
  openSearchPanel,
  searchKeymap,
  searchPanelOpen,
  selectMatches,
  selectNextOccurrence,
  selectSelectionMatches,
} from "@codemirror/search";
import { countColumn, EditorSelection, EditorState, Prec } from "@codemirror/state";
import {
  crosshairCursor,
  drawSelection,
  dropCursor,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  highlightSpecialChars,
  keymap,
  lineNumbers,
  rectangularSelection,
  ViewPlugin,
  type ViewUpdate,
  type Command,
  type KeyBinding,
} from "@codemirror/view";

/** Ctrl+Shift+Enter: a new line above, with the same indentation. */
const insertLineAbove: Command = ({ state, dispatch }) => {
  dispatch(
    state.update(
      state.changeByRange((range) => {
        const line = state.doc.lineAt(range.head);
        const indent = /^[ \t]*/.exec(line.text)![0];
        return {
          changes: { from: line.from, insert: indent + "\n" },
          range: EditorSelection.cursor(line.from + indent.length),
        };
      }),
      { scrollIntoView: true, userEvent: "input" },
    ),
  );
  return true;
};

/** Ctrl+F2 and Ctrl+Shift+L: select every occurrence of the selection or current word. */
const selectAllOccurrences: Command = (view) => {
  if (view.state.selection.main.empty && !selectNextOccurrence(view)) return false;
  return selectSelectionMatches(view);
};

/** Shift+Alt+I: one cursor at the end of each selected line. */
const cursorsAtLineEnds: Command = (view) => {
  const { doc, selection } = view.state;
  const ends = new Set<number>();
  for (const { from, to } of selection.ranges) {
    const first = doc.lineAt(from).number;
    let last = doc.lineAt(to).number;
    // A selection ending at the start of a line does not include that line.
    if (last > first && doc.line(last).from === to) last--;
    for (let n = first; n <= last; n++) ends.add(doc.line(n).to);
  }
  view.dispatch({
    selection: EditorSelection.create([...ends].map((pos) => EditorSelection.cursor(pos))),
  });
  return true;
};

/** Used where the file says nothing; the editor sets the indentation of each file. */
const INDENT = 4;

/** Tab: a tab, or spaces up to the next stop, as the file does; one level for selected lines. */
const insertIndent: Command = (view) => {
  const { state } = view;
  if (state.selection.ranges.some((range) => !range.empty)) return indentMore(view);
  const size = getIndentUnit(state);
  const tabs = state.facet(indentUnit).startsWith("\t");
  view.dispatch(
    state.changeByRange((range) => {
      const line = state.doc.lineAt(range.head);
      const column = countColumn(line.text, state.tabSize, range.head - line.from);
      const spaces = tabs ? "\t" : " ".repeat(size - (column % size));
      return {
        changes: { from: range.head, insert: spaces },
        range: EditorSelection.cursor(range.head + spaces.length),
      };
    }),
    { scrollIntoView: true, userEvent: "input" },
  );
  return true;
};

const replace: Command = (view) => {
  openSearchPanel(view);
  view.dom.querySelector<HTMLInputElement>(".cm-search input[name=replace]")?.focus();
  return true;
};

const scroll =
  (lines: number, page = false): Command =>
  (view) => {
    view.scrollDOM.scrollTop +=
      lines * (page ? view.scrollDOM.clientHeight : view.defaultLineHeight);
    return true;
  };

/** Toggles a checkbox of the find panel: "case", "re" or "word". */
const findOption =
  (name: string): Command =>
  (view) => {
    const box = view.dom.querySelector<HTMLInputElement>(`.cm-search input[name=${name}]`);
    box?.click();
    return !!box;
  };

const inFind = (key: string, run: Command): KeyBinding => ({
  key,
  run,
  scope: "editor search-panel",
});

const vscodeKeymap: KeyBinding[] = [
  inFind("Mod-g", gotoLine),
  inFind("Mod-h", replace),
  inFind("Alt-Enter", selectMatches),
  inFind("Alt-c", findOption("case")),
  inFind("Alt-r", findOption("re")),
  inFind("Alt-w", findOption("word")),
  { key: "Mod-Shift-Enter", run: insertLineAbove },
  { key: "Mod-l", run: selectLine, preventDefault: true },
  { key: "Mod-F2", run: selectAllOccurrences },
  { key: "Mod-Shift-l", run: selectAllOccurrences, preventDefault: true },
  { key: "Shift-Alt-i", run: cursorsAtLineEnds },
  { key: "Mod-ArrowUp", run: scroll(-1), preventDefault: true },
  { key: "Mod-ArrowDown", run: scroll(1), preventDefault: true },
  { key: "Alt-PageUp", run: scroll(-1, true) },
  { key: "Alt-PageDown", run: scroll(1, true) },
  { key: "Shift-Alt-ArrowRight", run: selectParentSyntax, preventDefault: true },
  { key: "Shift-Alt-ArrowLeft", run: undoSelection, preventDefault: true },
  { key: "Mod-Shift-\\", run: cursorMatchingBracket },
];

/** Editor commands reached with a Ctrl+K chord, keyed by the second key. */
export const chordCommands: Partial<Record<string, Command>> = {
  "ctrl+c": lineComment,
  "ctrl+u": lineUncomment,
  "ctrl+0": foldAll,
  "ctrl+j": unfoldAll,
  "ctrl+l": (view) => unfoldCode(view) || foldCode(view),
  "ctrl+x": (view) => {
    const changes = [];
    for (let n = 1; n <= view.state.doc.lines; n++) {
      const line = view.state.doc.line(n);
      const spaces = /[ \t]+$/.exec(line.text);
      if (spaces) changes.push({ from: line.from + spaces.index, to: line.to });
    }
    view.dispatch({ changes, userEvent: "delete" });
    return true;
  },
};

/** Matches counted at most, so a large file stays quick. */
const COUNT_LIMIT = 1000;

/** "3 di 12" next to the fields of the find panel. */
const matchCount = ViewPlugin.fromClass(
  class {
    update(update: ViewUpdate) {
      // Counting walks up to 1000 matches: only when the panel is open and the text,
      // the selection or the query has changed, not at every scroll or focus.
      if (!searchPanelOpen(update.state)) return;
      const changed =
        update.docChanged ||
        update.selectionSet ||
        !searchPanelOpen(update.startState) ||
        getSearchQuery(update.state) !== getSearchQuery(update.startState);
      if (!changed && update.view.dom.querySelector(".cm-match-count")) return;
      // An existing label changes at once; a panel just opened is drawn after this update.
      const shown = update.view.dom.querySelector(".cm-match-count");
      if (shown) {
        const text = describe(update.view);
        if (shown.textContent !== text) shown.textContent = text;
        return;
      }
      update.view.requestMeasure({
        key: this,
        read: (view) => view.dom.querySelector(".cm-search"),
        write: (panel, view) => {
          if (!panel) return;
          if (panel.querySelector(".cm-match-count")) return;
          const label = document.createElement("span");
          label.className = "cm-match-count";
          label.textContent = describe(view);
          panel.querySelector("input[name=search]")?.after(label);
        },
      });
    }
  },
);

function describe({ state }: EditorView) {
  const query = getSearchQuery(state);
  if (!query.search) return "";
  if (!query.valid) return "Espressione non valida";
  const { from, to } = state.selection.main;
  const cursor = query.getCursor(state);
  let total = 0;
  let current = 0;
  for (let next = cursor.next(); !next.done && total < COUNT_LIMIT; next = cursor.next()) {
    total++;
    if (next.value.from === from && next.value.to === to) current = total;
  }
  if (!total) return "Nessun risultato";
  const many = total === COUNT_LIMIT ? `${total}+` : String(total);
  if (current) return `${current} di ${many}`;
  return total === 1 ? "1 risultato" : `${many} risultati`;
}

/** The find and go-to-line panels in Italian. */
const italian = EditorState.phrases.of({
  Find: "Cerca",
  Replace: "Sostituisci",
  next: "successivo",
  previous: "precedente",
  all: "seleziona tutti",
  "match case": "maiuscole",
  regexp: "regex",
  "by word": "parola intera",
  replace: "sostituisci",
  "replace all": "sostituisci tutti",
  close: "chiudi",
  "Go to line": "Vai alla riga",
  go: "vai",
  "current match": "risultato corrente",
  "on line": "alla riga",
  "replaced $ matches": "$ corrispondenze sostituite",
  "replaced match on line $": "sostituita la corrispondenza alla riga $",
});

// Same content as CodeMirror's `basicSetup`, except for Ctrl+Alt+[ and Ctrl+Alt+]:
// on an Italian keyboard those are AltGr, which must type "[" and "]".
export const editorSetup = [
  lineNumbers(),
  highlightActiveLineGutter(),
  highlightSpecialChars(),
  history(),
  foldGutter(),
  drawSelection(),
  dropCursor(),
  EditorState.allowMultipleSelections.of(true),
  indentOnInput(),
  editorHighlight,
  syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
  bracketMatching(),
  closeBrackets(),
  autocompletion(),
  rectangularSelection(),
  crosshairCursor(),
  highlightActiveLine(),
  highlightSelectionMatches(),
  matchCount,
  italian,
  // Dimmer whitespace dots are in editorTheme.ts.
  indentUnit.of(" ".repeat(INDENT)),
  EditorState.tabSize.of(INDENT),
  EditorView.clickAddsSelectionRange.of((event) => event.altKey),
  Prec.high(keymap.of(vscodeKeymap)),
  keymap.of([
    ...closeBracketsKeymap,
    ...defaultKeymap,
    ...searchKeymap,
    ...historyKeymap,
    ...foldKeymap.filter((binding) => !binding.key?.startsWith("Ctrl-Alt-")),
    ...completionKeymap,
    ...lintKeymap,
    { key: "Tab", run: insertIndent, shift: indentLess },
  ]),
];
