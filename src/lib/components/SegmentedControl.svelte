<script module lang="ts">
  export interface SegmentOption<V extends string = string> {
    value: V;
    label: string;
    badge?: string;
    disabled?: boolean;
  }
</script>

<script lang="ts" generics="T extends string">

  interface Props {
    options: readonly SegmentOption<T>[];
    value: T;
    onchange?: (value: T, event?: MouseEvent) => void;
    size?: 'sm' | 'md';
    fullWidth?: boolean;
    ariaLabel?: string;
    class?: string;
  }

  let {
    options,
    value = $bindable(),
    onchange,
    size = 'md',
    fullWidth = false,
    ariaLabel,
    class: className = ''
  }: Props = $props();

  const activeIndex = $derived(
    Math.max(
      0,
      options.findIndex((o) => o.value === value)
    )
  );

  function selectOption(option: SegmentOption<T>, event?: MouseEvent) {
    if (option.disabled || option.value === value) return;
    value = option.value;
    onchange?.(option.value, event);
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
    event.preventDefault();

    const enabledIndices = options
      .map((o, idx) => (o.disabled ? -1 : idx))
      .filter((idx) => idx !== -1);
    if (enabledIndices.length <= 1) return;

    const currentPos = enabledIndices.indexOf(activeIndex);
    const dir = event.key === 'ArrowRight' ? 1 : -1;
    const nextPos = (currentPos + dir + enabledIndices.length) % enabledIndices.length;
    const nextOption = options[enabledIndices[nextPos]];
    if (nextOption) {
      selectOption(nextOption);
    }
  }
</script>

<div
  class="fovea-segmented size-{size} {fullWidth ? 'full-width' : ''} {className}"
  role="radiogroup"
  aria-label={ariaLabel}
  style="--count: {options.length}; --active-index: {activeIndex};"
  onkeydown={handleKeydown}
  tabindex="-1"
>
  <div class="segment-track" aria-hidden="true">
    <div class="segment-pill"></div>
  </div>

  {#each options as option (option.value)}
    {@const isActive = option.value === value}
    <button
      type="button"
      role="radio"
      aria-checked={isActive}
      disabled={option.disabled}
      class="segment-item {isActive ? 'is-active' : ''}"
      onclick={(e) => selectOption(option, e)}
    >
      <span class="segment-label">{option.label}</span>
      {#if option.badge}
        <span class="segment-badge">{option.badge}</span>
      {/if}
    </button>
  {/each}
</div>

<style>
  .fovea-segmented {
    position: relative;
    display: inline-grid;
    grid-template-columns: repeat(var(--count), minmax(0, 1fr));
    padding: 3px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-input);
    border: 1px solid var(--border-hairline);
    user-select: none;
    isolation: isolate;
  }

  .full-width {
    display: grid;
    width: 100%;
  }

  .segment-track {
    position: absolute;
    inset: 3px;
    display: grid;
    grid-template-columns: repeat(var(--count), minmax(0, 1fr));
    pointer-events: none;
    z-index: 0;
  }

  /* Pure GPU transform slide — zero layout thrashing */
  .segment-pill {
    grid-column: 1 / 2;
    height: 100%;
    border-radius: calc(var(--radius-lg) - 3px);
    background-color: var(--accent);
    box-shadow: var(--shadow-thumb);
    transform: translateX(calc(var(--active-index) * 100%));
    transition:
      transform var(--dur-base) var(--ease-spring),
      background-color var(--dur-fast) var(--ease-out);
    will-change: transform;
  }

  .size-sm {
    border-radius: var(--radius-md);
  }

  .size-sm .segment-pill {
    border-radius: calc(var(--radius-md) - 3px);
  }

  .segment-item {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    font-weight: 500;
    font-variant-numeric: tabular-nums;
    letter-spacing: -0.01em;
    white-space: nowrap;
    border-radius: calc(var(--radius-lg) - 3px);
    transition: color var(--dur-fast) var(--ease-out);
  }

  .size-sm .segment-item {
    height: 28px;
    padding: 0 10px;
    font-size: var(--text-xs);
  }

  .size-md .segment-item {
    height: 34px;
    padding: 0 14px;
    font-size: var(--text-sm);
  }

  .segment-item:hover:not(:disabled):not(.is-active) {
    color: var(--text-primary);
  }

  .segment-item.is-active {
    color: var(--accent-ink);
    font-weight: 600;
  }

  .segment-item:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .segment-badge {
    font-size: 10px;
    font-weight: 650;
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    background-color: var(--accent-secondary-soft);
    color: var(--accent-secondary-text);
    border: 1px solid var(--accent-secondary-border);
    line-height: 1.3;
  }

  .segment-item.is-active .segment-badge {
    background-color: color-mix(in srgb, var(--accent-ink) 16%, transparent);
    color: var(--accent-ink);
    border-color: color-mix(in srgb, var(--accent-ink) 22%, transparent);
  }
</style>
