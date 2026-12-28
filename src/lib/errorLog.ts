// Errors of the interface that nothing has caught go in `errori.log`, on this computer.
import { logError } from "./api";

/** Most errors of one session: the same mistake may come back at each key. */
const MAX = 20;

/** The message and the places in the code: never the text of a file. */
export function describe(reason: unknown) {
  const error = reason instanceof Error ? reason : null;
  const first = (error ? `${error.name}: ${error.message}` : String(reason)).split("\n")[0].slice(0, 300);
  const places = (error?.stack ?? "").split("\n").filter((line) => /^\s+at /.test(line)).slice(0, 12);
  return [first, ...places].join("\n");
}

/** Returns the function that stops listening. */
export function watchErrors() {
  const seen = new Set<string>();
  const report = (reason: unknown) => {
    const text = describe(reason);
    // A harmless notice of the browser.
    if (text.includes("ResizeObserver loop") || seen.has(text) || seen.size >= MAX) return;
    seen.add(text);
    logError(text).catch(() => {});
  };
  const onError = (event: ErrorEvent) => report(event.error ?? event.message);
  const onRejection = (event: PromiseRejectionEvent) => report(event.reason);
  window.addEventListener("error", onError);
  window.addEventListener("unhandledrejection", onRejection);
  return () => {
    window.removeEventListener("error", onError);
    window.removeEventListener("unhandledrejection", onRejection);
  };
}
