<script lang="ts">
  import type { Snippet } from 'svelte';
  import { ChevronLeft, ChevronRight } from 'lucide-svelte';

  interface Props {
    position?: number; // 0 to 100
    beforeLabel?: string;
    afterLabel?: string;
    ariaLabel?: string;
    aspectRatio?: string;
    before: Snippet;
    after: Snippet;
    class?: string;
  }

  let {
    position = $bindable(50),
    beforeLabel = 'Before',
    afterLabel = 'After',
    ariaLabel = 'Before and after comparison',
    aspectRatio = '16 / 10',
    before,
    after,
    class: className = ''
  }: Props = $props();

  let stageEl = $state<HTMLDivElement | null>(null);
  let dragging = $state(false);

  const clamped = $derived(Math.min(100, Math.max(0, position)));

  function updateFromClientX(clientX: number) {
    if (!stageEl) return;
    const rect = stageEl.getBoundingClientRect();
    if (rect.width <= 0) return;
    const next = ((clientX - rect.left) / rect.width) * 100;
    position = Math.min(100, Math.max(0, next));
  }

  function handlePointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    event.preventDefault();
    dragging = true;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    updateFromClientX(event.clientX);
  }

  function handleDragStart(event: DragEvent) {
    event.preventDefault();
  }

  function handlePointerMove(event: PointerEvent) {
    if (!dragging) return;
    updateFromClientX(event.clientX);
  }

  function handlePointerUp(event: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    if ((event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) {
      (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    const step = event.shiftKey ? 10 : 2;
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      position = Math.max(0, clamped - step);
    } else if (event.key === 'ArrowRight') {
      event.preventDefault();
      position = Math.min(100, clamped + step);
    } else if (event.key === 'Home') {
      event.preventDefault();
      position = 0;
    } else if (event.key === 'End') {
      event.preventDefault();
      position = 100;
    }
  }
</script>

<div
  bind:this={stageEl}
  class="fovea-compare {dragging ? 'is-dragging' : ''} {className}"
  style="aspect-ratio: {aspectRatio}; --split: {clamped}%;"
  role="slider"
  tabindex="0"
  aria-label={ariaLabel}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={Math.round(clamped)}
  onpointerdown={handlePointerDown}
  onpointermove={handlePointerMove}
  onpointerup={handlePointerUp}
  onpointercancel={handlePointerUp}
  ondragstart={handleDragStart}
  onkeydown={handleKeydown}
>
  <!-- After (Full base layer) -->
  <div class="compare-layer compare-after">
    {@render after()}
  </div>

  <!-- Before (Clipped via GPU clip-path) -->
  <div class="compare-layer compare-before">
    {@render before()}
  </div>

  <!-- Frosted labels -->
  {#if beforeLabel}
    <span class="compare-tag tag-before">{beforeLabel}</span>
  {/if}
  {#if afterLabel}
    <span class="compare-tag tag-after">{afterLabel}</span>
  {/if}

  <!-- GPU-translated divider + centered handle -->
  <div class="divider-rail" aria-hidden="true">
    <div class="divider-line">
      <div class="divider-handle">
        <ChevronLeft size={14} strokeWidth={2} />
        <ChevronRight size={14} strokeWidth={2} />
      </div>
    </div>
  </div>
</div>

<style>
  .fovea-compare {
    position: relative;
    width: 100%;
    border-radius: var(--radius-xl);
    overflow: hidden;
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-elevated);
    cursor: ew-resize;
    user-select: none;
    -webkit-user-select: none;
    -webkit-user-drag: none;
    touch-action: none;
  }

  .compare-layer {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-user-drag: none;
  }

  .compare-layer :global(img),
  .compare-layer :global(video) {
    pointer-events: none;
    user-select: none;
    -webkit-user-select: none;
    -webkit-user-drag: none;
  }

  .compare-before {
    clip-path: inset(0 calc(100% - var(--split)) 0 0);
    will-change: clip-path;
  }

  .compare-tag {
    position: absolute;
    top: 12px;
    z-index: 3;
    padding: 5px 10px;
    border-radius: var(--radius-pill);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: -0.01em;
    color: #ffffff;
    background-color: rgba(12, 12, 15, 0.64);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    border: 1px solid rgba(255, 255, 255, 0.14);
    pointer-events: none;
  }

  .tag-before {
    left: 12px;
  }

  .tag-after {
    right: 12px;
  }

  /* Pure GPU translateX across full-width rail (never animates left) */
  .divider-rail {
    position: absolute;
    inset: 0;
    z-index: 4;
    pointer-events: none;
    transform: translateX(var(--split));
    will-change: transform;
  }

  .divider-line {
    position: relative;
    width: 2px;
    height: 100%;
    margin-left: -1px;
    background-color: rgba(255, 255, 255, 0.92);
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.18);
  }

  .divider-handle {
    position: absolute;
    top: 50%;
    left: 50%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 1px;
    width: 38px;
    height: 30px;
    border-radius: var(--radius-pill);
    background-color: rgba(255, 255, 255, 0.96);
    color: #1d1d1f;
    border: 2px solid var(--accent-secondary);
    box-shadow: 0 4px 14px rgba(0, 0, 0, 0.28);
    transform: translate(-50%, -50%) scale(1);
    transition:
      transform var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out);
  }

  .fovea-compare:hover .divider-handle,
  .fovea-compare.is-dragging .divider-handle {
    transform: translate(-50%, -50%) scale(1.08);
    border-color: var(--accent);
  }
</style>
