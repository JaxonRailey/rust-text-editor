import { describe, expect, test } from "vitest";
import { detectIndent, formatOptions, indentOf, matchesGlob, type ConfigFile } from "../src/lib/fileStyle";

const P = "C:\\p";
const editor = (text: string, dir = P): ConfigFile => ({ dir, name: ".editorconfig", text });
const prettier = (text: string, name = ".prettierrc"): ConfigFile => ({ dir: P, name, text });
const options = (files: ConfigFile[], path = `${P}\\a.ts`, text = "") => formatOptions(files, path, text);

describe("detectIndent", () => {
  test.each([
    ["a\n  b\n    c\n  d\n", { tabs: false, size: 2 }],
    ["a:\n\tb\n\tc\n", { tabs: true, size: 4 }],
    ["/**\n * x\n * y\n */\nf {\n    a\n    b {\n        c\n    }\n}", { tabs: false, size: 4 }],
    ["a\nb", null],
  ])("%j", (text, found) => expect(detectIndent(text)).toEqual(found));
});

describe("indentOf", () => {
  const rules =
    "root=true\n[*]\nindent_style=space\nindent_size=4\n[*.{js,ts}]\nindent_size = 2 ; nota\n[src/**.py]\nindent_size=8\n";

  test("the last section that matches wins", () => {
    expect(indentOf([editor(rules)], `${P}\\s\\a.ts`, "", true).size).toBe(2);
    expect(indentOf([editor(rules)], `${P}\\a.css`, "", true).size).toBe(4);
    expect(indentOf([editor(rules)], `${P}\\src\\x\\a.py`, "", false).size).toBe(8);
    expect(indentOf([editor(rules)], `${P}\\a.py`, "", false).size).toBe(4);
  });

  test("the nearest file wins, and root stops the search", () => {
    const near = editor("[*]\nindent_size=3", `${P}\\s`);
    expect(indentOf([near, editor(rules)], `${P}\\s\\a.ts`, "", true)).toEqual({ tabs: false, size: 3 });
    const root = editor("root=true\n[*]\nindent_style=tab", `${P}\\s`);
    expect(indentOf([root, editor(rules)], `${P}\\s\\a.ts`, "", true)).toEqual({ tabs: true, size: 4 });
  });

  test("a Makefile always has tabs", () => {
    const spaces = editor("[*]\nindent_style=space");
    for (const name of ["Makefile", "GNUmakefile", "regole.mk"]) {
      expect(indentOf([spaces], `${P}\\${name}`, "", false).tabs).toBe(true);
    }
  });

  test("without a width Prettier uses 2, but the text comes first", () => {
    expect(indentOf([prettier("{}")], `${P}\\a.ts`, "", true).size).toBe(2);
    expect(indentOf([prettier("{}")], `${P}\\a.ts`, "a\n    b\n", true).size).toBe(4);
  });
});

describe("formatOptions", () => {
  test("follows the text without a configuration", () => {
    expect(options([]).options).toEqual({ tabWidth: 4, useTabs: false });
    expect(options([], undefined, "a\n  b\n").options.tabWidth).toBe(2);
  });

  test("reads JSON, simple YAML and package.json", () => {
    expect(options([prettier('{"singleQuote":true}')]).options).toEqual({
      tabWidth: 2,
      useTabs: false,
      singleQuote: true,
    });
    expect(options([prettier("# nota\nsemi: false\nprintWidth: 100 # x\nuseTabs: true\n")]).options).toEqual({
      tabWidth: 2,
      useTabs: true,
      semi: false,
      printWidth: 100,
    });
    expect(options([prettier('{"prettier":{"semi":false}}', "package.json")]).options.semi).toBe(false);
  });

  test("applies the overrides and drops what the editor decides", () => {
    const text =
      '{"parser":"flow","plugins":["x"],"overrides":[{"files":"*.ts","excludeFiles":"b.ts","options":{"semi":false}}]}';
    expect(options([prettier(text)]).options).toEqual({ tabWidth: 2, useTabs: false, semi: false });
    expect(options([prettier(text)], `${P}\\b.ts`).options.semi).toBeUndefined();
  });

  test("names the configurations it cannot read", () => {
    expect(options([prettier("overrides:\n  - files: x\n")]).unread).toBe(".prettierrc");
    expect(options([prettier("", "prettier.config.js")]).unread).toBe("prettier.config.js");
    expect(() => options([prettier("{rotto")])).toThrow(/JSON/);
  });
});

test.each([
  ["*.ts", "src\\a.ts", true],
  ["src/*.ts", "src\\x\\a.ts", false],
  ["src/**/*.ts", "src\\a.ts", true],
  ["[!a]*.ts", "a.ts", false],
  ["{a,b{1,2}}.ts", "b2.ts", true],
  ["file[.ts", "file[.ts", true],
  ["**/a.ts", "a.ts", true],
  ["/src/**", "src\\x\\a.ts", true],
  ["*.TS", "A.ts", true],
  ["a?.ts", "ab.ts", true],
  ["v{1..9}.ts", "v-42.ts", true],
  ["v{1..9}.ts", "v.ts", false],
  ["{a}.ts", "{a}.ts", true],
  ["[z-a].ts", "z.ts", false],
])("matchesGlob %s %s", (glob, path, hit) => {
  expect(matchesGlob(glob, P, `${P}\\${path}`)).toBe(hit);
});

test("a hostile pattern does not stop the editor", () => {
  const long = `${P}\\${"a".repeat(200)}.ts`;
  const start = performance.now();
  for (const glob of [`${"*a".repeat(40)}*b`, `${"**/a".repeat(40)}/b`, `${"{a,aa}".repeat(60)}b`, `${"a ".repeat(2000)}`]) {
    expect(matchesGlob(glob, P, long)).toBe(false);
  }
  const spaces = `x${" ".repeat(250_000)}y`;
  options([editor(`[*]\n${spaces}\nindent_size = 1${spaces}`), prettier(`semi: ${spaces}`)]);
  expect(performance.now() - start).toBeLessThan(1000);
});
