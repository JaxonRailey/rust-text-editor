/** The address of the live server for a file of the folder, or for its index. */
export function livePage(port: number, root: string, page: string | null) {
  const origin = `http://127.0.0.1:${port}/`;
  const base = root.replace(/[\\/]+$/, "") + "\\";
  if (!page || !page.toLowerCase().startsWith(base.toLowerCase())) return origin;
  return origin + page.slice(base.length).split(/[\\/]/).map(encodeURIComponent).join("/");
}

/**
 * The web address typed by the user, or null when it is not one.
 * Without a scheme it is https, and http for this computer.
 */
export function parseAddress(text: string): string | null {
  const typed = text.trim();
  if (!typed || /\s/.test(typed)) return null;
  // "localhost:8000" has a port, "file:" and "javascript:" are schemes.
  const scheme = /^[a-z][a-z\d+.-]*:(?!\d)/i.test(typed);
  const local = /^(localhost|127(\.\d+){3}|\[::1\])(?=[:/?#]|$)/i.test(typed);
  let url: URL;
  try {
    url = new URL(scheme ? typed : `${local ? "http" : "https"}://${typed}`);
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  // The addresses of the app itself.
  if (/\.localhost$/i.test(url.hostname)) return null;
  return url.href;
}
