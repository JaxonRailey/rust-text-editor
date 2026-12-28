import { beforeEach, expect, test, vi } from "vitest";

const gitStatus = vi.fn(async (dir: string) => ({ root: dir }));
vi.mock("../src/lib/api", () => ({ gitStatus, logError: vi.fn(async () => {}) }));

const { sharedStatus } = await import("../src/lib/gitStatus");
const { describe: say } = await import("../src/lib/errorLog");
const { changeBadge, changeTree, groupByFolder, isConflict } = await import("../src/lib/gitView");

beforeEach(() => {
  vi.useFakeTimers();
  gitStatus.mockClear();
});

test("views that refresh together run git once", async () => {
  await Promise.all([sharedStatus("C:\\p", 1), sharedStatus("c:/p/", 1), sharedStatus("C:\\p", 1)]);
  expect(gitStatus).toHaveBeenCalledTimes(1);
  // Another version, a request of the user and an old answer read again.
  void sharedStatus("C:\\p", 2);
  void sharedStatus("C:\\p", 2, true);
  vi.advanceTimersByTime(1500);
  void sharedStatus("C:\\p", 2);
  expect(gitStatus).toHaveBeenCalledTimes(4);
});

test("the log has the message and the places, not the text of a file", () => {
  const error = new Error("rotto\nconst segreto = 1;");
  error.stack = "Error: rotto\nconst segreto = 1;\n    at apri (app.js:1:2)\n    at via (app.js:3:4)";
  expect(say(error)).toBe("Error: rotto\n    at apri (app.js:1:2)\n    at via (app.js:3:4)");
  expect(say("x".repeat(1000))).toHaveLength(300);
  expect(say(undefined)).toBe("undefined");
});

test("the tree puts folders first and counts what they hold", () => {
  const change = (path: string, code = " M") => ({ path, orig_path: null, code });
  const tree = changeTree([change("z.txt"), change("b/c/d.txt"), change("b/a.txt")]);
  expect(tree.map((n) => n.name)).toEqual(["b", "z.txt"]);
  expect(tree[0].kind === "dir" && tree[0].changes).toHaveLength(2);
  expect(["UU", "AA", "DU"].every(isConflict) && !isConflict("??")).toBe(true);
});

test("a change has the same letter in the panel and in a commit", () => {
  expect(changeBadge(" M")[0]).toBe("M");
  expect(changeBadge("R ")).toEqual(["R", "renamed", "Rinominato"]);
  expect(changeBadge("T ")[2]).toBe("Tipo cambiato");
  expect([changeBadge("??")[0], changeBadge("UU")[0]]).toEqual(["U", "!"]);
});

test("the files of a commit are grouped by folder", () => {
  const files = ["core/match/a.py", "core/b.py", "z.txt", "core/ocr.py", "core-x/c.py", "core/ocr/d.py", "Alfa.md"];
  const groups = (limit?: number) =>
    groupByFolder(files.map((path) => ({ path })), limit).map((g) => [g.path, ...g.files.map((f) => f.path.split("/").at(-1))]);
  expect(groups()).toEqual([
    ["", "Alfa.md", "z.txt"],
    ["core", "b.py", "ocr.py"],
    ["core/match", "a.py"],
    ["core/ocr", "d.py"],
    ["core-x", "c.py"],
  ]);
  expect(groups(3)).toEqual([["", "Alfa.md", "z.txt"], ["core", "b.py"]]);
  expect(groupByFolder([])).toEqual([]);
});
