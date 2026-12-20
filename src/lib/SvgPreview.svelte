<script lang="ts" module>
  export const isSvg = (path: string) => /\.svg$/i.test(path);
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";

  let { text, name, onclose }: { text: string; name: string; onclose: () => void } = $props();

  const BACKGROUNDS = ["checker", "light", "dark"] as const;
  const LABELS = { checker: "Sfondo a scacchi", light: "Sfondo chiaro", dark: "Sfondo scuro" };
  let background = $state<(typeof BACKGROUNDS)[number]>("checker");

  let url = $state("");
  let invalid = $state(false);

  // The text is drawn as an <img>: scripts and outside links in an SVG never run there.
  // A short pause lets typing finish; a broken text keeps the last good picture.
  $effect(() => {
    const source = text;
    let stale = false;
    const next = URL.createObjectURL(new Blob([source], { type: "image/svg+xml" }));
    const timer = setTimeout(() => {
      const probe = new Image();
      probe.onload = () => {
        if (stale) return void URL.revokeObjectURL(next);
        const old = url;
        url = next;
        invalid = false;
        if (old) URL.revokeObjectURL(old);
      };
      probe.onerror = () => {
        URL.revokeObjectURL(next);
        if (!stale) invalid = true;
      };
      probe.src = next;
    }, 120);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  $effect(() => () => url && URL.revokeObjectURL(url));

  function cycle() {
    background = BACKGROUNDS[(BACKGROUNDS.indexOf(background) + 1) % BACKGROUNDS.length];
  }
</script>

<div class="preview">
  <div class="head">
    <span class="title" title={name}>Anteprima · {name}</span>
    {#if invalid}<span class="invalid" title="Il testo non è un SVG valido: resta l'ultima immagine corretta.">SVG non valido</span>{/if}
    <button class="icon-btn" title={LABELS[background]} aria-label={LABELS[background]} onclick={cycle}>
      <Icon name="layers" size={13} />
    </button>
    <button class="icon-btn" title="Chiudi l'anteprima (Ctrl+Shift+V)" onclick={onclose}>
      <Icon name="close" size={13} />
    </button>
  </div>
  <div class="stage {background}" class:invalid>
    {#if url}
      <img src={url} alt="Anteprima di {name}" draggable="false" />
    {:else if !invalid}
      <p class="empty">Caricamento…</p>
    {:else}
      <p class="empty">SVG non valido</p>
    {/if}
  </div>
</div>

<style>
  .preview {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    border-left: 1px solid var(--line-2);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
    height: 26px;
    padding: 0 4px 0 12px;
    border-bottom: 1px solid var(--line);
    color: var(--text-2);
    font-size: 12px;
    user-select: none;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .invalid {
    color: var(--red);
  }
  .stage {
    flex: 1;
    min-height: 0;
    padding: 16px;
    display: grid;
  }
  .stage.checker {
    background: conic-gradient(var(--bg-2) 25%, var(--bg-1) 0 50%, var(--bg-2) 0 75%, var(--bg-1) 0) 0 0 /
      16px 16px;
  }
  .stage.light {
    background: #ffffff;
  }
  .stage.dark {
    background: #101113;
  }
  img {
    width: 100%;
    height: 100%;
    min-width: 0;
    min-height: 0;
    object-fit: contain;
  }
  .stage.invalid img {
    opacity: 0.45;
  }
  .empty {
    margin: auto;
    color: var(--muted);
  }
</style>
