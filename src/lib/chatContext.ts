// The code sent with a chat question: the whole project, or the open files without one.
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

/**
 * `file` is the one in front, `docs` every open one. Open files are sent as they are
 * in the editor, unsaved changes included. Null when there is nothing to work on.
 */
export async function buildContext(
  file: OpenFile | null,
  docs: OpenFile[],
  root: string | null,
  readFolder: (root: string) => Promise<{ files: ContextFile[]; skipped: number }>,
): Promise<ChatContext | null> {
  const paths = new Map<string, string>();
  const files: { name: string; content: string }[] = [];
  const sent = new Set<string>();
  const add = (name: string, path: string, content: string) => {
    // Two files outside the project may share a name.
    const unique = paths.has(name) ? path : name;
    paths.set(unique, path);
    sent.add(path.toLowerCase());
    files.push({ name: unique, content });
  };
  let skipped = 0;
  let extra = docs;
  if (root) {
    const folder = await readFolder(root);
    const open = new Map(docs.map((d) => [d.path.toLowerCase(), d.content]));
    for (const f of folder.files) {
      add(f.relative, f.path, open.get(f.path.toLowerCase()) ?? f.content);
    }
    skipped = folder.skipped;
    // The file in front is sent even when it is outside the project, or too big for it.
    extra = file ? [file] : [];
  } else if (!docs.length) {
    return null;
  }
  for (const doc of extra) {
    const seen = root && within(doc.path, root) ? relative(doc.path, root) : doc.path;
    if (!sent.has(doc.path.toLowerCase()) && !isSecret(seen)) {
      add(relative(doc.path, root), doc.path, doc.content);
    }
  }
  const bytes = new TextEncoder();
  const size = files.reduce((sum, f) => sum + bytes.encode(f.content).length, 0);
  const summary = [
    `Contesto: ${root ? "progetto" : "file aperti"}`,
    `${files.length} file`,
    `${Math.ceil(size / 1024)} KB`,
    ...(skipped ? [`${skipped} esclusi per dimensione`] : []),
  ].join(", ");
  const intro = "File del progetto dell'utente, come contesto:";
  const current = file && [...paths].find(([, path]) => path === file.path)?.[0];
  const parts = [intro, ...files.map((f) => block(f.name, f.content))];
  parts.push(editInstructions(current ?? null));
  return { text: parts.join("\n\n"), summary, paths };
}
