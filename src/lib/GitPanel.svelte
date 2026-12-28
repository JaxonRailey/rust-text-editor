<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import {
    gitAbort,
    gitAddRemote,
    gitCancel,
    gitBranches,
    gitCommit,
    gitContinue,
    gitDiscard,
    gitFetch,
    gitMerge,
    gitRenameBranch,
    gitStash,
    gitStashDrop,
    gitStashes,
    gitStashPop,
    gitUndoable,
    gitUndoCommit,
    gitStage,
    gitUnstagePaths,
    gitCreateBranch,
    gitSwitch,
    gitInit,
    gitPublish,
    gitPull,
    gitPush,
    gitResolve,
    type Change,
    type GitStatus,
    type RemotePage,
    type Stash,
  } from "./api";
  import { sharedStatus } from "./gitStatus";
  import { ask, message as tell } from "./dialogs.svelte";
  import ContextMenu from "./ContextMenu.svelte";
  import FileIcon from "./FileIcon.svelte";
  import { changeBadge, changeTree, isConflict, renamedNote, type ChangeNode } from "./gitView";
  import Icon from "./Icon.svelte";
  import FormDialog, { type Form } from "./FormDialog.svelte";
  import PublishDialog from "./PublishDialog.svelte";

  let {
    root,
    version,
    oncount,
    onbranch,
    onremote,
    onchanged,
    onindex,
    onbeforeswitch,
    ondiff,
    isunsaved,
    diffPath = null,
    diffStaged = false,
  }: {
    root: string;
    version: number;
    oncount: (changes: number) => void;
    /** Current branch, or null outside a repository. */
    onbranch?: (branch: string | null) => void;
    /** Page of the remote repository, or null without one. */
    onremote?: (page: RemotePage | null) => void;
    /** Files or history changed: the explorer, the tabs and the graph must reload. */
    onchanged?: () => void;
    /** Files went into or out of the index: the open diffs must mark their lines again. */
    onindex?: () => void;
    /** Asked before the files change, with what is about to happen; false cancels. */
    onbeforeswitch?: (action?: string) => Promise<boolean>;
    /** Opens the changes of a file in the editor, side by side. */
    ondiff?: (repo: string, change: Change, staged: boolean) => void;
    /** True when the file is open with text that is not on disk yet. */
    isunsaved?: (repo: string, path: string) => boolean;
    /** Path of the change whose diff is in front. */
    diffPath?: string | null;
    /** True when that diff is the one of the staged changes. */
    diffStaged?: boolean;
  } = $props();

  let status = $state<GitStatus | null>(null);
  let stashes = $state.raw<Stash[]>([]);
  let loaded = $state(false);
  let collapsed = $state<string[]>([]);
  let message = $state("");
  let error = $state("");
  let busy = $state(false);
  /** Operation in progress, shown while busy. */
  let running = $state("");
  /** Folder of an operation that can be stopped, once it takes more than a moment. */
  let stoppable = $state<string | null>(null);
  /** Why the last reading of the status failed; it goes away at the next good one. */
  let loadError = $state("");
  const shownError = $derived(error || loadError);
  let reading = 0;

  /** `fresh` reads again after an operation of this panel, which did not change `version`. */
  async function refresh(fresh = true) {
    const mine = ++reading;
    try {
      const next = await sharedStatus(root, version, fresh);
      const aside = next ? await gitStashes(next.root) : [];
      // An older reading that ends late must not replace a newer one.
      if (mine !== reading) return;
      status = next;
      stashes = aside;
      loadError = "";
    } catch (e) {
      if (mine !== reading) return;
      loadError = String(e);
    }
    loaded = true;
  }

  $effect(() => {
    void version;
    void root;
    void refresh(false);
  });

  $effect(() => oncount(status?.changes.length ?? 0));
  $effect(() => onbranch?.(status?.branch ?? null));
  $effect(() => onremote?.(status?.web ?? null));

  /** True when the index differs from HEAD for the file. */
  const inIndex = (c: Change) => !isConflict(c.code) && "MARCD".includes(c.code[0]);
  /** True when the working copy differs from the index, or the file is new or in conflict. */
  const inTree = (c: Change) => c.code === "??" || isConflict(c.code) || c.code[1] !== " ";
  const stagedChanges = $derived(status?.changes.filter(inIndex) ?? []);
  const unstagedChanges = $derived(status?.changes.filter(inTree) ?? []);
  const conflicts = $derived(status?.changes.filter((c) => isConflict(c.code)) ?? []);
  const stagedTree = $derived(changeTree(stagedChanges));
  const unstagedTree = $derived(changeTree(unstagedChanges));

  /** The code to show for a file in a section: what the index or the working copy has. */
  const sideCode = (c: Change, staged: boolean) =>
    c.code === "??" || isConflict(c.code) ? c.code : staged ? `${c.code[0]} ` : ` ${c.code[1]}`;

  const pathsOf = (changes: Change[]) =>
    changes.flatMap((c) => (c.orig_path ? [c.path, c.orig_path] : [c.path]));

  /** The version on disk is the one Git takes: text still in a tab would be left out. */
  function allSaved(changes: Change[]) {
    const open = changes.find((c) => status && isunsaved?.(status.root, c.path));
    if (open) error = `${open.path} ha modifiche non salvate: salvalo prima.`;
    return !open;
  }

  /** Name of what Git left half way, and of the commands that end it. */
  const operations = {
    merge: ["Merge in corso", "Concludi il merge", "Annulla il merge"],
    rebase: ["Rebase in corso", "Continua il rebase", "Annulla il rebase"],
    "cherry-pick": ["Cherry-pick in corso", "Continua il cherry-pick", "Annulla il cherry-pick"],
    revert: ["Revert in corso", "Continua il revert", "Annulla il revert"],
  } as const;
  const operation = $derived(status?.operation ? operations[status.operation] : null);

  /** Keeps one whole version of the files in conflict, after asking. */
  async function resolve(changes: Change[], theirs: boolean, what: string) {
    if (!status || !changes.length || !allSaved(changes)) return;
    const repo = status.root;
    const side = theirs ? "in arrivo" : "attuale";
    const text = `Tenere solo la versione ${side} di ${what}? L'altra versione, e ciò che hai cambiato a mano nel file, non restano.`;
    if (!(await ask(text, { title: "Risolvi il conflitto", okLabel: "Tieni", kind: "warning" }))) return;
    await run("Risolvo il conflitto…", () => gitResolve(repo, changes.map((c) => c.path), theirs), true);
  }

  let conflictMenu: ContextMenu;

  function showConflict(event: MouseEvent, changes: Change[], what: string) {
    void conflictMenu.show(event, [
      ...(changes.length === 1
        ? [{ label: "Apri il file", run: () => showDiff(changes[0], false) }]
        : []),
      { label: "Tieni la versione attuale", run: () => void resolve(changes, false, what) },
      { label: "Tieni la versione in arrivo", run: () => void resolve(changes, true, what) },
      { label: "Segna come risolto", run: () => void move(changes, true) },
    ], "below");
  }

  /** Only a merge makes a commit of its own: the others keep the message of theirs. */
  const keepsMessage = $derived(!!status?.operation && status.operation !== "merge");

  function finish() {
    if (!status) return;
    const repo = status.root;
    const own = keepsMessage ? "" : message;
    return run("Un momento…", async () => {
      await gitContinue(repo, own);
      if (own) message = "";
    }, true, repo);
  }

  async function abort() {
    if (!status || !operation) return;
    const repo = status.root;
    const text = `${operation[2]}? I file tornano com'erano prima, e ciò che hai risolto va perso.`;
    if (!(await ask(text, { title: operation[2], okLabel: "Annulla tutto", cancelLabel: "Indietro", kind: "warning", danger: true }))) return;
    await run("Annullo…", () => gitAbort(repo), true);
  }

  /** Moves a folder or a whole section. A file in conflict is marked as resolved only by itself. */
  function moveAll(changes: Change[], toIndex: boolean) {
    const settled = changes.filter((c) => !isConflict(c.code));
    if (settled.length) return move(settled, toIndex);
    error = "I file in conflitto si segnano come risolti uno alla volta.";
  }

  /** Puts files in the index, or takes them out. */
  function move(changes: Change[], toIndex: boolean) {
    if (!status || !changes.length) return;
    const repo = status.root;
    if (toIndex && !allSaved(changes.filter((c) => isConflict(c.code)))) return;
    const paths = pathsOf(changes);
    return run(
      toIndex ? "Stage in corso…" : "Rimozione dallo stage…",
      async () => {
        await (toIndex ? gitStage(repo, paths) : gitUnstagePaths(repo, paths));
        onindex?.();
      },
    );
  }

  /** Throws away the changes of the working copy, after asking. New files go to the Recycle Bin. */
  async function discard(all: Change[], what: string) {
    if (!status || !all.length) return;
    const repo = status.root;
    // Git cannot restore a file in conflict: it stays as it is.
    const changes = all.filter((c) => !isConflict(c.code));
    if (!changes.length) {
      error = "I file in conflitto non si possono scartare: risolvi prima il conflitto.";
      return;
    }
    const left = all.length - changes.length;
    const fresh = changes.filter((c) => c.code === "??").length;
    const text =
      `Scartare le modifiche a ${what}?` +
      (changes.length > fresh ? " Non si può annullare." : "") +
      (fresh ? ` ${fresh === 1 ? "Il file nuovo andrà" : `I ${fresh} file nuovi andranno`} nel Cestino.` : "") +
      (left ? ` ${left === 1 ? "Il file in conflitto resta com'è" : `I ${left} file in conflitto restano come sono`}.` : "");
    if (!(await ask(text, { title: "Scarta le modifiche", okLabel: "Scarta", cancelLabel: "Annulla", kind: "warning", danger: changes.length > fresh }))) return;
    const paths = changes.map((c) => c.path);
    await run("Scarto le modifiche…", async () => {
      await gitDiscard(repo, paths);
      onchanged?.();
      onindex?.();
    });
  }

  function toggleCollapse(path: string) {
    collapsed = collapsed.includes(path)
      ? collapsed.filter((p) => p !== path)
      : [...collapsed, path];
  }

  let branchMenu: ContextMenu;
  let moreMenu: ContextMenu;
  /** The dialog that asks for a name, an address or a branch, if one is open. */
  let form = $state.raw<Form | null>(null);

  function openForm(next: Form) {
    error = "";
    form = next;
  }

  async function showBranches(event: MouseEvent) {
    if (!status) return;
    const repo = status.root;
    // The event loses its target after the await.
    const button = event.currentTarget;
    let list;
    try {
      list = await gitBranches(repo);
    } catch (e) {
      error = String(e);
      return;
    }
    Object.defineProperty(event, "currentTarget", { value: button, configurable: true });
    void branchMenu.show(event, [
      { label: "Nuovo branch…", run: askBranch },
      ...list.map((b) => ({
        label: b.remote ? `${b.name} (remoto)` : b.name,
        keys: b.current ? "attuale" : undefined,
        disabled: b.current,
        run: () => void switchTo(b.name, b.remote),
      })),
    ], "below");
  }

  async function switchTo(name: string, remote: boolean) {
    if (!status || (onbeforeswitch && !(await onbeforeswitch()))) return;
    const repo = status.root;
    await run("Switch in corso…", () => gitSwitch(repo, name, remote), true);
  }

  const detached = $derived(!!status?.branch.startsWith("HEAD ("));
  const here = $derived(detached ? "HEAD" : (status?.branch ?? ""));

  // With an error the dialog stays open and shows it, so the fields can be corrected.
  function askBranch() {
    if (!status) return;
    const repo = status.root;
    openForm({
      title: "Nuovo branch",
      text: `Parte da ${here}.`,
      action: "Crea",
      working: "Creazione…",
      fields: [{ label: "Nome" }],
      submit: async ([name]) => {
        if (await run("Creazione del branch…", () => gitCreateBranch(repo, name, null), true)) form = null;
      },
    });
  }

  function showMore(event: MouseEvent) {
    if (!status) return;
    const halfWay = !!status.operation || !!conflicts.length;
    void moreMenu.show(event, [
      { label: "Stash…", disabled: halfWay || !status.has_commits, run: askStash },
      { label: "Reset soft dell'ultimo commit…", disabled: halfWay || !status.has_commits, run: () => void undoCommit() },
      { label: "Merge…", disabled: halfWay || !status.has_commits, run: () => void askMerge() },
      { label: "Rinomina branch…", disabled: detached || !status.has_commits, run: askRename },
      { label: "Aggiungi remote…", run: askRemote },
      { label: "Aggiorna", run: () => ((error = ""), void refresh()) },
    ], "below");
  }

  async function askMerge() {
    if (!status) return;
    const repo = status.root;
    let list;
    try {
      list = (await gitBranches(repo)).filter((b) => !b.current);
    } catch (e) {
      error = String(e);
      return;
    }
    if (!list.length) {
      await tell("Non ci sono altri branch per il merge.", { title: "Merge" });
      return;
    }
    openForm({
      title: `Merge in ${here}`,
      text: "Scegli il branch di cui fare il merge.",
      action: "Merge",
      working: "Merge…",
      fields: [{
        label: "Branch di cui fare il merge",
        value: "0",
        options: list.map((b, i) => ({ value: String(i), label: b.name, note: b.remote ? "remoto" : undefined })),
      }],
      submit: async ([chosen]) => {
        const { name, remote } = list[Number(chosen)];
        if (onbeforeswitch && !(await onbeforeswitch("Fare il merge"))) return;
        const done = await run("Merge in corso…", () => gitMerge(repo, name, remote), true, repo);
        // A conflict is resolved in the panel.
        if (done || status?.operation || conflicts.length) form = null;
      },
    });
  }

  function fetch() {
    if (!status) return;
    const repo = status.root;
    return run("Fetch in corso…", () => gitFetch(repo), true, repo);
  }

  async function undoCommit() {
    if (!status) return;
    const repo = status.root;
    let last;
    try {
      last = await gitUndoable(repo);
    } catch (e) {
      error = String(e);
      return;
    }
    const text = `Fare il reset soft del commit “${last.subject}”? Il commit sparisce e le sue modifiche tornano in stage. I file restano come sono.`;
    if (!(await ask(text, { title: "Reset soft dell'ultimo commit", okLabel: "Reset" }))) return;
    const { hash } = last;
    await run("Reset in corso…", async () => {
      const old = await gitUndoCommit(repo, hash);
      // Ready to be corrected, unless another one is being written.
      if (!message.trim()) message = old;
    }, true);
  }

  function askRename() {
    if (!status) return;
    const { root: repo, branch } = status;
    openForm({
      title: "Rinomina branch",
      action: "Rinomina",
      working: "Rinomino…",
      fields: [{ label: "Nuovo nome", value: branch, change: true }],
      submit: async ([name]) => {
        let left: string | null = null;
        const done = await run("Rinomino il branch…", async () => {
          left = await gitRenameBranch(repo, branch, name);
        }, true);
        if (!done) return;
        form = null;
        if (left) await tell(renamedNote(left), { title: "Branch rinominato" });
      },
    });
  }

  function askRemote() {
    if (!status) return;
    const repo = status.root;
    openForm({
      title: "Aggiungi remote",
      text: "L'indirizzo viene controllato subito. Un remote che non risponde non viene aggiunto.",
      action: "Aggiungi",
      working: "Controllo…",
      fields: [
        // The usual name, when it is free.
        { label: "Nome", value: status.has_remote ? "" : "origin" },
        { label: "Indirizzo", placeholder: "https://… oppure git@…" },
      ],
      submit: async ([name, url]) => {
        if (await run("Leggo il remote…", () => gitAddRemote(repo, name, url), true, repo)) form = null;
      },
    });
  }

  function askStash() {
    if (!status) return;
    const repo = status.root;
    openForm({
      title: "Stash",
      text: "Toglie le modifiche dai file e le conserva, file nuovi compresi. Si riprendono con pop, dalla sezione “Stash” del pannello.",
      action: "Stash",
      working: "Stash…",
      fields: [{ label: "Nome (facoltativo)", optional: true }],
      submit: async ([name]) => {
        if (onbeforeswitch && !(await onbeforeswitch("Fare lo stash"))) return;
        if (await run("Stash in corso…", () => gitStash(repo, name), true)) form = null;
      },
    });
  }

  async function takeBack(stash: Stash) {
    if (!status) return;
    const repo = status.root;
    if (onbeforeswitch && !(await onbeforeswitch("Fare il pop dello stash"))) return;
    await run("Pop in corso…", async () => {
      await gitStashPop(repo, stash.hash);
      forget(stash);
    }, true);
  }

  async function dropStash(stash: Stash) {
    if (!status) return;
    const repo = status.root;
    const text = `Fare il drop dello stash “${stashName(stash)}”? Le sue modifiche vengono eliminate e non si possono recuperare.`;
    if (!(await ask(text, { title: "Drop dello stash", okLabel: "Drop", kind: "warning", danger: true }))) return;
    await run("Drop in corso…", async () => {
      await gitStashDrop(repo, stash.hash);
      forget(stash);
    });
  }

  /** Off the list at once: the next reading may take a moment. */
  const forget = (stash: Stash) => (stashes = stashes.filter((s) => s.hash !== stash.hash));

  const stashName = (stash: Stash) => stash.message || "Senza nome";
  const when = new Intl.DateTimeFormat("it-IT", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });

  function showDiff(change: Change, staged: boolean) {
    if (status) ondiff?.(status.root, change, staged);
  }

  function commit() {
    if (!status) return;
    const repo = status.root;
    return run("Commit in corso…", async () => {
      await gitCommit(repo, message);
      message = "";
    }, true, repo);
  }

  /**
   * Runs one Git operation at a time, then reloads the status. With `stopIn`, the folder it
   * works in, the user can stop it: it may wait for the network or for a hook. Returns true
   * when it has worked.
   */
  async function run(label: string, action: () => Promise<void>, filesChanged = false, stopIn: string | null = null) {
    if (busy) return false;
    busy = true;
    running = label;
    let done = false;
    const timer = setTimeout(() => (stoppable = stopIn), 1000);
    let fresh = true;
    try {
      await action();
      error = "";
      done = true;
      if (filesChanged && onchanged) {
        onchanged();
        // The new `version` already asks for a new reading.
        fresh = false;
      }
    } catch (e) {
      error = String(e);
      // A pull stopped by a conflict is an error, and has changed the files.
      if (filesChanged && onchanged) {
        onchanged();
        fresh = false;
      }
    }
    clearTimeout(timer);
    stoppable = null;
    await refresh(fresh);
    busy = false;
    running = "";
    return done;
  }

  const init = () => run("Inizializzazione…", () => gitInit(root), true);
  function pull() {
    if (!status) return;
    const repo = status.root;
    return run("Pull in corso…", () => gitPull(repo), true, repo);
  }
  const stop = () => stoppable && void gitCancel(stoppable);

  /** True while the dialog offers to publish the repository on GitHub. */
  let publishing = $state(false);
  let defaultName = $state("");
  const showPublish = $derived(publishing && !!status && !status.has_remote);
  // Once there is a remote the offer is over: it must not come back by itself.
  $effect(() => {
    if (status?.has_remote) publishing = false;
  });

  /** True when there are commits that no remote branch has yet. */
  const needsPush = $derived(
    !!status?.has_commits &&
      !status.branch.startsWith("HEAD (") &&
      (!status.upstream || status.ahead > 0),
  );

  /**
   * The one button under the message: it does the next step. Staged files come first,
   * or a partial stage could never be committed.
   */
  const step = $derived.by(() => {
    if (conflicts.length) return "conflict";
    if (operation) return "finish";
    if (stagedChanges.length) return "commit";
    if (unstagedChanges.length) return "stage";
    return needsPush ? "push" : "clean";
  });
  const stepIcons = { conflict: "alert", finish: "check", commit: "check", stage: "plus", push: "arrow-up", clean: "check" } as const;

  // The button ignores the second click of a double click: it could push.
  function runStep() {
    if (step === "stage") return move(unstagedChanges, true);
    if (step === "finish") return finish();
    if (step === "commit") return commit();
    if (step === "push") return push();
  }

  /** Without a remote there is nowhere to push: the first push offers to publish. */
  function push() {
    if (!status) return;
    const repo = status.root;
    if (status.has_remote) return run("Push in corso…", () => gitPush(repo), true, repo);
    // The folder name, with the characters GitHub does not accept turned into "-".
    const folder = repo.split(/[\\/]/).filter(Boolean).pop() ?? "";
    defaultName = folder.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^-+|-+$/g, "");
    error = "";
    publishing = true;
  }

  function publish(name: string, isPrivate: boolean) {
    if (!status) return;
    const repo = status.root;
    return run(
      "Pubblicazione su GitHub…",
      async () => {
        await gitPublish(repo, name, isPrivate);
        publishing = false;
      },
      true,
      repo,
    );
  }
</script>

{#snippet node(item: ChangeNode, depth: number, staged: boolean)}
  {#if item.kind === "dir"}
    {@const key = `${staged ? "s" : "u"}:${item.path}`}
    {@const open = !collapsed.includes(key)}
    <div
      class="row"
      style:padding-left="{depth * 24 + 6}px"
      style:background-size="{depth * 24}px 100%"
    >
      <button
        class="path"
        title={open ? "Chiudi la cartella" : "Apri la cartella"}
        aria-label="{open ? 'Chiudi' : 'Apri'} la cartella {item.path}"
        aria-expanded={open}
        onclick={() => toggleCollapse(key)}
      >
        <span class="chevron" class:open><Icon name="chevron" size={12} stroke={2} /></span>
        <FileIcon name={item.name} dir {open} />
        <span class="name">{item.name}</span>
      </button>
      {#if !staged}
        <button
          class="act danger"
          title="Scarta le modifiche della cartella"
          aria-label="Scarta le modifiche di {item.path}"
          disabled={busy}
          onclick={() => discard(item.changes, `la cartella ${item.name}`)}
        >
          <Icon name="undo" size={14} stroke={2} />
        </button>
      {/if}
      <button
        class="act"
        title={staged ? "Rimuovi tutta la cartella dallo stage" : "Metti in stage tutta la cartella"}
        aria-label="{staged ? 'Rimuovi dallo stage' : 'Metti in stage'} {item.path}"
        disabled={busy}
        onclick={() => moveAll(item.changes, !staged)}
      >
        <Icon name={staged ? "minus" : "plus"} size={14} stroke={2} />
      </button>
      <span class="code"></span>
    </div>
    {#if open}
      {#each item.children as child (child.kind === "dir" ? `d:${child.path}` : `f:${child.change.path}`)}
        {@render node(child, depth + 1, staged)}
      {/each}
    {/if}
  {:else}
    {@const change = item.change}
    {@const [letter, kind, label] = changeBadge(sideCode(change, staged))}
    <div
      class="row"
      class:active={diffPath === change.path && diffStaged === staged}
      style:padding-left="{depth * 24 + 6}px"
      style:background-size="{depth * 24}px 100%"
    >
      <button
        class="path"
        title="{change.path} — {staged ? 'mostra le modifiche in stage' : 'mostra le modifiche non in stage'}"
        onclick={() => showDiff(change, staged)}
      >
        <span class="chevron"></span>
        <FileIcon name={item.name} />
        <span class="name {kind}" class:struck={kind === "deleted" && !isConflict(change.code)}>{item.name}</span>
      </button>
      {#if isConflict(change.code)}
        <button
          class="act shown"
          title="Risolvi il conflitto…"
          aria-label="Risolvi il conflitto di {change.path}"
          disabled={busy}
          onclick={(event) => showConflict(event, [change], item.name)}
        >
          <Icon name="alert" size={14} stroke={2} />
        </button>
      {:else if !staged}
        <button
          class="act danger"
          title="Scarta le modifiche"
          aria-label="Scarta le modifiche di {change.path}"
          disabled={busy}
          onclick={() => discard([change], item.name)}
        >
          <Icon name="undo" size={14} stroke={2} />
        </button>
      {/if}
      <button
        class="act"
        title={staged ? "Rimuovi dallo stage" : isConflict(change.code) ? "Segna come risolto" : "Metti in stage"}
        aria-label="{staged ? 'Rimuovi dallo stage' : 'Metti in stage'} {change.path}"
        disabled={busy}
        onclick={() => move([change], !staged)}
      >
        <Icon name={staged ? "minus" : "plus"} size={14} stroke={2} />
      </button>
      <span class="code {kind}" title={label}>{letter}</span>
    </div>
  {/if}
{/snippet}

<div class="git">
  {#if status}
    <div class="branch">
      <button
        class="branch-name"
        title={status.upstream
          ? `${status.branch} → ${status.upstream}. Cambia o crea un branch`
          : `${status.branch}. Cambia o crea un branch`}
        disabled={busy}
        onclick={showBranches}
      >
        <Icon name="branch" size={14} />
        <span>{status.branch}</span>
        <span class="down"><Icon name="chevron" size={11} stroke={2} /></span>
      </button>
      <button
        class="icon-btn"
        title={status.has_remote ? "Fetch: controlla le novità sul remote, senza toccare i file" : "Fetch: nessun remote configurato"}
        disabled={busy || !status.has_remote}
        onclick={fetch}
      >
        <Icon name="fetch" size={14} />
      </button>
      <button
        class="icon-btn sync"
        title={status.upstream
          ? `Pull da ${status.upstream}${status.behind ? ` (${status.behind} da ricevere)` : ""}`
          : "Pull: nessun branch remoto collegato"}
        disabled={busy || !status.upstream}
        onclick={pull}
      >
        <Icon name="arrow-down" size={14} />{#if status.behind}<span>{status.behind}</span>{/if}
      </button>
      <button
        class="icon-btn sync"
        title={status.upstream
          ? `Push su ${status.upstream}${status.ahead ? ` (${status.ahead} da inviare)` : ""}`
          : status.has_remote
            ? "Push: crea il branch sul remote e lo collega"
            : "Push: pubblica il repository su GitHub"}
        disabled={busy}
        onclick={push}
      >
        <Icon name="arrow-up" size={14} />{#if status.ahead}<span>{status.ahead}</span>{/if}
      </button>
      <button class="icon-btn" title="Altri comandi" aria-label="Altri comandi" aria-haspopup="menu" disabled={busy} onclick={showMore}>
        <Icon name="more" size={14} stroke={2.6} />
      </button>
    </div>
    {#if operation || conflicts.length}
      <div class="halfway" role="status">
        <strong>{operation?.[0] ?? "File in conflitto"}</strong>
        <span>
          {conflicts.length
            ? "Apri i file in conflitto e scegli cosa tenere, poi segnali come risolti con +."
            : "Nessun conflitto rimasto: puoi concludere."}
          {#if status.operation === "rebase" && conflicts.length}
            In un rebase la versione in arrivo è quella del tuo commit.
          {/if}
        </span>
        <div class="halfway-actions">
          {#if conflicts.length > 1}
            <button class="link" disabled={busy} onclick={(event) => showConflict(event, conflicts, "tutti i file in conflitto")}>Risolvi tutti…</button>
          {/if}
          {#if operation}
            <button class="link" disabled={busy} onclick={abort}>{operation[2]}</button>
          {/if}
        </div>
      </div>
    {/if}
    <div class="composer">
      <textarea
        rows="3"
        placeholder={status.operation === "merge" ? "Messaggio (vuoto: quello di Git)" : "Messaggio di commit"}
        disabled={keepsMessage}
        title={keepsMessage ? "Il commit tiene il suo messaggio" : undefined}
        bind:value={message}
        onkeydown={(event) => {
          if (!event.ctrlKey || event.key !== "Enter" || busy) return;
          if (step === "finish") finish();
          else if (step === "commit" && message.trim()) commit();
        }}></textarea>
      <div class="step">
        <button
          class="btn action {step}"
          class:working={!!running}
          aria-live="polite"
          title={step === "commit" ? "Commit (Ctrl+Invio)" : undefined}
          disabled={busy || step === "clean" || step === "conflict" || (step === "commit" && !message.trim())}
          onclick={(event) => event.detail < 2 && runStep()}
        >
          <Icon name={stepIcons[step]} size={15} stroke={2.2} />
          {#if running}
            {running}
          {:else if step === "stage"}
            Metti tutto in stage ({unstagedChanges.length})
          {:else if step === "commit"}
            Commit di {stagedChanges.length} file
          {:else if step === "push"}
            Push delle modifiche{status.ahead ? ` (${status.ahead})` : ""}
          {:else if step === "conflict"}
            Conflitti da risolvere: {conflicts.length}
          {:else if step === "finish"}
            {operation?.[1]}
          {:else}
            Nessuna modifica
          {/if}
        </button>
        {#if stoppable}
          <button class="icon-btn" title="Ferma" aria-label="Ferma l'operazione" onclick={stop}>
            <Icon name="stop" size={14} stroke={2.2} />
          </button>
        {/if}
      </div>
    </div>
    {#if stagedChanges.length}
      <div class="section">
        <span>In stage</span>
        <span class="head-actions">
          <button
            class="act shown"
            title="Rimuovi tutto dallo stage"
            aria-label="Rimuovi tutto dallo stage"
            disabled={busy}
            onclick={() => move(stagedChanges, false)}
          >
            <Icon name="minus" size={14} stroke={2} />
          </button>
          <span class="count">{stagedChanges.length}</span>
        </span>
      </div>
      <div class="list">
        {#each stagedTree as item (item.kind === "dir" ? `d:${item.path}` : `f:${item.change.path}`)}
          {@render node(item, 0, true)}
        {/each}
      </div>
    {/if}
    <div class="section">
      <span>Modifiche</span>
      <span class="head-actions">
        {#if unstagedChanges.length}
          <button
            class="act shown danger"
            title="Scarta tutte le modifiche"
            aria-label="Scarta tutte le modifiche"
            disabled={busy}
            onclick={() => discard(unstagedChanges, "tutti i file")}
          >
            <Icon name="undo" size={14} stroke={2} />
          </button>
          <button
            class="act shown"
            title="Metti in stage tutto"
            aria-label="Metti in stage tutto"
            disabled={busy}
            onclick={() => moveAll(unstagedChanges, true)}
          >
            <Icon name="plus" size={14} stroke={2} />
          </button>
        {/if}
        <span class="count">{unstagedChanges.length}</span>
      </span>
    </div>
    <div class="list">
      {#each unstagedTree as item (item.kind === "dir" ? `d:${item.path}` : `f:${item.change.path}`)}
        {@render node(item, 0, false)}
      {:else}
        <div class="empty">
          <Icon name="check" size={28} stroke={1.3} />
          <span>
            {stagedChanges.length
              ? "Tutte le modifiche sono in stage."
              : "Nessuna modifica. L'albero di lavoro è pulito."}
          </span>
        </div>
      {/each}
    </div>
    {#if stashes.length}
      <div class="section">
        <span>Stash</span>
        <span class="count">{stashes.length}</span>
      </div>
      <div class="list">
        {#each stashes as stash (stash.hash)}
          <div class="stash">
            <span class="stash-name" title={stashName(stash)}>{stashName(stash)}</span>
            <span class="stash-line">
              <span class="stash-from">{stash.branch} · {when.format(stash.time * 1000)}</span>
              <button class="link" title="Pop: rimette le modifiche nei file e toglie lo stash" disabled={busy} onclick={() => takeBack(stash)}>pop</button>
              <span class="sep">|</span>
              <button class="link red" title="Drop: elimina lo stash" disabled={busy} onclick={() => dropStash(stash)}>drop</button>
            </span>
          </div>
        {/each}
      </div>
    {/if}
  {:else if loaded && !shownError}
    <div class="empty">
      <Icon name="git" size={30} stroke={1.2} />
      <span>La cartella non è un repository Git. Vuoi inizializzarla con <code>git init</code>?</span>
      <button class="btn primary" disabled={busy} onclick={init}>
        <Icon name="plus" size={14} stroke={2} />
        Inizializza repository
      </button>
    </div>
  {/if}
  {#if shownError && !showPublish && !form}<div class="error">{shownError}<CopyButton text={shownError} /></div>{/if}
</div>

{#if form}
  <FormDialog
    {form}
    {busy}
    error={shownError}
    onstop={stoppable ? stop : null}
    oncancel={() => {
      form = null;
      error = "";
    }}
  />
{/if}

{#if showPublish}
  <PublishDialog
    {defaultName}
    {busy}
    error={shownError}
    onpublish={publish}
    onstop={stoppable ? stop : null}
    oncancel={() => {
      publishing = false;
      error = "";
    }}
  />
{/if}

<ContextMenu bind:this={branchMenu} />
<ContextMenu bind:this={moreMenu} />
<ContextMenu bind:this={conflictMenu} />

<style>
  .git {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 0 12px;
  }
  .branch {
    display: flex;
    align-items: center;
    gap: 2px;
    margin: 0 10px;
    padding: 2px;
    /* In a narrow panel the buttons go under the name. */
    flex-wrap: wrap;
    justify-content: flex-end;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--bg-2);
    color: var(--accent);
  }
  .branch-name {
    flex: 1 1 96px;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 8px;
  }
  .branch-name:hover:not(:disabled) {
    background: var(--bg-4);
  }
  .branch-name span:not(.down) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 600;
  }
  .down {
    display: grid;
    color: var(--muted);
    transform: rotate(90deg);
  }
  .halfway {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0 10px;
    padding: 8px 10px;
    border: 1px solid var(--line-3);
    border-left: 3px solid var(--yellow);
    border-radius: var(--radius);
    background: var(--bg-2);
  }
  .halfway span {
    color: var(--muted);
  }
  .halfway-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 14px;
  }
  .link {
    color: var(--accent);
  }
  .link:hover:not(:disabled) {
    text-decoration: underline;
  }
  .stash {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 5px 14px;
  }
  .stash:hover {
    background: var(--bg-3);
  }
  .stash-name,
  .stash-from {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .stash-line {
    display: flex;
    gap: 6px;
    color: var(--muted);
    font-size: 11.5px;
  }
  .stash-from {
    flex: 1;
    min-width: 0;
  }
  .sep {
    color: var(--faint);
  }
  .link.red {
    color: var(--red);
  }
  .composer {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 0 10px;
  }
  textarea {
    resize: vertical;
    min-height: 64px;
    line-height: 1.45;
  }
  .step {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  /* Same shape in every state: only the text and the background change. */
  .action {
    flex: 1;
    min-width: 0;
    height: 36px;
    border-color: transparent;
    font-size: 13px;
    font-weight: 600;
    transition:
      background-color 300ms var(--ease),
      color 300ms var(--ease),
      opacity 300ms var(--ease);
  }
  /* The text of the operation in progress must stay readable. */
  .action.working:disabled {
    opacity: 0.8;
  }
  .action.stage {
    background: var(--yellow);
    color: #1b1c1f;
  }
  .action.commit {
    background: var(--accent-strong);
    color: var(--on-accent);
  }
  .action.push {
    background: var(--green);
    color: #1b1c1f;
  }
  .action.conflict {
    background: var(--red);
    color: #1b1c1f;
  }
  .action.clean {
    background: var(--bg-4);
    color: var(--muted);
  }
  .action:hover:not(:disabled) {
    border-color: transparent;
    filter: brightness(1.1);
  }
  .sync {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: auto;
    min-width: 26px;
    gap: 2px;
    padding: 0 5px;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
  .section {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 4px;
    padding: 0 14px;
    color: var(--muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .count {
    min-width: 18px;
    padding: 0 6px;
    border-radius: 9px;
    background: var(--bg-4);
    color: var(--text-2);
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
    letter-spacing: 0;
  }
  /* Same look as the file explorer: 24px per level, with indent guides. */
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    padding-right: 12px;
    color: var(--text-2);
    background-image: repeating-linear-gradient(
      to right,
      transparent 0 13px,
      var(--line-2) 13px 14px,
      transparent 14px 24px
    );
    background-repeat: no-repeat;
  }
  .row:hover {
    background-color: var(--bg-3);
    color: var(--text);
  }
  .row.active {
    background-color: var(--accent-soft);
    color: var(--text);
  }
  /* The + or − of a row shows when the pointer is over it. */
  .act {
    display: grid;
    place-items: center;
    flex-shrink: 0;
    width: 20px;
    height: 20px;
    border-radius: var(--radius);
    color: var(--muted);
    opacity: 0;
  }
  .row:hover .act,
  .act:focus-visible,
  .act.shown {
    opacity: 1;
  }
  .act:hover:not(:disabled) {
    background: var(--bg-5);
    color: var(--text);
  }
  .act.danger:hover:not(:disabled) {
    background: color-mix(in srgb, var(--red) 16%, transparent);
    color: var(--red);
  }
  .head-actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .path {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 100%;
    text-align: left;
    white-space: nowrap;
    border-radius: 0;
  }
  .chevron {
    flex-shrink: 0;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    color: var(--muted);
    transition: transform 150ms var(--ease);
  }
  .chevron.open {
    transform: rotate(90deg);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .struck {
    text-decoration: line-through;
    text-decoration-color: var(--red);
  }
  .dir {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-size: 11.5px;
  }
  .code {
    width: 14px;
    font-family: var(--font-mono);
    font-size: 11.5px;
    font-weight: 700;
    text-align: center;
  }
  .modified {
    color: var(--yellow);
  }
  .added {
    color: var(--green);
  }
  .deleted {
    color: var(--red);
  }
  .renamed {
    color: var(--cyan);
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 28px 24px;
    color: var(--muted);
    text-align: center;
    line-height: 1.5;
  }
  .error {
    padding: 0 14px;
  }
</style>
