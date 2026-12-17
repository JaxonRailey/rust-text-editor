// Pure helpers for the Git panel: the change tree and the side-by-side diff.
import type { Change } from "./api";

export interface ChangeFolder {
  kind: "dir";
  name: string;
  /** Folder path relative to the repository root, with "/" separators. */
  path: string;
  children: ChangeNode[];
  /** Every change inside this folder, at any depth. */
  changes: Change[];
}

export interface ChangeFile {
  kind: "file";
  name: string;
  change: Change;
}

export type ChangeNode = ChangeFolder | ChangeFile;

/** Builds the folder tree of the changes, sorted like the file explorer. */
export function changeTree(changes: Change[]): ChangeNode[] {
  const root: ChangeFolder = { kind: "dir", name: "", path: "", children: [], changes: [] };
  for (const change of changes) {
    const parts = change.path.split(/[\\/]/).filter(Boolean);
    let folder = root;
    folder.changes.push(change);
    for (const part of parts.slice(0, -1)) {
      const path = folder.path ? `${folder.path}/${part}` : part;
      let next = folder.children.find(
        (n): n is ChangeFolder => n.kind === "dir" && n.name === part,
      );
      if (!next) {
        next = { kind: "dir", name: part, path, children: [], changes: [] };
        folder.children.push(next);
      }
      next.changes.push(change);
      folder = next;
    }
    folder.children.push({ kind: "file", name: parts.at(-1) ?? change.path, change });
  }
  const sort = (nodes: ChangeNode[]) => {
    nodes.sort(
      (a, b) =>
        Number(a.kind === "file") - Number(b.kind === "file") ||
        a.name.toLowerCase().localeCompare(b.name.toLowerCase()),
    );
    for (const n of nodes) if (n.kind === "dir") sort(n.children);
  };
  sort(root.children);
  return root.children;
}

/** One side of a diff row: `null` is filler where the other side has a line. */
export interface Side {
  no: number;
  text: string;
  kind: "same" | "add" | "del";
}

export type DiffRow =
  | { type: "line"; left: Side | null; right: Side | null }
  | { type: "hunk"; text: string };

/**
 * Splits a unified diff into aligned rows for two columns.
 * Returns `null` when the text is not a diff (a message such as "binary file").
 */
export function sideBySide(diff: string): DiffRow[] | null {
  const lines = diff.split("\n");
  if (lines.at(-1) === "") lines.pop();
  const rows: DiffRow[] = [];
  const hasHunks = lines.some((l) => l.startsWith("@@"));
  // An untracked file comes as "+" lines with no header.
  if (!hasHunks && !(lines.length && lines.every((l) => l.startsWith("+")))) return null;

  let oldNo = 1;
  let newNo = 1;
  let inHunk = !hasHunks;
  let dels: Side[] = [];
  let adds: Side[] = [];
  const flush = () => {
    for (let i = 0; i < Math.max(dels.length, adds.length); i++) {
      rows.push({ type: "line", left: dels[i] ?? null, right: adds[i] ?? null });
    }
    dels = [];
    adds = [];
  };

  for (const line of lines) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/.exec(line);
    if (hunk) {
      flush();
      oldNo = Number(hunk[1]);
      newNo = Number(hunk[2]);
      inHunk = true;
      // With full context there is one hunk: its header adds nothing.
      if (rows.length || oldNo > 1 || newNo > 1) rows.push({ type: "hunk", text: line });
      continue;
    }
    if (!inHunk || line.startsWith("\\")) continue;
    const body = line.slice(1).replace(/\r$/, "");
    if (line.startsWith("-")) dels.push({ no: oldNo++, text: body, kind: "del" });
    else if (line.startsWith("+")) adds.push({ no: newNo++, text: body, kind: "add" });
    else {
      flush();
      rows.push({
        type: "line",
        left: { no: oldNo++, text: body, kind: "same" },
        right: { no: newNo++, text: body, kind: "same" },
      });
    }
  }
  flush();
  return rows;
}
