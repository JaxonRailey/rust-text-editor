import { expect, test } from "vitest";
import { buildContext, type FolderReader } from "../src/lib/chatContext";
import { applyEdits, parseAnswer } from "../src/lib/chatEdit";

const ROOT = "C:\\Proj";
const disk: Record<string, string> = {
  "AGENTS.md": "regole",
  "src/main.rs": "fn main() {}",
  "src/domain.rs": "struct D;",
  "src/grande.rs": "x",
};
const reader: FolderReader = {
  list: async () => Object.keys(disk).map((relative) => ({ relative, path: `${ROOT}\\${relative.replaceAll("/", "\\")}` })),
  read: async (_root, names) => ({
    files: names
      .filter((n) => n !== "src/grande.rs")
      .map((relative) => ({ relative, path: `${ROOT}\\${relative.replaceAll("/", "\\")}`, content: disk[relative] })),
    skipped: ["src/grande.rs"],
  }),
};
const names = async (question: string, docs: { path: string; content: string }[] = []) => {
  const context = await buildContext(docs[0] ?? null, docs, ROOT, reader, [question]);
  return [...context!.paths.keys()];
};

test("sends AGENTS.md and only the files named", async () => {
  expect(await names("ciao")).toEqual(["AGENTS.md"]);
  expect(await names("guarda domain.rs")).toEqual(["AGENTS.md", "src/domain.rs"]);
});

test("the open file is not sent when it is not named", async () => {
  const doc = { path: `${ROOT}\\src\\main.rs`, content: "non salvato" };
  expect(await names("ciao", [doc])).toEqual(["AGENTS.md"]);
  const context = await buildContext(doc, [doc], ROOT, reader, ["spiega main.rs"]);
  expect(context!.text).toContain("non salvato");
  expect(context!.text).not.toContain("fn main()");
});

test("never sends secrets, even when open and named", async () => {
  const docs = [".env", "chiavi\\id_rsa", ".ssh\\config"].map((name) => ({ path: `${ROOT}\\${name}`, content: "SEGRETO" }));
  const context = await buildContext(docs[0], docs, ROOT, reader, ["leggi .env, chiavi/id_rsa e .ssh/config"]);
  expect(context!.text).not.toContain("SEGRETO");
});

test("says which named files are missing", async () => {
  const context = await buildContext(null, [], ROOT, reader, ["apri grande.rs"]);
  expect(context!.summary).toContain("non inviati: src/grande.rs");
});

test("applies the edits of an answer", () => {
  const { edits, incomplete } = parseAnswer("Ecco:\n<<<<<<< SEARCH a.ts\nuno\n=======\ndue\n>>>>>>> REPLACE\n");
  expect(incomplete).toBeFalsy();
  expect(edits).toHaveLength(1);
  expect(applyEdits("zero\nuno\ntre\n", edits)).toBe("zero\ndue\ntre\n");
  // A text that is not there, or is there twice, changes nothing.
  expect(() => applyEdits("zero\n", edits)).toThrow();
  expect(() => applyEdits("uno\nuno\n", edits)).toThrow();
});

test("a cut answer is incomplete", () => {
  expect(parseAnswer("<<<<<<< SEARCH a.ts\nuno\n=======\ndu").incomplete).toBeTruthy();
});
