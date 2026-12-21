// Chat commands, as in Cursor: "/name" in a question stands for the file
// `.agents/commands/name.md`. The text typed around it is sent after the file.
import type { ChatCommand } from "./api";

/** The "/word" under the caret, if the "/" starts the text or follows a space. */
export function slashWord(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const match = /(^|\s)\/([^\s/]*)$/.exec(before);
  return match ? { start: caret - match[2].length - 1, query: match[2] } : null;
}

/** The "@word" under the caret, if the "@" starts the text or follows a space. */
export function atWord(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const match = /(^|\s)@([^\s@]*)$/.exec(before);
  return match ? { start: caret - match[2].length - 1, query: match[2] } : null;
}

/** A command or a file named in the text, shown as a pill: the range of its characters. */
export interface Pill {
  start: number;
  end: number;
  kind: "command" | "file";
}

/**
 * The "/name" that is a command of the project and the "@path" that is a file of it
 * (paths in lower case). Other words are plain text. A folder is not a pill: while
 * its "@path/" is typed the user is still choosing inside it.
 */
export function findPills(text: string, commands: ChatCommand[], files: Set<string>): Pill[] {
  const names = new Set(commands.map((c) => c.name.toLowerCase()));
  const pills: Pill[] = [];
  for (const m of text.matchAll(/(^|\s)(?:@([^\s@]+)|\/([^\s/]+))(?=\s|$)/g)) {
    const start = m.index + m[1].length;
    const end = m.index + m[0].length;
    if (m[2] !== undefined) {
      if (files.has(m[2].replaceAll("\\", "/").toLowerCase())) pills.push({ start, end, kind: "file" });
    } else if (names.has(m[3].toLowerCase())) {
      pills.push({ start, end, kind: "command" });
    }
  }
  return pills;
}

/** The text cut at the pills: plain pieces (`kind` null) and pills. */
export function splitPills(text: string, pills: Pill[]): { text: string; kind: Pill["kind"] | null }[] {
  const parts: { text: string; kind: Pill["kind"] | null }[] = [];
  let at = 0;
  for (const p of pills) {
    if (p.start > at) parts.push({ text: text.slice(at, p.start), kind: null });
    parts.push({ text: text.slice(p.start, p.end), kind: p.kind });
    at = p.end;
  }
  if (at < text.length) parts.push({ text: text.slice(at), kind: null });
  return parts;
}

/** A file or a folder of the project, by its path with "/". */
export interface PathChoice {
  path: string;
  dir: boolean;
}

/** Every file and every folder that holds one, from the paths of the files. */
export function pathChoices(files: string[]): PathChoice[] {
  const dirs = new Set<string>();
  for (const file of files) {
    for (let at = file.indexOf("/"); at >= 0; at = file.indexOf("/", at + 1)) dirs.add(file.slice(0, at));
  }
  return [
    ...[...dirs].map((path) => ({ path, dir: true })),
    ...files.map((path) => ({ path, dir: false })),
  ];
}

const MAX_PATHS = 60;

/**
 * What to offer after the "@". With a "/" in the query the folder is walked: its direct
 * children whose name holds the rest. Without one, the whole project is searched by name,
 * those whose name starts with the query first.
 */
export function matchPaths(all: PathChoice[], query: string): PathChoice[] {
  const q = query.replaceAll("\\", "/").toLowerCase();
  const slash = q.lastIndexOf("/");
  const base = (path: string) => path.slice(path.lastIndexOf("/") + 1).toLowerCase();
  if (slash < 0 && q) {
    const rank = (c: PathChoice) => (base(c.path).startsWith(q) ? 0 : base(c.path).includes(q) ? 1 : 2);
    return all
      .filter((c) => c.path.toLowerCase().includes(q))
      .sort((a, b) => rank(a) - rank(b) || a.path.length - b.path.length || a.path.localeCompare(b.path))
      .slice(0, MAX_PATHS);
  }
  const parent = q.slice(0, slash + 1);
  const part = q.slice(slash + 1);
  return all
    .filter((c) => {
      const p = c.path.toLowerCase();
      if (!p.startsWith(parent)) return false;
      const rest = p.slice(parent.length);
      return !!rest && !rest.includes("/") && rest.includes(part);
    })
    .sort(
      (a, b) =>
        Number(b.dir) - Number(a.dir) ||
        Number(base(b.path).startsWith(part)) - Number(base(a.path).startsWith(part)) ||
        a.path.localeCompare(b.path),
    )
    .slice(0, MAX_PATHS);
}

/** A skill has a description of its own, a command does not. */
export const isSkill = (command: ChatCommand) => !!command.description;

/**
 * Commands and skills that contain the query. The menu shows them as two groups, commands
 * first; in each, those that start with the query come first.
 */
export function matchCommands(commands: ChatCommand[], query: string): ChatCommand[] {
  const q = query.toLowerCase();
  const rank = (c: ChatCommand) => {
    const at = c.name.toLowerCase().indexOf(q);
    return at < 0 ? -1 : at === 0 ? 0 : 1;
  };
  return commands
    .filter((c) => rank(c) >= 0)
    .sort((a, b) => Number(isSkill(a)) - Number(isSkill(b)) || rank(a) - rank(b));
}

/** First line of the command that says something: a title or the first sentence. */
export function summary(command: ChatCommand): string {
  if (command.description) return command.description.replace(/\s+/g, " ");
  const line = command.content.split(/\r?\n/).find((l) => l.replace(/^[#>\s*-]+/, "").trim());
  return (line ?? "").replace(/^[#>\s*-]+/, "").trim();
}

/**
 * Replaces each "/name" that is a command: its content goes first, then the rest of
 * the text. Other "/words" (paths, URLs) stay. Null when no command is used.
 */
export function expandCommands(text: string, commands: ChatCommand[]): string | null {
  const byName = new Map(commands.map((c) => [c.name.toLowerCase(), c]));
  const used: ChatCommand[] = [];
  const rest = text.replace(/(^|\s)\/([^\s/]+)(?=\s|$)/g, (all, space: string, name: string) => {
    const command = byName.get(name.toLowerCase());
    if (!command) return all;
    if (!used.includes(command)) used.push(command);
    return space;
  });
  if (!used.length) return null;
  return [...used.map((c) => c.content), rest.trim()].filter(Boolean).join("\n\n");
}
