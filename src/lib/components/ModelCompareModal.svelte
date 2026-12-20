<script lang="ts">
  import { Check, Eye, RotateCcw, X } from 'lucide-svelte';
  import Badge from './Badge.svelte';
  import Button from './Button.svelte';
  import SegmentedControl, { type SegmentOption } from './SegmentedControl.svelte';
  import { toAssetUrl, type ModelCompareItem } from '$lib/api/fovea';
  import { formatNumber, t } from '$lib/i18n';

  interface Props {
    open: boolean;
    items: ModelCompareItem[];
    onselect: (modelId: string) => void;
    onclose: () => void;
  }

  let { open = false, items = [], onselect, onclose }: Props = $props();

  type ZoomLevel = '1' | '2' | '4';
  let zoom = $state<ZoomLevel>('1');
  let panX = $state(0);
  let panY = $state(0);
  let dragging = $state(false);
  let showOriginal = $state(false);
  let dragOriginX = 0;
  let dragOriginY = 0;
  let panStartX = 0;
  let panStartY = 0;

  const zoomNumeric = $derived(Number(zoom));

  const zoomOptions = $derived<SegmentOption<ZoomLevel>[]>([
    { value: '1', label: t('result.zoom100') },
    { value: '2', label: t('result.zoom200') },
    { value: '4', label: t('result.zoom400') }
  ]);

  function resetView() {
    zoom = '1';
    panX = 0;
    panY = 0;
    showOriginal = false;
  }

  function handleZoomChange(next: ZoomLevel) {
    zoom = next;
    if (next === '1') {
      panX = 0;
      panY = 0;
    }
  }

  function handlePointerDown(event: PointerEvent) {
    if (zoomNumeric <= 1) return;
    dragging = true;
    dragOriginX = event.clientX;
    dragOriginY = event.clientY;
    panStartX = panX;
    panStartY = panY;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }

  function handlePointerMove(event: PointerEvent) {
    if (!dragging || zoomNumeric <= 1) return;
    const dx = event.clientX - dragOriginX;
    const dy = event.clientY - dragOriginY;
    const limit = (zoomNumeric - 1) * 180;
    panX = Math.max(-limit, Math.min(limit, panStartX + dx));
    panY = Math.max(-limit, Math.min(limit, panStartY + dy));
  }

  function handlePointerUp(event: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    try {
      (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
    } catch {
      // Ignore if pointer capture already released
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (!open) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      onclose();
    }
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      onclose();
    }
  }

  $effect(() => {
    if (open) {
      resetView();
    }
  });
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div class="compare-backdrop" role="presentation" onclick={handleBackdropClick}>
    <div
      class="compare-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="compare-modal-title"
    >
      <header class="compare-header">
        <div class="compare-heading">
          <h2 id="compare-modal-title" class="compare-title">{t('studio.compareModalTitle')}</h2>
          <p class="compare-desc">{t('studio.compareModalDesc')}</p>
        </div>

        <div class="compare-toolbar">
          <SegmentedControl
            options={zoomOptions}
            value={zoom}
            onchange={handleZoomChange}
            size="sm"
            ariaLabel={t('result.zoomLabel')}
          />

          <Button
            variant={showOriginal ? 'primary' : 'secondary'}
            size="sm"
            onclick={() => (showOriginal = !showOriginal)}
          >
            {#snippet icon()}
              <Eye size={13} strokeWidth={1.75} />
            {/snippet}
            {t('studio.compareShowOriginal')}
          </Button>

          {#if zoomNumeric > 1 || panX !== 0 || panY !== 0}
            <Button variant="ghost" size="sm" onclick={resetView}>
              {#snippet icon()}
                <RotateCcw size={13} strokeWidth={1.75} />
              {/snippet}
              {t('result.resetZoom')}
            </Button>
          {/if}

          <button
            type="button"
            class="compare-close"
            aria-label={t('actions.close')}
            onclick={onclose}
          >
            <X size={16} strokeWidth={1.75} />
          </button>
        </div>
      </header>

      <div class="compare-grid">
        {#each items as item (item.model)}
          {@const imgUrl = toAssetUrl(showOriginal ? item.beforePath : item.imagePath)}
          <article class="compare-card">
            <div class="card-top">
              <div class="card-title-wrap">
                <span class="card-label" title={item.label}>{item.label}</span>
                <span class="card-model-id">{item.model}</span>
              </div>
              <Badge variant="neutral" size="sm">
                {t('studio.compareElapsed', { ms: formatNumber(item.elapsedMs) })}
              </Badge>
            </div>

            <div
              class="card-viewport {zoomNumeric > 1 ? 'is-zoomed' : ''} {dragging ? 'is-dragging' : ''}"
              role="presentation"
              onpointerdown={handlePointerDown}
              onpointermove={handlePointerMove}
              onpointerup={handlePointerUp}
              onpointercancel={handlePointerUp}
            >
              {#if imgUrl}
                <img
                  class="card-img"
                  src={imgUrl}
                  alt={item.label}
                  draggable="false"
                  style="transform: translate({panX}px, {panY}px) scale({zoomNumeric});"
                />
              {/if}
              {#if showOriginal}
                <span class="orig-pill">{t('studio.compareShowOriginal')}</span>
              {/if}
            </div>

            <div class="card-footer">
              <span class="card-dims tabular-nums">{item.width}×{item.height}</span>
              <Button variant="primary" size="sm" onclick={() => onselect(item.model)}>
                {#snippet icon()}
                  <Check size={14} strokeWidth={2} />
                {/snippet}
                {t('studio.compareUseModel')}
              </Button>
            </div>
          </article>
        {/each}
      </div>

      {#if zoomNumeric > 1}
        <p class="pan-hint">{t('result.panHint')}</p>
      {/if}
    </div>
  </div>
{/if}

<style>
  .compare-backdrop {
    position: fixed;
    inset: 0;
    z-index: var(--z-modal);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: var(--bg-scrim);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
  }

  .compare-dialog {
    display: flex;
    flex-direction: column;
    width: min(1240px, 100%);
    max-height: calc(100vh - 48px);
    border-radius: var(--radius-2xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-modal);
    overflow: hidden;
  }

  .compare-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
    border-bottom: 1px solid var(--border-hairline);
    flex-wrap: wrap;
  }

  .compare-heading {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .compare-title {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
  }

  .compare-desc {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .compare-toolbar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-wrap: wrap;
  }

  .compare-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border: none;
    border-radius: var(--radius-pill);
    background-color: var(--bg-input);
    color: var(--text-secondary);
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .compare-close:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .compare-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-4);
    padding: var(--space-4) var(--space-5);
    overflow-y: auto;
  }

  @media (max-width: 860px) {
    .compare-grid {
      grid-template-columns: 1fr;
    }
  }

  .compare-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-xl);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
    min-width: 0;
  }

  .card-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 8px;
  }

  .card-title-wrap {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .card-label {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-model-id {
    font-size: 11px;
    font-family: var(--font-mono);
    color: var(--text-tertiary);
  }

  .card-viewport {
    position: relative;
    aspect-ratio: 16 / 10;
    border-radius: var(--radius-lg);
    overflow: hidden;
    background-color: #0b0c0f;
    border: 1px solid var(--border-hairline);
    display: flex;
    align-items: center;
    justify-content: center;
    user-select: none;
    touch-action: none;
  }

  .card-viewport.is-zoomed {
    cursor: grab;
  }

  .card-viewport.is-dragging {
    cursor: grabbing;
  }

  .card-img {
    width: 100%;
    height: 100%;
    object-fit: contain;
    transform-origin: center center;
    will-change: transform;
    pointer-events: none;
  }

  .orig-pill {
    position: absolute;
    top: 8px;
    left: 8px;
    padding: 2px 8px;
    border-radius: var(--radius-pill);
    background-color: rgba(0, 0, 0, 0.72);
    color: #ffffff;
    font-size: 11px;
    font-weight: 600;
  }

  .card-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .card-dims {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .pan-hint {
    margin: 0;
    padding: 0 var(--space-5) var(--space-3);
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    text-align: center;
  }
</style>
