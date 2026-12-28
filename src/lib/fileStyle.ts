// The indentation of a file and the options of Prettier: from `.editorconfig` and
// `.prettierrc`, or else from the text itself.

export interface Indent {
  tabs: boolean;
  /** Columns of one level. */
  size: number;
}

/** A configuration file found in the folder of a file or above it, the nearest first. */
export interface ConfigFile {
  dir: string;
  name: string;
  text: string;
}

const DEFAULT_SIZE = 4;

const slashes = (path: string) => path.replaceAll("\\", "/");
const fileName = (path: string) => slashes(path).split("/").pop() ?? path;

/** The indentation most lines use; null when the text has none. */
export function detectIndent(text: string): Indent | null {
  let tabs = 0;
  let spaces = 0;
  let last = 0;
  const steps = new Map<number, number>();
  for (const line of text.split("\n", 3000)) {
    const [lead] = /^[ \t]*/.exec(line)!;
    const rest = line.slice(lead.length);
    // Empty lines say nothing, and a " * " comment is aligned, not indented.
    if (!rest.trim() || (rest[0] === "*" && lead.length % 2)) continue;
    if (lead[0] === "\t") {
      tabs++;
      last = 0;
      continue;
    }
    if (lead.length > 1) spaces++;
    const step = lead.length - last;
    if (step > 1 && step <= 8) steps.set(step, (steps.get(step) ?? 0) + 1);
    last = lead.length;
  }
  if (tabs > spaces) return { tabs: true, size: DEFAULT_SIZE };
  let size = 0;
  for (const [step, count] of [...steps].sort((a, b) => a[0] - b[0])) {
    if (count > (steps.get(size) ?? 0)) size = step;
  }
  return size ? { tabs: false, size } : null;
}

/** A set of positions in the text: true where the pattern read so far can end. */
type Ends = boolean[];
/** One piece of a pattern: from where it can start to where it can end. */
type Piece = (text: string, from: Ends) => Ends;

/** A longer pattern or line is not read: no real one gets near it. */
const MAX_LINE = 4096;

const one = (accepts: (char: string) => boolean): Piece => (text, from) =>
  from.map((_, i) => i > 0 && from[i - 1] && accepts(text[i - 1]));

const many = (accepts: (char: string) => boolean): Piece => (text, from) => {
  const to = [...from];
  for (let i = 1; i < to.length; i++) to[i] ||= to[i - 1] && accepts(text[i - 1]);
  return to;
};

/** "**" followed by "/", which also stands for no folder at all. */
const folders: Piece = (text, from) => {
  let open = false;
  return from.map((start, i) => {
    const end = start || (open && text[i - 1] === "/");
    open ||= start;
    return end;
  });
};

/** A whole number, for "{1..9}". */
const integer: Piece = (text, from) => {
  let inside = false;
  return from.map((_, i) => {
    const start = i > 0 && (from[i - 1] || (i > 1 && from[i - 2] && text[i - 2] === "-"));
    inside = (inside || start) && /[0-9]/.test(text[i - 1]);
    return inside;
  });
};

const sequence = (pieces: Piece[]): Piece => (text, from) =>
  pieces.reduce((at, piece) => (at.includes(true) ? piece(text, at) : at), from);

const either = (options: Piece[]): Piece => (text, from) => {
  const ends = options.map((option) => option(text, from));
  return from.map((_, i) => ends.some((end) => end[i]));
};

/**
 * `*`, `**`, `?`, `[a-z]`, `{a,b}` and `{1..9}`, on a path with "/". Not a regular expression:
 * with many "*" that could take minutes, and the pattern comes from the files of the project.
 */
function globPieces(glob: string): Piece {
  const pieces: Piece[] = [];
  const literal = (c: string) => pieces.push(one((char) => char === c));
  for (let i = 0; i < glob.length; i++) {
    const c = glob[i];
    if (c === "\\" && i + 1 < glob.length) literal(glob[++i]);
    else if (c === "*") {
      if (glob[i + 1] !== "*") pieces.push(many((char) => char !== "/"));
      else if (glob[i + 2] === "/") {
        pieces.push(folders);
        i += 2;
      } else {
        pieces.push(many(() => true));
        i++;
      }
    } else if (c === "?") pieces.push(one((char) => char !== "/"));
    else if (c === "[") {
      const end = glob.indexOf("]", i + 2);
      if (end < 0) {
        literal(c);
        continue;
      }
      const set = glob.slice(i + 1, end).replace(/[\\[\]^]/g, "\\$&");
      const chars = new RegExp(set[0] === "!" ? `[^${set.slice(1)}]` : `[${set}]`, "i");
      pieces.push(one((char) => chars.test(char)));
      i = end;
    } else if (c === "{") {
      let depth = 1;
      let end = i + 1;
      const parts: string[] = [];
      let start = end;
      for (; end < glob.length && depth; end++) {
        if (glob[end] === "{") depth++;
        else if (glob[end] === "}") depth--;
        if (!depth || (depth === 1 && glob[end] === ",")) {
          parts.push(glob.slice(start, end));
          start = end + 1;
        }
      }
      if (depth) literal(c);
      else {
        if (parts.length > 1) pieces.push(either(parts.map(globPieces)));
        else if (/^-?\d+\.\.-?\d+$/.test(parts[0])) pieces.push(integer);
        else {
          literal("{");
          pieces.push(globPieces(parts[0]));
          literal("}");
        }
        i = end - 1;
      }
    } else literal(c);
  }
  return sequence(pieces);
}

/** A pattern without "/" is for the file name, in any folder; else for the path from `dir`. */
export function matchesGlob(glob: string, dir: string, path: string) {
  const folder = `${slashes(dir).replace(/\/+$/, "")}/`.toLowerCase();
  const file = slashes(path).toLowerCase();
  if (glob.length > MAX_LINE || !file.startsWith(folder)) return false;
  const text = glob.includes("/") ? file.slice(folder.length) : fileName(file);
  try {
    const start = Array.from({ length: text.length + 1 }, (_, i) => i === 0);
    return globPieces(glob.replace(/^\.?\//, "").toLowerCase())(text, start)[text.length];
  } catch {
    // A set with a range the wrong way round, such as [z-a].
    return false;
  }
}

/** The properties `.editorconfig` gives to a file: the nearest file and the last section win. */
export function editorConfig(files: ConfigFile[], path: string): Map<string, string> {
  const found: Map<string, string>[] = [];
  for (const { dir, name, text } of files) {
    if (name !== ".editorconfig") continue;
    const properties = new Map<string, string>();
    let top = true;
    let applies = false;
    let root = false;
    for (const raw of text.replace(/^\uFEFF/, "").split(/\r?\n/)) {
      const line = raw.trim();
      if (!line || line.length > MAX_LINE || line[0] === "#" || line[0] === ";") continue;
      const section = /^\[(.*)\]$/.exec(line);
      if (section) {
        top = false;
        applies = matchesGlob(section[1], dir, path);
        continue;
      }
      const pair = /^([^=:]+?)\s*[=:]\s*(.*?)(?:\s+[#;].*)?$/.exec(line);
      if (!pair) continue;
      const key = pair[1].toLowerCase();
      const value = pair[2].toLowerCase();
      if (top) root ||= key === "root" && value === "true";
      else if (applies) properties.set(key, value);
    }
    found.push(properties);
    if (root) break;
  }
  const all = new Map(found.reverse().flatMap((p) => [...p]));
  for (const [key, value] of all) if (value === "unset") all.delete(key);
  return all;
}

type Options = Record<string, unknown>;

/** The part of the indentation that `.editorconfig` decides, as options of Prettier. */
function editorOptions(properties: Map<string, string>): Options {
  const options: Options = {};
  const number = (key: string) => {
    const value = Number(properties.get(key));
    return Number.isInteger(value) && value > 0 && value <= 400 ? value : undefined;
  };
  const style = properties.get("indent_style");
  if (style === "tab" || style === "space") options.useTabs = style === "tab";
  const width = number("indent_size") ?? number("tab_width");
  if (width && width <= 16) options.tabWidth = width;
  const print = number("max_line_length");
  if (print) options.printWidth = print;
  return options;
}

/** A value of a simple YAML line. */
function scalar(text: string): unknown {
  const quoted = /^(["'])(.*)\1$/.exec(text);
  if (quoted) return quoted[2];
  if (text === "true" || text === "false") return text === "true";
  return text !== "" && !Number.isNaN(Number(text)) ? Number(text) : text;
}

/** Text of `.prettierrc`: JSON, or YAML with one "key: value" per line. Null for other YAML. */
function parsePrettier(name: string, text: string): Options | null {
  const source = text.replace(/^\uFEFF/, "").trim();
  if (source.startsWith("{") || name.endsWith(".json")) {
    try {
      return JSON.parse(source);
    } catch {
      throw new Error(`${name} non è un JSON valido.`);
    }
  }
  const options: Options = {};
  for (const line of source.split(/\r?\n/)) {
    if (!line.trim() || line.length > MAX_LINE || /^\s*#|^---/.test(line)) continue;
    const pair = /^([A-Za-z]\w*):\s*(.*?)(?:\s+#.*)?$/.exec(line);
    // Lists and nested values, such as "overrides", need a real YAML reader.
    if (!pair || pair[2] === "") return null;
    options[pair[1]] = scalar(pair[2]);
  }
  return options;
}

export interface PrettierConfig {
  options: Options;
  /** A configuration the editor cannot read: a script, a shared package, nested YAML. */
  unread: string | null;
}

/** The options of the nearest configuration of Prettier; null without one. */
export function prettierConfig(files: ConfigFile[], path: string): PrettierConfig | null {
  for (const { dir, name, text } of files) {
    if (name === ".editorconfig") continue;
    let config: Options;
    if (name === "package.json") {
      let own: unknown;
      try {
        own = JSON.parse(text).prettier;
      } catch {
        continue;
      }
      if (own === undefined) continue;
      // The name of a shared package.
      if (typeof own === "string") return { options: {}, unread: "package.json" };
      config = own as Options;
    } else {
      const own = /^\.prettierrc(\.json|\.ya?ml)?$/.test(name) ? parsePrettier(name, text) : null;
      if (!own) return { options: {}, unread: name };
      config = own;
    }
    const { overrides, ...options } = config ?? {};
    const list = (value: unknown) => (Array.isArray(value) ? value : value ? [value] : []) as string[];
    for (const rule of Array.isArray(overrides) ? overrides : []) {
      const hit = (globs: unknown) => list(globs).some((glob) => matchesGlob(glob, dir, path));
      if (hit(rule?.files) && !hit(rule?.excludeFiles)) Object.assign(options, rule.options);
    }
    // The language and the line endings are the editor's; plugins cannot be loaded.
    for (const key of ["$schema", "parser", "plugins", "filepath", "endOfLine", "cursorOffset", "rangeStart", "rangeEnd", "requirePragma", "insertPragma"]) {
      delete options[key];
    }
    return { options, unread: null };
  }
  return null;
}

/** The options Prettier formats a file with. */
export function formatOptions(files: ConfigFile[], path: string, text: string) {
  const config = prettierConfig(files, path);
  const editor = editorOptions(editorConfig(files, path));
  const seen = detectIndent(text);
  // With a configuration the missing options are those of Prettier, as in its own command.
  const base = config && !config.unread
    ? { tabWidth: 2, useTabs: false }
    : { tabWidth: seen?.size ?? DEFAULT_SIZE, useTabs: seen?.tabs ?? false };
  return { options: { ...base, ...editor, ...config?.options } as Options, unread: config?.unread ?? null };
}

/** The indentation the Tab key uses in a file. `formatted` is true for the files of Prettier. */
export function indentOf(files: ConfigFile[], path: string, text: string, formatted: boolean): Indent {
  const name = fileName(path);
  // A recipe of a Makefile must start with a tab.
  const make = /^(gnu)?makefile$|\.mk$/i.test(name);
  const seen = detectIndent(text);
  const given = editorOptions(editorConfig(files, path));
  let size = DEFAULT_SIZE;
  if (formatted) {
    try {
      const config = prettierConfig(files, path);
      // The size Prettier uses when its configuration gives none.
      if (config && !config.unread) size = 2;
      Object.assign(given, config?.options);
    } catch {
      // The mistake is shown when the file is formatted.
    }
  }
  const indent = { tabs: seen?.tabs ?? /\.go$/i.test(name), size: seen?.size ?? size };
  if (typeof given.useTabs === "boolean") indent.tabs = given.useTabs;
  if (typeof given.tabWidth === "number" && given.tabWidth > 0) indent.size = given.tabWidth;
  return { ...indent, tabs: indent.tabs || make };
}
