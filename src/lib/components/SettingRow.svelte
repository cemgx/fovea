<script lang="ts">
  import type { Snippet } from 'svelte';
  import { ChevronRight } from 'lucide-svelte';
  import Badge, { type BadgeVariant } from './Badge.svelte';

  interface Props {
    label: string;
    value?: string;
    description?: string;
    badge?: string;
    badgeVariant?: BadgeVariant;
    expanded?: boolean;
    disabled?: boolean;
    onclick?: (event: MouseEvent) => void;
    icon?: Snippet;
    class?: string;
  }

  let {
    label,
    value,
    description,
    badge,
    badgeVariant = 'secondary',
    expanded = false,
    disabled = false,
    onclick,
    icon,
    class: className = ''
  }: Props = $props();
</script>

<button
  type="button"
  class="fovea-setting-row {expanded ? 'is-expanded' : ''} {className}"
  aria-expanded={expanded}
  {disabled}
  {onclick}
>
  <span class="row-left">
    {#if icon}
      <span class="row-icon" aria-hidden="true">
        {@render icon()}
      </span>
    {/if}
    <span class="row-text">
      <span class="row-label">{label}</span>
      {#if description}
        <span class="row-description">{description}</span>
      {/if}
    </span>
  </span>

  <span class="row-right">
    {#if badge}
      <Badge variant={badgeVariant} size="sm">{badge}</Badge>
    {/if}
    {#if value}
      <span class="row-value tabular-nums">{value}</span>
    {/if}
    <span class="row-chevron" aria-hidden="true">
      <ChevronRight size={16} strokeWidth={1.75} />
    </span>
  </span>
</button>

<style>
  .fovea-setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    width: 100%;
    min-height: 52px;
    padding: 12px 14px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-card);
    color: var(--text-primary);
    text-align: left;
    transform: scale(1);
    transition:
      transform var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  .fovea-setting-row:hover:not(:disabled) {
    background-color: var(--bg-elevated);
    border-color: var(--border-strong);
  }

  .fovea-setting-row:active:not(:disabled) {
    transform: scale(0.992);
  }

  .fovea-setting-row.is-expanded {
    border-color: var(--accent);
    background-color: var(--bg-elevated);
  }

  .fovea-setting-row:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .row-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .row-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-input);
    color: var(--text-secondary);
    flex-shrink: 0;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .fovea-setting-row:hover:not(:disabled) .row-icon {
    background-color: var(--accent-secondary-soft);
    color: var(--accent-secondary-text);
  }

  .row-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .row-label {
    font-size: var(--text-sm);
    font-weight: 550;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .row-description {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .row-value {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-secondary);
    max-width: 180px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .row-chevron {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
    transition: transform var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out);
  }

  .fovea-setting-row:hover .row-chevron {
    color: var(--text-secondary);
    transform: translateX(1px);
  }

  .fovea-setting-row.is-expanded .row-chevron {
    color: var(--accent-text);
    transform: rotate(90deg);
  }
</style>
