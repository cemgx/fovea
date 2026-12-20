<script lang="ts">
  import {
    Activity,
    AlertTriangle,
    ArrowDown,
    ArrowUp,
    Check,
    CheckCircle2,
    Clock,
    Copy,
    Film,
    Image as ImageIcon,
    Pause,
    Play,
    Plus,
    RotateCcw,
    Square,
    Trash2,
    X
  } from 'lucide-svelte';
  import { Badge, Button, Card, Modal, ProgressBar, toast } from '$lib/components';
  import { getFileName, toAssetUrl, type JobRecord, type PipelineStage } from '$lib/api/fovea';
  import { appState } from '$lib/state/app.svelte';
  import { formatDuration, formatNumber, i18n, t } from '$lib/i18n';

  const THROTTLE_DISMISS_KEY = 'fovea.dismissThrottleWarning';

  let cancelModalJobId = $state<string | null>(null);
  let displayProgress = $state<number>(0);
  let throttleDismissed = $state<boolean>(
    typeof localStorage !== 'undefined' && localStorage.getItem(THROTTLE_DISMISS_KEY) === '1'
  );

  const activeJob = $derived(appState.activeJob);
  const hasActiveJob = $derived(activeJob?.status === 'running');
  const failedJobs = $derived(
    appState.historyItems.filter((item) => item.status === 'failed')
  );
  const activeProgress = $derived(
    activeJob ? (appState.progressByJob[activeJob.id] ?? null) : null
  );
  const queuedJobs = $derived(appState.queuedJobs);
  const telemetry = $derived(appState.latestTelemetry);
  const telemetryHistory = $derived(appState.telemetryHistory);

  function dismissThrottleBanner() {
    throttleDismissed = true;
    try {
      localStorage.setItem(THROTTLE_DISMISS_KEY, '1');
    } catch {
      // Ignore storage errors
    }
  }

  async function copyJobError(job: JobRecord) {
    const text = job.error_message || t('status.failed');
    try {
      await navigator.clipboard.writeText(text);
      toast.success(t('processing.copyError'), t('processing.errorCopied'));
    } catch (err) {
      toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
    }
  }

  const targetProgress = $derived.by(() => {
    if (!activeJob) return 0;
    if (activeProgress) return activeProgress.progress_pct;
    return activeJob.progress;
  });

  // Smooth 60fps progress interpolation between 10 Hz IPC ticks
  $effect(() => {
    const target = targetProgress;
    let rafId = 0;

    const step = () => {
      const diff = target - displayProgress;
      if (Math.abs(diff) < 0.08 || target === 0 || target < displayProgress - 5) {
        displayProgress = target;
        return;
      }
      displayProgress = displayProgress + diff * 0.22;
      rafId = requestAnimationFrame(step);
    };

    rafId = requestAnimationFrame(step);
    return () => cancelAnimationFrame(rafId);
  });

  const activeStage = $derived<PipelineStage | string>(
    activeProgress?.stage ?? activeJob?.stage ?? 'queued'
  );

  const isPaused = $derived(activeJob?.status === 'paused' || activeStage === 'paused');
  const isCooling = $derived(activeStage === 'cooling');
  const isPauseAfterSegmentPending = $derived(
    Boolean(activeJob && appState.pauseAfterSegmentPending[activeJob.id])
  );

  const activeThumbUrl = $derived(toAssetUrl(activeJob?.thumbnail_path));

  const stageIndex = $derived.by(() => {
    if (activeStage === 'completed') return 3;
    if (activeStage === 'finalize') return 2;
    if (activeStage === 'upscale' || activeStage === 'cooling' || activeStage === 'paused') return 1;
    return 0;
  });

  const isIndeterminate = $derived(
    !isPaused && (activeStage === 'queued' || activeStage === 'probe' || activeStage === 'stage') && targetProgress < 3
  );

  function formatClockTime(isoUtc: string | null | undefined): string | null {
    if (!isoUtc) return null;
    const d = new Date(isoUtc);
    if (Number.isNaN(d.getTime())) return null;
    const tag = i18n.locale === 'tr' ? 'tr-TR' : 'en-US';
    return new Intl.DateTimeFormat(tag, {
      hour: '2-digit',
      minute: '2-digit',
      hour12: false
    }).format(d);
  }

  function shortResolutionLabel(w: number, h: number): string {
    const short = Math.min(w, h);
    if (short >= 2160) return '4K';
    return `${short}p`;
  }

  // Mini SVG sparkline points (60 samples, 160x30 viewBox)
  const sparklineData = $derived.by(() => {
    const samples = telemetryHistory;
    if (samples.length < 2) return null;
    const width = 160;
    const height = 28;
    const padY = 3;
    const usableH = height - padY * 2;
    const stepX = width / Math.max(1, samples.length - 1);

    const computePts = samples
      .map((s, idx) => {
        const x = idx * stepX;
        const val = Math.min(100, Math.max(0, s.isGpu ? s.computePct : s.cpuPct));
        const y = height - padY - (val / 100) * usableH;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(' ');

    const areaPts = `0,${height} ${computePts} ${width},${height}`;

    const encodePts = samples
      .map((s, idx) => {
        const x = idx * stepX;
        const val = Math.min(100, Math.max(0, s.encodePct));
        const y = height - padY - (val / 100) * usableH;
        return `${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(' ');

    return { computePts, areaPts, encodePts };
  });

  const vramText = $derived.by(() => {
    if (!telemetry || telemetry.vramTotalMb <= 0) return null;
    const usedGb = formatNumber(telemetry.vramUsedMb / 1024, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1
    });
    const totalGb = formatNumber(telemetry.vramTotalMb / 1024, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1
    });
    return t('processing.vramLabel', { used: usedGb, total: totalGb });
  });

  function confirmCancel() {
    if (!cancelModalJobId) return;
    const id = cancelModalJobId;
    cancelModalJobId = null;
    void appState.cancelJobById(id);
  }

  function statusBadgeVariant(job: JobRecord): 'accent' | 'warn' | 'neutral' {
    if (job.status === 'running') return 'accent';
    if (job.status === 'paused') return 'warn';
    return 'neutral';
  }
</script>

<div class="processing-page">
  <header class="page-header">
    <h1 class="page-title">{t('processing.title')}</h1>
    <div class="header-actions">
      {#if appState.resultJob && !activeJob}
        <Button
          variant="secondary"
          size="sm"
          onclick={() => appState.navigate('result')}
        >
          {#snippet icon()}
            <CheckCircle2 size={14} strokeWidth={1.75} />
          {/snippet}
          {t('processing.viewResult')}
        </Button>
      {/if}
      <Button
        variant="secondary"
        size="sm"
        onclick={() => void appState.browseAndOpenMedia(true, true)}
      >
        {#snippet icon()}
          <Plus size={14} strokeWidth={1.75} />
        {/snippet}
        {t('processing.addMore')}
      </Button>
    </div>
  </header>

  <!-- Hardware Telemetry Bar + Sparkline + Warnings -->
  <section class="telemetry-section" aria-label={t('processing.hardwareTitle')}>
    <div class="telemetry-bar">
      <div class="telemetry-metrics tabular-nums">
        <span class="telemetry-icon" aria-hidden="true">
          <Activity size={15} strokeWidth={1.75} />
        </span>

        {#if telemetry}
          <Badge variant={telemetry.isGpu ? 'secondary' : 'warn'} size="sm">
            {telemetry.isGpu ? t('processing.gpuLabel') : t('processing.cpuLabel')}
          </Badge>
          <span class="telemetry-device" title={telemetry.deviceName}>
            {telemetry.deviceName}
          </span>

          <span class="metric-sep" aria-hidden="true">·</span>
          <span class="metric-item">
            <span class="metric-k">{t('processing.computeLabel')}</span>
            <span class="metric-v">{Math.round(telemetry.computePct)}%</span>
          </span>

          {#if telemetry.isGpu}
            <span class="metric-sep" aria-hidden="true">·</span>
            <span class="metric-item">
              <span class="metric-k">{t('processing.nvencLabel')}</span>
              <span class="metric-v">{Math.round(telemetry.encodePct)}%</span>
            </span>
          {/if}

          <span class="metric-sep" aria-hidden="true">·</span>
          <span class="metric-item">
            <span class="metric-k">{t('processing.cpuLabel')}</span>
            <span class="metric-v">{Math.round(telemetry.cpuPct)}%</span>
          </span>

          {#if telemetry.tempC !== null}
            <span class="metric-sep" aria-hidden="true">·</span>
            <span class="metric-v">{t('processing.tempLabel', { temp: Math.round(telemetry.tempC) })}</span>
          {/if}

          {#if vramText}
            <span class="metric-sep" aria-hidden="true">·</span>
            <span class="metric-v">{vramText}</span>
          {/if}
        {:else}
          <span class="telemetry-idle">{t('processing.telemetryUnavailable')}</span>
        {/if}
      </div>

      <!-- Mini 60-sample GPU Sparkline -->
      {#if sparklineData}
        <div class="sparkline-box" aria-hidden="true">
          <svg viewBox="0 0 160 28" preserveAspectRatio="none">
            <polygon points={sparklineData.areaPts} class="spark-area" />
            <polyline points={sparklineData.encodePts} class="spark-encode" />
            <polyline points={sparklineData.computePts} class="spark-compute" />
          </svg>
        </div>
      {/if}
    </div>

    {#if telemetry?.cpuFallbackWarning}
      <div class="hw-banner" role="alert">
        <AlertTriangle size={16} strokeWidth={1.75} />
        <span>{t('processing.cpuFallbackBanner')}</span>
      </div>
    {/if}

    {#if hasActiveJob && telemetry?.isThrottled && !throttleDismissed}
      <div class="hw-banner" role="alert">
        <AlertTriangle size={16} strokeWidth={1.75} />
        <span class="hw-banner-text">
          {t('processing.throttleBanner', {
            mhz: telemetry.clockMhz ?? 0
          })}
          {#if telemetry.throttleReason}
            · {telemetry.throttleReason}
          {/if}
        </span>
        <button
          type="button"
          class="hw-banner-dismiss"
          aria-label={t('processing.dismissWarning')}
          title={t('processing.dismissWarning')}
          onclick={dismissThrottleBanner}
        >
          <X size={14} strokeWidth={2} />
        </button>
      </div>
    {/if}
  </section>

  <!-- Active Job Card -->
  {#if activeJob}
    <Card variant="default" padding="md">
      <div class="active-job">
        <div class="active-header">
          <div class="active-media">
            <div class="active-thumb">
              {#if activeThumbUrl}
                <img src={activeThumbUrl} alt={getFileName(activeJob.input_path)} />
              {:else if activeJob.media_type === 'video'}
                <Film size={22} strokeWidth={1.75} />
              {:else}
                <ImageIcon size={22} strokeWidth={1.75} />
              {/if}
            </div>

            <div class="active-meta">
              <div class="active-title-row">
                <h2 class="active-name">{getFileName(activeJob.input_path)}</h2>
                <Badge variant="secondary" size="sm">
                  {shortResolutionLabel(activeJob.src_width, activeJob.src_height)} → {activeJob.target_preset.toUpperCase()}
                </Badge>
                <Badge variant="neutral" size="sm">{activeJob.model}</Badge>
                {#if isPaused}
                  <Badge variant="warn" size="sm" dot>{t('processing.pausedNotice')}</Badge>
                {:else if isCooling}
                  <Badge variant="warn" size="sm" dot>{t('processing.stageCooling')}</Badge>
                {/if}
              </div>

              <!-- 3-Stage Pipeline Stepper -->
              <div class="stage-stepper" aria-label={t('processing.activeJob')}>
                {#each [
                  t('processing.stageAnalyzing'),
                  t('processing.stageUpscaling'),
                  t('processing.stageFinalizing')
                ] as label, idx (idx)}
                  {@const done = stageIndex > idx}
                  {@const current = stageIndex === idx}
                  <span class="stage-pill {done ? 'is-done' : ''} {current ? 'is-current' : ''}">
                    {#if done}
                      <Check size={12} strokeWidth={2.25} />
                    {:else}
                      <span class="stage-dot"></span>
                    {/if}
                    {label}
                  </span>
                {/each}
              </div>
            </div>
          </div>

          <div class="active-controls">
            {#if isPaused}
              <Button
                variant="primary"
                size="sm"
                onclick={() => void appState.resumeJobById(activeJob.id)}
              >
                {#snippet icon()}
                  <Play size={14} strokeWidth={1.75} />
                {/snippet}
                {t('processing.resume')}
              </Button>
            {:else}
              <Button
                variant="secondary"
                size="sm"
                onclick={() => void appState.pauseActiveJob(activeJob.id, 'instant')}
              >
                {#snippet icon()}
                  <Pause size={14} strokeWidth={1.75} />
                {/snippet}
                {t('processing.pauseNow')}
              </Button>

              {#if activeJob.media_type === 'video' && activeJob.total_segments > 1}
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={isPauseAfterSegmentPending}
                  title={t('processing.pauseAfterSegmentHint')}
                  onclick={() => void appState.pauseActiveJob(activeJob.id, 'after_segment')}
                >
                  {#snippet icon()}
                    <Clock size={14} strokeWidth={1.75} />
                  {/snippet}
                  {isPauseAfterSegmentPending
                    ? t('processing.pauseAfterSegmentPending')
                    : t('processing.pauseAfterSegment')}
                </Button>
              {/if}
            {/if}

            <Button
              variant="danger"
              size="sm"
              onclick={() => (cancelModalJobId = activeJob.id)}
            >
              {#snippet icon()}
                <Square size={13} strokeWidth={1.75} />
              {/snippet}
              {t('processing.cancel')}
            </Button>
          </div>
        </div>

        <!-- Smooth GPU Progress Bar + Live Tabular Stats -->
        <ProgressBar
          value={displayProgress}
          indeterminate={isIndeterminate}
          tone={isPaused || isCooling ? 'warn' : 'processing'}
          size="md"
          label={isPaused
            ? t('processing.pausedNotice')
            : isCooling
              ? (activeProgress?.message || t('processing.stageCooling'))
              : stageIndex === 0
                ? t('processing.stageAnalyzing')
                : stageIndex === 2
                  ? t('processing.stageFinalizing')
                  : t('processing.stageUpscaling')}
        >
          {#snippet metrics()}
            <div class="live-stats-row tabular-nums">
              <div class="stats-group">
                {#if activeProgress?.eta_state === 'estimated' && activeProgress.eta_secs !== null}
                  <span class="stat-strong">
                    {t('processing.etaLeft', { eta: formatDuration(activeProgress.eta_secs) })}
                  </span>
                  {@const finishClock = formatClockTime(activeProgress.estimated_finish_utc)}
                  {#if finishClock}
                    <span class="metric-sep">·</span>
                    <span>{t('processing.finishesAt', { time: finishClock })}</span>
                  {/if}
                {:else if isPaused}
                  <span>{t('processing.pausedNotice')}</span>
                {:else}
                  <span>{t('processing.etaCalculating')}</span>
                {/if}

                {#if activeProgress?.fps && activeProgress.fps > 0}
                  <span class="metric-sep">·</span>
                  <span>
                    {t('status.speed', {
                      fps: formatNumber(activeProgress.fps, {
                        minimumFractionDigits: 1,
                        maximumFractionDigits: 1
                      })
                    })}
                  </span>
                {/if}
              </div>

              <div class="stats-group">
                {#if activeJob.media_type === 'video'}
                  <span>
                    {t('processing.frameCounter', {
                      current: formatNumber(activeProgress?.current_frame ?? 0),
                      total: formatNumber(activeProgress?.total_frames || activeJob.src_frames)
                    })}
                  </span>
                  {#if (activeProgress?.total_segments || activeJob.total_segments) > 1}
                    <span class="metric-sep">·</span>
                    <span>
                      {t('processing.segmentCounter', {
                        current: Math.min(
                          activeProgress?.total_segments || activeJob.total_segments,
                          (activeProgress?.current_segment ?? activeJob.completed_segments) + 1
                        ),
                        total: activeProgress?.total_segments || activeJob.total_segments
                      })}
                    </span>
                  {/if}
                {/if}
              </div>
            </div>
          {/snippet}
        </ProgressBar>
      </div>
    </Card>
  {:else}
    <Card variant="default" padding="lg">
      <div class="empty-queue-hero">
        <p class="empty-title">{t('processing.noActiveJob')}</p>
        <p class="empty-desc">{t('processing.noActiveJobDesc')}</p>
        <Button variant="primary" size="md" onclick={() => appState.navigate('home')}>
          {t('processing.newUpscale')}
        </Button>
      </div>
    </Card>
  {/if}

  <!-- Persistent Failed Jobs Error Cards -->
  {#if failedJobs.length > 0}
    <section class="failed-section" aria-label={t('processing.failedJobs')}>
      <div class="section-header">
        <div class="section-title-group">
          <h2 class="section-title">{t('processing.failedJobs')}</h2>
          <Badge variant="error" size="sm">{failedJobs.length}</Badge>
        </div>
      </div>

      <div class="failed-list">
        {#each failedJobs as job (job.id)}
          <div class="failed-card" role="alert">
            <div class="failed-top">
              <div class="failed-info">
                <div class="failed-title-row">
                  <AlertTriangle size={15} strokeWidth={2} />
                  <span class="failed-name">{getFileName(job.input_path)}</span>
                  <Badge variant="secondary" size="sm">
                    {shortResolutionLabel(job.src_width, job.src_height)} → {job.target_preset.toUpperCase()}
                  </Badge>
                  <Badge variant="neutral" size="sm">{job.model}</Badge>
                  {#if job.completed_segments > 0}
                    <Badge variant="tertiary" size="sm">
                      {t('processing.segmentsPreserved', {
                        completed: job.completed_segments,
                        total: Math.max(1, job.total_segments)
                      })}
                    </Badge>
                  {/if}
                </div>
              </div>

              <div class="failed-actions">
                <Button variant="secondary" size="sm" onclick={() => void copyJobError(job)}>
                  {#snippet icon()}
                    <Copy size={13} strokeWidth={1.75} />
                  {/snippet}
                  {t('processing.copyError')}
                </Button>
                <Button variant="primary" size="sm" onclick={() => void appState.resumeJobById(job.id)}>
                  {#snippet icon()}
                    <RotateCcw size={13} strokeWidth={1.75} />
                  {/snippet}
                  {t('processing.retryJob')}
                </Button>
                <button
                  type="button"
                  class="icon-btn danger"
                  aria-label={t('processing.remove')}
                  title={t('processing.remove')}
                  onclick={() => void appState.deleteHistoryRecord(job.id, false)}
                >
                  <Trash2 size={14} strokeWidth={1.75} />
                </button>
              </div>
            </div>

            <pre class="failed-message">{job.error_message || t('status.failed')}</pre>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  <!-- Batch Queue List -->
  <section class="queue-section">
    <div class="section-header">
      <div class="section-title-group">
        <h2 class="section-title">{t('processing.batchQueue')}</h2>
        <Badge variant="neutral" size="sm">
          {t('processing.queueCount', { count: queuedJobs.length })}
        </Badge>
      </div>
    </div>

    {#if queuedJobs.length === 0}
      <div class="queue-empty-box">
        <span>{t('processing.queueEmpty')}</span>
      </div>
    {:else}
      <div class="queue-list">
        {#each queuedJobs as job, idx (job.id)}
          {@const thumb = toAssetUrl(job.thumbnail_path)}
          <div class="queue-row">
            <div class="queue-thumb">
              {#if thumb}
                <img src={thumb} alt={getFileName(job.input_path)} />
              {:else if job.media_type === 'video'}
                <Film size={16} strokeWidth={1.75} />
              {:else}
                <ImageIcon size={16} strokeWidth={1.75} />
              {/if}
            </div>

            <div class="queue-info">
              <span class="queue-name">{getFileName(job.input_path)}</span>
              <span class="queue-sub tabular-nums">
                {shortResolutionLabel(job.src_width, job.src_height)} → {job.target_preset.toUpperCase()} · {job.model}
              </span>
            </div>

            <Badge variant={statusBadgeVariant(job)} size="sm">
              {job.status === 'paused' ? t('status.paused') : t('status.queued')}
            </Badge>

            <div class="queue-row-actions">
              {#if job.status === 'paused'}
                <button
                  type="button"
                  class="icon-btn"
                  aria-label={t('processing.resume')}
                  title={t('processing.resume')}
                  onclick={() => void appState.resumeJobById(job.id)}
                >
                  <Play size={14} strokeWidth={1.75} />
                </button>
              {/if}
              <button
                type="button"
                class="icon-btn"
                disabled={idx === 0}
                aria-label={t('processing.moveUp')}
                title={t('processing.moveUp')}
                onclick={() => void appState.moveQueuedJob(job.id, -1)}
              >
                <ArrowUp size={14} strokeWidth={1.75} />
              </button>
              <button
                type="button"
                class="icon-btn"
                disabled={idx === queuedJobs.length - 1}
                aria-label={t('processing.moveDown')}
                title={t('processing.moveDown')}
                onclick={() => void appState.moveQueuedJob(job.id, 1)}
              >
                <ArrowDown size={14} strokeWidth={1.75} />
              </button>
              <button
                type="button"
                class="icon-btn danger"
                aria-label={t('processing.remove')}
                title={t('processing.remove')}
                onclick={() => void appState.removeQueuedJob(job.id)}
              >
                <Trash2 size={14} strokeWidth={1.75} />
              </button>
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </section>
</div>

<!-- Cancel Confirmation Modal -->
<Modal
  open={cancelModalJobId !== null}
  title={t('processing.cancelConfirmTitle')}
  description={t('processing.cancelConfirmDesc')}
  size="sm"
  onclose={() => (cancelModalJobId = null)}
>
  {#snippet footer()}
    <Button variant="secondary" size="sm" onclick={() => (cancelModalJobId = null)}>
      {t('processing.keepRunning')}
    </Button>
    <Button variant="danger" size="sm" onclick={confirmCancel}>
      {#snippet icon()}
        <X size={14} strokeWidth={1.75} />
      {/snippet}
      {t('processing.confirmCancel')}
    </Button>
  {/snippet}
</Modal>

<style>
  .processing-page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-6) var(--space-8);
    max-width: 1080px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .page-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }

  .page-title {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 600;
    letter-spacing: -0.025em;
    color: var(--text-primary);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  /* Telemetry Monitor Bar */
  .telemetry-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .telemetry-bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 10px 14px;
    border-radius: var(--radius-xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
    flex-wrap: wrap;
  }

  .telemetry-metrics {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    font-size: var(--text-xs);
    color: var(--text-secondary);
    min-width: 0;
  }

  .telemetry-icon {
    display: inline-flex;
    color: var(--accent-tertiary-text);
  }

  .telemetry-device {
    font-weight: 600;
    color: var(--text-primary);
    max-width: 240px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .metric-sep {
    color: var(--text-tertiary);
  }

  .metric-item {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .metric-k {
    color: var(--text-tertiary);
  }

  .metric-v {
    font-weight: 600;
    color: var(--text-primary);
  }

  .telemetry-idle {
    color: var(--text-tertiary);
  }

  .sparkline-box {
    width: 160px;
    height: 28px;
    flex-shrink: 0;
    border-radius: var(--radius-sm);
    background-color: var(--bg-input);
    overflow: hidden;
  }

  .sparkline-box svg {
    display: block;
    width: 100%;
    height: 100%;
  }

  .spark-area {
    fill: var(--progress-fill);
    fill-opacity: 0.14;
  }

  .spark-compute {
    fill: none;
    stroke: var(--progress-fill);
    stroke-width: 1.75;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .spark-encode {
    fill: none;
    stroke: var(--accent-secondary);
    stroke-width: 1.25;
    stroke-dasharray: 2 2;
    opacity: 0.75;
  }

  .hw-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-radius: var(--radius-lg);
    background-color: var(--warn-soft);
    color: var(--warn-text);
    font-size: var(--text-sm);
    font-weight: 550;
  }

  .hw-banner-text {
    flex: 1;
    min-width: 0;
  }

  .hw-banner-dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    opacity: 0.75;
    flex-shrink: 0;
    transition:
      opacity var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .hw-banner-dismiss:hover {
    opacity: 1;
    background-color: rgba(0, 0, 0, 0.08);
  }

  /* Persistent Failed Jobs Section */
  .failed-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    flex-shrink: 0;
  }

  .failed-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .failed-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-xl);
    background-color: var(--bg-card);
    border: 1px solid var(--accent-quaternary);
  }

  .failed-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .failed-info {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }

  .failed-title-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    color: var(--accent-quaternary-text);
  }

  .failed-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .failed-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .failed-message {
    margin: 0;
    padding: 10px 12px;
    border-radius: var(--radius-md);
    background-color: var(--accent-quaternary-soft);
    color: var(--accent-quaternary-text);
    font-family: var(--font-mono);
    font-size: 12px;
    line-height: 1.45;
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
    -webkit-user-select: text;
  }

  /* Active Job Card */
  .active-job {
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .active-header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .active-media {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    min-width: 0;
    flex: 1;
  }

  .active-thumb {
    width: 72px;
    height: 54px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
    flex-shrink: 0;
  }

  .active-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .active-meta {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .active-title-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .active-name {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .stage-stepper {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .stage-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: var(--radius-pill);
    font-size: 11.5px;
    font-weight: 550;
    color: var(--text-tertiary);
    background-color: var(--bg-input);
  }

  .stage-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-pill);
    background-color: currentColor;
    opacity: 0.5;
  }

  .stage-pill.is-current {
    background-color: var(--accent-soft);
    color: var(--accent-text);
  }

  .stage-pill.is-current .stage-dot {
    opacity: 1;
  }

  .stage-pill.is-done {
    background-color: var(--accent-tertiary-soft);
    color: var(--accent-tertiary-text);
  }

  .active-controls {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .live-stats-row {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-4);
  }

  .stats-group {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 7px;
  }

  .stat-strong {
    font-weight: 600;
    color: var(--text-primary);
  }

  .empty-queue-hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
    gap: var(--space-2);
    padding: var(--space-6) var(--space-4);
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

  /* Batch Queue */
  .queue-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .section-title-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .section-title {
    margin: 0;
    font-size: var(--text-base);
    font-weight: 600;
    color: var(--text-primary);
  }

  .queue-empty-box {
    padding: var(--space-5);
    border-radius: var(--radius-xl);
    border: 1px dashed var(--border-strong);
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-tertiary);
  }

  .queue-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .queue-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 10px 14px;
    border-radius: var(--radius-xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
  }

  .queue-thumb {
    width: 44px;
    height: 34px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-elevated);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
    flex-shrink: 0;
  }

  .queue-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .queue-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .queue-name {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .queue-sub {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .queue-row-actions {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    height: 28px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    transition:
      background-color var(--dur-fast) var(--ease-out),
      color var(--dur-fast) var(--ease-out);
  }

  .icon-btn:hover:not(:disabled) {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .icon-btn.danger:hover:not(:disabled) {
    background-color: var(--accent-quaternary-soft);
    color: var(--accent-quaternary-text);
  }

  .icon-btn:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }
</style>
