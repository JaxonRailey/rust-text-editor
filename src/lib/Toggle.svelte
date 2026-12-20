<script lang="ts">
  let {
    checked = $bindable(false),
    disabled = false,
    label = "",
    onchange,
  }: {
    checked?: boolean;
    disabled?: boolean;
    /** Name read by screen readers, when no text labels the switch. */
    label?: string;
    onchange?: (checked: boolean) => void;
  } = $props();
</script>

<button
  type="button"
  role="switch"
  class="switch"
  class:on={checked}
  aria-checked={checked}
  aria-label={label || undefined}
  {disabled}
  onclick={() => {
    checked = !checked;
    onchange?.(checked);
  }}
>
  <span class="knob"></span>
</button>

<style>
  .switch {
    position: relative;
    flex-shrink: 0;
    width: 34px;
    height: 20px;
    border: 1px solid var(--line-3);
    border-radius: 10px;
    background: var(--bg-4);
    transition:
      background-color var(--fast),
      border-color var(--fast);
  }
  .switch:hover:not(:disabled) {
    border-color: var(--muted);
  }
  .switch.on {
    border-color: var(--accent);
    background: var(--accent);
  }
  .knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--text-2);
    transition:
      transform 140ms var(--ease),
      background-color var(--fast);
  }
  .on .knob {
    transform: translateX(14px);
    background: var(--on-accent);
  }
  .switch:disabled {
    opacity: 0.45;
    cursor: default;
  }
</style>
