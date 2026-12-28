import { expect, test } from "vitest";
import { mentions } from "../src/lib/mentions";

const ROOT = "C:\\Proj";

// [question, file, named?, root]
const cases: [string, string, boolean, null?][] = [
  ["guarda domain.rs", "main.rs", false],
  ["apri a/index.ts", "b/index.ts", false],
  ["apri a/index.ts", "a/index.ts", true],
  ["apri a/index.ts", "x/a/index.ts", true],
  ["apri xa/index.ts", "a/index.ts", false],
  ["my-app.js", "app.js", false],
  ["style.css non va", "src/style.css", true],
  ["Correggi main.rs.", "src/main.rs", true],
  ["(main.rs)", "src/main.rs", true],
  ["src/main.rs", "main.rs", false],
  ["./main.rs", "main.rs", true],
  ["@src/lib/a.ts sistema", "src/lib/a.ts", true],
  ["src\\lib\\a.ts:12", "src/lib/a.ts", true],
  ["c:\\proj\\src\\a.ts", "src/a.ts", true],
  ["D:\\src\\a.ts", "src/a.ts", false],
  ["https://x.it/src/a.ts", "src/a.ts", false],
  ["main.rs.bak", "main.rs", false],
  ["leggi la license", "LICENSE", false],
  ["leggi LICENSE", "LICENSE", true],
  ["il makefile", "Makefile", true],
  ["a.tsx", "a.ts", false],
  ["la mia cartella/nota uno.md", "la mia cartella/nota uno.md", true],
  ["D:\\altro\\b.ts", "D:\\altro\\b.ts", true, null],
  ["b.ts", "D:\\altro\\b.ts", true, null],
  ["E:\\altro\\b.ts", "D:\\altro\\b.ts", false, null],
  ["perché.md", "perché.md", true],
  ["xperché.md", "perché.md", false],
  ["apri **main.rs**", "src/main.rs", true],
  ["*src/main.rs*", "src/main.rs", true],
  ["routes/+page.svelte", "page.svelte", false],
  ["+page.svelte", "src/routes/+page.svelte", true],
  ["+page.svelte", "page.svelte", false],
];

test.each(cases)("%s -> %s: %s", (question, path, named, root) => {
  expect(mentions(question, path, root === null ? null : ROOT)).toBe(named);
});
