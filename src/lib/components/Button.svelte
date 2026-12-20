<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import { Loader2 } from 'lucide-svelte';

  export type ButtonVariant = 'primary' | 'secondary' | 'ghost' | 'danger';
  export type ButtonSize = 'sm' | 'md' | 'lg';

  interface Props extends HTMLButtonAttributes {
    variant?: ButtonVariant;
    size?: ButtonSize;
    loading?: boolean;
    fullWidth?: boolean;
    icon?: Snippet;
    iconRight?: Snippet;
    children?: Snippet;
  }

  let {
    variant = 'primary',
    size = 'md',
    loading = false,
    fullWidth = false,
    disabled = false,
    type = 'button',
    class: className = '',
    icon,
    iconRight,
    children,
    ...rest
  }: Props = $props();

  const isDisabled = $derived(disabled || loading);
</script>

<button
  {type}
  disabled={isDisabled}
  aria-busy={loading || undefined}
  class="fovea-btn variant-{variant} size-{size} {fullWidth ? 'full-width' : ''} {className}"
  {...rest}
>
  {#if loading}
    <span class="btn-spinner" aria-hidden="true">
      <Loader2 size={size === 'sm' ? 14 : 16} strokeWidth={1.75} />
    </span>
  {:else if icon}
    <span class="btn-icon" aria-hidden="true">
      {@render icon()}
    </span>
  {/if}

  {#if children}
    <span class="btn-label">
      {@render children()}
    </span>
  {/if}

  {#if iconRight && !loading}
    <span class="btn-icon" aria-hidden="true">
      {@render iconRight()}
    </span>
  {/if}
</button>

<style>
  .fovea-btn {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    border-radius: var(--radius-lg);
    font-weight: 550;
    letter-spacing: -0.01em;
    line-height: 1;
    white-space: nowrap;
    border: 1px solid transparent;
    font-variant-numeric: tabular-nums;
    user-select: none;
    transform: scale(1);
    transition:
      transform var(--dur-fast) var(--ease-out),
      opacity var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .fovea-btn:active:not(:disabled) {
    transform: scale(0.98);
  }

  .fovea-btn:disabled {
    opacity: 0.48;
    cursor: not-allowed;
  }

  .full-width {
    width: 100%;
  }

  /* Sizes */
  .size-sm {
    height: 32px;
    padding: 0 12px;
    font-size: var(--text-xs);
    border-radius: var(--radius-md);
    gap: 6px;
  }

  .size-md {
    height: 38px;
    padding: 0 16px;
    font-size: var(--text-base);
    border-radius: var(--radius-lg);
  }

  .size-lg {
    height: 44px;
    padding: 0 20px;
    font-size: var(--text-md);
    border-radius: var(--radius-lg);
  }

  /* Variants */
  .variant-primary {
    background-color: var(--accent);
    color: var(--accent-ink);
  }

  .variant-primary:hover:not(:disabled) {
    background-color: var(--accent-hover);
  }

  .variant-secondary {
    background-color: var(--bg-card);
    color: var(--text-primary);
    border-color: var(--border-hairline);
  }

  .variant-secondary:hover:not(:disabled) {
    background-color: var(--bg-elevated);
    border-color: var(--border-strong);
  }

  .variant-ghost {
    background-color: transparent;
    color: var(--text-secondary);
  }

  .variant-ghost:hover:not(:disabled) {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .variant-danger {
    background-color: var(--accent-quaternary-soft);
    color: var(--accent-quaternary-text);
    border-color: transparent;
  }

  .variant-danger:hover:not(:disabled) {
    background-color: var(--accent-quaternary);
    color: var(--accent-quaternary-ink);
  }

  .btn-icon,
  .btn-spinner {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .btn-spinner {
    animation: fovea-spin 900ms linear infinite;
  }

  @keyframes fovea-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }
</style>
