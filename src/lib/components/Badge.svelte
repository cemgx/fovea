<script lang="ts">
  import type { Snippet } from 'svelte';

  export type BadgeVariant =
    | 'neutral'
    | 'accent'
    | 'secondary'
    | 'tertiary'
    | 'success'
    | 'warn'
    | 'error'
    | 'info';
  export type BadgeSize = 'sm' | 'md';

  interface Props {
    variant?: BadgeVariant;
    size?: BadgeSize;
    dot?: boolean;
    class?: string;
    children?: Snippet;
  }

  let {
    variant = 'neutral',
    size = 'md',
    dot = false,
    class: className = '',
    children
  }: Props = $props();
</script>

<span class="fovea-badge variant-{variant} size-{size} {className}">
  {#if dot}
    <span class="badge-dot" aria-hidden="true"></span>
  {/if}
  {@render children?.()}
</span>

<style>
  .fovea-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    border-radius: var(--radius-pill);
    font-weight: 550;
    letter-spacing: -0.005em;
    line-height: 1;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    border: 1px solid transparent;
    user-select: none;
  }

  .size-sm {
    height: 22px;
    padding: 0 8px;
    font-size: 11px;
  }

  .size-md {
    height: 26px;
    padding: 0 10px;
    font-size: var(--text-xs);
  }

  .badge-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-pill);
    background-color: currentColor;
    flex-shrink: 0;
  }

  .variant-neutral {
    background-color: var(--bg-input);
    color: var(--text-secondary);
    border-color: var(--border-hairline);
  }

  .variant-accent {
    background-color: var(--accent-soft);
    color: var(--accent-text);
  }

  .variant-secondary {
    background-color: var(--accent-secondary-soft);
    color: var(--accent-secondary-text);
    border-color: var(--accent-secondary-border);
  }

  .variant-tertiary {
    background-color: var(--accent-tertiary-soft);
    color: var(--accent-tertiary-text);
  }

  .variant-success {
    background-color: var(--success-soft);
    color: var(--success-text);
  }

  .variant-warn {
    background-color: var(--warn-soft);
    color: var(--warn-text);
  }

  .variant-error {
    background-color: var(--error-soft);
    color: var(--error-text);
  }

  .variant-info {
    background-color: var(--info-soft);
    color: var(--info-text);
  }
</style>
