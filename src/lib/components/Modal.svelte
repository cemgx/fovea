<script lang="ts">
  import type { Snippet } from 'svelte';
  import { X } from 'lucide-svelte';
  import { t } from '$lib/i18n';

  interface Props {
    open: boolean;
    title: string;
    description?: string;
    size?: 'sm' | 'md' | 'lg';
    closeOnBackdrop?: boolean;
    onclose?: () => void;
    children?: Snippet;
    footer?: Snippet;
  }

  let {
    open = $bindable(false),
    title,
    description,
    size = 'md',
    closeOnBackdrop = true,
    onclose,
    children,
    footer
  }: Props = $props();

  function close() {
    open = false;
    onclose?.();
  }

  function handleKeydown(event: KeyboardEvent) {
    if (!open) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      close();
    }
  }

  function handleBackdropClick(event: MouseEvent) {
    if (closeOnBackdrop && event.target === event.currentTarget) {
      close();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    class="fovea-modal-backdrop"
    role="presentation"
    onclick={handleBackdropClick}
  >
    <div
      class="fovea-modal size-{size}"
      role="dialog"
      aria-modal="true"
      aria-labelledby="fovea-modal-title"
      aria-describedby={description ? 'fovea-modal-desc' : undefined}
    >
      <header class="modal-header">
        <div class="modal-heading">
          <h2 id="fovea-modal-title" class="modal-title">{title}</h2>
          {#if description}
            <p id="fovea-modal-desc" class="modal-desc">{description}</p>
          {/if}
        </div>
        <button
          type="button"
          class="modal-close"
          aria-label={t('actions.close')}
          onclick={close}
        >
          <X size={16} strokeWidth={1.75} />
        </button>
      </header>

      <div class="modal-body">
        {@render children?.()}
      </div>

      {#if footer}
        <footer class="modal-footer">
          {@render footer()}
        </footer>
      {/if}
    </div>
  </div>
{/if}

<style>
  .fovea-modal-backdrop {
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
    animation: backdrop-in var(--dur-fast) var(--ease-out);
  }

  @keyframes backdrop-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  .fovea-modal {
    display: flex;
    flex-direction: column;
    width: 100%;
    max-height: calc(100vh - 48px);
    border-radius: var(--radius-2xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-modal);
    overflow: hidden;
    animation: modal-in var(--dur-base) var(--ease-spring);
    will-change: transform, opacity;
  }

  .size-sm {
    max-width: 400px;
  }

  .size-md {
    max-width: 500px;
  }

  .size-lg {
    max-width: 640px;
  }

  @keyframes modal-in {
    from {
      opacity: 0;
      transform: translateY(8px) scale(0.96);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .modal-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-5) var(--space-5) var(--space-4);
    border-bottom: 1px solid var(--border-hairline);
  }

  .modal-heading {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  .modal-title {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
  }

  .modal-desc {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .modal-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border: none;
    border-radius: var(--radius-pill);
    background-color: var(--bg-input);
    color: var(--text-secondary);
    flex-shrink: 0;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .modal-close:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .modal-close:active {
    transform: scale(0.94);
  }

  .modal-body {
    padding: var(--space-5);
    overflow-y: auto;
  }

  .modal-footer {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-4) var(--space-5);
    border-top: 1px solid var(--border-hairline);
    background-color: var(--bg-input);
  }
</style>
