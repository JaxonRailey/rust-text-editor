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

export interface GitStatus {
  root: string;
  branch: string;
  upstream: string | null;
  ahead: number;
  behind: number;
  has_remote: boolean;
  changes: Change[];
}

/** A provider as the backend shows it: the key itself never arrives. */
export interface ProviderInfo {
  id: string;
  name: string;
  base_url: string;
  models: string[];
  has_key: boolean;
}

/** A provider sent back to be saved. `api_key: null` keeps the stored key. */
export interface ProviderInput {
  id: string;
  name: string;
  base_url: string;
  models: string[];
  api_key: string | null;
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

export const readFile = (path: string) =>
  invoke<{ content: string; mtime: number }>("read_file", { path });

export const readImage = (path: string) => invoke<ArrayBuffer>("read_image", { path });

export const writeFile = (path: string, content: string, expectedMtime: number | null) =>
  invoke<number>("write_file", { path, content, expectedMtime });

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

export const formatRust = (code: string) => invoke<string>("format_rust", { code });

export const liveStart = (root: string, page: string | null) =>
  invoke<number>("live_start", { root, page });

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

/** Puts a file back as it is at HEAD; `from` is the old name of a renamed file. */
/** Throws away the changes of some files that are not in the stage. */
export const gitDiscard = (root: string, paths: string[]) =>
  invoke<void>("git_discard", { root, paths });

export const gitRevertFile = (root: string, path: string, from: string | null) =>
  invoke<void>("git_revert_file", { root, path, from });

/** The text of a file in the index; null when the index has no such file. */
export const gitIndexFile = (root: string, path: string) =>
  invoke<string | null>("git_index_file", { root, path });

/** Stages lines of the working copy (1-based, ends included); returns the new status code. */
export const gitStageLines = (root: string, path: string, ranges: [number, number][]) =>
  invoke<string | null>("git_stage_lines", { root, path, ranges });

/** Takes a file out of the index; returns the new status code. */
export const gitUnstage = (root: string, path: string) =>
  invoke<string | null>("git_unstage", { root, path });

export const gitInit = (dir: string) => invoke<void>("git_init", { dir });

export const gitClone = (url: string, parent: string) =>
  invoke<string>("git_clone", { url, parent });

export const gitPush = (root: string) => invoke<void>("git_push", { root });

export const gitPull = (root: string) => invoke<void>("git_pull", { root });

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
