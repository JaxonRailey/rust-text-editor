<script lang="ts" module>
  // Line icons on a 24px grid, drawn with the stroke style of the activity bar.
  const paths = {
    files: "M9 7V3h8l4 4v10H9V7H3v14h12v-4 M16 3v5h5",
    search: "M10.2 13.8 3.5 20.5 M20.5 9.5a6 6 0 1 1-12 0 6 6 0 0 1 12 0Z",
    git: "M7 7.5v9 M17 10.5c0 4-7 3-9.5 6.5 M9.5 5a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z M9.5 19a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z M19.5 8a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0Z",
    telegram: "M21 4 2.5 11.2l6.5 2.3 2.2 6.5 3.3-4 5 3.7Z M9 13.5 17 8",
    branch:
      "M6 9v6 M15 6a3 3 0 1 0 6 0 3 3 0 0 0-6 0Z M3 6a3 3 0 1 0 6 0 3 3 0 0 0-6 0Z M3 18a3 3 0 1 0 6 0 3 3 0 0 0-6 0Z M18 9c0 4.5-6 4-10.5 7.5",
    graph:
      "M7 8v8 M9 6.5c6 .5 8 2 8 5 M17 16.5c0-1.5 0-3 0-4.5 M9 6a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z M9 18a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z M19 13.5a2 2 0 1 1-4 0 2 2 0 0 1 4 0Z",
    "folder-open":
      "M3 19V6.5A1.5 1.5 0 0 1 4.5 5h4l2 2.5h7A1.5 1.5 0 0 1 19 9v1.5 M3 19l2.7-7.5A1.5 1.5 0 0 1 7.1 10.5H21a1 1 0 0 1 .94 1.34L19.4 18.5A1.5 1.5 0 0 1 18 19Z",
    folder:
      "M3 6.5A1.5 1.5 0 0 1 4.5 5h4l2 2.5h9A1.5 1.5 0 0 1 21 9v9.5a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 18.5Z",
    file: "M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8Z M14 3v5h5",
    plus: "M12 5v14 M5 12h14",
    minus: "M5 12h14",
    undo: "M9 14 4 9l5-5 M4 9h10.5a5.5 5.5 0 0 1 0 11H11",
    broadcast:
      "M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2Z M8.5 15.5a5 5 0 0 1 0-7 M15.5 8.5a5 5 0 0 1 0 7 M5.6 18.4a9 9 0 0 1 0-12.8 M18.4 5.6a9 9 0 0 1 0 12.8",
    sliders: "M4 7h16 M4 12h16 M4 17h16 M9 5v4 M15 10v4 M7 15v4",
    layers: "M12 3 3 8l9 5 9-5Z M3 12.5l9 5 9-5 M3 17l9 5 9-5",
    pencil: "M4 20l1-4L16 5l3 3L8 19Z M14 7l3 3",
    sparkle: "M12 4l2 6 6 2-6 2-2 6-2-6-6-2 6-2Z",
    settings:
      "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6Z M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1Z",
    play: "M7 5l12 7-12 7z",
    refresh: "M20 11a8 8 0 0 0-14.6-4.5L4 8 M4 4v4h4 M4 13a8 8 0 0 0 14.6 4.5L20 16 M20 20v-4h-4",
    close: "M6 6l12 12 M18 6 6 18",
    chevron: "M9 6l6 6-6 6",
    send: "M12 19V5 M5 12l7-7 7 7",
    "arrow-up": "M12 19V5 M6 11l6-6 6 6",
    "arrow-down": "M12 5v14 M6 13l6 6 6-6",
    stop: "M7 7h10v10H7Z",
    fetch: "M8 16.5H7a4 4 0 0 1-.6-7.95A6 6 0 0 1 18 8a4.3 4.3 0 0 1-.5 8.5H16 M12 11v9.5 M9 17.5l3 3 3-3",
    copy: "M9 9h11v11H9Z M5 15H4V4h11v1",
    more: "M5 12h.01 M12 12h.01 M19 12h.01",
    paperclip:
      "M21 11.5l-8.6 8.6a5 5 0 0 1-7.1-7.1l8.6-8.6a3.3 3.3 0 0 1 4.7 4.7l-8.6 8.6a1.7 1.7 0 0 1-2.4-2.4l8-8",
    sidebar: "M4 5h16v14H4Z M10 5v14",
    panel: "M4 5h16v14H4Z M14 5v14",
    split: "M4 5h16v14H4Z M12 5v14 M7 12h2 M15 12h2",
    check: "M5 12.5l4.5 4.5L19 7.5",
    alert: "M12 8v5 M12 16.5v.5 M10.3 3.9 2.4 18a2 2 0 0 0 1.7 3h15.8a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0Z",
    key: "M15.5 7.5a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z M10.3 9.7 3 17v4h4l1-1v-2h2v-2h2l1.2-1.2",
    keyboard: "M3 6h18v12H3Z M7 10h.01 M11 10h.01 M15 10h.01 M7 14h10",
    terminal: "M4 5h16v14H4Z M7.5 9.5 10 12l-2.5 2.5 M12 15h4.5",
    "chat-panel": "M4 5h16v14H4Z M14 5v14 M16.5 9h1.5 M16.5 12h1.5",
    globe:
      "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0Z M3 12h18 M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3Z",
    home: "M4 11l8-7 8 7 M6 9.5V20h12V9.5",
    external: "M14 4h6v6 M20 4l-9 9 M18 14v6H4V6h6",
    trash: "M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13",
  } as const;

  // Glyphs of the Codicons font (VS Code, CC BY 4.0, github.com/microsoft/vscode-codicons):
  // the "new file" and "new folder" icons that editor users already know.
  const glyphs = {
    "file-plus": "\uea7f",
    "folder-plus": "\uea80",
  } as const;

  export type IconName = keyof typeof paths | keyof typeof glyphs;
  const isGlyph = (name: IconName): name is keyof typeof glyphs => name in glyphs;
</script>

<script lang="ts">
  let {
    name,
    size = 16,
    stroke = 1.6,
  }: { name: IconName; size?: number; stroke?: number } = $props();
</script>

{#if isGlyph(name)}
  <span class="glyph" style:font-size="{size + 1}px" style:width="{size}px" style:height="{size}px" aria-hidden="true">{glyphs[name]}</span>
{:else}
<svg
  class="icon"
  viewBox="0 0 24 24"
  width={size}
  height={size}
  stroke-width={stroke}
  aria-hidden="true"
>
  <path d={paths[name]} />
</svg>
{/if}

<style>
  .glyph {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    font-family: "codicon";
    font-style: normal;
    font-weight: normal;
    line-height: 1;
    -webkit-font-smoothing: antialiased;
  }
  .icon {
    flex-shrink: 0;
    fill: none;
    stroke: currentColor;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
</style>
