<script lang="ts">
  import { Check } from 'lucide-svelte';
  import {
    PALETTES,
    theme,
    setPalette,
    extractOrigin,
    type PaletteId
  } from '$lib/theme';
  import { t } from '$lib/i18n';

  interface Props {
    compact?: boolean;
    onselect?: (palette: PaletteId) => void;
    class?: string;
  }

  let { compact = false, onselect, class: className = '' }: Props = $props();

  function handleSelect(id: PaletteId, event: MouseEvent) {
    setPalette(id, extractOrigin(event));
    onselect?.(id);
  }
</script>

<div
  class="fovea-palette-grid {compact ? 'is-compact' : ''} {className}"
  role="radiogroup"
  aria-label={t('theme.palette')}
>
  {#each PALETTES as item (item.id)}
    {@const isActive = theme.palette === item.id}
    <button
      type="button"
      role="radio"
      aria-checked={isActive}
      class="palette-card {isActive ? 'is-active' : ''}"
      onclick={(e) => handleSelect(item.id, e)}
    >
      <div class="palette-top">
        <div class="palette-swatches" aria-hidden="true">
          {#each item.swatches as hex, idx (idx)}
            <span class="swatch-dot" style="background-color: {hex};"></span>
          {/each}
        </div>

        {#if isActive}
          <span class="active-indicator" aria-hidden="true">
            <Check size={12} strokeWidth={2.5} />
          </span>
        {/if}
      </div>

      <div class="palette-meta">
        <span class="palette-name">{t(item.nameKey)}</span>
        {#if !compact}
          <span class="palette-desc">{t(item.descriptionKey)}</span>
        {/if}
      </div>
    </button>
  {/each}
</div>

<style>
  .fovea-palette-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(136px, 1fr));
    gap: var(--space-3);
    width: 100%;
  }

  .is-compact {
    grid-template-columns: repeat(auto-fit, minmax(126px, 1fr));
    gap: var(--space-2);
  }

  .palette-card {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-xl);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-card);
    color: var(--text-primary);
    text-align: left;
    transform: scale(1);
    transition:
      transform var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .is-compact .palette-card {
    padding: 10px 12px;
    gap: var(--space-2);
    border-radius: var(--radius-lg);
  }

  .palette-card:hover {
    border-color: var(--border-strong);
    background-color: var(--bg-elevated);
  }

  .palette-card:active {
    transform: scale(0.98);
  }

  .palette-card.is-active {
    border-color: var(--accent);
    background-color: var(--bg-elevated);
    box-shadow: 0 0 0 1px var(--accent);
  }

  .palette-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .palette-swatches {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .swatch-dot {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-pill);
    border: 1px solid var(--border-strong);
    flex-shrink: 0;
  }

  .is-compact .swatch-dot {
    width: 12px;
    height: 12px;
  }

  .active-indicator {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-pill);
    background-color: var(--accent);
    color: var(--accent-ink);
    flex-shrink: 0;
  }

  .palette-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .palette-name {
    font-size: var(--text-sm);
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .palette-desc {
    font-size: 11.5px;
    line-height: 1.35;
    color: var(--text-secondary);
  }
</style>
