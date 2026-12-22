<script lang="ts">
  import { onMount, type Snippet } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { Minus, Square, Copy, X } from 'lucide-svelte';
  import { t } from '$lib/i18n';

  interface Props {
    title?: string;
    subtitle?: string;
    center?: Snippet;
    actions?: Snippet;
  }

  let { title = 'Fovea', subtitle, center, actions }: Props = $props();

  let maximized = $state(false);
  let inTauri = $state(false);
  let isMac = $state(detectMacOs());

  function detectMacOs(): boolean {
    if (typeof navigator === 'undefined') return false;
    const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
    const platform = nav.userAgentData?.platform ?? navigator.platform ?? '';
    return /mac/i.test(platform) || /macintosh|mac os x/i.test(navigator.userAgent);
  }

  function checkTauri(): boolean {
    return (
      typeof window !== 'undefined' &&
      '__TAURI_INTERNALS__' in (window as unknown as Record<string, unknown>)
    );
  }

  async function safeInvoke<T>(command: string): Promise<T | undefined> {
    if (!checkTauri()) return undefined;
    try {
      return await invoke<T>(command);
    } catch {
      return undefined;
    }
  }

  async function refreshMaximized() {
    const state = await safeInvoke<boolean>('is_maximized');
    if (typeof state === 'boolean') {
      maximized = state;
    }
  }

  async function handleMinimize() {
    await safeInvoke('minimize_window');
  }

  async function handleToggleMaximize() {
    await safeInvoke('toggle_maximize');
    await refreshMaximized();
  }

  async function handleClose() {
    await safeInvoke('close_window');
  }

  onMount(() => {
    inTauri = checkTauri();
    if (!inTauri) return;

    void refreshMaximized();
    const onResize = () => {
      void refreshMaximized();
    };
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  });
</script>

<header class="fovea-titlebar {isMac ? 'is-macos' : ''}" data-tauri-drag-region>
  <!-- Left: Brand mark + wordmark (78px left safe inset on macOS for native traffic lights) -->
  <div class="titlebar-brand" data-tauri-drag-region ondblclick={handleToggleMaximize} role="presentation">
    <span class="brand-mark" aria-hidden="true">
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none">
        <rect
          x="2.25"
          y="2.25"
          width="19.5"
          height="19.5"
          rx="5.5"
          stroke="currentColor"
          stroke-opacity="0.82"
          stroke-width="1.6"
        />
        <circle
          cx="12"
          cy="12"
          r="6.25"
          stroke="currentColor"
          stroke-opacity="0.22"
          stroke-width="1.25"
        />
        <path
          d="M 9.42 8.31 A 4.5 4.5 0 0 0 14.58 15.69"
          stroke="var(--accent)"
          stroke-width="2"
          stroke-linecap="round"
        />
        <circle cx="12" cy="12" r="1.45" fill="currentColor" />
      </svg>
    </span>
    <span class="brand-name">{title}</span>
    {#if subtitle}
      <span class="brand-divider" aria-hidden="true"></span>
      <span class="brand-subtitle">{subtitle}</span>
    {/if}
  </div>

  <!-- Center: Optional navigation or status -->
  <div class="titlebar-center" data-tauri-drag-region>
    {#if center}
      <div class="no-drag">
        {@render center()}
      </div>
    {/if}
  </div>

  <!-- Right: Quick indicators + native Windows 11 window controls -->
  <div class="titlebar-right">
    {#if actions}
      <div class="titlebar-actions no-drag">
        {@render actions()}
      </div>
    {/if}

    {#if !isMac}
      <div class="window-controls no-drag" role="group" aria-label={title}>
        <button
          type="button"
          class="win-btn"
          aria-label={t('window.minimize')}
          title={t('window.minimize')}
          onclick={handleMinimize}
        >
          <Minus size={14} strokeWidth={1.75} />
        </button>

        <button
          type="button"
          class="win-btn"
          aria-label={maximized ? t('window.restore') : t('window.maximize')}
          title={maximized ? t('window.restore') : t('window.maximize')}
          onclick={handleToggleMaximize}
        >
          {#if maximized}
            <Copy size={12} strokeWidth={1.75} />
          {:else}
            <Square size={12} strokeWidth={1.75} />
          {/if}
        </button>

        <button
          type="button"
          class="win-btn win-close"
          aria-label={t('window.close')}
          title={t('window.close')}
          onclick={handleClose}
        >
          <X size={15} strokeWidth={1.75} />
        </button>
      </div>
    {/if}
  </div>
</header>

<style>
  .fovea-titlebar {
    position: sticky;
    top: 0;
    z-index: var(--z-titlebar);
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    height: var(--titlebar-height);
    padding-left: var(--space-4);
    background-color: var(--bg-panel);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border-bottom: 1px solid var(--border-hairline);
    user-select: none;
    -webkit-app-region: drag;
  }

  .fovea-titlebar.is-macos {
    padding-left: 78px;
    padding-right: var(--space-4);
  }

  .no-drag {
    -webkit-app-region: no-drag;
  }

  .titlebar-brand {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 100%;
  }

  .brand-mark {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .brand-name {
    font-family: var(--font-brand);
    font-size: var(--text-sm);
    font-weight: 650;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .brand-divider {
    width: 1px;
    height: 12px;
    background-color: var(--border-strong);
  }

  .brand-subtitle {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .titlebar-center {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
  }

  .titlebar-right {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    height: 100%;
    gap: var(--space-2);
  }

  .titlebar-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding-right: var(--space-1);
  }

  .window-controls {
    display: flex;
    align-items: stretch;
    height: 100%;
  }

  .win-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 46px;
    height: 100%;
    border: none;
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .win-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .win-btn:active {
    background-color: var(--bg-active);
  }

  .win-close:hover {
    background-color: #c42b1c;
    color: #ffffff;
  }

  .win-close:active {
    background-color: #b22518;
    color: #ffffff;
  }
</style>
