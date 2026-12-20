<script lang="ts">
  import {
    Download,
    FolderOpen,
    History,
    Pause,
    Play,
    Plus,
    Repeat,
    RotateCcw,
    ShieldCheck,
    Volume2,
    VolumeX
  } from 'lucide-svelte';
  import {
    Badge,
    Button,
    CompareSlider,
    SegmentedControl,
    Slider,
    toast,
    type SegmentOption
  } from '$lib/components';
  import {
    formatShortTimecode,
    getFileExtension,
    getFileName,
    pickSaveFilePath,
    revealInExplorer,
    saveAsCopy,
    toAssetUrl
  } from '$lib/api/fovea';
  import { appState } from '$lib/state/app.svelte';
  import { formatBytes, formatDuration, formatNumber, t } from '$lib/i18n';

  type ZoomLevel = '1' | '2' | '4';

  const job = $derived(appState.resultJob);
  const beforeUrl = $derived(toAssetUrl(job?.input_path));
  const afterUrl = $derived(toAssetUrl(job?.output_path));

  // Zoom & Pan state (pure GPU translate3d + scale)
  let zoomStr = $state<ZoomLevel>('1');
  let panX = $state(0);
  let panY = $state(0);
  let panning = $state(false);
  let panStartX = 0;
  let panStartY = 0;
  let panOriginX = 0;
  let panOriginY = 0;
  const zoom = $derived(Number(zoomStr));

  // Synchronized dual video playback state
  let beforeVideoEl = $state<HTMLVideoElement | null>(null);
  let afterVideoEl = $state<HTMLVideoElement | null>(null);
  let isPlaying = $state(false);
  let isMuted = $state(false);
  let loopEnabled = $state(true);
  let currentTime = $state(0);
  let duration = $state(0);

  let savingCopy = $state(false);

  const zoomOptions = $derived<SegmentOption<ZoomLevel>[]>([
    { value: '1', label: t('result.zoom100') },
    { value: '2', label: t('result.zoom200') },
    { value: '4', label: t('result.zoom400') }
  ]);

  const compareAspectRatio = $derived.by(() => {
    if (!job) return '16 / 9';
    return `${Math.max(1, job.target_width)} / ${Math.max(1, job.target_height)}`;
  });

  const mediaTransformStyle = $derived(
    `transform: translate3d(${panX}px, ${panY}px, 0) scale(${zoom});`
  );

  const sourceShortLabel = $derived.by(() => {
    if (!job) return '';
    const short = Math.min(job.src_width, job.src_height);
    return short >= 2160 ? '4K' : `${short}p`;
  });

  const avgFps = $derived.by(() => {
    if (!job || job.media_type !== 'video' || job.elapsed_secs <= 0.1) return null;
    return job.src_frames / job.elapsed_secs;
  });

  function resetView() {
    zoomStr = '1';
    panX = 0;
    panY = 0;
  }

  function handleZoomChange(next: ZoomLevel) {
    zoomStr = next;
    if (next === '1') {
      panX = 0;
      panY = 0;
    } else {
      clampPan(panX, panY, Number(next));
    }
  }

  function clampPan(nextX: number, nextY: number, z: number) {
    const limit = (z - 1) * 240;
    panX = Math.max(-limit, Math.min(limit, nextX));
    panY = Math.max(-limit, Math.min(limit, nextY));
  }

  function handleStageWheel(event: WheelEvent) {
    if (zoom <= 1) return;
    event.preventDefault();
    clampPan(panX - event.deltaX * 0.8, panY - event.deltaY * 0.8, zoom);
  }

  function handlePanPointerDown(event: PointerEvent) {
    if (zoom <= 1 || (event.button !== 1 && !event.shiftKey)) return;
    event.preventDefault();
    event.stopPropagation();
    panning = true;
    panStartX = event.clientX;
    panStartY = event.clientY;
    panOriginX = panX;
    panOriginY = panY;
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
  }

  function handlePanPointerMove(event: PointerEvent) {
    if (!panning) return;
    clampPan(
      panOriginX + (event.clientX - panStartX),
      panOriginY + (event.clientY - panStartY),
      zoom
    );
  }

  function handlePanPointerUp(event: PointerEvent) {
    if (!panning) return;
    panning = false;
    if ((event.currentTarget as HTMLElement).hasPointerCapture(event.pointerId)) {
      (event.currentTarget as HTMLElement).releasePointerCapture(event.pointerId);
    }
  }

  function syncVideosNow() {
    if (!beforeVideoEl || !afterVideoEl) return;
    const drift = Math.abs(beforeVideoEl.currentTime - afterVideoEl.currentTime);
    if (drift > 0.04) {
      beforeVideoEl.currentTime = afterVideoEl.currentTime;
    }
  }

  async function toggleDualPlay() {
    if (!beforeVideoEl || !afterVideoEl) return;
    if (afterVideoEl.paused) {
      beforeVideoEl.currentTime = afterVideoEl.currentTime;
      try {
        await Promise.all([afterVideoEl.play(), beforeVideoEl.play()]);
      } catch {
        // Ignore autoplay interruption
      }
    } else {
      afterVideoEl.pause();
      beforeVideoEl.pause();
      syncVideosNow();
    }
  }

  function handleDualSeek(nextTime: number) {
    currentTime = nextTime;
    if (afterVideoEl) afterVideoEl.currentTime = nextTime;
    if (beforeVideoEl) beforeVideoEl.currentTime = nextTime;
  }

  function toggleMute() {
    if (!afterVideoEl) return;
    afterVideoEl.muted = !afterVideoEl.muted;
    isMuted = afterVideoEl.muted;
  }

  function toggleLoop() {
    loopEnabled = !loopEnabled;
    if (afterVideoEl) afterVideoEl.loop = loopEnabled;
    if (beforeVideoEl) beforeVideoEl.loop = loopEnabled;
  }

  function handleGlobalPlaybackToggle() {
    if (appState.route === 'result' && job?.media_type === 'video') {
      void toggleDualPlay();
    }
  }

  // Tight rAF sync loop while dual videos are playing
  $effect(() => {
    if (!isPlaying || job?.media_type !== 'video') return;
    let rafId = 0;
    const tickSync = () => {
      if (afterVideoEl) {
        currentTime = afterVideoEl.currentTime;
      }
      syncVideosNow();
      rafId = requestAnimationFrame(tickSync);
    };
    rafId = requestAnimationFrame(tickSync);
    return () => cancelAnimationFrame(rafId);
  });

  $effect(() => {
    window.addEventListener('fovea-toggle-playback', handleGlobalPlaybackToggle);
    return () => window.removeEventListener('fovea-toggle-playback', handleGlobalPlaybackToggle);
  });

  // Reset zoom/playback when result job changes
  $effect(() => {
    const _id = job?.id;
    if (_id) {
      resetView();
      isPlaying = false;
      currentTime = 0;
      duration = job?.src_duration_secs ?? 0;
    }
  });

  async function handleRevealInExplorer() {
    if (!job) return;
    try {
      await revealInExplorer(job.output_path);
    } catch (err) {
      toast.error(
        t('result.explorerErrorTitle'),
        err instanceof Error ? err.message : String(err)
      );
    }
  }

  async function handleSaveAs() {
    if (!job) return;
    savingCopy = true;
    try {
      const ext = getFileExtension(job.output_path);
      const dst = await pickSaveFilePath(getFileName(job.output_path), ext);
      if (!dst) return;
      await saveAsCopy(job.output_path, dst);
      toast.success(t('result.saveAsSuccessTitle'), getFileName(dst));
    } catch (err) {
      toast.error(
        t('result.saveAsErrorTitle'),
        err instanceof Error ? err.message : String(err)
      );
    } finally {
      savingCopy = false;
    }
  }
</script>

{#if !job}
  <div class="result-empty">
    <p class="empty-title">{t('result.noResult')}</p>
    <p class="empty-desc">{t('result.noResultDesc')}</p>
    <Button variant="primary" size="md" onclick={() => appState.navigate('history')}>
      {#snippet icon()}
        <History size={16} strokeWidth={1.75} />
      {/snippet}
      {t('result.goToHistory')}
    </Button>
  </div>
{:else}
  <div class="result-page">
    <!-- Top Header & Loupe Controls -->
    <header class="result-header">
      <div class="title-group">
        <h1 class="result-title">{getFileName(job.output_path)}</h1>
        <Badge variant="secondary" size="sm">
          {t('result.resolutionChange', {
            from: sourceShortLabel,
            to: job.target_preset.toUpperCase()
          })}
        </Badge>
        {#if job.output_blake3}
          <Badge variant="tertiary" size="sm">
            <ShieldCheck size={12} strokeWidth={2} />
            {t('result.blake3Verified')}
          </Badge>
        {/if}
      </div>

      <div class="zoom-controls">
        {#if zoom > 1}
          <Button variant="ghost" size="sm" onclick={resetView}>
            {#snippet icon()}
              <RotateCcw size={13} strokeWidth={1.75} />
            {/snippet}
            {t('result.resetZoom')}
          </Button>
        {/if}
        <SegmentedControl
          options={zoomOptions}
          value={zoomStr}
          onchange={handleZoomChange}
          size="sm"
          ariaLabel={t('result.zoomLabel')}
        />
      </div>
    </header>

    <!-- Main Interactive Before/After Stage -->
    <div
      class="compare-stage {panning ? 'is-panning' : ''}"
      role="region"
      aria-label={t('result.title')}
      onwheel={handleStageWheel}
      onpointerdown={handlePanPointerDown}
      onpointermove={handlePanPointerMove}
      onpointerup={handlePanPointerUp}
      onpointercancel={handlePanPointerUp}
    >
      <div class="compare-inner">
        <CompareSlider
          bind:position={appState.comparePosition}
          beforeLabel={t('result.beforeLabel', { width: job.src_width, height: job.src_height })}
          afterLabel={t('result.afterLabel', { width: job.target_width, height: job.target_height })}
          aspectRatio={compareAspectRatio}
        >
          {#snippet before()}
            <div class="zoom-layer" style={mediaTransformStyle}>
              {#if job.media_type === 'video' && beforeUrl}
                <!-- svelte-ignore a11y_media_has_caption -->
                <video
                  bind:this={beforeVideoEl}
                  class="stage-media"
                  src={beforeUrl}
                  muted
                  loop={loopEnabled}
                  playsinline
                  preload="auto"
                ></video>
              {:else if beforeUrl}
                <img class="stage-media" src={beforeUrl} alt={t('upscale.before')} draggable="false" />
              {/if}
            </div>
          {/snippet}

          {#snippet after()}
            <div class="zoom-layer" style={mediaTransformStyle}>
              {#if job.media_type === 'video' && afterUrl}
                <!-- svelte-ignore a11y_media_has_caption -->
                <video
                  bind:this={afterVideoEl}
                  class="stage-media"
                  src={afterUrl}
                  muted={isMuted}
                  loop={loopEnabled}
                  playsinline
                  preload="auto"
                  onplay={() => {
                    isPlaying = true;
                    if (beforeVideoEl && beforeVideoEl.paused) {
                      beforeVideoEl.currentTime = afterVideoEl?.currentTime ?? 0;
                      void beforeVideoEl.play();
                    }
                  }}
                  onpause={() => {
                    isPlaying = false;
                    beforeVideoEl?.pause();
                    syncVideosNow();
                  }}
                  onloadedmetadata={() => {
                    if (afterVideoEl && Number.isFinite(afterVideoEl.duration)) {
                      duration = afterVideoEl.duration;
                    }
                  }}
                ></video>
              {:else if afterUrl}
                <img class="stage-media" src={afterUrl} alt={t('upscale.after')} draggable="false" />
              {/if}
            </div>
          {/snippet}
        </CompareSlider>
      </div>

      {#if job.media_type === 'video'}
        <div class="dual-player-bar">
          <button
            type="button"
            class="ctrl-btn"
            aria-label={isPlaying ? t('studio.videoPause') : t('studio.videoPlay')}
            onclick={() => void toggleDualPlay()}
          >
            {#if isPlaying}
              <Pause size={15} strokeWidth={1.75} />
            {:else}
              <Play size={15} strokeWidth={1.75} />
            {/if}
          </button>

          <span class="timecode tabular-nums">{formatShortTimecode(currentTime)}</span>

          <div class="scrub-wrap">
            <Slider
              value={currentTime}
              min={0}
              max={Math.max(0.1, duration || job.src_duration_secs || 1)}
              step={0.04}
              onchange={handleDualSeek}
            />
          </div>

          <span class="timecode tabular-nums">
            {formatShortTimecode(duration || job.src_duration_secs)}
          </span>

          <button
            type="button"
            class="ctrl-btn {loopEnabled ? 'is-active' : ''}"
            aria-label={t('result.loop')}
            title={t('result.loop')}
            onclick={toggleLoop}
          >
            <Repeat size={14} strokeWidth={1.75} />
          </button>

          <button
            type="button"
            class="ctrl-btn"
            aria-label={isMuted ? t('studio.videoUnmute') : t('studio.videoMute')}
            onclick={toggleMute}
          >
            {#if isMuted}
              <VolumeX size={15} strokeWidth={1.75} />
            {:else}
              <Volume2 size={15} strokeWidth={1.75} />
            {/if}
          </button>

          <Badge variant="tertiary" size="sm">{t('result.syncStatus')}</Badge>
        </div>
      {/if}
    </div>

    <!-- Metadata & Action Footer -->
    <footer class="result-footer">
      <div class="meta-strip tabular-nums">
        <div class="meta-cell">
          <span class="meta-label">{t('result.elapsedLabel')}</span>
          <span class="meta-value">{formatDuration(job.elapsed_secs)}</span>
        </div>

        {#if avgFps !== null}
          <div class="meta-cell">
            <span class="meta-label">{t('result.avgFpsLabel')}</span>
            <span class="meta-value">
              {t('status.speed', {
                fps: formatNumber(avgFps, { maximumFractionDigits: 1 })
              })}
            </span>
          </div>
        {/if}

        {#if job.output_file_size}
          <div class="meta-cell">
            <span class="meta-label">{t('result.sizeLabel')}</span>
            <span class="meta-value">{formatBytes(job.output_file_size)}</span>
          </div>
        {/if}

        <div class="meta-cell">
          <span class="meta-label">{t('result.deviceLabel')}</span>
          <span class="meta-value">{job.gpu_name || 'GPU'}</span>
        </div>
      </div>

      <div class="action-strip">
        <Button variant="secondary" size="md" onclick={() => void handleRevealInExplorer()}>
          {#snippet icon()}
            <FolderOpen size={15} strokeWidth={1.75} />
          {/snippet}
          {t('result.showInExplorer')}
        </Button>

        <Button
          variant="secondary"
          size="md"
          loading={savingCopy}
          onclick={() => void handleSaveAs()}
        >
          {#snippet icon()}
            <Download size={15} strokeWidth={1.75} />
          {/snippet}
          {t('result.saveAs')}
        </Button>

        <Button variant="primary" size="md" onclick={() => appState.navigate('home')}>
          {#snippet icon()}
            <Plus size={15} strokeWidth={1.75} />
          {/snippet}
          {t('result.upscaleAnother')}
        </Button>
      </div>
    </footer>
  </div>
{/if}

<style>
  .result-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    gap: var(--space-2);
    padding: var(--space-8);
  }

  .empty-title {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }

  .empty-desc {
    margin: 0 0 var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .result-page {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--space-4) var(--space-6);
    gap: var(--space-4);
    overflow: hidden;
  }

  .result-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .title-group {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    min-width: 0;
  }

  .result-title {
    margin: 0;
    font-size: var(--text-lg);
    font-weight: 600;
    letter-spacing: -0.02em;
    color: var(--text-primary);
    max-width: 420px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .zoom-controls {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .compare-stage {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-2xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
    overflow: hidden;
  }

  .compare-inner {
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    overflow: hidden;
  }

  .compare-inner :global(.fovea-compare) {
    max-height: 100%;
    max-width: 100%;
    width: auto;
    height: auto;
    min-width: min(100%, 520px);
  }

  .zoom-layer {
    width: 100%;
    height: 100%;
    transform-origin: center center;
    will-change: transform;
    transition: transform 90ms var(--ease-out);
  }

  .stage-media {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    background-color: #090a0d;
  }

  .dual-player-bar {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 8px 12px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
    flex-shrink: 0;
  }

  .ctrl-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .ctrl-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .ctrl-btn.is-active {
    background-color: var(--accent-soft);
    color: var(--accent-text);
  }

  .timecode {
    font-size: var(--text-xs);
    font-weight: 550;
    color: var(--text-secondary);
    min-width: 42px;
    text-align: center;
  }

  .scrub-wrap {
    flex: 1;
    min-width: 0;
  }

  .result-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
    flex-shrink: 0;
  }

  .meta-strip {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-5);
  }

  .meta-cell {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .meta-label {
    font-size: 11px;
    color: var(--text-tertiary);
  }

  .meta-value {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .action-strip {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
