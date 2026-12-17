// Edits of the open file written by the model as search/replace blocks.

export interface Edit {
  /** Name of the file as the model wrote it; null for the file in front. */
  path: string | null;
  search: string[];
  replace: string[];
}

const SEARCH = /^<{7} SEARCH(?:[ \t]+(.*?))?\s*$/;
const MIDDLE = /^={7}\s*$/;
const REPLACE = /^>{7} REPLACE\s*$/;
const FENCE = /^\s*(`{3,}|~{3,})[\w+-]*\s*$/;

export const editInstructions = (current: string | null) =>
  [
    "Puoi modificare e creare i file del progetto. Quando l'utente chiede un cambiamento, rispondi con uno o più blocchi in questo formato esatto, con il percorso del file dopo SEARCH:",
    "<<<<<<< SEARCH percorso/del/file\nrighe attuali del file, copiate esattamente\n=======\nnuove righe\n>>>>>>> REPLACE",
    "Ogni SEARCH contiene righe intere e consecutive, e compare una sola volta nel file: aggiungi righe vicine se serve. Non riscrivere un file intero. Per creare un file, o riempirne uno vuoto, lascia SEARCH vuoto. Fuori dai blocchi aggiungi solo una breve spiegazione.",
    ...(current ? [`Il file che l'utente sta guardando è "${current}".`] : []),
  ].join("\n\n");

/** Splits an answer into its edits and a Markdown text that shows them as diffs. */
export function parseAnswer(answer: string) {
  const edits: Edit[] = [];
  const out: string[] = [];
  let search: string[] | null = null;
  let path: string | null = null;
  let replace: string[] | null = null;
  // True just after a block, to drop the fence that closes it.
  let closed = false;
  const diff = (edit: Edit) => [
    "~~~~~~diff",
    ...(edit.path ? [`@@ ${edit.path}`] : []),
    ...edit.search.map((line) => `- ${line}`),
    ...edit.replace.map((line) => `+ ${line}`),
    "~~~~~~",
  ];
  for (const line of answer.replace(/\r\n?/g, "\n").split("\n")) {
    if (!search) {
      const start = SEARCH.exec(line);
      if (start) {
        path = start[1] || null;
        // A fence of the model around the block, not the end of the previous diff.
        if (!closed && FENCE.test(out.at(-1) ?? "")) out.pop();
        search = [];
      } else if (!(closed && FENCE.test(line))) out.push(line);
      closed = false;
    } else if (!replace) {
      if (MIDDLE.test(line)) replace = [];
      else search.push(line);
    } else if (REPLACE.test(line)) {
      const edit = { path, search, replace };
      edits.push(edit);
      out.push(...diff(edit));
      search = replace = null;
      closed = true;
    } else replace.push(line);
  }
  // A block still being written, or cut off.
  if (search) out.push(...diff({ path, search, replace: replace ?? [] }));
  return { edits, incomplete: !!search, display: out.join("\n") };
}

function positions(lines: string[], search: string[], same: (a: string, b: string) => boolean) {
  const found: number[] = [];
  for (let at = 0; at + search.length <= lines.length; at++) {
    if (search.every((line, i) => same(lines[at + i], line))) found.push(at);
  }
  return found;
}

/** The edits of each file, in order. `fallback` names the file of a block without one. */
export function byFile(edits: Edit[], fallback: string | null) {
  const files = new Map<string, Edit[]>();
  for (const edit of edits) {
    const name = edit.path?.replaceAll("\\", "/") ?? fallback;
    if (!name) throw new Error("Una modifica non dice a quale file si riferisce.");
    files.set(name, [...(files.get(name) ?? []), edit]);
  }
  return files;
}

/** Applies all the edits, or throws and changes nothing. */
export function applyEdits(content: string, edits: Edit[]): string {
  let lines = content.split("\n");
  edits.forEach(({ search, replace }, index) => {
    const which = `Modifica ${index + 1}`;
    if (!search.join("").trim()) {
      if (lines.join("").trim()) throw new Error(`${which}: il testo da cercare è vuoto.`);
      lines = [...replace, ""];
      return;
    }
    let found = positions(lines, search, (a, b) => a === b);
    // Models often lose the spaces at the end of a line.
    if (!found.length) found = positions(lines, search, (a, b) => a.trimEnd() === b.trimEnd());
    if (!found.length) throw new Error(`${which}: il testo da sostituire non è nel file.`);
    if (found.length > 1) throw new Error(`${which}: il testo da sostituire compare più volte.`);
    lines.splice(found[0], search.length, ...replace);
  });
  return lines.join("\n");
}
