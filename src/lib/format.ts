// "Format file": Prettier for web languages and PHP, rustfmt for Rust.
// Prettier and each language are loaded the first time they are needed.
import type { Options, Plugin } from "prettier";
import { formatRust, styleFiles } from "./api";
import { formatOptions } from "./fileStyle";
import { keepTagsOnOneLine } from "./htmlTags";

interface Language {
  parser: string;
  plugins: () => Promise<unknown>[];
}

const babel = () => import("prettier/plugins/babel");
const estree = () => import("prettier/plugins/estree");
const typescript = () => import("prettier/plugins/typescript");
const postcss = () => import("prettier/plugins/postcss");
const html = () => import("prettier/plugins/html");
const markdown = () => import("prettier/plugins/markdown");
const yaml = () => import("prettier/plugins/yaml");

const js: Language = { parser: "babel", plugins: () => [babel(), estree()] };
const ts: Language = { parser: "typescript", plugins: () => [typescript(), estree()] };
const json: Language = { parser: "json", plugins: () => [babel(), estree()] };
const css = (parser: string): Language => ({ parser, plugins: () => [postcss()] });
// Embedded scripts and styles need their own plugins.
const embedded = () => [babel(), typescript(), estree(), postcss()];
const web = (parser: string): Language => ({
  parser,
  plugins: () => [html(), ...embedded()],
});
const md: Language = { parser: "markdown", plugins: () => [markdown()] };
const yml: Language = { parser: "yaml", plugins: () => [yaml()] };

const languages: Record<string, Language> = {
  js,
  jsx: js,
  mjs: js,
  cjs: js,
  ts,
  tsx: ts,
  mts: ts,
  cts: ts,
  json,
  jsonc: json,
  css: css("css"),
  scss: css("scss"),
  less: css("less"),
  html: web("html"),
  htm: web("html"),
  vue: web("vue"),
  md,
  yaml: yml,
  yml,
  svelte: {
    parser: "svelte",
    plugins: () => [import("prettier-plugin-svelte/browser"), ...embedded()],
  },
  php: { parser: "php", plugins: () => [import("@prettier/plugin-php/standalone")] },
};

const extension = (path: string) => path.slice(path.lastIndexOf(".") + 1).toLowerCase();

export const canFormat = (path: string) =>
  extension(path) === "rs" || extension(path) in languages;

/**
 * Returns the formatted text and where the cursor lands in it. Throws on syntax errors.
 * `note` tells the user which configuration of the project could not be followed.
 */
export async function formatText(
  path: string,
  text: string,
  cursor: number,
): Promise<{ text: string; cursor: number; note?: string }> {
  if (extension(path) === "rs") {
    const formatted = await formatRust(path, text);
    return { text: formatted, cursor: Math.min(cursor, formatted.length) };
  }
  const language = languages[extension(path)];
  const [files, prettier, ...plugins] = await Promise.all([
    styleFiles(path),
    import("prettier/standalone"),
    ...language.plugins(),
  ]);
  const style = formatOptions(files, path, text);
  const note = style.unread
    ? `${style.unread}: configurazione di Prettier non leggibile dall'editor. Usati i rientri del file.`
    : undefined;
  const options: Options = {
    ...style.options,
    parser: language.parser,
    plugins: plugins as Plugin[],
    endOfLine: "lf",
    // The PHP plugin's default, "auto", reads composer.json through Node.
    ...(language.parser === "php" ? { phpVersion: "8.4" } : {}),
  };
  const result = await prettier.formatWithCursor(text, { ...options, cursorOffset: cursor });
  const end = result.formatted.length;
  const cursorAt = Math.max(0, Math.min(result.cursorOffset, end));
  // Prettier breaks long tags: those that were on one line stay on one line.
  if (language.parser === "html") {
    return { ...keepTagsOnOneLine(text, result.formatted, cursorAt), note };
  }
  return { text: result.formatted, cursor: cursorAt, note };
}
