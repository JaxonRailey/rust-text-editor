// Text in Atom's One Dark colours and font, on the "Grafite" surfaces of app.css.
import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { EditorView } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { columnTags } from "./languages";

const c = {
  bg: "var(--bg-2)",
  gutter: "var(--bg-2)",
  text: "#abb2bf",
  muted: "#636d83",
  lineNo: "#636d83",
  lineNoActive: "#abb2bf",
  activeLine: "rgba(255, 255, 255, 0.035)",
  activeGutter: "var(--bg-3)",
  selection: "var(--bg-5)",
  selectionBlur: "var(--bg-4)",
  cursor: "#528bff",
  match: "rgba(82, 139, 255, 0.24)",
  matchActive: "rgba(82, 139, 255, 0.45)",
  panel: "var(--bg-1)",
  raised: "var(--bg-3)",
  border: "var(--line-2)",
  accent: "#528bff",
  guide: "rgba(171, 178, 191, 0.15)",

  // One Dark syntax hues.
  comment: "#5c6370",
  punctuation: "#828997",
  cyan: "#56b6c2",
  blue: "#61afef",
  purple: "#c678dd",
  green: "#98c379",
  red: "#e06c75",
  orange: "#d19a66",
  yellow: "#e5c07b",
  invalid: "#f05151",
};

// Atom's default editor font stack, size and line height.
const font = "Menlo, Consolas, 'DejaVu Sans Mono', monospace";

export const editorTheme = EditorView.theme(
  {
    "&": {
      color: c.text,
      backgroundColor: c.bg,
      fontSize: "var(--editor-font-size, 14px)",
    },
    ".cm-scroller": {
      fontFamily: font,
      lineHeight: "1.75",
      fontVariantLigatures: "none",
      fontWeight: "400",
    },
    ".cm-content": {
      caretColor: c.cursor,
      padding: "10px 0 40vh",
      userSelect: "text",
    },
    ".cm-line": { padding: "0 24px 0 6px" },
    ".cm-cursor, .cm-dropCursor": { borderLeft: `2px solid ${c.cursor}` },
    "&.cm-focused .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": {
      backgroundColor: `${c.selection} !important`,
    },
    "&:not(.cm-focused) .cm-selectionBackground": {
      backgroundColor: `${c.selectionBlur} !important`,
    },
    ".cm-activeLine": { backgroundColor: c.activeLine },
    ".cm-selectionMatch": {
      backgroundColor: "rgba(82, 139, 255, 0.12)",
      outline: "1px solid rgba(82, 139, 255, 0.35)",
      borderRadius: "2px",
    },
    ".cm-searchMatch": {
      backgroundColor: c.match,
      borderRadius: "2px",
    },
    ".cm-searchMatch.cm-searchMatch-selected": {
      backgroundColor: c.matchActive,
      outline: `2px solid ${c.accent}`,
    },
    "&.cm-focused .cm-matchingBracket": {
      backgroundColor: "rgba(82, 139, 255, 0.18)",
      outline: "1px solid rgba(82, 139, 255, 0.6)",
      borderRadius: "2px",
      color: "inherit",
    },
    "&.cm-focused .cm-nonmatchingBracket": {
      backgroundColor: "rgba(239, 116, 119, 0.2)",
      color: "inherit",
    },

    ".cm-gutters": {
      backgroundColor: c.gutter,
      color: c.lineNo,
      border: "none",
      paddingLeft: "8px",
    },
    ".cm-lineNumbers .cm-gutterElement": {
      minWidth: "34px",
      padding: "0 10px 0 6px",
      fontVariantNumeric: "tabular-nums",
    },
    ".cm-activeLineGutter": {
      backgroundColor: c.activeGutter,
      color: c.lineNoActive,
    },
    ".cm-foldGutter .cm-gutterElement": {
      color: c.muted,
      padding: "0 4px",
      transition: "color 120ms",
    },
    ".cm-foldGutter .cm-gutterElement:hover": { color: c.text },
    ".cm-foldPlaceholder": {
      backgroundColor: c.raised,
      border: `1px solid ${c.border}`,
      color: c.accent,
      borderRadius: "4px",
      padding: "0 6px",
      margin: "0 4px",
    },

    ".cm-tooltip": {
      backgroundColor: c.panel,
      color: c.text,
      border: `1px solid ${c.border}`,
      borderRadius: "6px",
      boxShadow: "0 8px 24px rgba(0,0,0,.45)",
      overflow: "hidden",
    },
    ".cm-tooltip.cm-tooltip-autocomplete > ul": {
      fontFamily: font,
      fontSize: "13px",
      padding: "4px",
      maxHeight: "16em",
    },
    ".cm-tooltip.cm-tooltip-autocomplete > ul > li": {
      padding: "3px 8px",
      borderRadius: "5px",
      lineHeight: "1.5",
    },
    ".cm-tooltip-autocomplete ul li[aria-selected]": {
      backgroundColor: c.selection,
      color: "#ffffff",
    },
    ".cm-completionMatchedText": {
      textDecoration: "none",
      color: c.accent,
      fontWeight: "600",
    },
    ".cm-completionDetail": { color: c.muted, fontStyle: "normal", marginLeft: "1em" },
    ".cm-completionIcon": { opacity: "0.7", width: "1.2em", paddingRight: "0.8em" },
    ".cm-tooltip .cm-tooltip-arrow:before": { borderTopColor: c.border, borderBottomColor: c.border },
    ".cm-tooltip .cm-tooltip-arrow:after": {
      borderTopColor: c.panel,
      borderBottomColor: c.panel,
    },

    // The Ctrl+F / Ctrl+H panel.
    ".cm-panels": {
      backgroundColor: c.panel,
      color: c.text,
      fontFamily: "var(--font-ui)",
    },
    ".cm-panels.cm-panels-top": { borderBottom: `1px solid ${c.border}` },
    ".cm-panels.cm-panels-bottom": { borderTop: `1px solid ${c.border}` },
    ".cm-panel.cm-search": {
      padding: "6px 40px 6px 12px",
    },
    ".cm-panel.cm-search input, .cm-panel.cm-search button, .cm-panel.cm-search label": {
      margin: "3px 6px 3px 0",
      verticalAlign: "middle",
    },
    ".cm-panel.cm-search label": {
      display: "inline-flex",
      alignItems: "center",
      gap: "4px",
      fontSize: "12px",
      color: c.text,
    },
    ".cm-panel.cm-search [name=close]": {
      top: "8px",
      right: "10px",
      width: "22px",
      height: "22px",
      borderRadius: "5px",
      color: c.text,
      fontSize: "16px",
      lineHeight: "1",
      padding: "0",
    },
    ".cm-panel.cm-search [name=close]:hover": { backgroundColor: c.raised, color: "#fff" },
    ".cm-match-count": {
      display: "inline-block",
      minWidth: "96px",
      marginRight: "6px",
      verticalAlign: "middle",
      fontSize: "12px",
      color: c.muted,
    },
    ".cm-textfield": {
      backgroundColor: c.raised,
      border: `1px solid ${c.border}`,
      borderRadius: "6px",
      color: c.text,
      padding: "4px 8px",
      margin: "0",
      fontSize: "13px",
      minWidth: "200px",
    },
    ".cm-textfield:focus": {
      borderColor: c.accent,
      boxShadow: "none",
    },
    ".cm-button": {
      backgroundImage: "none",
      backgroundColor: c.raised,
      border: `1px solid ${c.border}`,
      borderRadius: "6px",
      color: c.text,
      padding: "3px 10px",
      margin: "0",
      fontSize: "12px",
      textTransform: "none",
    },
    ".cm-button:hover": { backgroundColor: "var(--bg-4)", borderColor: "rgba(255,255,255,.16)" },
    ".cm-button:active": { backgroundImage: "none", backgroundColor: "var(--bg-5)" },

    ".cm-highlightSpace": {
      backgroundImage: `radial-gradient(circle at 50% 55%, ${c.guide} 11%, transparent 0)`,
    },
    ".cm-highlightTab": {
      backgroundImage: `linear-gradient(to right, transparent 0 15%, ${c.guide} 15% 85%, transparent 85%)`,
      backgroundSize: "100% 1px",
      backgroundPosition: "center",
      backgroundRepeat: "no-repeat",
    },
    ".cm-specialChar": { color: c.invalid },
    ".cm-diagnostic-error": { borderLeftColor: c.invalid },
    ".cm-lintRange-error": {
      backgroundImage: "none",
      textDecoration: `underline wavy ${c.invalid}`,
    },
  },
  { dark: true },
);

// Also used by the chat for code blocks (markdown.ts).
export const codeHighlight = HighlightStyle.define([
  { tag: [t.keyword, t.modifier, t.definitionKeyword, t.moduleKeyword, t.controlKeyword, t.operatorKeyword], color: c.purple },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: c.blue },
  { tag: t.definition(t.function(t.variableName)), color: c.blue },
  { tag: [t.string, t.special(t.string), t.character, t.attributeValue], color: c.green },
  { tag: [t.number, t.integer, t.float, t.bool, t.null, t.atom, t.constant(t.variableName)], color: c.orange },
  { tag: t.standard(t.variableName), color: c.cyan },
  { tag: [t.typeName, t.className, t.namespace, t.definition(t.typeName)], color: c.yellow },
  { tag: [t.propertyName, t.definition(t.propertyName)], color: c.red },
  { tag: [t.variableName, t.definition(t.variableName)], color: c.text },
  { tag: [t.self, t.tagName], color: c.red },
  { tag: t.attributeName, color: c.orange },
  { tag: [t.operator, t.punctuation, t.separator, t.bracket, t.angleBracket], color: c.text },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: c.comment, fontStyle: "italic" },
  { tag: [t.regexp, t.escape], color: c.cyan },
  { tag: [t.meta, t.annotation, t.processingInstruction], color: c.punctuation },
  { tag: [t.labelName, t.macroName], color: c.red },
  { tag: t.heading, color: c.red, fontWeight: "700" },
  { tag: t.strong, color: c.orange, fontWeight: "700" },
  { tag: t.emphasis, color: c.purple, fontStyle: "italic" },
  { tag: t.strikethrough, textDecoration: "line-through" },
  { tag: [t.link, t.url], color: c.cyan, textDecoration: "underline" },
  { tag: t.quote, color: c.comment, fontStyle: "italic" },
  { tag: t.monospace, color: c.green },
  { tag: [t.inserted], color: c.green },
  { tag: [t.deleted], color: c.invalid },
  { tag: [t.changed], color: c.yellow },
  { tag: t.invalid, color: c.invalid },
  // CSV and TSV: one colour per column.
  ...[c.text, c.blue, c.green, c.yellow, c.purple, c.red].map((color, i) => ({
    tag: columnTags[i],
    color,
  })),
]);

export const editorHighlight = syntaxHighlighting(codeHighlight);
