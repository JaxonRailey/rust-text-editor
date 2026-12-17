<script lang="ts">
  import { fileColor } from "./fileIcon";

  let {
    name,
    dir = false,
    open = false,
    size = 16,
  }: { name: string; dir?: boolean; open?: boolean; size?: number } = $props();
</script>

{#if dir}
  <svg class="glyph" viewBox="0 0 16 16" width={size} height={size} aria-hidden="true">
    {#if open}
      <path
        d="M1.5 4.2c0-.66.54-1.2 1.2-1.2h3l1.4 1.6h5.2c.66 0 1.2.54 1.2 1.2V7H4.3a1.2 1.2 0 0 0-1.13.8L1.5 12.5Z"
        fill="#8b9cff"
        opacity="0.55"
      />
      <path d="M3.2 7.8A1.2 1.2 0 0 1 4.33 7H15l-1.9 5.2a1.2 1.2 0 0 1-1.13.8H1.5Z" fill="#8b9cff" />
    {:else}
      <path
        d="M1.5 4.2c0-.66.54-1.2 1.2-1.2h3l1.4 1.6h6.2c.66 0 1.2.54 1.2 1.2v6c0 .66-.54 1.2-1.2 1.2H2.7c-.66 0-1.2-.54-1.2-1.2Z"
        fill="#8b9cff"
        opacity="0.8"
      />
    {/if}
  </svg>
{:else}
  <svg
    class="glyph"
    viewBox="0 0 16 16"
    width={size}
    height={size}
    aria-hidden="true"
    style:color={fileColor(name)}
  >
    <path
      d="M4 1.5h5.2L13 5.3v8.2c0 .55-.45 1-1 1H4c-.55 0-1-.45-1-1v-11c0-.55.45-1 1-1Z"
      fill="currentColor"
      fill-opacity="0.16"
      stroke="currentColor"
      stroke-width="1.1"
      stroke-linejoin="round"
    />
    <path d="M9 1.6V5.5h3.9" fill="none" stroke="currentColor" stroke-width="1.1" stroke-linejoin="round" />
    <path d="M5.5 9h5 M5.5 11.3h3.2" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" />
  </svg>
{/if}

<style>
  .glyph {
    flex-shrink: 0;
    display: block;
  }
</style>
