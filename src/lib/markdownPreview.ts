// The "Anteprima" mode of Markdown files. The text in the editor stays Markdown:
// the syntax is only hidden and styled, so editing never rewrites the file.
import { markdown, markdownKeymap, markdownLanguage } from "@codemirror/lang-markdown";
import { syntaxTree } from "@codemirror/language";
import {
  EditorState,
  Prec,
  RangeSet,
  StateField,
  Transaction,
  type Range,
} from "@codemirror/state";
import { Decoration, EditorView, keymap, WidgetType, type DecorationSet } from "@codemirror/view";
import { allLanguages } from "./languages";
import { renderMarkdown } from "./markdown";

export const isMarkdown = (path: string) => /\.(md|markdown)$/i.test(path);

class Bullet extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const dot = document.createElement("span");
    dot.className = "md-bullet";
    dot.textContent = "•";
    return dot;
  }
}

class Checkbox extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  eq(other: Checkbox) {
    return other.checked === this.checked;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = "md-task";
    box.checked = this.checked;
    box.addEventListener("mousedown", (event) => event.preventDefault());
    box.addEventListener("click", (event) => {
      event.preventDefault();
      // The position is read now: the text above may have changed.
      const from = view.posAtDOM(box);
      const mark = view.state.sliceDoc(from, from + 3);
      if (!/^\[[ xX]\]$/.test(mark)) return;
      view.dispatch({
        changes: { from: from + 1, to: from + 2, insert: mark[1] === " " ? "x" : " " },
        userEvent: "input",
      });
    });
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

class Rule extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const line = document.createElement("span");
    line.className = "md-hr";
    return line;
  }
  ignoreEvent() {
    return false;
  }
}

/** A rendered table. A click puts the cursor inside, which shows its source. */
class Table extends WidgetType {
  constructor(readonly source: string) {
    super();
  }
  eq(other: Table) {
    return other.source === this.source;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("div");
    box.className = "md-table";
    box.title = "Clic per modificare la tabella";
    // `renderMarkdown` shows raw HTML as text and refuses unsafe links.
    box.innerHTML = renderMarkdown(this.source);
    box.addEventListener("mousedown", (event) => {
      event.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(box) } });
      view.focus();
    });
    box.addEventListener("click", (event) => event.preventDefault());
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

interface Preview {
  decorations: DecorationSet;
  /** Hidden syntax: the cursor moves over it as one character. */
  hidden: DecorationSet;
}

const hide = Decoration.replace({});

function build(state: EditorState): Preview {
  const all: Range<Decoration>[] = [];
  const hidden: Range<Decoration>[] = [];
  const { doc } = state;

  /** True when the cursor or a selection is on one of these lines. */
  const touched = (from: number, to: number) => {
    const first = doc.lineAt(from).from;
    const last = doc.lineAt(to).to;
    return state.selection.ranges.some((r) => r.from <= last && r.to >= first);
  };
  const conceal = (from: number, to: number, deco = hide) => {
    if (to <= from) return;
    all.push(deco.range(from, to));
    hidden.push(deco.range(from, to));
  };
  const style = (from: number, to: number, name: string, title?: string) => {
    if (to > from) {
      const attributes = title ? { title } : undefined;
      all.push(Decoration.mark({ class: name, attributes }).range(from, to));
    }
  };
  const lines = (from: number, to: number, name: string) => {
    for (let n = doc.lineAt(from).number; n <= doc.lineAt(to).number; n++) {
      all.push(Decoration.line({ class: name }).range(doc.line(n).from));
    }
  };
  /** The mark and the spaces that follow it. */
  const withSpace = (to: number) => {
    let end = to;
    while (/[ \t]/.test(doc.sliceString(end, end + 1))) end++;
    return end;
  };

  syntaxTree(state).iterate({
    enter(ref) {
      const { name, from, to } = ref;
      const node = ref.node;
      const heading = /^(?:ATX|Setext)Heading(\d)$/.exec(name);
      if (heading) {
        lines(from, to, `md-h md-h${heading[1]}`);
        return;
      }
      switch (name) {
        case "HeaderMark": {
          const parent = node.parent!;
          if (parent.name.startsWith("Setext")) conceal(from, to);
          // "# " at the start, or the optional closing "#".
          else if (from === parent.from) conceal(from, withSpace(to));
          else conceal(from, to);
          return;
        }
        case "Emphasis":
          style(from, to, "md-em");
          return;
        case "StrongEmphasis":
          style(from, to, "md-strong");
          return;
        case "Strikethrough":
          style(from, to, "md-strike");
          return;
        case "InlineCode":
          style(from, to, "md-code");
          return;
        case "EmphasisMark":
        case "StrikethroughMark":
          conceal(from, to);
          return;
        case "CodeMark":
          if (node.parent?.name === "InlineCode") conceal(from, to);
          return;
        case "Escape":
          conceal(from, from + 1);
          return;
        case "Link":
        case "Image": {
          const marks = node.getChildren("LinkMark");
          const url = node.getChild("URL");
          // Reference links stay as written.
          if (marks.length < 2 || !url) return;
          const image = name === "Image";
          conceal(from, marks[0].to);
          conceal(marks[1].from, to);
          style(
            marks[0].to,
            marks[1].from,
            image ? "md-image" : "md-link",
            doc.sliceString(url.from, url.to),
          );
          return false;
        }
        case "Blockquote":
          lines(from, to, "md-quote");
          return;
        case "QuoteMark":
          conceal(from, withSpace(to));
          return;
        case "ListMark": {
          const task = node.parent?.getChild("Task");
          if (task) conceal(from, withSpace(to));
          else if (node.parent?.parent?.name === "BulletList") {
            conceal(from, to, Decoration.replace({ widget: new Bullet() }));
          }
          return;
        }
        case "TaskMarker": {
          const checked = doc.sliceString(from, to).toLowerCase() === "[x]";
          conceal(from, to, Decoration.replace({ widget: new Checkbox(checked) }));
          return;
        }
        case "HorizontalRule":
          if (!touched(from, to)) conceal(from, to, Decoration.replace({ widget: new Rule() }));
          return;
        case "FencedCode": {
          lines(from, to, "md-fence");
          const first = doc.lineAt(from);
          const last = doc.lineAt(to);
          // The fences show up on their own line, so they can be typed and changed.
          if (!touched(from, from)) conceal(from, first.to);
          const closed = node.getChildren("CodeMark").length > 1;
          if (closed && !touched(to, to)) conceal(Math.max(last.from, from), to);
          return;
        }
        case "Table": {
          if (touched(from, to)) {
            lines(from, to, "md-table-source");
            return false;
          }
          const start = doc.lineAt(from).from;
          const end = doc.lineAt(to).to;
          const widget = new Table(doc.sliceString(start, end));
          all.push(Decoration.replace({ widget, block: true }).range(start, end));
          return false;
        }
      }
    },
  });
  return { decorations: Decoration.set(all, true), hidden: RangeSet.of(hidden, true) };
}

const previewField = StateField.define<Preview>({
  create: build,
  update(value, tr) {
    const changed =
      tr.docChanged || tr.selection || syntaxTree(tr.state) !== syntaxTree(tr.startState);
    return changed ? build(tr.state) : value;
  },
  provide: (field) => [
    EditorView.decorations.from(field, (value) => value.decorations),
    EditorView.atomicRanges.of((view) => view.state.field(field).hidden),
  ],
});

/** Where the text of a line starts, after its hidden mark; null without one. */
function contentStart(state: EditorState, pos: number) {
  const { hidden } = state.field(previewField);
  const line = state.doc.lineAt(pos);
  let end = line.from + /^[ \t]*/.exec(line.text)![0].length;
  let marked = false;
  for (let moved = true; moved; ) {
    moved = false;
    hidden.between(end, end, (from, to) => {
      if (from !== end) return;
      end = to;
      while (end < line.to && /[ \t]/.test(state.sliceDoc(end, end + 1))) end++;
      moved = marked = true;
    });
  }
  return marked ? end : null;
}

/**
 * A hidden mark such as "- " or "# " has no visible width: text typed or pasted
 * in front of it goes after it, or the list or heading would be lost.
 */
const typeAfterMark = EditorState.transactionFilter.of((tr) => {
  if (!tr.docChanged || !tr.isUserEvent("input")) return tr;
  const inserted: { from: number; to: number; text: string }[] = [];
  tr.changes.iterChanges((from, to, _from, _to, text) =>
    inserted.push({ from, to, text: text.toString() }),
  );
  const [change] = inserted;
  if (inserted.length !== 1 || change.from !== change.to || change.text.startsWith("\n")) return tr;
  const start = contentStart(tr.startState, change.from);
  if (start === null || change.from >= start) return tr;
  return {
    changes: { from: start, insert: change.text },
    selection: { anchor: start + change.text.length },
    userEvent: tr.annotation(Transaction.userEvent),
    scrollIntoView: true,
  };
});

const INLINE = /^(Emphasis|StrongEmphasis|Strikethrough|InlineCode|Link)$/;

/**
 * Backspace and Delete next to a hidden inline mark remove the visible
 * character beyond it, so the formatting stays.
 */
const deleteBeyondMarks = (forward: boolean) => (view: EditorView) => {
  const { state } = view;
  const { main } = state.selection;
  if (!main.empty || state.selection.ranges.length > 1) return false;
  const { hidden } = state.field(previewField);
  let pos = main.head;
  let skipped = false;
  for (let moved = true; moved; ) {
    moved = false;
    hidden.between(pos, pos, (from, to) => {
      if ((forward ? from : to) !== pos) return;
      let node = syntaxTree(state).resolveInner(from, 1);
      while (node.parent && !INLINE.test(node.name)) node = node.parent;
      if (!INLINE.test(node.name)) return;
      pos = forward ? to : from;
      moved = skipped = true;
    });
  }
  const line = state.doc.lineAt(pos);
  if (!skipped || (forward ? pos >= line.to : pos <= line.from)) return false;
  const [from, to] = forward ? [pos, pos + 1] : [pos - 1, pos];
  view.dispatch({
    changes: { from, to },
    selection: { anchor: from },
    userEvent: forward ? "delete.forward" : "delete.backward",
  });
  return true;
};

const previewTheme = EditorView.theme({
  ".cm-scroller": { fontFamily: "var(--font-ui)", lineHeight: "1.8" },
  ".cm-gutters": { display: "none" },
  ".cm-content": { maxWidth: "820px", margin: "0 auto", padding: "20px 24px 40vh" },
  ".cm-line": { padding: "0 8px" },
  ".cm-activeLine": { backgroundColor: "transparent" },
  ".cm-highlightSpace": { backgroundImage: "none" },
  ".md-h": { fontWeight: "600", lineHeight: "1.35", paddingTop: "8px" },
  // The source highlighter underlines headings.
  ".md-h *": { textDecoration: "none", color: "var(--text)" },
  ".md-h1": { fontSize: "1.8em", borderBottom: "1px solid var(--line-2)" },
  ".md-h2": { fontSize: "1.45em", borderBottom: "1px solid var(--line)" },
  ".md-h3": { fontSize: "1.2em" },
  ".md-h4, .md-h5, .md-h6": { fontSize: "1em" },
  ".md-strong": { fontWeight: "700" },
  ".md-em": { fontStyle: "italic" },
  ".md-strike": { textDecoration: "line-through" },
  ".md-code": {
    fontFamily: "var(--font-mono)",
    fontSize: "0.9em",
    background: "var(--bg-4)",
    borderRadius: "3px",
    padding: "1px 4px",
  },
  ".md-link, .md-link *": { color: "var(--accent)", textDecoration: "underline" },
  ".md-image": { color: "var(--muted)", border: "1px dashed var(--line-3)", padding: "0 6px" },
  ".md-bullet": { color: "var(--muted)" },
  ".md-task": { verticalAlign: "middle", margin: "0 6px 0 0" },
  ".md-hr": {
    display: "inline-block",
    width: "100%",
    verticalAlign: "middle",
    borderTop: "1px solid var(--line-3)",
  },
  ".md-quote": { borderLeft: "3px solid var(--line-3)", paddingLeft: "14px" },
  ".md-fence": {
    fontFamily: "var(--font-mono)",
    fontSize: "0.9em",
    background: "var(--bg-0)",
    paddingLeft: "14px",
  },
  ".md-table-source": { fontFamily: "var(--font-mono)", fontSize: "0.9em" },
  ".md-table table": { borderCollapse: "collapse", margin: "4px 8px", cursor: "text" },
  ".md-table th, .md-table td": {
    border: "1px solid var(--line-3)",
    padding: "4px 12px",
    textAlign: "left",
  },
  ".md-table th": { background: "var(--bg-3)" },
});

export function markdownPreview() {
  return [
    markdown({ base: markdownLanguage, codeLanguages: allLanguages }),
    previewField,
    typeAfterMark,
    Prec.highest(previewTheme),
    EditorView.lineWrapping,
    Prec.highest(
      keymap.of([
        { key: "Backspace", run: deleteBeyondMarks(false) },
        { key: "Delete", run: deleteBeyondMarks(true) },
        ...markdownKeymap.filter((b) => b.key === "Enter"),
      ]),
    ),
  ];
}
