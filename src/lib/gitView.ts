// Pure helpers for the views of Git: the change tree and the letters of the changes.
import type { Change } from "./api";

/** Porcelain codes of the files with a merge conflict. */
const CONFLICTS = new Set(["DD", "AU", "UD", "UA", "DU", "AA", "UU"]);
export const isConflict = (code: string) => CONFLICTS.has(code);

const LABELS: Record<string, [string, string, string]> = {
  M: ["M", "modified", "Modificato"],
  T: ["T", "modified", "Tipo cambiato"],
  A: ["A", "added", "Aggiunto"],
  D: ["D", "deleted", "Eliminato"],
  R: ["R", "renamed", "Rinominato"],
  C: ["C", "renamed", "Copiato"],
  U: ["!", "deleted", "In conflitto"],
  "?": ["U", "added", "Non tracciato"],
};

/** Letter, colour class and description of a porcelain status code. */
export function changeBadge(code: string): [string, string, string] {
  const key = isConflict(code) ? "U" : (code.trim()[0] ?? "M");
  return LABELS[key] ?? [code.trim(), "modified", code];
}

/** What to know after a branch with a remote one has a new name. */
export const renamedNote = (left: string) =>
  `Sul remote resta ${left}, con il nome vecchio. Il prossimo Push crea il branch con il nome nuovo.`;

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

/** Files grouped under the whole path of their folder; "" is the root of the repository. */
export interface FileGroup<T> {
  path: string;
  files: T[];
}

/** Groups files by folder: the root first, then the folders, each one before those it contains. */
export function groupByFolder<T extends { path: string }>(files: T[], limit = Infinity): FileGroup<T>[] {
  const sorted = files
    .map((file) => ({ file, parts: file.path.toLowerCase().split("/") }))
    .sort((a, b) => {
      for (let i = 0; ; i++) {
        const [lastA, lastB] = [i === a.parts.length - 1, i === b.parts.length - 1];
        // In a folder its own files come before its folders.
        if (lastA !== lastB) return lastA ? -1 : 1;
        const order = a.parts[i].localeCompare(b.parts[i]);
        if (order || lastA) return order;
      }
    });
  const groups = new Map<string, FileGroup<T>>();
  for (const { file } of sorted.slice(0, limit)) {
    const path = file.path.slice(0, Math.max(0, file.path.lastIndexOf("/")));
    const group = groups.get(path);
    if (group) group.files.push(file);
    else groups.set(path, { path, files: [file] });
  }
  return [...groups.values()];
}

/** Builds the folder tree of the changes, sorted like the file explorer. */
export function changeTree(changes: Change[]): ChangeNode[] {
  const root: ChangeFolder = { kind: "dir", name: "", path: "", children: [], changes: [] };
  // Folders by path: a lookup in the children would be slow with many untracked files.
  const folders = new Map<string, ChangeFolder>([["", root]]);
  for (const change of changes) {
    const parts = change.path.split(/[\\/]/).filter(Boolean);
    let folder = root;
    folder.changes.push(change);
    for (const part of parts.slice(0, -1)) {
      const path = folder.path ? `${folder.path}/${part}` : part;
      let next = folders.get(path);
      if (!next) {
        next = { kind: "dir", name: part, path, children: [], changes: [] };
        folder.children.push(next);
        folders.set(path, next);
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
