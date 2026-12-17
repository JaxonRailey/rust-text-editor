import { languageFor } from "./languages";

// Colour of the file glyph, by extension or by full name.
const byExt: Record<string, string> = {
  ts: "#5aa9ff",
  tsx: "#5aa9ff",
  mts: "#5aa9ff",
  cts: "#5aa9ff",
  js: "#f3d55b",
  jsx: "#f3d55b",
  mjs: "#f3d55b",
  cjs: "#f3d55b",
  svelte: "#ff7b54",
  vue: "#5fd3a0",
  html: "#ff8a65",
  htm: "#ff8a65",
  css: "#7aa7ff",
  scss: "#f48fb1",
  less: "#7aa7ff",
  json: "#f3cd72",
  jsonc: "#f3cd72",
  md: "#8fb8ff",
  mdx: "#8fb8ff",
  txt: "#9aa3b5",
  rs: "#ff9e64",
  toml: "#c0a3ff",
  yaml: "#ff8fa3",
  yml: "#ff8fa3",
  py: "#6fb7ff",
  go: "#6fd6ee",
  java: "#ff8a65",
  kt: "#c18cff",
  c: "#7aa7ff",
  h: "#c18cff",
  cpp: "#5aa9ff",
  hpp: "#c18cff",
  cs: "#8bd17c",
  php: "#9d9cff",
  rb: "#ff6b81",
  sh: "#8bd17c",
  ps1: "#6fb7ff",
  bat: "#8bd17c",
  sql: "#f3cd72",
  xml: "#ff8a65",
  svg: "#f3b25b",
  png: "#c18cff",
  jpg: "#c18cff",
  jpeg: "#c18cff",
  gif: "#c18cff",
  ico: "#c18cff",
  webp: "#c18cff",
  lock: "#727a8e",
  env: "#f3cd72",
};

const byName: Record<string, string> = {
  "package.json": "#8bd17c",
  "cargo.toml": "#ff9e64",
  "cargo.lock": "#ff9e64",
  ".gitignore": "#ff7a5c",
  ".gitattributes": "#ff7a5c",
  license: "#f3cd72",
  dockerfile: "#5aa9ff",
};

export function fileColor(name: string): string {
  const lower = name.toLowerCase();
  if (byName[lower]) return byName[lower];
  const dot = lower.lastIndexOf(".");
  return (dot >= 0 && byExt[lower.slice(dot + 1)]) || "#8a93a6";
}

export function languageName(name: string): string {
  return languageFor(name)?.name ?? "Testo semplice";
}
