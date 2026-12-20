<script lang="ts">
  import {
    AlertTriangle,
    Calendar,
    Copy,
    Film,
    FolderOpen,
    Grid2x2,
    Image as ImageIcon,
    LayoutGrid,
    Loader2,
    MoreHorizontal,
    RefreshCw,
    RotateCcw,
    Search,
    ShieldAlert,
    ShieldCheck,
    Trash2,
    X
  } from 'lucide-svelte';
  import {
    Badge,
    Button,
    Modal,
    SegmentedControl,
    toast,
    type SegmentOption
  } from '$lib/components';
  import { getFileName, revealInExplorer, toAssetUrl, type JobRecord } from '$lib/api/fovea';
  import { appState } from '$lib/state/app.svelte';
  import { formatDate, t } from '$lib/i18n';

  type TypeFilter = 'all' | 'video' | 'image';
  type LayoutMode = 'square' | 'masonry';

  let searchQuery = $state('');
  let typeFilter = $state<TypeFilter>('all');
  let layoutMode = $state<LayoutMode>('square');
  let groupByDate = $state(true);

  let openMenuJobId = $state<string | null>(null);
  let hoveredVideoId = $state<string | null>(null);

  let deleteTarget = $state<JobRecord | null>(null);
  let deleteOutputFile = $state(false);

  const filterOptions = $derived<SegmentOption<TypeFilter>[]>([
    { value: 'all', label: t('history.filterAll') },
    { value: 'video', label: t('history.filterVideo') },
    { value: 'image', label: t('history.filterPhoto') }
  ]);

  const layoutOptions = $derived<SegmentOption<LayoutMode>[]>([
    { value: 'square', label: t('history.layoutSquare') },
    { value: 'masonry', label: t('history.layoutMasonry') }
  ]);

  const filteredItems = $derived.by<JobRecord[]>(() => {
    const q = searchQuery.trim().toLowerCase();
    return appState.historyItems.filter((item) => {
      if (typeFilter !== 'all' && item.media_type !== typeFilter) return false;
      if (!q) return true;
      const name = getFileName(item.input_path).toLowerCase();
      const out = getFileName(item.output_path).toLowerCase();
      const model = item.model.toLowerCase();
      const target = item.target_preset.toLowerCase();
      return name.includes(q) || out.includes(q) || model.includes(q) || target.includes(q);
    });
  });

  function bucketKeyForDate(iso: string): 'today' | 'yesterday' | 'thisWeek' | 'earlier' {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return 'earlier';
    const now = new Date();
    const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const startOfYesterday = startOfToday - 86_400_000;
    const startOfWeek = startOfToday - 6 * 86_400_000;
    const ts = d.getTime();
    if (ts >= startOfToday) return 'today';
    if (ts >= startOfYesterday) return 'yesterday';
    if (ts >= startOfWeek) return 'thisWeek';
    return 'earlier';
  }

  const groupedSections = $derived.by(() => {
    if (!groupByDate) {
      return [{ id: 'all', label: '', items: filteredItems }];
    }
    const buckets: Record<'today' | 'yesterday' | 'thisWeek' | 'earlier', JobRecord[]> = {
      today: [],
      yesterday: [],
      thisWeek: [],
      earlier: []
    };
    for (const item of filteredItems) {
      const key = bucketKeyForDate(item.completed_at ?? item.updated_at);
      buckets[key].push(item);
    }
    const labels = {
      today: t('history.today'),
      yesterday: t('history.yesterday'),
      thisWeek: t('history.thisWeek'),
      earlier: t('history.earlier')
    };
    return (['today', 'yesterday', 'thisWeek', 'earlier'] as const)
      .filter((k) => buckets[k].length > 0)
      .map((k) => ({ id: k, label: labels[k], items: buckets[k] }));
  });

  function handleWindowPointerDown(event: PointerEvent) {
    if (!openMenuJobId) return;
    const target = event.target as HTMLElement | null;
    if (!target?.closest('.card-menu-anchor')) {
      openMenuJobId = null;
    }
  }

  function handleWindowKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && openMenuJobId) {
      openMenuJobId = null;
    }
  }

  function openCard(item: JobRecord) {
    if (item.status === 'completed') {
      appState.openResult(item);
    }
  }

  async function handleReveal(item: JobRecord) {
    openMenuJobId = null;
    try {
      await revealInExplorer(item.output_path);
    } catch (err) {
      toast.error(
        t('result.explorerErrorTitle'),
        err instanceof Error ? err.message : String(err)
      );
    }
  }

  function handleVerify(item: JobRecord) {
    openMenuJobId = null;
    void appState.verifyHistoryItem(item.id);
  }

  function handleReprocess(item: JobRecord) {
    openMenuJobId = null;
    void appState.reprocessHistoryItem(item);
  }

  async function handleRetryFailed(item: JobRecord) {
    openMenuJobId = null;
    await appState.resumeJobById(item.id);
    appState.navigate('processing');
  }

  async function handleCopyError(item: JobRecord) {
    openMenuJobId = null;
    const text = item.error_message || t('status.failed');
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t('processing.copyError'), t('processing.errorCopied'));
    } catch (err) {
      toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
    }
  }

  function requestDelete(item: JobRecord) {
    openMenuJobId = null;
    deleteOutputFile = false;
    deleteTarget = item;
  }

  async function confirmDelete() {
    if (!deleteTarget) return;
    const id = deleteTarget.id;
    const delFile = deleteOutputFile;
    deleteTarget = null;
    await appState.deleteHistoryRecord(id, delFile);
  }

  function aspectForItem(item: JobRecord): string {
    if (layoutMode === 'square') return '16 / 10';
    const w = Math.max(1, item.target_width || item.src_width || 16);
    const h = Math.max(1, item.target_height || item.src_height || 9);
    const ratio = Math.min(2.2, Math.max(0.55, w / h));
    return `${ratio.toFixed(3)}`;
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} onkeydown={handleWindowKeydown} />

<div class="history-page">
  <header class="history-topbar">
    <h1 class="page-title">{t('history.title')}</h1>

    <div class="toolbar-controls">
      <!-- Search Input -->
      <div class="search-box">
        <span class="search-icon" aria-hidden="true">
          <Search size={14} strokeWidth={1.75} />
        </span>
        <input
          type="text"
          class="search-input"
          bind:value={searchQuery}
          placeholder={t('history.searchPlaceholder')}
          aria-label={t('history.searchPlaceholder')}
        />
        {#if searchQuery}
          <button
            type="button"
            class="search-clear"
            aria-label={t('actions.close')}
            onclick={() => (searchQuery = '')}
          >
            <X size={13} strokeWidth={1.75} />
          </button>
        {/if}
      </div>

      <!-- Type Filter -->
      <SegmentedControl
        options={filterOptions}
        bind:value={typeFilter}
        size="sm"
        ariaLabel={t('history.title')}
      />

      <!-- Square / Masonry Toggle -->
      <SegmentedControl
        options={layoutOptions}
        bind:value={layoutMode}
        size="sm"
        ariaLabel={t('history.layoutSquare')}
      />

      <!-- Group by date toggle -->
      <button
        type="button"
        class="group-toggle {groupByDate ? 'is-active' : ''}"
        aria-pressed={groupByDate}
        onclick={() => (groupByDate = !groupByDate)}
      >
        <Calendar size={14} strokeWidth={1.75} />
        <span>{t('history.groupByDate')}</span>
      </button>
    </div>
  </header>

  {#if appState.historyItems.length === 0}
    <div class="history-empty">
      <div class="empty-icon" aria-hidden="true">
        {#if layoutMode === 'square'}
          <Grid2x2 size={24} strokeWidth={1.75} />
        {:else}
          <LayoutGrid size={24} strokeWidth={1.75} />
        {/if}
      </div>
      <p class="empty-title">{t('history.emptyTitle')}</p>
      <p class="empty-desc">{t('history.emptyDesc')}</p>
    </div>
  {:else if filteredItems.length === 0}
    <div class="history-empty">
      <p class="empty-title">{t('history.noMatches')}</p>
    </div>
  {:else}
    <div class="history-sections">
      {#each groupedSections as section (section.id)}
        <section class="date-section">
          {#if section.label}
            <h2 class="section-heading">{section.label}</h2>
          {/if}

          <div class="items-grid mode-{layoutMode}">
            {#each section.items as item (item.id)}
              {@const thumbUrl = toAssetUrl(item.thumbnail_path)}
              {@const videoPreviewUrl =
                item.media_type === 'video' && item.status === 'completed'
                  ? toAssetUrl(item.output_path)
                  : null}
              {@const integrity = appState.integrityByJob[item.id]}
              {@const isVerifying = Boolean(appState.verifyingIds[item.id])}
              {@const menuOpen = openMenuJobId === item.id}

              <article
                class="history-card {item.status === 'completed' ? 'is-clickable' : ''}"
                onmouseenter={() => {
                  if (videoPreviewUrl) hoveredVideoId = item.id;
                }}
                onmouseleave={() => {
                  if (hoveredVideoId === item.id) hoveredVideoId = null;
                }}
              >
                <div
                  class="card-media"
                  style="aspect-ratio: {aspectForItem(item)};"
                  role="button"
                  tabindex={item.status === 'completed' ? 0 : -1}
                  onclick={() => openCard(item)}
                  onkeydown={(e) => {
                    if (e.key === 'Enter' || e.key === ' ') {
                      e.preventDefault();
                      openCard(item);
                    }
                  }}
                >
                  {#if hoveredVideoId === item.id && videoPreviewUrl}
                    <!-- svelte-ignore a11y_media_has_caption -->
                    <video
                      class="media-asset"
                      src={videoPreviewUrl}
                      autoplay
                      muted
                      loop
                      playsinline
                    ></video>
                  {:else if thumbUrl}
                    <img
                      class="media-asset"
                      src={thumbUrl}
                      alt={getFileName(item.output_path)}
                      loading="lazy"
                    />
                  {:else}
                    <div class="media-fallback">
                      {#if item.media_type === 'video'}
                        <Film size={24} strokeWidth={1.75} />
                      {:else}
                        <ImageIcon size={24} strokeWidth={1.75} />
                      {/if}
                    </div>
                  {/if}

                  <div class="media-overlay-top">
                    <Badge variant="secondary" size="sm">
                      {item.target_preset.toUpperCase()}
                    </Badge>

                    {#if item.status !== 'completed'}
                      <Badge
                        variant={item.status === 'failed' ? 'error' : 'neutral'}
                        size="sm"
                      >
                        {item.status === 'failed' ? t('status.failed') : t('status.cancelled')}
                      </Badge>
                    {:else if integrity}
                      <Badge variant={integrity.matches ? 'tertiary' : 'error'} size="sm">
                        {#if integrity.matches}
                          <ShieldCheck size={11} strokeWidth={2} />
                          {t('history.verifiedMatch')}
                        {:else if !integrity.file_exists}
                          <ShieldAlert size={11} strokeWidth={2} />
                          {t('history.verifiedMissing')}
                        {:else}
                          <ShieldAlert size={11} strokeWidth={2} />
                          {t('history.verifiedMismatch')}
                        {/if}
                      </Badge>
                    {/if}
                  </div>
                </div>

                <div class="card-footer">
                  <div class="card-meta">
                    <span class="card-name" title={getFileName(item.output_path)}>
                      {getFileName(item.output_path)}
                    </span>
                    <span class="card-sub tabular-nums">
                      {formatDate(item.completed_at ?? item.updated_at)} · {item.model}
                    </span>
                  </div>

                  <div class="card-menu-anchor">
                    <button
                      type="button"
                      class="menu-trigger"
                      aria-label={t('history.moreActions')}
                      aria-expanded={menuOpen}
                      onclick={(e) => {
                        e.stopPropagation();
                        openMenuJobId = menuOpen ? null : item.id;
                      }}
                    >
                      {#if isVerifying}
                        <span class="spin-icon">
                          <Loader2 size={15} strokeWidth={1.75} />
                        </span>
                      {:else}
                        <MoreHorizontal size={16} strokeWidth={1.75} />
                      {/if}
                    </button>

                    {#if menuOpen}
                      <div class="item-menu" role="menu">
                        {#if item.status === 'completed'}
                          <button
                            type="button"
                            class="menu-item"
                            role="menuitem"
                            disabled={isVerifying}
                            onclick={() => handleVerify(item)}
                          >
                            <ShieldCheck size={14} strokeWidth={1.75} />
                            <span>
                              {isVerifying ? t('history.verifying') : t('history.verifyIntegrity')}
                            </span>
                          </button>

                          <button
                            type="button"
                            class="menu-item"
                            role="menuitem"
                            onclick={() => void handleReveal(item)}
                          >
                            <FolderOpen size={14} strokeWidth={1.75} />
                            <span>{t('history.showInExplorer')}</span>
                          </button>
                        {/if}

                        {#if item.status === 'failed'}
                          <button
                            type="button"
                            class="menu-item"
                            role="menuitem"
                            onclick={() => void handleRetryFailed(item)}
                          >
                            <RotateCcw size={14} strokeWidth={1.75} />
                            <span>{t('processing.retryJob')}</span>
                          </button>

                          <button
                            type="button"
                            class="menu-item"
                            role="menuitem"
                            onclick={() => void handleCopyError(item)}
                          >
                            <Copy size={14} strokeWidth={1.75} />
                            <span>{t('processing.copyError')}</span>
                          </button>
                        {/if}

                        <button
                          type="button"
                          class="menu-item"
                          role="menuitem"
                          onclick={() => handleReprocess(item)}
                        >
                          <RefreshCw size={14} strokeWidth={1.75} />
                          <span>{t('history.reprocess')}</span>
                        </button>

                        <div class="menu-divider"></div>

                        <button
                          type="button"
                          class="menu-item is-danger"
                          role="menuitem"
                          onclick={() => requestDelete(item)}
                        >
                          <Trash2 size={14} strokeWidth={1.75} />
                          <span>{t('history.deleteItem')}</span>
                        </button>
                      </div>
                    {/if}
                  </div>
                </div>

                {#if item.status === 'failed'}
                  <div class="card-error-panel" role="alert">
                    <div class="card-error-head">
                      <AlertTriangle size={13} strokeWidth={2} />
                      <span>
                        {#if item.completed_segments > 0}
                          {t('processing.segmentsPreserved', {
                            completed: item.completed_segments,
                            total: Math.max(1, item.total_segments)
                          })}
                        {:else}
                          {t('processing.jobFailedTitle')}
                        {/if}
                      </span>
                    </div>
                    <pre class="card-error-text">{item.error_message || t('status.failed')}</pre>
                    <div class="card-error-actions">
                      <Button variant="secondary" size="sm" onclick={() => void handleCopyError(item)}>
                        {#snippet icon()}
                          <Copy size={12} strokeWidth={1.75} />
                        {/snippet}
                        {t('processing.copyError')}
                      </Button>
                      <Button variant="primary" size="sm" onclick={() => void handleRetryFailed(item)}>
                        {#snippet icon()}
                          <RotateCcw size={12} strokeWidth={1.75} />
                        {/snippet}
                        {t('processing.retryJob')}
                      </Button>
                    </div>
                  </div>
                {/if}
              </article>
            {/each}
          </div>
        </section>
      {/each}
    </div>
  {/if}
</div>

<!-- Delete Confirmation Modal -->
<Modal
  open={deleteTarget !== null}
  title={t('history.deleteModalTitle')}
  description={deleteTarget
    ? t('history.deleteModalDesc', { name: getFileName(deleteTarget.output_path) })
    : ''}
  size="sm"
  onclose={() => (deleteTarget = null)}
>
  {#if deleteTarget?.status === 'completed'}
    <label class="delete-checkbox-row">
      <input type="checkbox" bind:checked={deleteOutputFile} />
      <span>{t('history.deleteFileCheckbox')}</span>
    </label>
  {/if}

  {#snippet footer()}
    <Button variant="secondary" size="sm" onclick={() => (deleteTarget = null)}>
      {t('actions.cancel')}
    </Button>
    <Button variant="danger" size="sm" onclick={() => void confirmDelete()}>
      {#snippet icon()}
        <Trash2 size={14} strokeWidth={1.75} />
      {/snippet}
      {t('actions.delete')}
    </Button>
  {/snippet}
</Modal>

<style>
  .history-page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-6) var(--space-8);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .history-topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
  }

  .page-title {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 600;
    letter-spacing: -0.025em;
    color: var(--text-primary);
  }

  .toolbar-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .search-box {
    position: relative;
    display: flex;
    align-items: center;
    width: 240px;
  }

  .search-icon {
    position: absolute;
    left: 10px;
    display: inline-flex;
    color: var(--text-tertiary);
    pointer-events: none;
  }

  .search-input {
    width: 100%;
    height: 34px;
    padding: 0 28px 0 30px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-card);
    color: var(--text-primary);
    font-size: var(--text-xs);
    transition: border-color var(--dur-fast) var(--ease-out);
  }

  .search-input::placeholder {
    color: var(--text-tertiary);
  }

  .search-input:focus {
    outline: none;
    border-color: var(--accent);
  }

  .search-clear {
    position: absolute;
    right: 6px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border: none;
    border-radius: var(--radius-pill);
    background: transparent;
    color: var(--text-tertiary);
  }

  .search-clear:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .group-toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 34px;
    padding: 0 11px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-card);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 550;
    transition:
      background-color var(--dur-fast) var(--ease-out),
      border-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .group-toggle:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .group-toggle.is-active {
    background-color: var(--accent-soft);
    border-color: var(--accent);
    color: var(--accent-text);
  }

  .history-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: var(--space-2);
    padding: var(--space-10);
  }

  .empty-icon {
    width: 48px;
    height: 48px;
    border-radius: var(--radius-xl);
    background-color: var(--bg-elevated);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
    margin-bottom: var(--space-1);
  }

  .empty-title {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }

  .empty-desc {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    max-width: 380px;
  }

  .history-sections {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .date-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-heading {
    margin: 0;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: -0.01em;
  }

  /* Square Grid */
  .items-grid.mode-square {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(250px, 1fr));
    gap: var(--space-4);
  }

  /* Masonry Layout */
  .items-grid.mode-masonry {
    columns: 3 250px;
    column-gap: var(--space-4);
  }

  .items-grid.mode-masonry .history-card {
    break-inside: avoid;
    margin-bottom: var(--space-4);
  }

  .history-card {
    position: relative;
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
    transition:
      border-color var(--dur-fast) var(--ease-out),
      transform var(--dur-fast) var(--ease-out);
  }

  .history-card.is-clickable:hover {
    border-color: var(--border-strong);
    transform: translateY(-2px);
  }

  .card-media {
    position: relative;
    width: 100%;
    border-radius: var(--radius-xl) var(--radius-xl) 0 0;
    overflow: hidden;
    background-color: var(--bg-elevated);
    cursor: pointer;
  }

  .media-asset {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .media-fallback {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
  }

  .media-overlay-top {
    position: absolute;
    top: 10px;
    left: 10px;
    right: 10px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    pointer-events: none;
  }

  .card-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 10px 12px;
  }

  .card-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .card-name {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-sub {
    font-size: 11px;
    color: var(--text-tertiary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .card-menu-anchor {
    position: relative;
    flex-shrink: 0;
  }

  .menu-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .menu-trigger:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .spin-icon {
    display: inline-flex;
    animation: spin 900ms linear infinite;
  }

  @keyframes spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .item-menu {
    position: absolute;
    right: 0;
    bottom: calc(100% + 6px);
    z-index: var(--z-popover);
    min-width: 205px;
    padding: 5px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-popover);
    backdrop-filter: blur(20px);
    -webkit-backdrop-filter: blur(20px);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-popover);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .menu-item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 8px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-xs);
    font-weight: 500;
    text-align: left;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .menu-item:hover:not(:disabled) {
    background-color: var(--bg-hover);
  }

  .menu-item.is-danger {
    color: var(--accent-quaternary-text);
  }

  .menu-item.is-danger:hover {
    background-color: var(--accent-quaternary-soft);
  }

  .card-error-panel {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 12px 12px;
    border-top: 1px solid var(--border-hairline);
    background-color: var(--accent-quaternary-soft);
    border-radius: 0 0 var(--radius-xl) var(--radius-xl);
  }

  .card-error-head {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--accent-quaternary-text);
  }

  .card-error-text {
    margin: 0;
    padding: 8px 9px;
    border-radius: var(--radius-md);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
    color: var(--accent-quaternary-text);
    font-family: var(--font-mono);
    font-size: 11px;
    line-height: 1.4;
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 120px;
    overflow-y: auto;
    user-select: text;
    -webkit-user-select: text;
  }

  .card-error-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .menu-divider {
    height: 1px;
    background-color: var(--border-hairline);
    margin: 3px 6px;
  }

  .delete-checkbox-row {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: var(--text-sm);
    color: var(--text-primary);
    cursor: pointer;
    user-select: none;
  }

  .delete-checkbox-row input {
    width: 16px;
    height: 16px;
    accent-color: var(--accent-quaternary);
  }
</style>
