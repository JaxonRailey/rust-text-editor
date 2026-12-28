<script lang="ts" module>
  // SVG stays out: it is text, and the editor is the way to change it.
  const IMAGE = /\.(png|jpe?g|gif|webp|bmp|ico|avif)$/i;
  export const isImageFile = (path: string) => IMAGE.test(path);
</script>

<script lang="ts">
  import CopyButton from "./CopyButton.svelte";
  import { readImage } from "./api";

  let { path, version }: { path: string; version: number } = $props();

  let url = $state("");
  let error = $state("");
  let size = $state(0);
  let natural = $state<{ w: number; h: number } | null>(null);
  let fit = $state(true);

  const MIME: Record<string, string> = {
    png: "image/png",
    jpg: "image/jpeg",
    jpeg: "image/jpeg",
    gif: "image/gif",
    webp: "image/webp",
    bmp: "image/bmp",
    ico: "image/x-icon",
    avif: "image/avif",
  };

  // Loads again when the folder changes on disk; the old picture stays until the new one is ready.
  $effect(() => {
    void version;
    const file = path;
    let stale = false;
    readImage(file).then(
      (bytes) => {
        if (stale) return;
        const type = MIME[file.slice(file.lastIndexOf(".") + 1).toLowerCase()] ?? "";
        const next = URL.createObjectURL(new Blob([bytes], { type }));
        const old = url;
        url = next;
        size = bytes.byteLength;
        error = "";
        if (old) URL.revokeObjectURL(old);
      },
      (e) => {
        if (!stale) error = String(e);
      },
    );
    return () => (stale = true);
  });

  $effect(() => () => url && URL.revokeObjectURL(url));

  const label = (bytes: number) =>
    bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
</script>

<div class="view">
  {#if error}
    <p data-error class="message">{error}<CopyButton text={error} /></p>
  {:else if url}
    <div class="stage" class:fit>
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <img
        src={url}
        alt={path}
        draggable="false"
        title={fit ? "Clic per le dimensioni reali" : "Clic per adattare alla finestra"}
        onclick={() => (fit = !fit)}
        onload={(event) => {
          const img = event.currentTarget as HTMLImageElement;
          natural = { w: img.naturalWidth, h: img.naturalHeight };
        }}
      />
    </div>
    <div class="info">
      {#if natural}<span>{natural.w} × {natural.h} px</span>{/if}
      <span>{label(size)}</span>
      <button onclick={() => (fit = !fit)}>{fit ? "Adattata" : "100%"}</button>
    </div>
  {:else}
    <p class="message">Caricamento…</p>
  {/if}
</div>

<style>
  .view {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .stage {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: grid;
    place-items: center;
    padding: 16px;
    /* A checkerboard shows the transparent parts. */
    background:
      conic-gradient(var(--bg-2) 25%, var(--bg-1) 0 50%, var(--bg-2) 0 75%, var(--bg-1) 0) 0 0 / 16px 16px;
  }
  img {
    display: block;
    margin: auto;
    cursor: zoom-in;
    image-rendering: auto;
    box-shadow: 0 2px 14px rgba(0, 0, 0, 0.35);
  }
  .stage.fit img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .stage:not(.fit) img {
    cursor: zoom-out;
    max-width: none;
  }
  .info {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 5px 12px;
    border-top: 1px solid var(--line);
    background: var(--bg-1);
    color: var(--muted);
    font-size: 12px;
    user-select: none;
  }
  .info button {
    margin-left: auto;
    padding: 2px 8px;
    color: var(--text-2);
  }
  .info button:hover {
    background: var(--bg-4);
    color: var(--text);
  }
  .message {
    margin: auto;
    color: var(--muted);
  }
</style>
