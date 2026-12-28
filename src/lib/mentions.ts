// Whether the text of a question names a file. A file that is not named is never sent,
// so a name counts only as a whole: "domain.rs" does not name "main.rs".

/** Letters that can be part of a file name; a dot counts only when a letter follows. */
const inName = (text: string, at: number) =>
  /[\p{L}\p{N}_-]/u.test(text[at] ?? "") ||
  (text[at] === "." && /[\p{L}\p{N}_]/u.test(text[at + 1] ?? ""));

/**
 * What stands before a path in a sentence: a space, a quote, a bracket, "@", the "**" of
 * Markdown... Not "+" and "#", which file names may hold.
 */
const STOP = /[\s"'`´«»“”‘’()[\]{}<>,;:@=|*?—–…]/;

/** Names without extension that are not words of a sentence, in lower case. */
const KNOWN = new Set(["dockerfile", "makefile"]);

/**
 * True when `question` names the file at `path`: by its whole path, by the last part of it
 * ("lib/a.ts" for "src/lib/a.ts") or by its file name alone. A path written in the question
 * names only the files it leads to: "a/index.ts" does not name "b/index.ts".
 * `path` is relative to `root` for the files of the project, else absolute.
 */
export function mentions(question: string, path: string, root: string | null = null) {
  const original = question.replaceAll("\\", "/");
  let text = original.toLowerCase();
  // Lower case may change the length of a few letters: then the case is not compared.
  let cased = text.length === original.length ? original : text;
  if (root) {
    const folder = `${root.replaceAll("\\", "/").replace(/\/+$/, "").toLowerCase()}/`;
    for (let at = text.indexOf(folder); at >= 0; at = text.indexOf(folder, at)) {
      text = text.slice(0, at) + text.slice(at + folder.length);
      cased = cased.slice(0, at) + cased.slice(at + folder.length);
    }
  }
  const whole = path.replaceAll("\\", "/");
  const full = whole.toLowerCase();
  const base = full.slice(full.lastIndexOf("/") + 1);
  if (!base) return false;
  for (let at = text.indexOf(base); at >= 0; at = text.indexOf(base, at + 1)) {
    const end = at + base.length;
    if (inName(text, end) || text[end] === "/") continue;
    // The whole path, which may hold spaces.
    const start = end - full.length;
    if (full !== base && start >= 0 && text.startsWith(full, start)) {
      if (start === 0 || STOP.test(text[start - 1])) return true;
    }
    let from = at;
    while (from > 0 && !STOP.test(text[from - 1])) from--;
    const before = text.slice(from, at).replace(/^(\.\/)+/, "");
    // A path from another disk, or a web address: only the whole path counts.
    if (before[0] === "/" && text[from - 1] === ":") continue;
    if (before) {
      if (before.endsWith("/") && `/${full}`.endsWith(`/${before.replace(/^\/+/, "")}${base}`)) return true;
      continue;
    }
    // A name such as LICENSE is also a word: it counts only as the file writes it.
    const name = whole.slice(whole.length - base.length);
    if (base.includes(".") || KNOWN.has(base) || text[from - 1] === "@") return true;
    if (name !== base && cased.slice(at, end) === name) return true;
  }
  return false;
}
