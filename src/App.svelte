<script lang="ts">
  import { onMount, tick } from 'svelte';
  import {
    CheckCircle2,
    History,
    Layers,
    PanelLeftClose,
    PanelLeftOpen,
    Play,
    Plus,
    Settings,
    Sliders
  } from 'lucide-svelte';
  import { Badge, Button, Modal, Titlebar, Toast } from '$lib/components';
  import { getFileName, showMainWindow } from '$lib/api/fovea';
  import { i18n, initI18n, t } from '$lib/i18n';
  import { initTheme } from '$lib/theme';
  import { appState, type AppRoute } from '$lib/state/app.svelte';
  import HomeScreen from '$lib/screens/HomeScreen.svelte';
  import StudioScreen from '$lib/screens/StudioScreen.svelte';
  import ProcessingScreen from '$lib/screens/ProcessingScreen.svelte';
  import ResultScreen from '$lib/screens/ResultScreen.svelte';
  import HistoryScreen from '$lib/screens/HistoryScreen.svelte';
  import SettingsScreen from '$lib/screens/SettingsScreen.svelte';

  function isInteractiveTypingTarget(el: Element | null): boolean {
    if (!el) return false;
    const tag = el.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
    return (el as HTMLElement).isContentEditable;
  }

  function handleGlobalKeydown(event: KeyboardEvent) {
    const activeEl = document.activeElement;

    // Ctrl+O / Cmd+O -> open media dialog
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'o') {
      event.preventDefault();
      void appState.browseAndOpenMedia(true);
      return;
    }

    // Escape -> close recovery modal if open
    if (event.key === 'Escape' && appState.recoveryModalOpen) {
      event.preventDefault();
      appState.dismissRecovery();
      return;
    }

    if (isInteractiveTypingTarget(activeEl)) return;

    // Space -> play/pause video preview in Studio or Result
    if (event.code === 'Space' || event.key === ' ') {
      if (
        activeEl &&
        (activeEl.tagName === 'BUTTON' || activeEl.getAttribute('role') === 'button')
      ) {
        return;
      }
      if (
        (appState.route === 'studio' && appState.studioProbe?.media_type === 'video' && !appState.studioPreview) ||
        (appState.route === 'result' && appState.resultJob?.media_type === 'video')
      ) {
        event.preventDefault();
        window.dispatchEvent(new CustomEvent('fovea-toggle-playback'));
      }
      return;
    }

    // Left/Right arrows -> nudge compare slider in Studio preview or Result
    if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
      if (
        activeEl &&
        (activeEl.getAttribute('role') === 'slider' ||
          activeEl.getAttribute('role') === 'radio' ||
          activeEl.closest('[role="radiogroup"]'))
      ) {
        return;
      }
      const compareActive =
        appState.route === 'result' ||
        (appState.route === 'studio' && appState.studioPreview !== null);
      if (compareActive) {
        event.preventDefault();
        const step = (event.shiftKey ? 10 : 2) * (event.key === 'ArrowLeft' ? -1 : 1);
        appState.nudgeCompare(step);
      }
    }
  }

  interface NavItem {
    id: AppRoute;
    labelKey: 'nav.new' | 'nav.studio' | 'nav.queue' | 'nav.result' | 'nav.history' | 'nav.settings';
    badge?: number;
    visible: boolean;
  }

  const navItems = $derived<NavItem[]>([
    { id: 'home', labelKey: 'nav.new', visible: true },
    { id: 'studio', labelKey: 'nav.studio', visible: appState.studioProbe !== null },
    {
      id: 'processing',
      labelKey: 'nav.queue',
      badge: appState.activeQueueCount,
      visible: true
    },
    { id: 'result', labelKey: 'nav.result', visible: appState.resultJob !== null },
    { id: 'history', labelKey: 'nav.history', visible: true },
    { id: 'settings', labelKey: 'nav.settings', visible: true }
  ]);

  onMount(() => {
    const stopTheme = initTheme();
    const stopApp = appState.init();

    void (async () => {
      try {
        await initI18n();
        await tick();
      } finally {
        await showMainWindow();
      }
    })();

    return () => {
      stopApp();
      stopTheme();
    };
  });
</script>

<svelte:window onkeydown={handleGlobalKeydown} />

<div
  class="fovea-app"
  data-i18n-root
  data-i18n-switching={i18n.switching ? 'true' : 'false'}
>
  <Titlebar title={t('app.name')} />

  <div class="fovea-shell">
    <!-- Slim Collapsible Apple Left Rail -->
    <aside
      class="fovea-rail {appState.sidebarCollapsed ? 'is-collapsed' : ''}"
      aria-label={t('app.name')}
    >
      <nav class="rail-nav">
        {#each navItems as item (item.id)}
          {#if item.visible}
            {@const isActive = appState.route === item.id}
            <button
              type="button"
              class="rail-item {isActive ? 'is-active' : ''}"
              aria-current={isActive ? 'page' : undefined}
              title={appState.sidebarCollapsed ? t(item.labelKey) : undefined}
              onclick={() => appState.navigate(item.id)}
            >
              <span class="rail-icon" aria-hidden="true">
                {#if item.id === 'home'}
                  <Plus size={17} strokeWidth={1.75} />
                {:else if item.id === 'studio'}
                  <Sliders size={17} strokeWidth={1.75} />
                {:else if item.id === 'processing'}
                  <Layers size={17} strokeWidth={1.75} />
                {:else if item.id === 'result'}
                  <CheckCircle2 size={17} strokeWidth={1.75} />
                {:else if item.id === 'history'}
                  <History size={17} strokeWidth={1.75} />
                {:else}
                  <Settings size={17} strokeWidth={1.75} />
                {/if}
              </span>

              {#if !appState.sidebarCollapsed}
                <span class="rail-label">{t(item.labelKey)}</span>
              {/if}

              {#if item.badge && item.badge > 0}
                <span class="rail-badge tabular-nums {appState.sidebarCollapsed ? 'is-dot' : ''}">
                  {item.badge}
                </span>
              {/if}
            </button>
          {/if}
        {/each}
      </nav>

      <div class="rail-footer">
        <button
          type="button"
          class="rail-collapse-btn"
          aria-label={appState.sidebarCollapsed
            ? t('nav.expandSidebar')
            : t('nav.collapseSidebar')}
          title={appState.sidebarCollapsed
            ? t('nav.expandSidebar')
            : t('nav.collapseSidebar')}
          onclick={() => appState.toggleSidebar()}
        >
          {#if appState.sidebarCollapsed}
            <PanelLeftOpen size={16} strokeWidth={1.75} />
          {:else}
            <PanelLeftClose size={16} strokeWidth={1.75} />
          {/if}
        </button>
      </div>
    </aside>

    <!-- Main View Router with GPU-only Opacity/Translate Transition -->
    <main class="fovea-main">
      {#key appState.route}
        <div class="view-stage">
          {#if appState.route === 'home'}
            <HomeScreen />
          {:else if appState.route === 'studio'}
            <StudioScreen />
          {:else if appState.route === 'processing'}
            <ProcessingScreen />
          {:else if appState.route === 'result'}
            <ResultScreen />
          {:else if appState.route === 'history'}
            <HistoryScreen />
          {:else if appState.route === 'settings'}
            <SettingsScreen />
          {/if}
        </div>
      {/key}
    </main>
  </div>

  <!-- Startup Crash-Recovery Modal -->
  <Modal
    bind:open={appState.recoveryModalOpen}
    title={t('recovery.title')}
    description={t('recovery.description', { count: appState.resumableJobs.length })}
    size="md"
    onclose={() => appState.dismissRecovery()}
  >
    <div class="recovery-list">
      {#each appState.resumableJobs as job (job.id)}
        <div class="recovery-item">
          <div class="recovery-info">
            <span class="recovery-name">{getFileName(job.input_path)}</span>
            <span class="recovery-sub tabular-nums">
              {t('recovery.segmentProgress', {
                completed: job.completed_segments,
                total: Math.max(1, job.total_segments)
              })}
            </span>
          </div>
          <Badge variant="secondary" size="sm">{job.target_preset.toUpperCase()}</Badge>
        </div>
      {/each}
    </div>

    {#snippet footer()}
      <Button variant="secondary" size="sm" onclick={() => appState.dismissRecovery()}>
        {t('recovery.dismiss')}
      </Button>
      <Button variant="primary" size="sm" onclick={() => void appState.resumeAllInterrupted()}>
        {#snippet icon()}
          <Play size={14} strokeWidth={1.75} />
        {/snippet}
        {t('recovery.resumeAll')}
      </Button>
    {/snippet}
  </Modal>

  <Toast />
</div>

<style>
  .fovea-app {
    flex: 1;
    min-height: 0;
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .fovea-shell {
    flex: 1;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  /* Slim Collapsible Apple Left Rail */
  .fovea-rail {
    width: 184px;
    flex-shrink: 0;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    padding: var(--space-3) var(--space-2);
    background-color: var(--bg-panel);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border-right: 1px solid var(--border-hairline);
    transition: width var(--dur-base) var(--ease-spring);
  }

  .fovea-rail.is-collapsed {
    width: 60px;
  }

  .rail-nav {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .rail-item {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 38px;
    padding: 0 11px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    letter-spacing: -0.01em;
    text-align: left;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .fovea-rail.is-collapsed .rail-item {
    justify-content: center;
    padding: 0;
  }

  .rail-item:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .rail-item:active {
    transform: scale(0.98);
  }

  .rail-item.is-active {
    background-color: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 600;
  }

  .rail-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .rail-label {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .rail-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 20px;
    height: 20px;
    padding: 0 6px;
    border-radius: var(--radius-pill);
    background-color: var(--accent);
    color: var(--accent-ink);
    font-size: 11px;
    font-weight: 650;
    line-height: 1;
  }

  .rail-badge.is-dot {
    position: absolute;
    top: 4px;
    right: 6px;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    font-size: 10px;
  }

  .rail-footer {
    display: flex;
    justify-content: flex-end;
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-hairline);
  }

  .fovea-rail.is-collapsed .rail-footer {
    justify-content: center;
  }

  .rail-collapse-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-tertiary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .rail-collapse-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  /* Main Stage & GPU View Transition */
  .fovea-main {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    overflow: hidden;
  }

  .view-stage {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    animation: view-enter var(--dur-base) var(--ease-out);
    will-change: transform, opacity;
  }

  @keyframes view-enter {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  /* Recovery Modal List */
  .recovery-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .recovery-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 10px 12px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
  }

  .recovery-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .recovery-name {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .recovery-sub {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }
</style>
