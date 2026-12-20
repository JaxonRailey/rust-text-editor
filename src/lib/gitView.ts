// Pure helper for the Git panel: the change tree.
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
