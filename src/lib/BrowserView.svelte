<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import { livePage, parseAddress } from "./address";

  let {
    url,
    loads,
    livePort,
    onbrowse,
    onproject,
    onexternal,
  }: {
    /** The address to load; "" shows an empty page. */
    url: string;
    /** Grows at each load, also of the same address. */
    loads: number;
    /** Port of the running live server. */
    livePort: number | null;
    onbrowse: (url: string) => void;
    /** Shows the page of the project; absent without an open folder. */
    onproject?: () => void;
    /** Opens an address in the default browser. */
    onexternal: (url: string) => void;
  } = $props();

  let frame = $state<HTMLIFrameElement>();
  let input = $state<HTMLInputElement>();
  /** The page in the frame. Only those of the live server tell when a link changes it. */
  let shown = $state("");
  let text = $state("");
  let invalid = $state(false);
  /** The site does not let its page be shown in a frame. */
  let refused = $state(false);

  $effect(() => {
    void loads;
    show(url);
    text = url;
    refused = false;
    // Without a project there is only an address to type.
    if (!url) untrack(() => !onproject && input?.focus());
  });

  function show(address: string) {
    shown = address;
    invalid = false;
  }

  function onmessage(event: MessageEvent) {
    if (!livePort || event.source !== frame?.contentWindow) return;
    const origin = livePage(livePort, "", null);
    const page: unknown = event.data?.idePage;
    if (`${event.origin}/` !== origin || typeof page !== "string" || !page.startsWith(origin)) return;
    follow(page);
  }

  /** The page in the frame has changed by itself. */
  function follow(page: string) {
    // An address being typed stays.
    const typing = text !== shown;
    show(page);
    if (!typing) text = page;
  }

  onMount(() => {
    const unlisten = listen<string>("page-refused", ({ payload }) => {
      // A refused page is empty: with frames inside, one of those was refused, such as an ad.
      if (!frame?.contentWindow || frame.contentWindow.length) return;
      follow(payload);
      refused = true;
    });
    return () => void unlisten.then((stop) => stop());
  });

  function host(address: string) {
    return URL.canParse(address) ? new URL(address).host : address;
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    const address = parseAddress(text);
    invalid = !address;
    if (address) onbrowse(address);
  }
</script>

<svelte:window {onmessage} />

<div class="browser">
  <form class="bar" onsubmit={submit}>
    <button
      type="button"
      class="icon-btn"
      title="Pagina del progetto"
      aria-label="Pagina del progetto"
      disabled={!onproject}
      onclick={onproject}
    >
      <Icon name="home" size={15} />
    </button>
    <button
      type="button"
      class="icon-btn"
      title="Ricarica"
      aria-label="Ricarica"
      disabled={!shown}
      onclick={() => onbrowse(shown)}
    >
      <Icon name="refresh" size={15} />
    </button>
    <input
      bind:this={input}
      bind:value={text}
      class:invalid
      aria-label="Indirizzo"
      aria-invalid={invalid}
      title={invalid ? "Indirizzo non valido" : undefined}
      placeholder="Scrivi un indirizzo e premi Invio"
      spellcheck="false"
      autocomplete="off"
      oninput={() => (invalid = false)}
      onfocus={(event) => event.currentTarget.select()}
      onkeydown={(event) => {
        if (event.key !== "Escape") return;
        text = shown;
        invalid = false;
      }}
    />
    <button
      type="button"
      class="icon-btn"
      title="Apri nel browser esterno. Alcuni siti non si lasciano mostrare qui dentro."
      aria-label="Apri nel browser esterno"
      disabled={!shown}
      onclick={() => onexternal(shown)}
    >
      <Icon name="external" size={15} />
    </button>
  </form>
  {#if url}
    {#key loads}
      <!-- No allow-top-navigation: a page must not take the place of the editor. -->
      <iframe
        bind:this={frame}
        src={url}
        hidden={refused}
        title="Pagina web"
        sandbox="allow-scripts allow-same-origin allow-forms allow-modals allow-downloads"
      ></iframe>
    {/key}
    {#if refused}
      <div class="refused" role="status">
        <strong>{host(shown)} non si può mostrare qui</strong>
        <span>Il sito non permette di aprire questa pagina dentro un'altra app.</span>
        <button type="button" class="btn primary" onclick={() => onexternal(shown)}>
          <Icon name="external" size={14} /> Apri nel browser esterno
        </button>
      </div>
    {/if}
  {:else}
    <div class="blank"></div>
  {/if}
</div>

<style>
  .browser {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 4px;
    flex-shrink: 0;
    padding: 4px 8px;
    border-bottom: 1px solid var(--line);
  }
  input {
    flex: 1;
    min-width: 0;
    height: 26px;
    padding: 0 10px;
    font-size: 12px;
  }
  input.invalid {
    border-color: var(--red);
  }
  iframe,
  .blank {
    flex: 1;
    min-height: 0;
    width: 100%;
    border: 0;
  }
  .refused {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 0;
    padding: 22px;
    overflow: auto;
    text-align: center;
    line-height: 1.5;
    color: var(--text-2);
  }
  .refused strong {
    font-weight: 600;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .refused .btn {
    flex-shrink: 0;
    margin-top: 8px;
  }
  /* A page without a background expects white behind it. */
  iframe {
    background: #ffffff;
    color-scheme: light;
  }
</style>
