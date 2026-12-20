<script lang="ts">
  import type { Snippet } from 'svelte';

  export type ProgressTone = 'processing' | 'accent' | 'secondary' | 'tertiary' | 'success' | 'warn' | 'error';

  interface Props {
    value?: number; // 0 to 100
    indeterminate?: boolean;
    label?: string;
    showPercent?: boolean;
    tone?: ProgressTone;
    size?: 'sm' | 'md';
    metrics?: Snippet;
    class?: string;
  }

  let {
    value = 0,
    indeterminate = false,
    label,
    showPercent = true,
    tone = 'processing',
    size = 'md',
    metrics,
    class: className = ''
  }: Props = $props();

  const clamped = $derived(Math.min(100, Math.max(0, Number.isFinite(value) ? value : 0)));
  const ratio = $derived(clamped / 100);
</script>

<div class="fovea-progress {className}">
  {#if label || (showPercent && !indeterminate)}
    <div class="progress-header">
      {#if label}
        <span class="progress-label">{label}</span>
      {:else}
        <span></span>
      {/if}

      {#if showPercent && !indeterminate}
        <span class="progress-pct tabular-nums">{Math.round(clamped)}%</span>
      {/if}
    </div>
  {/if}

  <div
    class="progress-track size-{size}"
    role="progressbar"
    aria-label={label}
    aria-valuemin={0}
    aria-valuemax={100}
    aria-valuenow={indeterminate ? undefined : Math.round(clamped)}
  >
    {#if indeterminate}
      <div class="progress-indeterminate tone-{tone}"></div>
    {:else}
      <div
        class="progress-fill tone-{tone}"
        style="transform: scaleX({ratio});"
      ></div>
    {/if}
  </div>

  {#if metrics}
    <div class="progress-metrics tabular-nums">
      {@render metrics()}
    </div>
  {/if}
</div>

<style>
  .fovea-progress {
    display: flex;
    flex-direction: column;
    gap: 8px;
    width: 100%;
  }

  .progress-header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .progress-label {
    font-size: var(--text-sm);
    font-weight: 550;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .progress-pct {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .progress-track {
    position: relative;
    width: 100%;
    border-radius: var(--radius-pill);
    background-color: var(--bg-input);
    overflow: hidden;
  }

  .size-sm {
    height: 6px;
  }

  .size-md {
    height: 8px;
  }

  /* Pure GPU scaleX progress bar */
  .progress-fill {
    width: 100%;
    height: 100%;
    border-radius: var(--radius-pill);
    transform-origin: left center;
    transition: transform var(--dur-base) var(--ease-out);
    will-change: transform;
  }

  /* Pure GPU translateX indeterminate shimmer */
  .progress-indeterminate {
    position: absolute;
    inset: 0;
    width: 42%;
    border-radius: var(--radius-pill);
    animation: fovea-indeterminate 1.4s var(--ease-out) infinite;
    will-change: transform;
  }

  @keyframes fovea-indeterminate {
    0% {
      transform: translateX(-110%);
    }
    100% {
      transform: translateX(260%);
    }
  }

  .tone-processing {
    background-color: var(--progress-fill);
  }

  .tone-accent {
    background-color: var(--accent);
  }

  .tone-secondary {
    background-color: var(--accent-secondary);
  }

  .tone-tertiary {
    background-color: var(--accent-tertiary);
  }

  .tone-success {
    background-color: var(--success);
  }

  .tone-warn {
    background-color: var(--warn);
  }

  .tone-error {
    background-color: var(--error);
  }

  .progress-metrics {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2) var(--space-4);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
</style>
