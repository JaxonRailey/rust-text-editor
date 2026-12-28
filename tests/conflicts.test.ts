import { Text } from "@codemirror/state";
import { expect, test } from "vitest";
import { findConflicts, type Choice } from "../src/lib/conflicts";
import { resolution } from "../src/lib/conflictView";

const simple = "prima\n<<<<<<< HEAD\nmio 1\nmio 2\n=======\nloro\n>>>>>>> altro ramo\ndopo";

function solve(text: string, choice: Choice, index = 0) {
  const doc = Text.of(text.split("\n"));
  const { from, to, insert } = resolution(doc, findConflicts(doc.iterLines())[index], choice);
  return text.slice(0, from) + insert + text.slice(to);
}

test("finds the parts of a conflict", () => {
  expect(findConflicts(simple.split("\n"))).toEqual([
    { start: 2, currentEnd: 5, middle: 5, end: 7, current: "HEAD", incoming: "altro ramo" },
  ]);
});

test("keeps the chosen version", () => {
  expect(solve(simple, "current")).toBe("prima\nmio 1\nmio 2\ndopo");
  expect(solve(simple, "incoming")).toBe("prima\nloro\ndopo");
  expect(solve(simple, "both")).toBe("prima\nmio 1\nmio 2\nloro\ndopo");
});

test("leaves out the base of the diff3 style", () => {
  const text = "<<<<<<< HEAD\nmio\n||||||| 1a2b3c\nbase\n=======\nloro\n>>>>>>> x";
  expect(solve(text, "both")).toBe("mio\nloro");
});

test("an empty version leaves no empty line", () => {
  const text = "a\n<<<<<<< HEAD\n=======\nloro\n>>>>>>> x\nb";
  expect(solve(text, "current")).toBe("a\nb");
  expect(solve(text, "incoming")).toBe("a\nloro\nb");
});

test("more conflicts are separate", () => {
  const text = `${simple}\n${simple}`;
  expect(findConflicts(text.split("\n")).map((c) => c.start)).toEqual([2, 10]);
  expect(solve(text, "incoming", 1)).toBe(`${simple}\nprima\nloro\ndopo`);
});

test("other text is not a conflict", () => {
  for (const text of ["Titolo\n=======\ntesto", "<<<<<<< HEAD\nsolo\n=======", "<<<<<<<\n=======\n>>>>>>>", ">>>>>>> x"]) {
    expect(findConflicts(text.split("\n"))).toEqual([]);
  }
});
