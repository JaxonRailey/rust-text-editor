import MarkdownIt from "markdown-it";
import { LanguageDescription } from "@codemirror/language";
import { allLanguages } from "./languages";
import { highlightCode } from "@lezer/highlight";
import { StyleModule } from "style-mod";
import { codeHighlight } from "./editorTheme";

const escapeHtml = (text: string) =>
  text.replace(/[&<>"']/g, (ch) => `&#${ch.charCodeAt(0)};`);

// Languages load on demand; listeners re-render the chat when one arrives.
const listeners = new Set<() => void>();
export function onLanguageLoaded(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

let stylesMounted = false;

// Colours code with the editor's syntax style. An empty string lets
// markdown-it escape the code itself (unknown language or still loading).
function highlight(code: string, lang: string): string {
  const desc = lang ? LanguageDescription.matchLanguageName(allLanguages, lang, true) : null;
  if (!desc) return "";
  if (!desc.support) {
    desc.load().then(
      () => listeners.forEach((listener) => listener()),
      () => {},
    );
    return "";
  }
  if (!stylesMounted && codeHighlight.module) {
    StyleModule.mount(document, codeHighlight.module);
    stylesMounted = true;
  }
  const tree = desc.support.language.parser.parse(code);
  let html = "";
  highlightCode(
    code,
    tree,
    codeHighlight,
    (text, classes) => (html += classes ? `<span class="${classes}">${escapeHtml(text)}</span>` : escapeHtml(text)),
    () => (html += "\n"),
  );
  return html;
}

// Chat answers come from a model and may echo text from attached files.
// Raw HTML stays escaped (html: false) and dangerous link schemes are refused
// by markdown-it's validateLink, so nothing in the answer can run in the webview.
const md = new MarkdownIt({ html: false, linkify: true, breaks: true, highlight });

// Images are off: a remote image URL would be fetched at once and could leak data.
md.disable("image");

// Links show their target on hover; ChatPanel blocks navigation on click.
const defaultLinkOpen =
  md.renderer.rules.link_open ?? ((tokens, idx, options, _env, self) => self.renderToken(tokens, idx, options));
md.renderer.rules.link_open = (tokens, idx, options, env, self) => {
  const href = tokens[idx].attrGet("href");
  if (href) tokens[idx].attrSet("title", href);
  return defaultLinkOpen(tokens, idx, options, env, self);
};

// Code blocks get a header with the language and a copy button (handled in ChatPanel).
const defaultFence = md.renderer.rules.fence!;
md.renderer.rules.fence = (tokens, idx, options, env, self) => {
  const lang = tokens[idx].info.trim().split(/\s+/)[0];
  return (
    `<div class="code-block"><div class="code-head"><span>${escapeHtml(lang)}</span>` +
    `<button type="button" class="copy" title="Copia il codice">Copia</button></div>` +
    defaultFence(tokens, idx, options, env, self) +
    `</div>`
  );
};

export function renderMarkdown(text: string): string {
  return md.render(text);
}
