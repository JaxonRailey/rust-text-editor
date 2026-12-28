<script lang="ts">
  import "@xterm/xterm/css/xterm.css";
  import { onMount } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { prefs } from "./settings.svelte";
  import { termKill, termResize, termSpawn, termWrite } from "./api";

  let {
    cwd,
    onexit,
  }: {
    /** Folder the shell starts in; the user's home when null. */
    cwd: string | null;
    onexit?: () => void;
  } = $props();

  let host: HTMLDivElement;
  let term: Terminal | undefined;
  let refit = () => {};

  $effect(() => {
    const size = prefs.terminalFontSize;
    if (!term) return;
    term.options.fontSize = size;
    refit();
  });

  export function focus() {
    term?.focus();
  }

  onMount(() => {
    let id: number | null = null;
    let exited = false;
    // Input typed, or answers xterm sends, before the shell id is known.
    // ConPTY waits for the answer to its cursor query before it runs the shell.
    let queued: string[] = [];
    let disposed = false;
    let observer: ResizeObserver | undefined;
    const decoder = new TextDecoder();

    const start = async () => {
      // The cell size depends on the font: it must be loaded before the first measure.
      // `fonts.ready` is not enough: it does not wait for a font no text has used yet.
      const fontFamily = getComputedStyle(host).getPropertyValue("--font-mono");
      await document.fonts.load(`${prefs.terminalFontSize}px ${fontFamily}`).catch(() => {});
      if (disposed) return;
      term = new Terminal({
        fontFamily,
        fontSize: prefs.terminalFontSize,
        lineHeight: 1.3,
        cursorBlink: true,
        scrollback: 5000,
        allowProposedApi: false,
        theme: {
          background: "#1b1c1f",
          foreground: "#dcdde0",
          cursor: "#e3e4e6",
          cursorAccent: "#1b1c1f",
          selectionBackground: "rgba(77, 142, 247, 0.32)",
          black: "#232428",
          red: "#ef7477",
          green: "#6cc08f",
          yellow: "#e2bd68",
          blue: "#4d8ef7",
          magenta: "#dd8fc4",
          cyan: "#63bfd3",
          white: "#b3b5ba",
          brightBlack: "#7c7f87",
          brightRed: "#ff8f91",
          brightGreen: "#8ed8ab",
          brightYellow: "#f0d08a",
          brightBlue: "#7cb8ff",
          brightMagenta: "#f0a8d8",
          brightCyan: "#8fd6ff",
          brightWhite: "#e3e4e6",
        },
      });
      const fit = new FitAddon();
      term.loadAddon(fit);
      refit = () => host.clientWidth && host.clientHeight && fit.fit();
      term.open(host);
      // Ctrl+C copies when text is selected, otherwise it reaches the shell.
      // Ctrl+V is left to the browser, whose paste event xterm handles.
      term.attachCustomKeyEventHandler((event) => {
        if (event.type !== "keydown" || !event.ctrlKey || event.altKey) return true;
        const key = event.key.toLowerCase();
        if (key === "c" && !event.shiftKey && term?.hasSelection()) {
          void navigator.clipboard.writeText(term.getSelection());
          term.clearSelection();
          return false;
        }
        return key !== "v";
      });
      fit.fit();
      term.onData((data) => {
        if (id !== null) void termWrite(id, data);
        else if (!exited) queued.push(data);
      });
      term.onResize(({ cols, rows }) => id !== null && void termResize(id, cols, rows));
      // A hidden tab measures 0×0: it is fitted again when shown.
      observer = new ResizeObserver(() => {
        if (host.clientWidth && host.clientHeight) fit.fit();
      });
      observer.observe(host);

      try {
        const spawned = await termSpawn(cwd, term.cols, term.rows, (bytes) => {
          if (bytes.length) {
            term?.write(decoder.decode(bytes, { stream: true }));
            return;
          }
          id = null;
          exited = true;
          term?.write("\r\n\x1b[90m[Processo terminato]\x1b[0m\r\n");
          onexit?.();
        });
        if (disposed) void termKill(spawned);
        else if (!exited) {
          // Sent in order, before any new input.
          for (const data of queued) void termWrite(spawned, data);
          queued = [];
          id = spawned;
        }
      } catch (e) {
        term.write(`\x1b[31mImpossibile avviare la shell: ${e}\x1b[0m\r\n`);
      }
      term.focus();
    };
    void start();

    return () => {
      disposed = true;
      observer?.disconnect();
      if (id !== null) void termKill(id);
      term?.dispose();
    };
  });
</script>

<div class="terminal" bind:this={host}></div>

<style>
  .terminal {
    height: 100%;
    background: #1b1c1f;
  }
  /* The margin goes here: the fit of xterm counts only the padding of its own element. */
  .terminal :global(.xterm) {
    padding: 6px 0 0 12px;
  }
  .terminal :global(.xterm-viewport) {
    background-color: transparent !important;
  }
</style>
