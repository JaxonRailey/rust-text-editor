import { expect, test } from "vitest";
import { findFiles, MAX_SHOWN, parseQuery } from "../src/lib/quickOpen";

const files = [
  "src/lib/GitPanel.svelte",
  "src/lib/gitView.ts",
  "src/routes/+page.svelte",
  "src-tauri/src/git.rs",
  "README.md",
  "docs/my-git.md",
  ".gitignore",
];
const find = (text: string, recent?: string[]) => findFiles(files, parseQuery(text).words, recent);

test("reads the line after the name", () => {
  expect(parseQuery("main.rs:20")).toEqual({ words: ["main.rs"], line: 20 });
  expect(parseQuery("main.rs:")).toEqual({ words: ["main.rs"], line: null });
  expect(parseQuery(" Src\\Lib a ")).toEqual({ words: ["src/lib", "a"], line: null });
  expect(parseQuery("")).toEqual({ words: [], line: null });
});

test("the name counts more than the folder", () => {
  expect(find("git.rs")[0]).toBe("src-tauri/src/git.rs");
  expect(find("git").slice(0, 3)).toEqual(["src-tauri/src/git.rs", "src/lib/gitView.ts", "src/lib/GitPanel.svelte"]);
  expect(find("page")).toEqual(["src/routes/+page.svelte"]);
});

test("finds the letters in order and more words", () => {
  expect(find("gtpnl")).toEqual(["src/lib/GitPanel.svelte"]);
  expect(find("lib git")).toEqual(["src/lib/gitView.ts", "src/lib/GitPanel.svelte"]);
  expect(find("zzz")).toEqual([]);
});

test("the recent files come first", () => {
  expect(find("", ["README.md", "src/lib/gitView.ts"]).slice(0, 2)).toEqual(["README.md", "src/lib/gitView.ts"]);
  expect(find("git", ["src/lib/GitPanel.svelte"])[0]).toBe("src/lib/GitPanel.svelte");
});

test("a big project stays quick and short", () => {
  const many = Array.from({ length: 50_000 }, (_, i) => `modulo${i % 90}/parte${i % 7}/file${i}.ts`);
  const start = performance.now();
  expect(findFiles(many, ["file49"])).toHaveLength(MAX_SHOWN);
  expect(performance.now() - start).toBeLessThan(1000);
});
