<script lang="ts">
  import {
    AlertTriangle,
    ChevronDown,
    Columns3,
    Cpu,
    Eye,
    Film,
    Folder,
    FolderOpen,
    Image as ImageIcon,
    Loader2,
    Pause,
    Play,
    RotateCcw,
    SlidersHorizontal,
    Sparkles,
    Thermometer,
    Volume2,
    VolumeX,
    X,
    Zap
  } from 'lucide-svelte';
  import {
    Badge,
    Button,
    CompareSlider,
    ModelCompareModal,
    PopoverMenu,
    SegmentedControl,
    SettingRow,
    Slider,
    type PopoverOption,
    type SegmentOption
  } from '$lib/components';
  import {
    formatShortTimecode,
    pickFolder,
    toAssetUrl,
    type TargetPreset
  } from '$lib/api/fovea';
  import {
    appState,
    type ContentType,
    type DenoiseLevel
  } from '$lib/state/app.svelte';
  import { formatBytes, formatDuration, formatNumber, t } from '$lib/i18n';

  let advancedOpen = $state(false);
  let modelMenuOpen = $state(false);
  let codecMenuOpen = $state(false);

  // Video playback controls
  let videoEl = $state<HTMLVideoElement | null>(null);
  let isPlaying = $state(false);
  let isMuted = $state(false);
  let currentTime = $state(0);
  let duration = $state(0);

  const probe = $derived(appState.studioProbe);
  const plan = $derived(appState.studioPlan);
  const diskInfo = $derived(appState.studioDiskInfo);
  const preview = $derived(appState.studioPreview);

  const thumbUrl = $derived(toAssetUrl(probe?.thumbnail_path));
  const mediaUrl = $derived(toAssetUrl(probe?.path));
  const previewBeforeUrl = $derived(toAssetUrl(preview?.beforePath));
  const previewAfterUrl = $derived(toAssetUrl(preview?.afterPath));

  const targetSegmentOptions = $derived<SegmentOption<TargetPreset>[]>(
    appState.studioTargetOptions.map((opt) => ({
      value: opt.preset,
      label:
        opt.preset === '4k'
          ? t('resolutions.4k')
          : opt.preset === '1440p'
            ? t('resolutions.1440p')
            : opt.preset === '1080p'
              ? t('resolutions.1080p')
              : t('resolutions.720p'),
      disabled: !opt.enabled
    }))
  );

  const contentOptions = $derived<SegmentOption<ContentType>[]>([
    { value: 'real', label: t('studio.contentReal') },
    { value: 'anime', label: t('studio.contentAnime') },
    { value: 'old', label: t('studio.contentOld') }
  ]);

  const saveModeOptions = $derived<SegmentOption<'beside_source' | 'custom_dir'>[]>([
    { value: 'beside_source', label: t('studio.besideSource') },
    { value: 'custom_dir', label: t('studio.customFolder') }
  ]);

  const denoiseOptions = $derived<SegmentOption<DenoiseLevel>[]>([
    { value: 'off', label: t('studio.denoiseOff') },
    { value: 'light', label: t('studio.denoiseLight') },
    { value: 'medium', label: t('studio.denoiseMedium') },
    { value: 'strong', label: t('studio.denoiseStrong') }
  ]);

  const segmentLengthOptions = $derived<SegmentOption<'8' | '15' | '30'>[]>([
    { value: '8', label: t('studio.segmentSecs', { secs: 8 }) },
    { value: '15', label: t('studio.segmentSecs', { secs: 15 }) },
    { value: '30', label: t('studio.segmentSecs', { secs: 30 }) }
  ]);

  const availableModels = $derived.by(() => {
    const isVideo = probe?.media_type === 'video';
    const list = isVideo
      ? (appState.engineStatus?.video_models ?? [])
      : (appState.engineStatus?.photo_models ?? []);
    if (list.length > 0) return list;
    return isVideo
      ? [
          {
            id: 'realesr-animevideov3',
            label: 'Real-ESRGAN Fast Video (v3)',
            processor: 'realesrgan',
            supported_scales: [2, 3, 4],
            media_type: 'video'
          },
          {
            id: 'realesrgan-plus',
            label: 'Real-ESRGAN Plus (4x)',
            processor: 'realesrgan',
            supported_scales: [4],
            media_type: 'video'
          },
          {
            id: 'realcugan-se',
            label: 'Real-CUGAN SE',
            processor: 'realcugan',
            supported_scales: [2, 3, 4],
            media_type: 'video'
          }
        ]
      : [
          {
            id: 'realesrgan-x4plus',
            label: 'Real-ESRGAN x4 Plus',
            processor: 'upscayl-bin',
            supported_scales: [2, 3, 4],
            media_type: 'image'
          },
          {
            id: 'realesrgan-x4plus-anime',
            label: 'Real-ESRGAN x4 Plus Anime',
            processor: 'upscayl-bin',
            supported_scales: [2, 3, 4],
            media_type: 'image'
          }
        ];
  });

  const modelPopoverOptions = $derived<PopoverOption<string>[]>(
    availableModels.map((m) => {
      const minScale = Math.min(...m.supported_scales);
      const maxScale = Math.max(...m.supported_scales);
      const scaleBadge = minScale === maxScale ? `${maxScale}×` : `${minScale}–${maxScale}×`;
      return {
        value: m.id,
        label: m.label,
        description: m.processor,
        badge: scaleBadge
      };
    })
  );

  const selectedModelLabel = $derived(
    availableModels.find((m) => m.id === appState.studioModel)?.label ?? appState.studioModel
  );

  const preferredEncoder = $derived(appState.engineStatus?.preferred_encoder ?? 'hevc_nvenc');

  const codecPopoverOptions = $derived.by<PopoverOption<string>[]>(() => {
    const encoders = appState.engineStatus?.available_encoders ?? [
      'hevc_nvenc',
      'h264_nvenc',
      'libx265',
      'libx264'
    ];
    return [
      {
        value: 'auto',
        label: t('studio.codecAuto', { encoder: preferredEncoder.toUpperCase() }),
        badge: 'AUTO'
      },
      ...encoders.map((enc) => ({
        value: enc,
        label: enc.toUpperCase(),
        badge:
          enc.includes('nvenc') ||
          enc.includes('videotoolbox') ||
          enc.includes('amf') ||
          enc.includes('qsv')
            ? 'HW'
            : 'CPU'
      }))
    ];
  });

  const selectedCodecLabel = $derived(
    appState.studioCodec === 'auto'
      ? t('studio.codecAuto', { encoder: preferredEncoder.toUpperCase() })
      : appState.studioCodec.toUpperCase()
  );

  const sourceMetaLine = $derived.by(() => {
    if (!probe) return '';
    if (probe.media_type === 'image') {
      return t('studio.sourceMetaPhoto', {
        width: probe.display_width,
        height: probe.display_height,
        codec: probe.codec.toUpperCase(),
        size: formatBytes(probe.file_size)
      });
    }
    const fps = formatNumber(probe.avg_frame_rate || 30, { maximumFractionDigits: 2 });
    return t('studio.sourceMetaVideo', {
      width: probe.display_width,
      height: probe.display_height,
      fps,
      duration: formatShortTimecode(probe.duration_secs),
      codec: probe.codec.toUpperCase()
    });
  });

  const scaleWarningVisible = $derived(Boolean(plan && plan.scale_ratio > 4.0001));
  const diskInsufficient = $derived(Boolean(diskInfo && !diskInfo.is_sufficient));
  const diskLowWarning = $derived(Boolean(diskInfo && (diskInfo.warning || !diskInfo.is_sufficient)));

  const ctaLabel = $derived.by(() => {
    const eta = appState.studioEstimatedEtaSecs;
    if (eta && appState.studioHasEnabledTarget) {
      return t('studio.upscaleWithEta', { eta: formatDuration(eta) });
    }
    return t('studio.upscaleAction');
  });

  const previewAspectRatio = $derived.by(() => {
    if (!probe) return '16 / 9';
    return `${Math.max(1, probe.display_width)} / ${Math.max(1, probe.display_height)}`;
  });

  async function handleSaveModeChange(mode: 'beside_source' | 'custom_dir') {
    if (mode === 'beside_source') {
      await appState.setStudioOutputMode({ mode: 'beside_source' });
    } else {
      const existing =
        appState.studioOutputMode.mode === 'custom_dir'
          ? appState.studioOutputMode.path
          : appState.settings.output_mode.mode === 'custom_dir'
            ? appState.settings.output_mode.path
            : '';
      if (existing) {
        await appState.setStudioOutputMode({ mode: 'custom_dir', path: existing });
      } else {
        const chosen = await pickFolder();
        if (chosen) {
          await appState.setStudioOutputMode({ mode: 'custom_dir', path: chosen });
        } else {
          await appState.setStudioOutputMode({ mode: 'beside_source' });
        }
      }
    }
  }

  async function handlePickCustomFolder() {
    const cur =
      appState.studioOutputMode.mode === 'custom_dir' ? appState.studioOutputMode.path : undefined;
    const chosen = await pickFolder(cur);
    if (chosen) {
      await appState.setStudioOutputMode({ mode: 'custom_dir', path: chosen });
    }
  }

  function togglePlayback() {
    if (!videoEl) return;
    if (videoEl.paused) {
      void videoEl.play();
    } else {
      videoEl.pause();
    }
  }

  function toggleMute() {
    if (!videoEl) return;
    videoEl.muted = !videoEl.muted;
    isMuted = videoEl.muted;
  }

  function handleSeek(nextTime: number) {
    if (!videoEl) return;
    videoEl.currentTime = nextTime;
    currentTime = nextTime;
  }

  function handleGlobalPlaybackToggle() {
    if (appState.route === 'studio' && probe?.media_type === 'video' && !preview) {
      togglePlayback();
    }
  }

  $effect(() => {
    window.addEventListener('fovea-toggle-playback', handleGlobalPlaybackToggle);
    return () => window.removeEventListener('fovea-toggle-playback', handleGlobalPlaybackToggle);
  });

  $effect(() => {
    // Reset video timeline when source file changes
    const _path = probe?.path;
    if (_path) {
      isPlaying = false;
      currentTime = 0;
      duration = probe?.duration_secs ?? 0;
    }
  });
</script>

{#if !probe}
  <div class="studio-empty">
    <p class="empty-copy">{t('studio.noMediaSelected')}</p>
    <Button variant="primary" size="md" onclick={() => void appState.browseAndOpenMedia(false)}>
      {#snippet icon()}
        <FolderOpen size={16} strokeWidth={1.75} />
      {/snippet}
      {t('studio.openMedia')}
    </Button>
  </div>
{:else}
  <div class="studio-layout">
    <!-- Left 340px Control Rail (Higgsfield layout) -->
    <aside class="studio-rail">
      <div class="rail-scroll">
        <!-- Source Media Card -->
        <div class="source-card">
          <div class="source-thumb">
            {#if thumbUrl}
              <img src={thumbUrl} alt={probe.file_name} />
            {:else if probe.media_type === 'video'}
              <Film size={20} strokeWidth={1.75} />
            {:else}
              <ImageIcon size={20} strokeWidth={1.75} />
            {/if}
          </div>

          <div class="source-info">
            <div class="source-top">
              <span class="source-name" title={probe.file_name}>{probe.file_name}</span>
              <button
                type="button"
                class="change-btn"
                disabled={appState.studioProbing}
                onclick={() => void appState.browseAndOpenMedia(false)}
              >
                {appState.studioProbing ? t('home.loadingMedia') : t('studio.changeFile')}
              </button>
            </div>
            <p class="source-meta tabular-nums">{sourceMetaLine}</p>
            <div class="source-badges">
              <Badge variant="secondary" size="sm">
                {probe.media_type === 'video' ? t('studio.videoTag') : t('studio.photoTag')}
              </Badge>
              {#if probe.is_vfr}
                <Badge variant="warn" size="sm">{t('studio.vfrBadge')}</Badge>
              {/if}
              {#if probe.audio_streams > 0}
                <Badge variant="neutral" size="sm">
                  {t('studio.audioCount', { count: probe.audio_streams })}
                </Badge>
              {/if}
              {#if probe.subtitle_streams > 0}
                <Badge variant="neutral" size="sm">
                  {t('studio.subtitleCount', { count: probe.subtitle_streams })}
                </Badge>
              {/if}
            </div>
          </div>
        </div>

        <!-- Target Resolution -->
        <div class="control-block">
          <div class="block-header">
            <span class="block-label">{t('resolutions.label')}</span>
            {#if plan}
              <span class="block-meta tabular-nums">
                {t('studio.outputTarget', {
                  width: plan.target_display_width,
                  height: plan.target_display_height,
                  scale: formatNumber(plan.scale_ratio, { maximumFractionDigits: 1 })
                })}
              </span>
            {/if}
          </div>

          <SegmentedControl
            options={targetSegmentOptions}
            value={appState.studioTargetPreset}
            onchange={(val) => void appState.selectStudioTarget(val)}
            fullWidth
            ariaLabel={t('resolutions.label')}
          />
        </div>

        <!-- Content Type -->
        <div class="control-block">
          <span class="block-label">{t('studio.contentType')}</span>
          <SegmentedControl
            options={contentOptions}
            value={appState.studioContentType}
            onchange={(val) => void appState.selectStudioContentType(val)}
            fullWidth
            size="sm"
            ariaLabel={t('studio.contentType')}
          />
        </div>

        <!-- Model Popover -->
        <div class="control-block">
          <PopoverMenu
            options={modelPopoverOptions}
            value={appState.studioModel}
            bind:open={modelMenuOpen}
            onselect={(val) => void appState.selectStudioModel(val)}
          >
            {#snippet trigger({ open, toggle })}
              <SettingRow
                label={t('studio.modelLabel')}
                value={selectedModelLabel}
                expanded={open}
                onclick={toggle}
              >
                {#snippet icon()}
                  <Cpu size={15} strokeWidth={1.75} />
                {/snippet}
              </SettingRow>
            {/snippet}
          </PopoverMenu>
        </div>

        <!-- Save Location -->
        <div class="control-block">
          <span class="block-label">{t('studio.saveLocation')}</span>
          <SegmentedControl
            options={saveModeOptions}
            value={appState.studioOutputMode.mode}
            onchange={(val) => void handleSaveModeChange(val)}
            fullWidth
            size="sm"
            ariaLabel={t('studio.saveLocation')}
          />
          {#if appState.studioOutputMode.mode === 'custom_dir'}
            <button type="button" class="folder-picker-row" onclick={() => void handlePickCustomFolder()}>
              <Folder size={14} strokeWidth={1.75} />
              <span class="folder-path" title={appState.studioOutputMode.path}>
                {appState.studioOutputMode.path || t('studio.chooseFolder')}
              </span>
            </button>
          {/if}
        </div>

        <!-- Collapsible Advanced Section -->
        <div class="advanced-section">
          <button
            type="button"
            class="advanced-toggle"
            aria-expanded={advancedOpen}
            onclick={() => (advancedOpen = !advancedOpen)}
          >
            <span class="advanced-title">
              <SlidersHorizontal size={14} strokeWidth={1.75} />
              {t('studio.advanced')}
            </span>
            <span class="advanced-chevron {advancedOpen ? 'is-open' : ''}">
              <ChevronDown size={15} strokeWidth={1.75} />
            </span>
          </button>

          {#if advancedOpen}
            <div class="advanced-body">
              <div class="control-block">
                <span class="block-label">{t('studio.denoise')}</span>
                <SegmentedControl
                  options={denoiseOptions}
                  value={appState.studioDenoise}
                  onchange={(val) => (appState.studioDenoise = val)}
                  fullWidth
                  size="sm"
                  ariaLabel={t('studio.denoise')}
                />
              </div>

              {#if probe.media_type === 'video'}
                <div class="control-block">
                  <PopoverMenu
                    options={codecPopoverOptions}
                    value={appState.studioCodec}
                    bind:open={codecMenuOpen}
                    onselect={(val) => (appState.studioCodec = val)}
                  >
                    {#snippet trigger({ open, toggle })}
                      <SettingRow
                        label={t('studio.codec')}
                        value={selectedCodecLabel}
                        expanded={open}
                        onclick={toggle}
                      />
                    {/snippet}
                  </PopoverMenu>
                </div>

                <div class="control-block">
                  <Slider
                    id="studio-cq-slider"
                    label={t('studio.qualityCq')}
                    bind:value={appState.studioQualityCq}
                    min={14}
                    max={30}
                    step={1}
                    formatValue={(v) => `CQ ${v}`}
                  />
                  <div class="slider-hints">
                    <span>{t('studio.qualityHigher')}</span>
                    <span>{t('studio.qualitySmaller')}</span>
                  </div>
                </div>

                <div class="control-block">
                  <span class="block-label">{t('studio.segmentDuration')}</span>
                  <SegmentedControl
                    options={segmentLengthOptions}
                    value={String(appState.studioSegmentDuration) as '8' | '15' | '30'}
                    onchange={(val) => (appState.studioSegmentDuration = Number(val))}
                    fullWidth
                    size="sm"
                    ariaLabel={t('studio.segmentDuration')}
                  />
                </div>

                <!-- RIFE 2x Frame Interpolation (Video only) -->
                <div class="adv-toggle-row">
                  <div class="adv-toggle-copy">
                    <span class="adv-toggle-label">
                      <Zap size={13} strokeWidth={1.75} />
                      {t('studio.rifeLabel')}
                    </span>
                    <span class="adv-toggle-desc">{t('studio.rifeDesc')}</span>
                  </div>
                  <button
                    type="button"
                    role="switch"
                    aria-checked={appState.studioInterpolateFps}
                    aria-label={t('studio.rifeLabel')}
                    class="adv-switch {appState.studioInterpolateFps ? 'is-on' : ''}"
                    onclick={() => (appState.studioInterpolateFps = !appState.studioInterpolateFps)}
                  >
                    <span class="adv-switch-thumb"></span>
                  </button>
                </div>
              {/if}

              <!-- Quiet / Thermal Mode -->
              <div class="adv-toggle-row">
                <div class="adv-toggle-copy">
                  <span class="adv-toggle-label">
                    <Thermometer size={13} strokeWidth={1.75} />
                    {t('studio.quietMode')}
                  </span>
                  <span class="adv-toggle-desc">{t('studio.quietModeDesc')}</span>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={appState.studioQuietMode}
                  aria-label={t('studio.quietMode')}
                  class="adv-switch {appState.studioQuietMode ? 'is-on' : ''}"
                  onclick={() => (appState.studioQuietMode = !appState.studioQuietMode)}
                >
                  <span class="adv-switch-thumb"></span>
                </button>
              </div>

              {#if appState.studioQuietMode}
                <div class="control-block">
                  <Slider
                    id="studio-max-temp-slider"
                    label={t('studio.maxTempLabel')}
                    bind:value={appState.studioMaxTempC}
                    min={65}
                    max={90}
                    step={1}
                    formatValue={(v) => `${v}°C`}
                  />
                </div>
              {/if}
            </div>
          {/if}
        </div>

        <!-- Smart Warnings -->
        {#if !appState.studioHasEnabledTarget}
          <div class="studio-warning tone-warn" role="status">
            <AlertTriangle size={15} strokeWidth={1.75} />
            <span>{t('studio.alreadyMaxResolution')}</span>
          </div>
        {/if}

        {#if scaleWarningVisible && plan}
          <div class="studio-warning tone-warn" role="status">
            <AlertTriangle size={15} strokeWidth={1.75} />
            <span>
              {t('studio.scaleWarning4x', {
                scale: formatNumber(plan.scale_ratio, { maximumFractionDigits: 1 })
              })}
            </span>
          </div>
        {/if}

        {#if diskLowWarning && diskInfo}
          <div class="studio-warning {diskInsufficient ? 'tone-error' : 'tone-warn'}" role="alert">
            <AlertTriangle size={15} strokeWidth={1.75} />
            <span>
              {t('studio.diskWarning', {
                free: formatBytes(diskInfo.free_bytes),
                required: formatBytes(diskInfo.required_bytes)
              })}
            </span>
          </div>
        {/if}
      </div>

      <!-- Pinned Bottom CTA -->
      <div class="rail-footer">
        <Button
          variant="primary"
          size="lg"
          fullWidth
          loading={appState.studioSubmitting}
          disabled={!appState.studioHasEnabledTarget || diskInsufficient}
          onclick={() => void appState.startStudioUpscale()}
        >
          {#snippet icon()}
            <Sparkles size={16} strokeWidth={1.75} />
          {/snippet}
          {ctaLabel}
        </Button>
      </div>
    </aside>

    <!-- Right Preview Canvas -->
    <section class="studio-canvas">
      <div class="canvas-toolbar">
        <div class="canvas-title-group">
          <span class="canvas-filename">{probe.file_name}</span>
          {#if preview}
            <Badge variant="tertiary" size="sm">
              {t('studio.frameAt', { time: formatShortTimecode(appState.studioPreviewTimestamp) })}
            </Badge>
          {/if}
        </div>

        <div class="canvas-actions">
          {#if preview}
            <Button variant="secondary" size="sm" onclick={() => appState.clearStudioPreview()}>
              {#snippet icon()}
                <RotateCcw size={14} strokeWidth={1.75} />
              {/snippet}
              {t('studio.exitPreview')}
            </Button>
          {/if}

          {#if appState.studioPreviewLoading || appState.studioCompareLoading}
            <Button variant="danger" size="sm" onclick={() => void appState.cancelStudioPreview()}>
              {#snippet icon()}
                <X size={14} strokeWidth={1.75} />
              {/snippet}
              {t('studio.cancelPreview')}
            </Button>
          {/if}

          <Button
            variant="secondary"
            size="sm"
            loading={appState.studioCompareLoading}
            disabled={!appState.studioHasEnabledTarget || appState.studioPreviewLoading || appState.studioProbing}
            onclick={() =>
              void appState.requestCompareModels(
                probe.media_type === 'video' ? currentTime : 0
              )}
          >
            {#snippet icon()}
              <Columns3 size={14} strokeWidth={1.75} />
            {/snippet}
            {appState.studioCompareLoading
              ? t('studio.compareModelsLoading')
              : t('studio.compareModels')}
          </Button>

          {#if probe.media_type === 'video'}
            <Button
              variant="secondary"
              size="sm"
              loading={appState.studioPreviewLoading}
              disabled={!appState.studioHasEnabledTarget || appState.studioCompareLoading || appState.studioProbing}
              onclick={() =>
                void appState.requestSingleFramePreview(currentTime)}
            >
              {#snippet icon()}
                <Eye size={14} strokeWidth={1.75} />
              {/snippet}
              {appState.studioPreviewLoading
                ? t('studio.previewFrameLoading')
                : t('studio.previewFrame')}
            </Button>
          {/if}
        </div>
      </div>

      <div class="canvas-stage">
        {#if preview && previewBeforeUrl && previewAfterUrl}
          <div class="compare-wrapper">
            <CompareSlider
              bind:position={appState.comparePosition}
              beforeLabel={t('result.beforeLabel', {
                width: probe.display_width,
                height: probe.display_height
              })}
              afterLabel={t('result.afterLabel', {
                width: preview.width,
                height: preview.height
              })}
              aspectRatio={previewAspectRatio}
            >
              {#snippet before()}
                <img class="stage-media" src={previewBeforeUrl} alt={t('upscale.before')} draggable="false" />
              {/snippet}
              {#snippet after()}
                <img class="stage-media" src={previewAfterUrl} alt={t('upscale.after')} draggable="false" />
              {/snippet}
            </CompareSlider>
          </div>
        {:else if probe.media_type === 'video' && mediaUrl}
          <div class="media-player-box">
            <!-- svelte-ignore a11y_media_has_caption -->
            <video
              bind:this={videoEl}
              class="video-element"
              src={mediaUrl}
              playsinline
              onclick={togglePlayback}
              onplay={() => (isPlaying = true)}
              onpause={() => (isPlaying = false)}
              onloadedmetadata={() => {
                if (videoEl && Number.isFinite(videoEl.duration)) {
                  duration = videoEl.duration;
                }
              }}
              ontimeupdate={() => {
                if (videoEl) currentTime = videoEl.currentTime;
              }}
            ></video>

            <div class="player-bar">
              <button
                type="button"
                class="player-icon-btn"
                aria-label={isPlaying ? t('studio.videoPause') : t('studio.videoPlay')}
                onclick={togglePlayback}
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
                  max={Math.max(0.1, duration || probe.duration_secs || 1)}
                  step={0.05}
                  onchange={handleSeek}
                />
              </div>

              <span class="timecode tabular-nums">
                {formatShortTimecode(duration || probe.duration_secs)}
              </span>

              <button
                type="button"
                class="player-icon-btn"
                aria-label={isMuted ? t('studio.videoUnmute') : t('studio.videoMute')}
                onclick={toggleMute}
              >
                {#if isMuted}
                  <VolumeX size={15} strokeWidth={1.75} />
                {:else}
                  <Volume2 size={15} strokeWidth={1.75} />
                {/if}
              </button>
            </div>
          </div>
        {:else if mediaUrl || thumbUrl}
          <div class="photo-viewer-box">
            <img
              class="photo-element"
              src={mediaUrl ?? thumbUrl ?? ''}
              alt={probe.file_name}
              draggable="false"
            />
          </div>
        {:else}
          <div class="media-placeholder">
            {#if probe.media_type === 'video'}
              <Film size={32} strokeWidth={1.75} />
            {:else}
              <ImageIcon size={32} strokeWidth={1.75} />
            {/if}
            <span>{probe.file_name}</span>
          </div>
        {/if}

        {#if appState.studioProbing}
          <div class="probing-overlay" role="status" aria-live="polite">
            <div class="probing-pill">
              <span class="probing-spinner" aria-hidden="true">
                <Loader2 size={18} strokeWidth={2} />
              </span>
              <span>{t('home.loadingMedia')}</span>
            </div>
          </div>
        {/if}
      </div>
    </section>
  </div>

  <ModelCompareModal
    open={appState.studioCompareOpen}
    items={appState.studioCompareItems}
    onselect={(modelId) => void appState.applyComparedModel(modelId)}
    onclose={() => appState.closeCompareModal()}
  />
{/if}

<style>
  .studio-empty {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    padding: var(--space-8);
  }

  .empty-copy {
    margin: 0;
    font-size: var(--text-base);
    color: var(--text-secondary);
  }

  .studio-layout {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 340px minmax(0, 1fr);
    overflow: hidden;
  }

  /* Left 340px Control Rail */
  .studio-rail {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background-color: var(--bg-panel);
    border-right: 1px solid var(--border-hairline);
  }

  .adv-toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-top: 2px;
  }

  .adv-toggle-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .adv-toggle-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--text-xs);
    font-weight: 550;
    color: var(--text-primary);
  }

  .adv-toggle-desc {
    font-size: 11px;
    color: var(--text-tertiary);
    line-height: 1.35;
  }

  .adv-switch {
    position: relative;
    width: 38px;
    height: 22px;
    padding: 2px;
    border: none;
    border-radius: var(--radius-pill);
    background-color: var(--border-strong);
    flex-shrink: 0;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .adv-switch.is-on {
    background-color: var(--accent-tertiary);
  }

  .adv-switch-thumb {
    display: block;
    width: 18px;
    height: 18px;
    border-radius: var(--radius-pill);
    background-color: #ffffff;
    box-shadow: var(--shadow-thumb);
    transform: translateX(0);
    transition: transform var(--dur-fast) var(--ease-spring);
  }

  .adv-switch.is-on .adv-switch-thumb {
    transform: translateX(16px);
  }

  .rail-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .rail-footer {
    padding: var(--space-4);
    border-top: 1px solid var(--border-hairline);
    background-color: var(--bg-panel);
  }

  .source-card {
    display: flex;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
  }

  .source-thumb {
    width: 60px;
    height: 60px;
    border-radius: var(--radius-md);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
    overflow: hidden;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--text-tertiary);
    flex-shrink: 0;
  }

  .source-thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .source-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .source-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .source-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .change-btn {
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 550;
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    flex-shrink: 0;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .change-btn:hover:not(:disabled) {
    background-color: var(--accent-soft);
  }

  .change-btn:disabled {
    opacity: 0.55;
    cursor: wait;
  }

  .source-meta {
    margin: 0;
    font-size: 11.5px;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .source-badges {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .control-block {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .block-header {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .block-label {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    letter-spacing: 0.01em;
  }

  .block-meta {
    font-size: 11px;
    color: var(--accent-secondary-text);
    font-weight: 550;
  }

  .folder-picker-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 9px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-card);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    text-align: left;
    transition:
      border-color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .folder-picker-row:hover {
    border-color: var(--border-strong);
    background-color: var(--bg-elevated);
    color: var(--text-primary);
  }

  .folder-path {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .advanced-section {
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-card);
    overflow: visible;
  }

  .advanced-toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    width: 100%;
    padding: 11px 13px;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 550;
  }

  .advanced-title {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }

  .advanced-chevron {
    display: inline-flex;
    color: var(--text-tertiary);
    transition: transform var(--dur-fast) var(--ease-out);
  }

  .advanced-chevron.is-open {
    transform: rotate(180deg);
  }

  .advanced-body {
    padding: 0 13px 13px;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    border-top: 1px solid var(--border-hairline);
    padding-top: var(--space-3);
  }

  .slider-hints {
    display: flex;
    justify-content: space-between;
    font-size: 11px;
    color: var(--text-tertiary);
    margin-top: -2px;
  }

  .studio-warning {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 10px 12px;
    border-radius: var(--radius-lg);
    font-size: var(--text-xs);
    line-height: 1.45;
  }

  .studio-warning :global(svg) {
    flex-shrink: 0;
    margin-top: 1px;
  }

  .studio-warning.tone-warn {
    background-color: var(--warn-soft);
    color: var(--warn-text);
  }

  .studio-warning.tone-error {
    background-color: var(--accent-quaternary-soft);
    color: var(--accent-quaternary-text);
  }

  /* Right Preview Canvas */
  .studio-canvas {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: var(--space-4) var(--space-5);
    gap: var(--space-3);
    overflow: hidden;
  }

  .canvas-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-shrink: 0;
  }

  .canvas-title-group {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .canvas-filename {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-secondary);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .canvas-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .canvas-stage {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--radius-2xl);
    background-color: var(--bg-card);
    border: 1px solid var(--border-hairline);
    padding: var(--space-4);
    overflow: hidden;
  }

  .probing-overlay {
    position: absolute;
    inset: 0;
    z-index: 10;
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--bg-scrim);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    border-radius: var(--radius-2xl);
  }

  .probing-pill {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    padding: 12px 20px;
    border-radius: var(--radius-pill);
    background-color: var(--bg-card);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow-popover);
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: 550;
  }

  .probing-spinner {
    display: inline-flex;
    color: var(--accent);
    animation: studio-spin 900ms linear infinite;
  }

  @keyframes studio-spin {
    from {
      transform: rotate(0deg);
    }
    to {
      transform: rotate(360deg);
    }
  }

  .compare-wrapper {
    width: 100%;
    max-height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .compare-wrapper :global(.fovea-compare) {
    max-height: calc(100vh - 180px);
    max-width: 100%;
    width: auto;
    height: auto;
    min-width: min(100%, 480px);
  }

  .stage-media {
    width: 100%;
    height: 100%;
    object-fit: contain;
    display: block;
    background-color: #0b0c0f;
  }

  .media-player-box {
    width: 100%;
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-height: 0;
  }

  .video-element {
    flex: 1;
    min-height: 0;
    width: 100%;
    border-radius: var(--radius-xl);
    background-color: #090a0d;
    object-fit: contain;
    cursor: pointer;
  }

  .player-bar {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: 8px 12px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
    flex-shrink: 0;
  }

  .player-icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    border: none;
    border-radius: var(--radius-md);
    background-color: transparent;
    color: var(--text-primary);
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .player-icon-btn:hover {
    background-color: var(--bg-hover);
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

  .photo-viewer-box {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 0;
  }

  .photo-element {
    max-width: 100%;
    max-height: 100%;
    border-radius: var(--radius-xl);
    object-fit: contain;
  }

  .media-placeholder {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-tertiary);
    font-size: var(--text-sm);
  }
</style>
