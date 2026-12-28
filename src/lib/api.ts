import { Channel, invoke } from "@tauri-apps/api/core";

export interface Entry {
  name: string;
  path: string;
  is_dir: boolean;
}

export interface Change {
  path: string;
  orig_path: string | null;
  code: string;
}

/** The page of the remote repository: "owner/repo" and its address. */
export interface RemotePage {
  label: string;
  url: string;
}

export interface GitStatus {
  root: string;
  branch: string;
  upstream: string | null;
  ahead: number;
  behind: number;
  has_remote: boolean;
  has_commits: boolean;
  web: RemotePage | null;
  /** What Git has left half way, often for a conflict. */
  operation: "merge" | "rebase" | "cherry-pick" | "revert" | null;
  changes: Change[];
}

/** A provider as the backend shows it: the key itself never arrives. */
export interface ProviderInfo {
  id: string;
  name: string;
  base_url: string;
  models: string[];
  has_key: boolean;
  disabled: boolean;
}

/** A provider sent back to be saved. `api_key: null` keeps the stored key. */
export interface ProviderInput {
  id: string;
  name: string;
  base_url: string;
  models: string[];
  api_key: string | null;
  disabled: boolean;
}

export interface Config {
  providers: ProviderInfo[];
  /** The default model: `provider id::model name`. */
  model: string;
  /** The prompt in use: the user's, or the default. */
  system_prompt: string;
  default_system_prompt: string;
}

export interface ChatMessage {
  role: "system" | "user" | "assistant";
  content: string;
}

export interface SearchMatch {
  line: number;
  column: number;
  length: number;
  before: string;
  hit: string;
  after: string;
}

export interface SearchResults {
  files: { path: string; relative: string; matches: SearchMatch[] }[];
  total: number;
  truncated: boolean;
}

export const fileMtimes = (paths: string[]) =>
  invoke<(number | null)[]>("file_mtimes", { paths });

export const openConfig = (folder: boolean) => invoke<void>("open_config", { folder });

export const telegramSync = (reload: boolean) => invoke<void>("telegram_sync", { reload });

export const projectFile = (root: string, relative: string, create: boolean) =>
  invoke<{ path: string; exists: boolean }>("project_file", { root, relative, create });

export const settingsPath = () => invoke<string>("settings_path");

export const listModels = (provider: string | null, baseUrl: string, apiKey: string | null) =>
  invoke<string[]>("list_models", { provider, baseUrl, apiKey });

export interface SearchOptions {
  matchCase: boolean;
  wholeWord: boolean;
  regex: boolean;
}

/** A query as typed, with its options. */
export interface SearchRequest {
  root: string;
  query: string;
  options: SearchOptions;
}

/** `open` are the files with unsaved changes, searched as they are in the editor. */
export const searchFiles = (
  { root, query, options }: SearchRequest,
  open: { path: string; content: string }[],
) => invoke<SearchResults>("search_files", { root, query, options, open });

export const replaceText = (content: string, { query, options }: SearchRequest, replacement: string) =>
  invoke<{ content: string; count: number }>("replace_text", {
    content,
    query,
    replacement,
    options,
  });

export const replaceFiles = (
  { root, query, options }: SearchRequest,
  files: string[],
  replacement: string,
) =>
  invoke<{ count: number; files: number; failed: string[] }>("replace_files", {
    root,
    files,
    query,
    replacement,
    options,
  });

export const listDir = (path: string) => invoke<Entry[]>("list_dir", { path });

export type Encoding = "utf-8" | "utf-16le" | "utf-16be" | "windows-1252";

/** Unsaved text of an open file, kept on disk until it is saved or thrown away. */
export interface Draft {
  path: string;
  content: string;
  eol: "\n" | "\r\n";
  mtime: number;
  encoding: Encoding;
  /** Changed by the assistant and not saved by the user yet. */
  review: boolean;
}

export const recoverySave = (drafts: Draft[]) => invoke<void>("recovery_save", { drafts });

export const recoveryLoad = () => invoke<Draft[]>("recovery_load");

/** Files and folders asked from outside ("Open with"), handed over once. */
export const takeLaunchPaths = () => invoke<string[]>("take_launch_paths");

export const readFile = (path: string) =>
  invoke<{ content: string; mtime: number; encoding: Encoding }>("read_file", { path });

export const readImage = (path: string) => invoke<ArrayBuffer>("read_image", { path });

export const writeFile = (
  path: string,
  content: string,
  expectedMtime: number | null,
  encoding: Encoding = "utf-8",
) => invoke<number>("write_file", { path, content, expectedMtime, encoding });

export const createFile = (dir: string, name: string) =>
  invoke<string>("create_file", { dir, name });

export const createDir = (dir: string, name: string) =>
  invoke<string>("create_dir", { dir, name });

export const renamePath = (path: string, name: string) =>
  invoke<string>("rename_path", { path, name });

export const movePath = (path: string, dir: string) => invoke<string>("move_path", { path, dir });

export const duplicateFile = (path: string) => invoke<string>("duplicate_file", { path });

export const deletePath = (path: string) => invoke<void>("delete_path", { path });

export const revealPath = (path: string) => invoke<void>("reveal_path", { path });

/** `.editorconfig` and the configurations of Prettier that count for a file, nearest first. */
export const styleFiles = (path: string) =>
  invoke<import("./fileStyle").ConfigFile[]>("style_files", { path });

/** Every file of the folder but the ignored ones, for "open by name": paths with "/". */
export const projectFiles = (root: string) => invoke<string[]>("project_files", { root });

/** Asks for the "folder-changed" event of a folder, in place of the one before. */
export const watchFolder = (root: string | null) => invoke<void>("watch_folder", { root });

export const logError = (message: string) => invoke<void>("log_error", { message });

/** `path` tells the edition, from the Cargo.toml of its package. */
export const formatRust = (path: string, code: string) =>
  invoke<string>("format_rust", { path, code });

/** With `browser` the default browser opens too, on `page` or on the folder. */
export const liveStart = (root: string, page: string | null, browser: boolean) =>
  invoke<number>("live_start", { root, page, browser });

/** Opens a web address in the default browser. */
export const openPage = (url: string) => invoke<void>("open_page", { url });

export const liveStop = () => invoke<void>("live_stop");

export const gitStatus = (dir: string) => invoke<GitStatus | null>("git_status", { dir });

export interface Commit {
  hash: string;
  parents: string[];
  author: string;
  /** Seconds since 1970. */
  time: number;
  /** Full ref names, for example "HEAD -> refs/heads/main" or "tag: refs/tags/v1". */
  refs: string[];
  subject: string;
}

export interface Branch {
  name: string;
  remote: boolean;
  current: boolean;
}

export const gitLog = (root: string) => invoke<Commit[]>("git_log", { root });

/** The files a commit changed against its parent; without a parent, all its files. */
export const gitCommitChanges = (root: string, hash: string, parent: string | null) =>
  invoke<Change[]>("git_commit_changes", { root, hash, parent });

/** The lines added and removed in each file of a commit, by path: null for a binary file. */
export type CommitLines = Record<string, [number | null, number | null]>;

/** Slower than the list of the files: Git reads them all. */
export const gitCommitLines = (root: string, hash: string, parent: string | null) =>
  invoke<CommitLines>("git_commit_lines", { root, hash, parent });

/** The text of a file in a commit; null when the commit has no such file. */
export const gitCommitFile = (root: string, hash: string, path: string) =>
  invoke<string | null>("git_commit_file", { root, hash, path });

export const gitBranches = (root: string) => invoke<Branch[]>("git_branches", { root });

export const gitSwitch = (root: string, name: string, remote: boolean) =>
  invoke<void>("git_switch", { root, name, remote });

export const gitCreateBranch = (root: string, name: string, start: string | null) =>
  invoke<void>("git_create_branch", { root, name, start });

/** The text of a file at HEAD, or null when HEAD does not have it. */
export const gitHeadFile = (root: string, path: string) =>
  invoke<string | null>("git_head_file", { root, path });

export const gitCommit = (root: string, message: string) =>
  invoke<void>("git_commit", { root, message });

/** Puts whole files in the index. */
export const gitStage = (root: string, paths: string[]) =>
  invoke<void>("git_stage", { root, paths });

/** Takes whole files out of the index. */
export const gitUnstagePaths = (root: string, paths: string[]) =>
  invoke<void>("git_unstage_paths", { root, paths });

/** Takes lines out of the index (line numbers of the index, 1-based, ends included). */
export const gitUnstageLines = (root: string, path: string, ranges: [number, number][]) =>
  invoke<void>("git_unstage_lines", { root, path, ranges });

/** Throws away the unstaged changes of some lines (1-based, ends included). */
export const gitRevertLines = (root: string, path: string, ranges: [number, number][]) =>
  invoke<void>("git_revert_lines", { root, path, ranges });

/** Throws away the changes of some files that are not in the stage. */
export const gitDiscard = (root: string, paths: string[]) =>
  invoke<void>("git_discard", { root, paths });

/** The text of a file in the index; null when the index has no such file. */
export const gitIndexFile = (root: string, path: string) =>
  invoke<string | null>("git_index_file", { root, path });

/** Stages lines of the working copy (1-based, ends included); returns the new status code. */
export const gitStageLines = (root: string, path: string, ranges: [number, number][]) =>
  invoke<string | null>("git_stage_lines", { root, path, ranges });

export const gitInit = (dir: string) => invoke<void>("git_init", { dir });

export const gitClone = (url: string, parent: string) =>
  invoke<string>("git_clone", { url, parent });

export const gitPush = (root: string) => invoke<void>("git_push", { root });

/** Creates the repository on GitHub as `origin` and pushes, through the GitHub CLI. */
export const gitPublish = (root: string, name: string, isPrivate: boolean) =>
  invoke<void>("git_publish", { root, name, private: isPrivate });

export const gitOpenWeb = (root: string) => invoke<void>("git_open_web", { root });

/** Keeps one whole version of some files in conflict and marks them as resolved. */
export const gitResolve = (root: string, paths: string[], theirs: boolean) =>
  invoke<void>("git_resolve", { root, paths, theirs });

/** Finishes the merge or the rebase that a conflict had stopped. */
export const gitContinue = (root: string, message: string) =>
  invoke<void>("git_continue", { root, message });

/** Goes back to before the merge or the rebase. */
export const gitAbort = (root: string) => invoke<void>("git_abort", { root });

/** Reads the news of every remote; files and branches stay as they are. */
export const gitFetch = (root: string) => invoke<void>("git_fetch", { root });

/** The last commit, if it can be undone; the error says why it cannot. */
export const gitUndoable = (root: string) =>
  invoke<{ hash: string; subject: string }>("git_undoable", { root });

/** Takes the last commit back, with its changes in the index. Returns its message. */
export const gitUndoCommit = (root: string, hash: string) =>
  invoke<string>("git_undo_commit", { root, hash });

/** Changes put aside with `git stash`. */
export interface Stash {
  hash: string;
  /** Seconds since 1970. */
  time: number;
  branch: string;
  /** Empty when the user gave none. */
  message: string;
}

export const gitStashes = (root: string) => invoke<Stash[]>("git_stashes", { root });

/** Puts aside all the changes, new files included. */
export const gitStash = (root: string, message: string) =>
  invoke<void>("git_stash", { root, message });

/** Brings changes back and takes them off the list; with a conflict they stay there too. */
export const gitStashPop = (root: string, hash: string) =>
  invoke<void>("git_stash_pop", { root, hash });

export const gitStashDrop = (root: string, hash: string) =>
  invoke<void>("git_stash_drop", { root, hash });

/** Joins a branch into the current one. */
export const gitMerge = (root: string, name: string, remote: boolean) =>
  invoke<void>("git_merge", { root, name, remote });

/** Makes a commit that takes back what another did. */
export const gitRevert = (root: string, hash: string) => invoke<void>("git_revert", { root, hash });

/** Copies a commit onto the current branch. */
export const gitCherryPick = (root: string, hash: string) =>
  invoke<void>("git_cherry_pick", { root, hash });

/** Adds a remote and reads it; one that does not answer is not kept. */
export const gitAddRemote = (root: string, name: string, url: string) =>
  invoke<void>("git_add_remote", { root, name, url });

/** Renames a branch. Returns the remote branch left with the old name, if there is one. */
export const gitRenameBranch = (root: string, old: string, name: string) =>
  invoke<string | null>("git_rename_branch", { root, old, new: name });

export const gitPull = (root: string) => invoke<void>("git_pull", { root });

/** Stops the commit, pull, push, publication or clone that runs in a folder. */
export const gitCancel = (dir: string) => invoke<void>("git_cancel", { dir });

export const getConfig = () => invoke<Config>("get_config");

export const saveConfig = (providers: ProviderInput[], model: string, systemPrompt: string) =>
  invoke<Config>("save_config", { providers, model, systemPrompt });

export const chatSend = (
  id: number,
  messages: ChatMessage[],
  context: string | null,
  model: string | null,
  root: string | null,
  remote: boolean,
) => invoke<void>("chat_send", { id, messages, context, model, root, remote });

export interface McpStatus {
  name: string;
  disabled: boolean;
  running: boolean;
  tools: string[];
  error: string | null;
}

export const mcpLoad = () => invoke<{ path: string; text: string }>("mcp_load");
export const mcpSave = (text: string) => invoke<void>("mcp_save", { text });
/** What the servers are doing; none is started. */
export const mcpStatus = () => invoke<McpStatus[]>("mcp_status");
/** Starts one server again and tells what it offers. */
export const mcpStart = (name: string) => invoke<McpStatus>("mcp_start", { name });
/** The user's answer to the confirmation of a tool call. */
export const mcpApprove = (call: number, answer: "once" | "always" | "no") =>
  invoke<void>("mcp_approve", { call, answer });

export interface ContextFile {
  path: string;
  relative: string;
  content: string;
}

/** The files of the folder the chat may send, without their content. */
export const folderFiles = (root: string) =>
  invoke<{ path: string; relative: string }[]>("folder_files", { root });

/** The content of the named files; `skipped` are those too large or not text. */
export const readContext = (root: string, relatives: string[]) =>
  invoke<{ files: ContextFile[]; skipped: string[] }>("read_context", { root, relatives });

export interface ChatCommand {
  /** File name without ".md": typed after "/". */
  name: string;
  content: string;
  /** Set for a skill. */
  description?: string | null;
}

/** The commands of the folder (`.agents/commands`) and the skills, of the folder and global. */
export const listCommands = (root: string | null) => invoke<ChatCommand[]>("list_commands", { root });

export const chatCancel = () => invoke<void>("chat_cancel");

/** Starts a shell. Its output arrives as raw bytes; an empty message means it has ended. */
export const termSpawn = (
  cwd: string | null,
  cols: number,
  rows: number,
  onOutput: (bytes: Uint8Array) => void,
) => {
  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (data) => onOutput(new Uint8Array(data));
  return invoke<number>("term_spawn", { cwd, cols, rows, onOutput: channel });
};

export const termWrite = (id: number, data: string) => invoke<void>("term_write", { id, data });

export const termResize = (id: number, cols: number, rows: number) =>
  invoke<void>("term_resize", { id, cols, rows });

export const termKill = (id: number) => invoke<void>("term_kill", { id });

/** True for `base` itself and for anything inside it. Windows paths ignore case. */
export const within = (path: string, base: string) => {
  const p = path.toLowerCase();
  const b = base.toLowerCase();
  return p === b || p.startsWith(b + "\\");
};

export const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).pop() ?? path;

export interface TelegramStatus {
  state: "off" | "connecting" | "pairing" | "connected" | "error";
  bot: string | null;
  /** Pairing code, while no chat is paired. */
  code: string | null;
  message: string | null;
}

export const telegramStatus = () => invoke<TelegramStatus>("telegram_status");
export const telegramConnect = (token: string) => invoke<void>("telegram_connect", { token });
export const telegramDisconnect = () => invoke<void>("telegram_disconnect");
/** A message or file exchanged with the phone. */
export interface TelegramItem {
  id: number;
  incoming: boolean;
  text: string;
  file: string | null;
  /** Milliseconds since 1970. */
  time: number;
}

export const telegramItems = () => invoke<TelegramItem[]>("telegram_items");
export const telegramSendText = (text: string) => invoke<void>("telegram_send_text", { text });
export const telegramSendFile = (path: string) => invoke<void>("telegram_send_file", { path });
/** Gives Telegram the outcome of a "/ai" question the assistant panel took. */
export const telegramAiReply = (id: number, text: string | null, error: string | null) =>
  invoke<void>("telegram_ai_reply", { id, text, error });
/** Tells the remote control which folder is open. */
export const telegramSetRoot = (root: string | null) => invoke<void>("telegram_set_root", { root });
