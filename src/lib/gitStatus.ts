// One reading of the Git status for all the views. Each one asks for it when `version`
// changes: those that ask together get the same answer, instead of running git once each.
import { gitStatus, type GitStatus } from "./api";

let last: { key: string; at: number; result: Promise<GitStatus | null> } | null = null;

/** Views refresh together: a later request must see what changed in the meantime. */
const SHARED_MS = 1000;

/** `fresh` always runs git, for a change that did not raise `version`. */
export function sharedStatus(dir: string, version: number, fresh = false) {
  const key = `${version}|${dir.replaceAll("\\", "/").replace(/\/+$/, "").toLowerCase()}`;
  if (fresh || last?.key !== key || Date.now() - last.at > SHARED_MS) {
    last = { key, at: Date.now(), result: gitStatus(dir) };
  }
  return last.result;
}
