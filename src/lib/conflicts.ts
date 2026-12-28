// The conflicts Git writes in a file:
//   <<<<<<< HEAD
//   the current version
//   ||||||| base          (only with some settings of Git)
//   =======
//   the version that arrives
//   >>>>>>> other-branch

/** Lines are numbered from 1. */
export interface Conflict {
  start: number;
  /** The line that ends the current version: "|||||||" or "=======". */
  currentEnd: number;
  middle: number;
  end: number;
  /** What Git calls the two versions, such as "HEAD" and "main". */
  current: string;
  incoming: string;
}

export type Choice = "current" | "incoming" | "both";

/** The complete conflicts of a text. An unfinished one is only text. */
export function findConflicts(lines: Iterable<string>): Conflict[] {
  const found: Conflict[] = [];
  let open: Partial<Conflict> | null = null;
  let number = 0;
  for (const line of lines) {
    number++;
    // Almost every line stops here.
    const first = line[0];
    if (first !== "<" && first !== "|" && first !== "=" && first !== ">") continue;
    if (line.startsWith("<<<<<<< ")) open = { start: number, current: line.slice(8).trim() };
    else if (!open) continue;
    else if (/^\|{7}( |$)/.test(line) && !open.currentEnd) open.currentEnd = number;
    else if (/^={7}\s*$/.test(line) && !open.middle) {
      open.middle = number;
      open.currentEnd ??= number;
    } else if (line.startsWith(">>>>>>> ") && open.middle) {
      found.push({ ...open, end: number, incoming: line.slice(8).trim() } as Conflict);
      open = null;
    }
  }
  return found;
}

/** First and last line to keep for a choice; an empty version has the last before the first. */
export function kept(conflict: Conflict, choice: Choice): [number, number][] {
  const current: [number, number] = [conflict.start + 1, conflict.currentEnd - 1];
  const incoming: [number, number] = [conflict.middle + 1, conflict.end - 1];
  const all = choice === "current" ? [current] : choice === "incoming" ? [incoming] : [current, incoming];
  return all.filter(([from, to]) => to >= from);
}
