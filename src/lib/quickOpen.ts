// "Open by name" (Ctrl+P): which files of the project match, the best first.

export interface Query {
  words: string[];
  /** From "name:12". */
  line: number | null;
}

export function parseQuery(text: string): Query {
  const [, name, line] = /^(.*?)(?::(\d*))?$/s.exec(text.trim())!;
  return {
    words: name.toLowerCase().replaceAll("\\", "/").split(/\s+/).filter(Boolean),
    line: Number(line) || null,
  };
}

/** Whether the letters of `word` are all in `text`, in the same order. */
function inOrder(text: string, word: string) {
  let at = -1;
  for (const letter of word) if ((at = text.indexOf(letter, at + 1)) < 0) return false;
  return true;
}

/** How well a word finds a path in lower case: 0 is best, -1 is not at all. */
function rank(path: string, base: string, word: string) {
  const at = base.indexOf(word);
  if (at === 0) return base.length === word.length ? 0 : 1;
  if (at > 0) return /[^\p{L}\p{N}]/u.test(base[at - 1]) ? 2 : 3;
  if (path.includes(word)) return 4;
  if (inOrder(base, word)) return 5;
  return inOrder(path, word) ? 6 : -1;
}

export const MAX_SHOWN = 100;

/**
 * The files that match every word, by name first, then by folder, then with the letters only
 * in order ("gtpnl" finds "GitPanel"). At the same level those in `recent` come first, then
 * the short names. An empty question shows the recent files, then the others.
 */
export function findFiles(files: string[], words: string[], recent: string[] = []): string[] {
  const order = new Map(recent.map((path, i) => [path.toLowerCase(), i]));
  const found: { path: string; name: number; score: number; recent: number }[] = [];
  for (const path of files) {
    const lower = path.toLowerCase();
    const base = lower.slice(lower.lastIndexOf("/") + 1);
    let score = 0;
    for (const word of words) {
      const level = rank(lower, base, word);
      if (level < 0) {
        score = -1;
        break;
      }
      score += level;
    }
    if (score >= 0) found.push({ path, name: base.length, score, recent: order.get(lower) ?? Infinity });
  }
  const near = (a: number, b: number) => (a === b ? 0 : a - b);
  return found
    .sort(
      (a, b) =>
        a.score - b.score ||
        near(a.recent, b.recent) ||
        (words.length ? a.name - b.name : 0) ||
        a.path.length - b.path.length ||
        (a.path < b.path ? -1 : 1),
    )
    .slice(0, MAX_SHOWN)
    .map((f) => f.path);
}
