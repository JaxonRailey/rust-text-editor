// The code sent with a chat question: AGENTS.md and the files the user names.
import { baseName, within, type ContextFile } from "./api";
import { editInstructions } from "./chatEdit";

interface OpenFile {
  path: string;
  content: string;
}

export interface ChatContext {
  text: string;
  /** Short note shown under the question. */
  summary: string;
  /** Absolute path of every file sent, by the name the model knows. */
  paths: Map<string, string>;
}

/**
 * Files whose content must not leave the computer, as in `context.rs`: keys, and
 * everything that is, or is inside, a dot file or folder (.env, .ssh, .aws).
 * Give a path relative to the project for the files inside it.
 */
export const isSecret = (path: string) =>
  path.split(/[\\/]/).some((part) => part.startsWith(".")) ||
  /^(config|credentials|secrets)\.json$|^id_(rsa|ed25519)$|\.(pem|key|pfx|p12)$/i.test(baseName(path));

const relative = (path: string, root: string | null) =>
  root && within(path, root)
    ? path.slice(root.length).replace(/^[\\/]+/, "").replaceAll("\\", "/")
    : baseName(path);

const block = (name: string, content: string) => `<file path="${name}">\n${content}\n</file>`;

const escape = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Most files one question may pull in by name. */
const MAX_NAMED = 20;
/** Most characters read from disk for one question, as `MAX_TOTAL` in `context.rs`. */
const MAX_TOTAL = 400 * 1024;

/** Whether a question names the file: by its path in the project, or by its file name. */
function mentions(question: string, name: string) {
  const text = question.toLowerCase().replaceAll("\\", "/");
  const path = name.toLowerCase();
  if (text.includes(path)) return true;
  const base = path.slice(path.lastIndexOf("/") + 1);
  return new RegExp(`(^|[^\\w.-])${escape(base)}($|[^\\w-]|\\.(?!\\w))`).test(text);
}

/**
 * Only `AGENTS.md` of the project, if there is one, and the files the user names in the
 * questions of this chat. `docs` are the open files: they are sent as they are in the
 * editor, unsaved changes included. `file` is the one in front, used to place edits.
 * Null when there is no project and nothing was named.
 */
export interface FolderReader {
  /** The files of the project the chat may send, without their content. */
  list: (root: string) => Promise<{ path: string; relative: string }[]>;
  /** Reads some of them; `skipped` are those too large or not text. */
  read: (root: string, relatives: string[]) => Promise<{ files: ContextFile[]; skipped: string[] }>;
}

export async function buildContext(
  file: OpenFile | null,
  docs: OpenFile[],
  root: string | null,
  folder: FolderReader,
  questions: string[],
): Promise<ChatContext | null> {
  const paths = new Map<string, string>();
  const files: { name: string; content: string }[] = [];
  const sent = new Set<string>();
  // Named files that could not be sent, so the model knows they are missing.
  const skipped: string[] = [];
  const add = (name: string, path: string, content: string) => {
    // Two files outside the project may share a name.
    const unique = paths.has(name) ? path : name;
    paths.set(unique, path);
    sent.add(path.toLowerCase());
    files.push({ name: unique, content });
  };
  const open = new Map(docs.map((d) => [d.path.toLowerCase(), d.content]));
  const asked = (name: string) => questions.some((q) => mentions(q, name));
  if (root) {
    // Only the names are listed: the content is read for the files that are named.
    let named = 0;
    const wanted = (await folder.list(root)).filter((f) => {
      if (f.relative.toLowerCase() === "agents.md") return true;
      if (named >= MAX_NAMED || !asked(f.relative)) return false;
      named++;
      return true;
    });
    // Open files go as they are in the editor, unsaved changes included.
    const closed = wanted.filter((f) => !open.has(f.path.toLowerCase())).map((f) => f.relative);
    const read = closed.length ? await folder.read(root, closed) : { files: [], skipped: [] };
    const fromDisk = new Map(read.files.map((f) => [f.relative, f.content]));
    let total = 0;
    for (const f of wanted) {
      const edited = open.get(f.path.toLowerCase());
      const content = edited ?? fromDisk.get(f.relative);
      // Open files are always sent, as before; files read from disk share a limit.
      if (content === undefined || (edited === undefined && total + content.length > MAX_TOTAL)) {
        skipped.push(f.relative);
        continue;
      }
      total += content.length;
      add(f.relative, f.path, content);
    }
  }
  // Open files the user names, even outside the project or too big for it.
  for (const doc of docs) {
    const name = relative(doc.path, root);
    const seen = root && within(doc.path, root) ? name : doc.path;
    if (!sent.has(doc.path.toLowerCase()) && !isSecret(seen) && asked(name)) {
      add(name, doc.path, doc.content);
    }
  }
  if (!root && !files.length) return null;
  const bytes = new TextEncoder();
  const size = files.reduce((sum, f) => sum + bytes.encode(f.content).length, 0);
  const left = skipped.length ? ` · non inviati: ${skipped.join(", ")}` : "";
  const summary =
    (files.length
      ? `Contesto: ${files.map((f) => f.name).join(", ")} (${Math.ceil(size / 1024)} KB)`
      : "Contesto: nessun file") + left;
  const intro = files.length
    ? "File inviati come contesto (AGENTS.md del progetto e i file che l'utente ha nominato):"
    : "Nessun file è stato inviato come contesto.";
  const missing = skipped.length
    ? `L'utente ha nominato anche questi file, che non sono stati inviati perché troppo grandi o non di testo: ${skipped.join(", ")}.`
    : "";
  const hint = root
    ? "Gli altri file del progetto non sono inclusi: se ti servono, chiedi all'utente di nominarli."
    : "";
  const current = file && [...paths].find(([, path]) => path === file.path)?.[0];
  const parts = [intro, ...files.map((f) => block(f.name, f.content)), missing, hint].filter(Boolean);
  parts.push(editInstructions(current ?? null));
  return { text: parts.join("\n\n"), summary, paths };
}
