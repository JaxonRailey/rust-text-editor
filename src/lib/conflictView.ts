// Shows the conflicts of Git in the editor: a colour for each version, and over each
// conflict the buttons that choose what to keep.
import { StateField, type EditorState, type Extension, type Range, type Text } from "@codemirror/state";
import { Decoration, EditorView, WidgetType, type DecorationSet } from "@codemirror/view";
import { findConflicts, kept, type Choice, type Conflict } from "./conflicts";

interface Found {
  conflicts: Conflict[];
  marks: DecorationSet;
}

const NONE: Found = { conflicts: [], marks: Decoration.none };

/** The change that leaves only the chosen lines, as one step that Ctrl+Z undoes. */
export function resolution(doc: Text, conflict: Conflict, choice: Choice) {
  const text = kept(conflict, choice)
    .map(([from, to]) => doc.sliceString(doc.line(from).from, doc.line(to).to))
    .join("\n");
  const from = doc.line(conflict.start).from;
  const to = doc.line(conflict.end).to;
  // With nothing to keep, the empty line goes too.
  const all = !text && to < doc.length ? to + 1 : to;
  return { from, to: all, insert: text };
}

function choose(view: EditorView, dom: HTMLElement, choice: Choice) {
  const { doc } = view.state;
  const line = doc.lineAt(view.posAtDOM(dom)).number;
  const conflict = view.state.field(field).conflicts.find((c) => c.start === line);
  if (!conflict) return;
  view.dispatch({ changes: resolution(doc, conflict, choice), userEvent: "input.conflict" });
  view.focus();
}

class Buttons extends WidgetType {
  constructor(
    readonly current: string,
    readonly incoming: string,
  ) {
    super();
  }
  eq(other: Buttons) {
    return other.current === this.current && other.incoming === this.incoming;
  }
  toDOM(view: EditorView) {
    const bar = document.createElement("div");
    bar.className = "cm-conflict-bar";
    const add = (label: string, title: string, choice: Choice) => {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = label;
      button.title = title;
      // The click must not move the cursor first.
      button.onmousedown = (event) => event.preventDefault();
      button.onclick = () => choose(view, bar, choice);
      bar.append(button);
    };
    add("Tieni l'attuale", `Tiene solo la versione attuale (${this.current})`, "current");
    add("Tieni quella in arrivo", `Tiene solo la versione in arrivo (${this.incoming})`, "incoming");
    add("Tieni entrambe", "Tiene prima l'attuale, poi quella in arrivo", "both");
    return bar;
  }
  ignoreEvent() {
    return true;
  }
}

const mark = (name: string) => Decoration.line({ class: `cm-conflict-${name}` });
const [head, current, base, incoming] = ["head", "current", "base", "incoming"].map(mark);

function read(state: EditorState): Found {
  const { doc } = state;
  const conflicts = findConflicts(doc.iterLines());
  if (!conflicts.length) return NONE;
  const marks: Range<Decoration>[] = [];
  for (const c of conflicts) {
    const widget = new Buttons(c.current, c.incoming);
    marks.push(Decoration.widget({ widget, block: true, side: -1 }).range(doc.line(c.start).from));
    for (let n = c.start; n <= c.end; n++) {
      const kind =
        n === c.start || n === c.currentEnd || n === c.middle || n === c.end
          ? head
          : n < c.currentEnd ? current : n < c.middle ? base : incoming;
      marks.push(kind.range(doc.line(n).from));
    }
  }
  return { conflicts, marks: Decoration.set(marks, true) };
}

const field = StateField.define<Found>({
  create: read,
  update(found, tr) {
    if (!tr.docChanged) return found;
    // A text without conflicts is read again only when a mark is written in it.
    let written = !!found.conflicts.length;
    if (!written) {
      tr.changes.iterChanges((_a, _b, from, to) => {
        const line = tr.newDoc.lineAt(from).from;
        written ||= /^[<>=|]{7}/m.test(tr.newDoc.sliceString(line, Math.min(tr.newDoc.length, to + 8)));
      });
    }
    return written ? read(tr.state) : found;
  },
  provide: (f) => EditorView.decorations.from(f, (found) => found.marks),
});

export const conflictView: Extension = [
  field,
  EditorView.baseTheme({
    ".cm-conflict-bar": { display: "flex", gap: "14px", padding: "3px 6px", fontSize: "12px" },
    ".cm-conflict-bar button": { color: "var(--accent)", cursor: "pointer", fontFamily: "var(--font-ui)" },
    ".cm-conflict-bar button:hover": { textDecoration: "underline" },
    ".cm-conflict-head": { backgroundColor: "var(--bg-4)", color: "var(--muted)" },
    ".cm-conflict-current": { backgroundColor: "var(--add-bg)" },
    ".cm-conflict-base": { backgroundColor: "var(--bg-2)" },
    ".cm-conflict-incoming": { backgroundColor: "var(--accent-soft)" },
  }),
];
