import type { SvelteSet } from "svelte/reactivity";
import type { Entry } from "./api";

/** The name being typed in the explorer: a new file or folder in `dir`, or a rename. */
export type Editing =
  | { kind: "create"; dir: string; folder: boolean }
  | { kind: "rename"; path: string };

/** What every row of the explorer shares. */
export interface Tree {
  readonly editing: Editing | null;
  /** Why the last name was refused. */
  readonly nameError: string;
  /** Paths of the open folders. It survives renames and moves. */
  readonly expanded: SvelteSet<string>;
  /** Folder under the dragged item, when it can be dropped there. */
  readonly dropDir: string | null;
  /** Path of the row last clicked or focused: new items are made in its folder. */
  readonly selected: string | null;
  select(entry: Entry): void;
  dragStart(event: PointerEvent, entry: Entry): void;
  submit(name: string): void;
  cancel(): void;
  menu(event: MouseEvent, entry: Entry): void;
  key(event: KeyboardEvent, entry: Entry): void;
}
