<script lang="ts">
  import { CheckCircle2, Info, AlertTriangle, AlertCircle, X } from 'lucide-svelte';
  import { toast } from './toast.svelte.js';
  import { t } from '$lib/i18n';
</script>

<div class="fovea-toast-viewport" role="region" aria-live="polite" aria-label="Notifications">
  {#each toast.items as item (item.id)}
    <div class="fovea-toast variant-{item.variant}" role="status">
      <span class="toast-icon" aria-hidden="true">
        {#if item.variant === 'success'}
          <CheckCircle2 size={17} strokeWidth={1.75} />
        {:else if item.variant === 'warn'}
          <AlertTriangle size={17} strokeWidth={1.75} />
        {:else if item.variant === 'error'}
          <AlertCircle size={17} strokeWidth={1.75} />
        {:else}
          <Info size={17} strokeWidth={1.75} />
        {/if}
      </span>

      <div class="toast-body">
        <p class="toast-title">{item.title}</p>
        {#if item.description}
          <p class="toast-desc">{item.description}</p>
        {/if}
      </div>

      <button
        type="button"
        class="toast-dismiss"
        aria-label={t('actions.dismiss')}
        onclick={() => toast.dismiss(item.id)}
      >
        <X size={14} strokeWidth={1.75} />
      </button>
    </div>
  {/each}
</div>

<style>
  .fovea-toast-viewport {
    position: fixed;
    right: var(--space-5);
    bottom: var(--space-5);
    z-index: var(--z-toast);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    width: min(380px, calc(100vw - 32px));
    pointer-events: none;
  }

  .fovea-toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--radius-xl);
    background-color: var(--bg-popover);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-popover);
    animation: toast-in var(--dur-base) var(--ease-spring);
    will-change: transform, opacity;
  }

  @keyframes toast-in {
    from {
      opacity: 0;
      transform: translateY(10px) scale(0.97);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  .toast-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    margin-top: 1px;
    flex-shrink: 0;
  }

  .variant-success .toast-icon {
    color: var(--success-text);
  }

  .variant-info .toast-icon {
    color: var(--info-text);
  }

  .variant-warn .toast-icon {
    color: var(--warn-text);
  }

  .variant-error .toast-icon {
    color: var(--error-text);
  }

  .toast-body {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toast-title {
    margin: 0;
    font-size: var(--text-sm);
    font-weight: 600;
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .toast-desc {
    margin: 0;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .toast-dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-tertiary);
    flex-shrink: 0;
    transition: background-color var(--dur-fast) var(--ease-out), color var(--dur-fast) var(--ease-out);
  }

  .toast-dismiss:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }
</style>
