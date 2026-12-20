<script module lang="ts">
  export interface PopoverOption<V extends string = string> {
    value: V;
    label: string;
    description?: string;
    badge?: string;
    disabled?: boolean;
  }
</script>

<script lang="ts" generics="T extends string">
  import type { Snippet } from 'svelte';
  import { Check } from 'lucide-svelte';

  interface Props {
    options: readonly PopoverOption<T>[];
    value: T;
    open?: boolean;
    align?: 'left' | 'right' | 'full';
    onselect?: (value: T) => void;
    trigger: Snippet<[{ open: boolean; toggle: () => void }]>;
    class?: string;
  }

  let {
    options,
    value = $bindable(),
    open = $bindable(false),
    align = 'full',
    onselect,
    trigger,
    class: className = ''
  }: Props = $props();

  let containerEl = $state<HTMLDivElement | null>(null);
  let highlightedIndex = $state<number>(0);

  function toggle() {
    if (open) {
      open = false;
    } else {
      const idx = options.findIndex((o) => o.value === value && !o.disabled);
      highlightedIndex = idx >= 0 ? idx : 0;
      open = true;
    }
  }

  function close() {
    open = false;
  }

  function selectOption(option: PopoverOption<T>) {
    if (option.disabled) return;
    value = option.value;
    onselect?.(option.value);
    open = false;
  }

  function moveHighlight(delta: number) {
    const enabled = options
      .map((o, i) => (o.disabled ? -1 : i))
      .filter((i) => i !== -1);
    if (enabled.length === 0) return;

    const currentPos = enabled.indexOf(highlightedIndex);
    const nextPos =
      currentPos === -1
        ? 0
        : (currentPos + delta + enabled.length) % enabled.length;
    highlightedIndex = enabled[nextPos];
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (!open) return;

    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      moveHighlight(1);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      moveHighlight(-1);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      const target = options[highlightedIndex];
      if (target && !target.disabled) {
        selectOption(target);
      }
    }
  }

  function handleWindowPointerDown(event: PointerEvent) {
    if (!open || !containerEl) return;
    if (!containerEl.contains(event.target as Node)) {
      close();
    }
  }
</script>

<svelte:window onkeydown={handleWindowKeydown} onpointerdown={handleWindowPointerDown} />

<div class="fovea-popover {className}" bind:this={containerEl}>
  {@render trigger({ open, toggle })}

  {#if open}
    <div class="popover-panel align-{align}" role="listbox" tabindex="-1">
      {#each options as option, idx (option.value)}
        {@const isSelected = option.value === value}
        {@const isHighlighted = idx === highlightedIndex}
        <button
          type="button"
          role="option"
          aria-selected={isSelected}
          disabled={option.disabled}
          class="popover-item {isSelected ? 'is-selected' : ''} {isHighlighted ? 'is-highlighted' : ''}"
          onmouseenter={() => (highlightedIndex = idx)}
          onclick={() => selectOption(option)}
        >
          <span class="item-content">
            <span class="item-top">
              <span class="item-label">{option.label}</span>
              {#if option.badge}
                <span class="item-badge">{option.badge}</span>
              {/if}
            </span>
            {#if option.description}
              <span class="item-desc">{option.description}</span>
            {/if}
          </span>

          <span class="item-check" aria-hidden="true">
            {#if isSelected}
              <Check size={15} strokeWidth={2} />
            {/if}
          </span>
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .fovea-popover {
    position: relative;
    width: 100%;
  }

  .popover-panel {
    position: absolute;
    top: calc(100% + 6px);
    z-index: var(--z-popover);
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 220px;
    padding: 6px;
    border-radius: var(--radius-xl);
    background-color: var(--bg-popover);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-popover);
    transform-origin: top center;
    animation: popover-in var(--dur-fast) var(--ease-out);
    will-change: transform, opacity;
  }

  .align-full {
    left: 0;
    right: 0;
  }

  .align-left {
    left: 0;
  }

  .align-right {
    right: 0;
  }

  @keyframes popover-in {
    from {
      opacity: 0;
      transform: translateY(-4px) scale(0.98);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .popover-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    width: 100%;
    padding: 9px 10px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-primary);
    text-align: left;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .popover-item.is-highlighted:not(:disabled),
  .popover-item:hover:not(:disabled) {
    background-color: var(--bg-hover);
  }

  .popover-item.is-selected {
    background-color: var(--accent-soft);
  }

  .popover-item:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .item-content {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .item-top {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .item-label {
    font-size: var(--text-sm);
    font-weight: 550;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .item-badge {
    font-size: 10px;
    font-weight: 600;
    padding: 1px 6px;
    border-radius: var(--radius-pill);
    background-color: var(--accent-secondary-soft);
    color: var(--accent-secondary-text);
    border: 1px solid var(--accent-secondary-border);
  }

  .item-desc {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .item-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 18px;
    height: 18px;
    color: var(--accent-tertiary-text);
    flex-shrink: 0;
  }
</style>
