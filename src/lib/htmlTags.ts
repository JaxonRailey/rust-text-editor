// Prettier breaks a long HTML tag over several lines. These helpers put back, on one
// line, the tags that were on one line before the formatting.

interface Tag {
  start: number;
  end: number;
}

/** Elements whose content is text, not markup. */
const RAW = new Set(["script", "style", "textarea", "title"]);

/** The opening tags of an HTML text, in order. Comments and raw text are skipped. */
export function openingTags(text: string): Tag[] {
  const tags: Tag[] = [];
  let i = 0;
  while (i < text.length) {
    const start = text.indexOf("<", i);
    if (start < 0) break;
    if (text.startsWith("<!--", start)) {
      const close = text.indexOf("-->", start + 4);
      i = close < 0 ? text.length : close + 3;
      continue;
    }
    if (!/[a-zA-Z]/.test(text[start + 1] ?? "")) {
      i = start + 1;
      continue;
    }
    // The end of the tag: a ">" outside the quotes of the attributes.
    let end = start + 1;
    let quote = "";
    for (; end < text.length; end++) {
      const c = text[end];
      if (quote) {
        if (c === quote) quote = "";
      } else if (c === '"' || c === "'") {
        quote = c;
      } else if (c === ">") {
        break;
      }
    }
    if (end >= text.length) break;
    tags.push({ start, end: end + 1 });
    i = end + 1;
    const name = /^<([a-zA-Z][^\s/>]*)/.exec(text.slice(start, end))?.[1].toLowerCase() ?? "";
    if (RAW.has(name) && !text[end - 1].includes("/")) {
      const close = text.toLowerCase().indexOf(`</${name}`, i);
      i = close < 0 ? text.length : close;
    }
  }
  return tags;
}

/**
 * Gives back to the tags of `formatted` the single line they had in `original`, when the
 * formatting broke them. Does nothing if the two texts do not hold the same tags.
 * Returns the text and where the cursor lands in it.
 */
export function keepTagsOnOneLine(
  original: string,
  formatted: string,
  cursor: number,
): { text: string; cursor: number } {
  const before = openingTags(original);
  const after = openingTags(formatted);
  if (before.length !== after.length) return { text: formatted, cursor };
  let text = formatted;
  // From the end, so the positions of the tags above stay valid.
  for (let i = after.length - 1; i >= 0; i--) {
    const old = original.slice(before[i].start, before[i].end);
    const now = formatted.slice(after[i].start, after[i].end);
    if (old.includes("\n") || !now.includes("\n")) continue;
    // Prettier closes void elements with "/>".
    const tag = now.endsWith("/>") && !old.endsWith("/>") ? `${old.slice(0, -1).trimEnd()} />` : old;
    text = text.slice(0, after[i].start) + tag + text.slice(after[i].end);
    const delta = tag.length - now.length;
    if (cursor >= after[i].end) cursor += delta;
    else if (cursor > after[i].start) cursor = Math.min(cursor, after[i].start + tag.length);
  }
  return { text, cursor };
}
