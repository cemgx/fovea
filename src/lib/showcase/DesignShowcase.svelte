<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    Cpu,
    Film,
    Play,
    Pause,
    RotateCcw,
    SlidersHorizontal,
    FolderOpen,
    Layers,
    Bell,
    CheckCircle2
  } from 'lucide-svelte';

  import {
    theme,
    setThemeMode,
    extractOrigin,
    type ThemeMode
  } from '$lib/theme';
  import {
    i18n,
    setLocale,
    t,
    formatDuration,
    formatBytes,
    formatNumber,
    type Locale
  } from '$lib/i18n';
  import {
    Badge,
    Button,
    Card,
    CompareSlider,
    Dropzone,
    Modal,
    PalettePicker,
    PopoverMenu,
    ProgressBar,
    SegmentedControl,
    SettingRow,
    Slider,
    Toast,
    toast,
    type SegmentOption,
    type PopoverOption
  } from '$lib/components';
  import DemoArtwork from './DemoArtwork.svelte';

  type ResolutionKey = '720p' | '1080p' | '1440p' | '4k';
  type ModelKey = 'realesrgan-x4plus' | 'realesr-animevideov3' | 'realcugan';
  type EncoderKey = 'hevc_nvenc' | 'h264_nvenc' | 'av1';

  let resolution = $state<ResolutionKey>('4k');
  let selectedModel = $state<ModelKey>('realesrgan-x4plus');
  let selectedEncoder = $state<EncoderKey>('hevc_nvenc');
  let modelMenuOpen = $state(false);
  let encoderMenuOpen = $state(false);

  let sharpness = $state(68);
  let qualityCq = $state(18);
  let comparePos = $state(50);

  let loadedFile = $state<{ name: string; size: number } | null>(null);
  let modalOpen = $state(false);
  let loadingBtn = $state(false);

  const TOTAL_FRAMES = 300;
  let progress = $state(62);
  let indeterminate = $state(false);
  let simulating = $state(false);
  let simTimer: ReturnType<typeof setInterval> | null = null;

  const currentFrames = $derived(Math.round((progress / 100) * TOTAL_FRAMES));
  const simFps = $derived(selectedModel === 'realesr-animevideov3' ? 24.6 : 12.4);
  const etaSeconds = $derived(
    progress >= 100 ? 0 : Math.max(0, Math.round(((100 - progress) / 100) * 260))
  );

  const estimatedBytes = $derived.by(() => {
    const base =
      resolution === '4k'
        ? 418 * 1024 * 1024
        : resolution === '1440p'
          ? 242 * 1024 * 1024
          : resolution === '1080p'
            ? 148 * 1024 * 1024
            : 84 * 1024 * 1024;
    const cqFactor = 1 + (22 - qualityCq) * 0.04;
    return Math.round(base * Math.max(0.6, cqFactor));
  });

  const themeOptions = $derived<SegmentOption<ThemeMode>[]>([
    { value: 'system', label: t('theme.system') },
    { value: 'light', label: t('theme.light') },
    { value: 'dark', label: t('theme.dark') }
  ]);

  const localeOptions = $derived<SegmentOption<Locale>[]>([
    { value: 'tr', label: t('language.tr') },
    { value: 'en', label: t('language.en') }
  ]);

  const resolutionOptions = $derived<SegmentOption<ResolutionKey>[]>([
    { value: '720p', label: t('resolutions.720p') },
    { value: '1080p', label: t('resolutions.1080p') },
    { value: '1440p', label: t('resolutions.1440p') },
    { value: '4k', label: t('resolutions.4k'), badge: '4×' }
  ]);

  const modelOptions = $derived<PopoverOption<ModelKey>[]>([
    {
      value: 'realesrgan-x4plus',
      label: t('upscale.modelRealEsrgan'),
      description: t('upscale.modelRealEsrganDesc'),
      badge: '4×'
    },
    {
      value: 'realesr-animevideov3',
      label: t('upscale.modelAnimeV3'),
      description: t('upscale.modelAnimeV3Desc'),
      badge: '2×–4×'
    },
    {
      value: 'realcugan',
      label: t('upscale.modelRealCugan'),
      description: t('upscale.modelRealCuganDesc')
    }
  ]);

  const encoderOptions = $derived<PopoverOption<EncoderKey>[]>([
    {
      value: 'hevc_nvenc',
      label: t('upscale.encoderHevcNvenc'),
      description: t('upscale.encoderHevcNvencDesc'),
      badge: 'GPU'
    },
    {
      value: 'h264_nvenc',
      label: t('upscale.encoderH264Nvenc'),
      description: t('upscale.encoderH264NvencDesc'),
      badge: 'GPU'
    },
    {
      value: 'av1',
      label: t('upscale.encoderAv1'),
      description: t('upscale.encoderAv1Desc')
    }
  ]);

  const activeModelLabel = $derived(
    modelOptions.find((m) => m.value === selectedModel)?.label ?? ''
  );

  const activeEncoderLabel = $derived(
    encoderOptions.find((e) => e.value === selectedEncoder)?.label ?? ''
  );

  const activeResolutionLabel = $derived(
    resolutionOptions.find((r) => r.value === resolution)?.label ?? '4K'
  );

  function stopSimulation() {
    if (simTimer) {
      clearInterval(simTimer);
      simTimer = null;
    }
    simulating = false;
  }

  function toggleSimulation() {
    if (simulating) {
      stopSimulation();
      return;
    }

    indeterminate = false;
    if (progress >= 100) {
      progress = 0;
    }

    simulating = true;
    simTimer = setInterval(() => {
      progress = Math.min(100, progress + 2);
      if (progress >= 100) {
        stopSimulation();
        toast.success(
          t('showcase.toastSuccessTitle'),
          t('showcase.toastSuccessBody', {
            size: formatBytes(estimatedBytes),
            duration: formatDuration(260)
          })
        );
      }
    }, 120);
  }

  function resetSimulation() {
    stopSimulation();
    indeterminate = false;
    progress = 0;
  }

  function handleDroppedFiles(files: File[]) {
    const file = files[0];
    if (!file) return;
    loadedFile = { name: file.name, size: file.size };
    toast.info(
      t('showcase.droppedToastTitle'),
      t('showcase.droppedToastBody', {
        name: file.name,
        size: formatBytes(file.size)
      })
    );
  }

  function loadSampleClip() {
    const name = t('showcase.sampleFilename');
    const size = 48.6 * 1024 * 1024;
    loadedFile = { name, size };
    toast.info(
      t('showcase.droppedToastTitle'),
      t('showcase.droppedToastBody', { name, size: formatBytes(size) })
    );
  }

  function triggerLoadingDemo() {
    if (loadingBtn) return;
    loadingBtn = true;
    setTimeout(() => {
      loadingBtn = false;
      toast.success(
        t('showcase.toastSuccessTitle'),
        t('showcase.toastSuccessBody', {
          size: formatBytes(estimatedBytes),
          duration: formatDuration(142)
        })
      );
    }, 1400);
  }

  onDestroy(() => {
    stopSimulation();
  });
</script>

<main
  class="showcase-shell"
  data-i18n-root
  data-i18n-switching={i18n.switching ? 'true' : 'false'}
>
  <div class="showcase-container">
    <!-- Plain, functional top control bar -->
    <section class="header-bar">
      <h1 class="header-title">{t('app.name')}</h1>

      <div class="header-controls">
        <div class="control-group">
          <span class="control-label">{t('theme.appearance')}</span>
          <SegmentedControl
            size="sm"
            options={themeOptions}
            value={theme.mode}
            ariaLabel={t('theme.appearance')}
            onchange={(nextMode, event) => setThemeMode(nextMode, extractOrigin(event))}
          />
        </div>

        <div class="control-group">
          <span class="control-label">{t('language.label')}</span>
          <SegmentedControl
            size="sm"
            options={localeOptions}
            value={i18n.locale}
            ariaLabel={t('language.label')}
            onchange={(nextLang) => setLocale(nextLang)}
          />
        </div>
      </div>
    </section>

    <!-- 5 Color Palettes Picker -->
    <section class="section-block">
      <div class="section-head">
        <h2 class="section-title">{t('theme.palette')}</h2>
      </div>
      <PalettePicker />
    </section>

    <!-- Main 2-Column Workspace Layout -->
    <section class="studio-grid">
      <!-- Left Settings Column -->
      <Card variant="glass" padding="lg" class="controls-card">
        <div class="card-section-head">
          <div class="section-icon" aria-hidden="true">
            <SlidersHorizontal size={16} strokeWidth={1.75} />
          </div>
          <div class="section-title-row">
            <h2 class="section-title">{t('showcase.sectionControls')}</h2>
            <Badge variant="secondary" size="sm">{activeResolutionLabel}</Badge>
          </div>
        </div>

        <div class="stack-lg">
          <div class="field-block">
            <span class="field-label">{t('resolutions.label')}</span>
            <SegmentedControl
              fullWidth
              options={resolutionOptions}
              bind:value={resolution}
              ariaLabel={t('resolutions.label')}
            />
          </div>

          <div class="field-block">
            <PopoverMenu
              options={modelOptions}
              bind:value={selectedModel}
              bind:open={modelMenuOpen}
            >
              {#snippet trigger({ open, toggle })}
                <SettingRow
                  label={t('upscale.model')}
                  value={activeModelLabel}
                  expanded={open}
                  onclick={toggle}
                >
                  {#snippet icon()}
                    <Cpu size={15} strokeWidth={1.75} />
                  {/snippet}
                </SettingRow>
              {/snippet}
            </PopoverMenu>

            <PopoverMenu
              options={encoderOptions}
              bind:value={selectedEncoder}
              bind:open={encoderMenuOpen}
            >
              {#snippet trigger({ open, toggle })}
                <SettingRow
                  label={t('upscale.encoder')}
                  value={activeEncoderLabel}
                  badge="NVENC"
                  badgeVariant="secondary"
                  expanded={open}
                  onclick={toggle}
                >
                  {#snippet icon()}
                    <Film size={15} strokeWidth={1.75} />
                  {/snippet}
                </SettingRow>
              {/snippet}
            </PopoverMenu>
          </div>

          <div class="sliders-box">
            <Slider
              id="slider-sharpness"
              label={t('upscale.sharpness')}
              bind:value={sharpness}
              min={0}
              max={100}
              unit="%"
            />
            <Slider
              id="slider-cq"
              label={t('upscale.quality')}
              bind:value={qualityCq}
              min={14}
              max={28}
              formatValue={(v) => `CQ ${v}`}
            />
          </div>

          <div class="studio-cta-row">
            <Button
              variant="primary"
              size="lg"
              fullWidth
              onclick={toggleSimulation}
            >
              {#snippet icon()}
                {#if simulating}
                  <Pause size={16} strokeWidth={1.75} />
                {:else}
                  <Play size={16} strokeWidth={1.75} />
                {/if}
              {/snippet}
              {simulating ? t('actions.pause') : t('upscale.startUpscale')}
            </Button>

            <Button variant="secondary" size="lg" onclick={() => (modalOpen = true)}>
              {t('actions.exportPreset')}
            </Button>
          </div>
        </div>
      </Card>

      <!-- Right Preview & Dropzone Column -->
      <div class="preview-column">
        <Dropzone
          title={t('upscale.dropTitle')}
          subtitle={t('upscale.dropSubtitle')}
          activeTitle={t('upscale.dropActive')}
          onfiles={handleDroppedFiles}
        >
          {#snippet preview()}
            <div class="compare-wrapper">
              <CompareSlider
                bind:position={comparePos}
                beforeLabel={t('upscale.beforeTag')}
                afterLabel={t('upscale.afterTag')}
                ariaLabel={t('upscale.compareHint')}
              >
                {#snippet before()}
                  <DemoArtwork variant="before" />
                {/snippet}
                {#snippet after()}
                  <DemoArtwork variant="after" />
                {/snippet}
              </CompareSlider>
              <div class="compare-caption">
                <span>{t('upscale.compareHint')}</span>
                <span class="tabular-nums">{Math.round(comparePos)}%</span>
              </div>
            </div>
          {/snippet}

          {#snippet actions()}
            <Button variant="secondary" size="sm" onclick={loadSampleClip}>
              {#snippet icon()}
                <FolderOpen size={14} strokeWidth={1.75} />
              {/snippet}
              {t('showcase.sampleDropBtn')}
            </Button>
            {#if loadedFile}
              <Badge variant="tertiary" dot>
                {t('upscale.selectedFile', { name: loadedFile.name })}
              </Badge>
            {/if}
          {/snippet}
        </Dropzone>
      </div>
    </section>

    <!-- Progress Section -->
    <Card variant="default" padding="lg">
      <div class="progress-top-row">
        <div class="card-section-head">
          <div class="section-icon" aria-hidden="true">
            <Layers size={16} strokeWidth={1.75} />
          </div>
          <div class="section-title-row">
            <h2 class="section-title">{t('showcase.sectionProgress')}</h2>
            <Badge variant={progress >= 100 ? 'tertiary' : 'secondary'} dot size="sm">
              {progress >= 100 ? t('status.completed') : t('status.processing')}
            </Badge>
          </div>
        </div>

        <div class="progress-actions">
          <Button variant="secondary" size="sm" onclick={toggleSimulation}>
            {#snippet icon()}
              {#if simulating}
                <Pause size={14} strokeWidth={1.75} />
              {:else}
                <Play size={14} strokeWidth={1.75} />
              {/if}
            {/snippet}
            {simulating ? t('actions.pause') : t('showcase.simulateRun')}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onclick={() => {
              stopSimulation();
              indeterminate = !indeterminate;
            }}
          >
            {t('showcase.toggleIndeterminate')}
          </Button>
          <Button variant="ghost" size="sm" onclick={resetSimulation}>
            {#snippet icon()}
              <RotateCcw size={14} strokeWidth={1.75} />
            {/snippet}
            {t('actions.reset')}
          </Button>
        </div>
      </div>

      <div class="progress-body">
        <ProgressBar
          value={progress}
          {indeterminate}
          label={indeterminate
            ? t('status.indeterminate')
            : progress >= 100
              ? t('status.completed')
              : `${activeModelLabel} · ${activeResolutionLabel}`}
          tone={progress >= 100 ? 'tertiary' : 'processing'}
        >
          {#snippet metrics()}
            <div class="metric-cluster">
              <span>
                {t('status.frames', {
                  current: formatNumber(currentFrames),
                  total: formatNumber(TOTAL_FRAMES)
                })}
              </span>
              <span class="dot-sep" aria-hidden="true">·</span>
              <span>
                {t('status.speed', {
                  fps: formatNumber(simFps, { minimumFractionDigits: 1, maximumFractionDigits: 1 })
                })}
              </span>
            </div>

            <div class="metric-cluster">
              <span>
                {t('status.eta')}: <strong>{formatDuration(etaSeconds)}</strong>
              </span>
              <span class="dot-sep" aria-hidden="true">·</span>
              <span>
                {t('status.outputSize')}: <strong>{formatBytes(estimatedBytes)}</strong>
              </span>
            </div>
          {/snippet}
        </ProgressBar>
      </div>
    </Card>

    <!-- Controls & Status Section -->
    <Card variant="default" padding="lg">
      <div class="card-section-head">
        <div class="section-icon" aria-hidden="true">
          <Bell size={16} strokeWidth={1.75} />
        </div>
        <h2 class="section-title">{t('showcase.sectionComponents')}</h2>
      </div>

      <div class="primitives-grid">
        <div class="primitive-group">
          <h3 class="primitive-label">{t('showcase.buttonsLabel')}</h3>
          <div class="wrap-row">
            <Button variant="primary" size="md">{t('actions.apply')}</Button>
            <Button variant="secondary" size="md">{t('actions.save')}</Button>
            <Button variant="ghost" size="md">{t('actions.cancel')}</Button>
            <Button variant="danger" size="md">{t('actions.delete')}</Button>
            <Button
              variant="primary"
              size="md"
              loading={loadingBtn}
              onclick={triggerLoadingDemo}
            >
              {t('showcase.loadingDemo')}
            </Button>
          </div>
          <div class="wrap-row">
            <Button variant="secondary" size="sm">SM</Button>
            <Button variant="secondary" size="md">MD</Button>
            <Button variant="secondary" size="lg">LG</Button>
          </div>
        </div>

        <div class="primitive-group">
          <h3 class="primitive-label">{t('showcase.badgesLabel')}</h3>
          <div class="wrap-row">
            <Badge variant="accent" dot>{t('status.processing')}</Badge>
            <Badge variant="secondary">4K · HEVC</Badge>
            <Badge variant="tertiary" dot>{t('status.ready')}</Badge>
            <Badge variant="success" dot>{t('status.completed')}</Badge>
            <Badge variant="warn" dot>{t('status.warning')}</Badge>
            <Badge variant="error" dot>{t('status.failed')}</Badge>
            <Badge variant="neutral">{t('status.queued')}</Badge>
          </div>
        </div>

        <div class="primitive-group">
          <h3 class="primitive-label">{t('showcase.dialogsLabel')}</h3>
          <div class="wrap-row">
            <Button
              variant="secondary"
              size="sm"
              onclick={() =>
                toast.success(
                  t('showcase.toastSuccessTitle'),
                  t('showcase.toastSuccessBody', {
                    size: formatBytes(estimatedBytes),
                    duration: formatDuration(260)
                  })
                )}
            >
              {t('showcase.triggerSuccess')}
            </Button>

            <Button
              variant="secondary"
              size="sm"
              onclick={() =>
                toast.info(t('showcase.toastInfoTitle'), t('showcase.toastInfoBody'))}
            >
              {t('showcase.triggerInfo')}
            </Button>

            <Button
              variant="secondary"
              size="sm"
              onclick={() =>
                toast.warn(t('showcase.toastWarnTitle'), t('showcase.toastWarnBody'))}
            >
              {t('showcase.triggerWarn')}
            </Button>

            <Button
              variant="danger"
              size="sm"
              onclick={() =>
                toast.error(t('showcase.toastErrorTitle'), t('showcase.toastErrorBody'))}
            >
              {t('showcase.triggerError')}
            </Button>

            <Button variant="primary" size="sm" onclick={() => (modalOpen = true)}>
              {t('actions.exportPreset')}
            </Button>
          </div>
        </div>
      </div>
    </Card>
  </div>
</main>

<!-- Preset Summary Modal -->
<Modal
  bind:open={modalOpen}
  title={t('showcase.modalTitle')}
  description={t('showcase.modalDescription')}
>
  <dl class="summary-list">
    <div class="summary-row">
      <dt>{t('showcase.modalSummaryResolution')}</dt>
      <dd class="tabular-nums">{activeResolutionLabel}</dd>
    </div>
    <div class="summary-row">
      <dt>{t('showcase.modalSummaryModel')}</dt>
      <dd>{activeModelLabel}</dd>
    </div>
    <div class="summary-row">
      <dt>{t('showcase.modalSummaryEncoder')}</dt>
      <dd>{activeEncoderLabel} · CQ {qualityCq}</dd>
    </div>
    <div class="summary-row">
      <dt>{t('showcase.modalSummarySharpness')}</dt>
      <dd class="tabular-nums">{sharpness}%</dd>
    </div>
    <div class="summary-row">
      <dt>{t('showcase.modalSummaryEstSize')}</dt>
      <dd class="tabular-nums">{formatBytes(estimatedBytes)}</dd>
    </div>
  </dl>

  {#snippet footer()}
    <Button variant="ghost" onclick={() => (modalOpen = false)}>
      {t('actions.cancel')}
    </Button>
    <Button
      variant="primary"
      onclick={() => {
        modalOpen = false;
        toast.success(
          t('showcase.modalConfirm'),
          `${activeModelLabel} · ${activeResolutionLabel}`
        );
      }}
    >
      {#snippet icon()}
        <CheckCircle2 size={15} strokeWidth={1.75} />
      {/snippet}
      {t('showcase.modalConfirm')}
    </Button>
  {/snippet}
</Modal>

<Toast />

<style>
  .showcase-shell {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-6) var(--space-6) var(--space-12);
  }

  .showcase-container {
    max-width: 1180px;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
  }

  .header-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: space-between;
    gap: var(--space-4);
    padding-bottom: var(--space-4);
    border-bottom: 1px solid var(--border-hairline);
  }

  .header-title {
    margin: 0;
    font-family: var(--font-brand);
    font-size: var(--text-xl);
    font-weight: 650;
    letter-spacing: -0.02em;
    line-height: 1.2;
    color: var(--text-primary);
  }

  .header-controls {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--space-4);
  }

  .control-group {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .control-label {
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.02em;
    text-transform: uppercase;
    color: var(--text-tertiary);
  }

  .section-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .card-section-head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-bottom: var(--space-5);
  }

  .section-title-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .section-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-md);
    background-color: var(--accent-secondary-soft);
    border: 1px solid var(--accent-secondary-border);
    color: var(--accent-secondary-text);
    flex-shrink: 0;
  }

  .section-title {
    margin: 0;
    font-size: var(--text-md);
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .studio-grid {
    display: grid;
    grid-template-columns: minmax(320px, 410px) minmax(0, 1fr);
    gap: var(--space-5);
    align-items: start;
  }

  @media (max-width: 920px) {
    .studio-grid {
      grid-template-columns: 1fr;
    }
  }

  :global(.controls-card) {
    overflow: visible;
  }

  .stack-lg {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .field-block {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .field-label {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: -0.005em;
  }

  .sliders-box {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background-color: var(--bg-input);
    border: 1px solid var(--border-hairline);
  }

  .studio-cta-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding-top: var(--space-1);
  }

  .preview-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .compare-wrapper {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .compare-caption {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0 4px;
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  .progress-top-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
  }

  .progress-top-row .card-section-head {
    margin-bottom: 0;
  }

  .progress-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .progress-body {
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background-color: var(--bg-input);
    border: 1px solid var(--border-hairline);
  }

  .metric-cluster {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .metric-cluster strong {
    font-weight: 600;
    color: var(--text-primary);
  }

  .dot-sep {
    color: var(--text-tertiary);
  }

  .primitives-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(280px, 1fr));
    gap: var(--space-5);
  }

  .primitive-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-lg);
    background-color: var(--bg-input);
    border: 1px solid var(--border-hairline);
  }

  .primitive-label {
    margin: 0;
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: 0.01em;
    text-transform: uppercase;
  }

  .wrap-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .summary-list {
    margin: 0;
    display: flex;
    flex-direction: column;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-hairline);
    overflow: hidden;
  }

  .summary-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 11px 14px;
    border-bottom: 1px solid var(--border-hairline);
    font-size: var(--text-sm);
  }

  .summary-row:last-child {
    border-bottom: none;
  }

  .summary-row dt {
    color: var(--text-secondary);
  }

  .summary-row dd {
    margin: 0;
    font-weight: 600;
    color: var(--text-primary);
  }
</style>
