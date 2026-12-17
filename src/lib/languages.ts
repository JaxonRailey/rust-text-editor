// Every language the app can highlight: the CodeMirror list, plus the file types
// it lacks. Used by the editor, the Markdown code blocks, the chat and the status bar.
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import {
  LanguageDescription,
  LanguageSupport,
  StreamLanguage,
  type StreamParser,
} from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { Tag } from "@lezer/highlight";

/** One tag per CSV column; the colours repeat after the last one. */
export const columnTags = Array.from({ length: 6 }, () => Tag.define());

interface CsvState {
  separator: string;
  column: number;
  quoted: boolean;
}

/** The separator that appears most in the first line, outside quotes. */
function guessSeparator(line: string) {
  const plain = line.replace(/"[^"]*"/g, "");
  const count = (c: string) => plain.split(c).length - 1;
  return [",", ";", "\t", "|"].reduce((best, c) => (count(c) > count(best) ? c : best), ",");
}

const csv = (separator?: string): StreamParser<CsvState> => ({
  startState: () => ({ separator: separator ?? "", column: 0, quoted: false }),
  token(stream, state) {
    state.separator ||= guessSeparator(stream.string);
    // A quoted field may continue on the next line: the column does not restart.
    if (stream.sol() && !state.quoted) state.column = 0;
    if (!state.quoted && stream.eat(state.separator)) {
      state.column++;
      return "operator";
    }
    while (!stream.eol()) {
      if (!state.quoted && stream.peek() === state.separator) break;
      if (stream.next() === '"') {
        // "" inside a quoted field is a literal quote.
        if (state.quoted && stream.eat('"')) continue;
        state.quoted = !state.quoted;
      }
    }
    return `column${state.column % columnTags.length}`;
  },
  tokenTable: Object.fromEntries(columnTags.map((tag, i) => [`column${i}`, tag])),
});

/** A small highlighter for comments, strings, numbers and a list of words. */
function words(comment: RegExp, list: string, extra?: [RegExp, string][]): StreamParser<null> {
  const keywords = new Set(list.split(" "));
  return {
    startState: () => null,
    token(stream) {
      if (stream.eatSpace()) return null;
      if (stream.match(comment)) {
        stream.skipToEnd();
        return "comment";
      }
      for (const [pattern, style] of extra ?? []) if (stream.match(pattern)) return style;
      if (stream.match(/^"(?:[^"\\]|\\.)*"?/) || stream.match(/^'[^']*'?/)) return "string";
      if (stream.match(/^\d+(\.\d+)?\b/)) return "number";
      const word = stream.match(/^[A-Za-z_][\w-]*/) as RegExpMatchArray | null;
      if (word) return keywords.has(word[0].toLowerCase()) ? "keyword" : null;
      stream.next();
      return null;
    },
  };
}

const stream = <State>(parser: StreamParser<State>) =>
  Promise.resolve(new LanguageSupport(StreamLanguage.define(parser)));

const existing = (name: string) => () =>
  LanguageDescription.matchLanguageName(languages, name, false)!.load();

const own = [
  LanguageDescription.of({
    name: "Markdown",
    extensions: ["md", "markdown", "mdx"],
    load: async () =>
      markdown({ base: markdownLanguage, codeLanguages: allLanguages }),
  }),
  LanguageDescription.of({ name: "JSON con commenti", extensions: ["jsonc", "json5"], load: existing("JSON") }),
  LanguageDescription.of({ name: "CSV", extensions: ["csv"], load: () => stream(csv()) }),
  LanguageDescription.of({ name: "TSV", extensions: ["tsv"], load: () => stream(csv("\t")) }),
  LanguageDescription.of({ name: "Svelte", extensions: ["svelte", "astro"], load: existing("HTML") }),
  LanguageDescription.of({
    name: "Batch",
    extensions: ["bat", "cmd"],
    load: () =>
      stream(
        words(
          /^(::|rem\b)/i,
          "echo set setlocal endlocal if else for in do goto call exit not exist defined start pause shift",
          [
            [/^%~?\w+%?|^%[^%\s]+%|^![^!\s]+!/, "variableName"],
            [/^:\w+/, "labelName"],
            [/^@/, "operator"],
          ],
        ),
      ),
  }),
  LanguageDescription.of({
    name: "Makefile",
    extensions: ["mk"],
    filename: /^(GNU)?[Mm]akefile$/,
    load: () =>
      stream(
        words(/^#/, "include define endef ifeq ifneq ifdef ifndef else endif export override", [
          [/^\$[({][^)}]*[)}]|^\$[@<^*?]/, "variableName"],
          [/^\.?[\w./%-]+(?=\s*:(?!=))/, "propertyName"],
        ]),
      ),
  }),
  LanguageDescription.of({
    name: "Terraform",
    extensions: ["tf", "tfvars", "hcl"],
    load: () =>
      stream(
        words(
          /^(#|\/\/)/,
          "resource variable output module provider data locals terraform for_each count true false null",
          [[/^[\w-]+(?=\s*=[^=])/, "propertyName"]],
        ),
      ),
  }),
  LanguageDescription.of({
    name: "GraphQL",
    extensions: ["graphql", "gql"],
    load: () =>
      stream(
        words(
          /^#/,
          "query mutation subscription fragment on type interface union enum input scalar schema extend implements directive true false null",
          [
            [/^\$\w+/, "variableName"],
            [/^@\w+/, "labelName"],
          ],
        ),
      ),
  }),
  LanguageDescription.of({
    name: "Ambiente",
    extensions: ["env", "editorconfig", "conf", "cfg"],
    filename: /^\.(env(\..+)?|editorconfig|npmrc|gitconfig)$/,
    load: existing("Properties files"),
  }),
  LanguageDescription.of({
    name: "Elenco di esclusioni",
    filename: /^\.\w+ignore$|^\.gitattributes$/,
    load: existing("Properties files"),
  }),
];

export const allLanguages: LanguageDescription[] = [...own, ...languages];

/** The language of a file, by name; the extension may be uppercase. */
export function languageFor(name: string): LanguageDescription | null {
  return (
    LanguageDescription.matchFilename(allLanguages, name) ??
    LanguageDescription.matchFilename(allLanguages, name.toLowerCase())
  );
}
