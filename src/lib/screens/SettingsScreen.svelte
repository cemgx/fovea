<script lang="ts">
  import {
    AlertTriangle,
    Bell,
    Check,
    Copy,
    Cpu,
    Download,
    Folder,
    FolderOpen,
    Moon,
    RefreshCw,
    Thermometer,
    Trash2
  } from 'lucide-svelte';
  import {
    Badge,
    Button,
    Card,
    Modal,
    PalettePicker,
    PopoverMenu,
    SegmentedControl,
    SettingRow,
    Slider,
    toast,
    type PopoverOption,
    type SegmentOption
  } from '$lib/components';
  import {
    getSystemReport,
    openLogsFolder,
    pickFolder,
    type OptionalModelEntry,
    type TargetPreset
  } from '$lib/api/fovea';
  import { appState } from '$lib/state/app.svelte';
  import { formatBytes, i18n, setLocale, t, type Locale } from '$lib/i18n';
  import {
    extractOrigin,
    setThemeMode,
    theme,
    type PaletteId,
    type ThemeMode
  } from '$lib/theme';

  const THROTTLE_DISMISS_KEY = 'fovea.dismissThrottleWarning';

  let codecMenuOpen = $state(false);
  let copyingReport = $state(false);
  let clearingCache = $state(false);
  let refreshingDiag = $state(false);
  let confirmLicenseModel = $state<OptionalModelEntry | null>(null);
  let throttleWarningDismissed = $state(
    typeof localStorage !== 'undefined' && localStorage.getItem(THROTTLE_DISMISS_KEY) === '1'
  );

  function restoreThrottleWarning() {
    try {
      localStorage.removeItem(THROTTLE_DISMISS_KEY);
    } catch {
      // Ignore storage errors
    }
    throttleWarningDismissed = false;
  }

  function optionalModelDescription(entry: OptionalModelEntry): string {
    if (entry.id === 'gfpgan-v1.4') return t('settings.optionalModelDesc_gfpgan');
    if (entry.id === '4x-ultrasharp') return t('settings.optionalModelDesc_ultrasharp');
    if (entry.id === '4x-remacri') return t('settings.optionalModelDesc_remacri');
    return entry.description;
  }

  function optionalModelNotice(entry: OptionalModelEntry): string {
    if (entry.requiresNonCommercialNotice) {
      return t('settings.modelNonCommercialNotice', {
        name: entry.name,
        license: entry.license
      });
    }
    return entry.nonCommercialNotice ?? '';
  }

  async function handleOpenLogsFolder() {
    try {
      await openLogsFolder();
    } catch (err) {
      toast.error(
        t('settings.openLogsErrorTitle'),
        err instanceof Error ? err.message : String(err)
      );
    }
  }

  const settings = $derived(appState.settings);
  const status = $derived(appState.engineStatus);
  const optionalModels = $derived(appState.optionalModels);

  function handleModelDownloadClick(entry: OptionalModelEntry) {
    if (entry.requiresNonCommercialNotice) {
      confirmLicenseModel = entry;
    } else {
      void appState.installOptionalModel(entry.id, true);
    }
  }

  async function confirmOptionalDownload() {
    const model = confirmLicenseModel;
    if (!model) return;
    confirmLicenseModel = null;
    await appState.installOptionalModel(model.id, true);
  }

  const appearanceOptions = $derived<SegmentOption<ThemeMode>[]>([
    { value: 'system', label: t('theme.system') },
    { value: 'light', label: t('theme.light') },
    { value: 'dark', label: t('theme.dark') }
  ]);

  const languageOptions = $derived<SegmentOption<Locale>[]>([
    { value: 'en', label: t('language.en') },
    { value: 'tr', label: t('language.tr') }
  ]);

  const outputModeOptions = $derived<SegmentOption<'beside_source' | 'custom_dir'>[]>([
    { value: 'beside_source', label: t('studio.besideSource') },
    { value: 'custom_dir', label: t('studio.customFolder') }
  ]);

  const targetOptions = $derived<SegmentOption<TargetPreset>[]>([
    { value: '720p', label: t('resolutions.720p') },
    { value: '1080p', label: t('resolutions.1080p') },
    { value: '1440p', label: t('resolutions.1440p') },
    { value: '4k', label: t('resolutions.4k') }
  ]);

  const isMac =
    typeof navigator !== 'undefined' &&
    /mac/i.test(
      (navigator as Navigator & { userAgentData?: { platform?: string } }).userAgentData
        ?.platform ??
        navigator.platform ??
        navigator.userAgent
    );

  const preferredEncoder = $derived(status?.preferred_encoder ?? (isMac ? 'hevc_videotoolbox' : 'hevc_nvenc'));

  const codecOptions = $derived.by<PopoverOption<string>[]>(() => {
    const available = status?.available_encoders ?? [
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
      ...available.map((enc) => ({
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

  const activeCodecLabel = $derived(
    settings.codec_preference === 'auto'
      ? t('studio.codecAuto', { encoder: preferredEncoder.toUpperCase() })
      : settings.codec_preference.toUpperCase()
  );

  function handleAppearanceChange(next: ThemeMode, event?: MouseEvent) {
    setThemeMode(next, extractOrigin(event));
    void appState.updateSettings({ theme: next });
  }

  function handlePaletteSelect(next: PaletteId) {
    void appState.updateSettings({ palette: next });
  }

  function handleLanguageChange(next: Locale) {
    setLocale(next);
    void appState.updateSettings({ language: next });
  }

  async function handleOutputModeChange(mode: 'beside_source' | 'custom_dir') {
    if (mode === 'beside_source') {
      await appState.updateSettings({ output_mode: { mode: 'beside_source' } });
    } else {
      const existing =
        settings.output_mode.mode === 'custom_dir' ? settings.output_mode.path : '';
      if (existing) {
        await appState.updateSettings({ output_mode: { mode: 'custom_dir', path: existing } });
      } else {
        const picked = await pickFolder();
        if (picked) {
          await appState.updateSettings({ output_mode: { mode: 'custom_dir', path: picked } });
        }
      }
    }
  }

  async function handleBrowseDefaultFolder() {
    const cur = settings.output_mode.mode === 'custom_dir' ? settings.output_mode.path : undefined;
    const picked = await pickFolder(cur);
    if (picked) {
      await appState.updateSettings({ output_mode: { mode: 'custom_dir', path: picked } });
    }
  }

  async function handleCopyReport() {
    copyingReport = true;
    try {
      const report = await getSystemReport();
      await navigator.clipboard.writeText(report);
      toast.success(t('settings.reportCopiedTitle'), t('settings.reportCopiedBody'));
    } catch (err) {
      toast.error(
        t('settings.reportErrorTitle'),
        err instanceof Error ? err.message : String(err)
      );
    } finally {
      copyingReport = false;
    }
  }

  async function handleClearCache() {
    clearingCache = true;
    try {
      const res = await appState.clearCacheAction();
      if (res) {
        toast.success(
          t('settings.cacheClearedTitle'),
          t('settings.cacheClearedBody', {
            size: formatBytes(res.bytesFreed),
            count: res.filesRemoved
          })
        );
      }
    } finally {
      clearingCache = false;
    }
  }

  async function handleRefreshDiagnostics() {
    refreshingDiag = true;
    try {
      await appState.refreshEngineStatus();
    } finally {
      refreshingDiag = false;
    }
  }
</script>

<div class="settings-page">
  <header class="settings-header">
    <h1 class="page-title">{t('settings.title')}</h1>
  </header>

  <!-- 1. Appearance & Language -->
  <Card variant="default" padding="md">
    {#snippet header()}
      <h2 class="section-title">{t('settings.sectionAppearance')}</h2>
    {/snippet}

    <div class="settings-stack">
      <div class="setting-line">
        <span class="setting-label">{t('theme.appearance')}</span>
        <SegmentedControl
          options={appearanceOptions}
          value={theme.mode}
          onchange={handleAppearanceChange}
          size="sm"
          ariaLabel={t('theme.appearance')}
        />
      </div>

      <div class="setting-column">
        <span class="setting-label">{t('theme.palette')}</span>
        <PalettePicker onselect={handlePaletteSelect} />
      </div>

      <div class="setting-line">
        <span class="setting-label">{t('language.label')}</span>
        <SegmentedControl
          options={languageOptions}
          value={i18n.locale}
          onchange={handleLanguageChange}
          size="sm"
          ariaLabel={t('language.label')}
        />
      </div>
    </div>
  </Card>

  <!-- 2. Default Output & Encoding -->
  <Card variant="default" padding="md">
    {#snippet header()}
      <h2 class="section-title">{t('settings.sectionOutput')}</h2>
    {/snippet}

    <div class="settings-stack">
      <div class="setting-line">
        <span class="setting-label">{t('settings.defaultTarget')}</span>
        <SegmentedControl
          options={targetOptions}
          value={(settings.default_target?.toLowerCase() as TargetPreset) || '1440p'}
          onchange={(val) => void appState.updateSettings({ default_target: val })}
          size="sm"
          ariaLabel={t('settings.defaultTarget')}
        />
      </div>

      <div class="setting-line">
        <span class="setting-label">{t('settings.defaultOutputMode')}</span>
        <SegmentedControl
          options={outputModeOptions}
          value={settings.output_mode.mode}
          onchange={(val) => void handleOutputModeChange(val)}
          size="sm"
          ariaLabel={t('settings.defaultOutputMode')}
        />
      </div>

      {#if settings.output_mode.mode === 'custom_dir'}
        <div class="folder-row">
          <div class="folder-info">
            <Folder size={15} strokeWidth={1.75} />
            <span class="folder-value">
              {settings.output_mode.path || t('settings.noFolderSelected')}
            </span>
          </div>
          <Button variant="secondary" size="sm" onclick={() => void handleBrowseDefaultFolder()}>
            {t('settings.browseFolder')}
          </Button>
        </div>
      {/if}

      <PopoverMenu
        options={codecOptions}
        value={settings.codec_preference}
        bind:open={codecMenuOpen}
        onselect={(val) => void appState.updateSettings({ codec_preference: val })}
      >
        {#snippet trigger({ open, toggle })}
          <SettingRow
            label={t('settings.defaultCodec')}
            value={activeCodecLabel}
            expanded={open}
            onclick={toggle}
          />
        {/snippet}
      </PopoverMenu>

      <Slider
        id="settings-cq-slider"
        label={t('settings.defaultQuality')}
        value={settings.quality_cq}
        min={14}
        max={30}
        step={1}
        formatValue={(v) => `CQ ${v}`}
        onchange={(val) => void appState.updateSettings({ quality_cq: val })}
      />
    </div>
  </Card>

  <!-- 3. Compute & Vulkan GPU -->
  <Card variant="default" padding="md">
    {#snippet header()}
      <h2 class="section-title">{t('settings.sectionHardware')}</h2>
    {/snippet}

    <div class="settings-stack">
      <div class="setting-column">
        <span class="setting-label">{t('settings.vulkanGpu')}</span>

        <div class="gpu-list" role="radiogroup" aria-label={t('settings.vulkanGpu')}>
          <button
            type="button"
            role="radio"
            aria-checked={settings.selected_device_index === null}
            class="gpu-option {settings.selected_device_index === null ? 'is-selected' : ''}"
            onclick={() => void appState.updateSettings({ selected_device_index: null })}
          >
            <span class="gpu-left">
              <Cpu size={15} strokeWidth={1.75} />
              <span class="gpu-text">
                <span class="gpu-name">{t('settings.gpuAuto')}</span>
              </span>
            </span>
            <span class="gpu-right">
              {#if settings.selected_device_index === null}
                <span class="gpu-check"><Check size={13} strokeWidth={2.5} /></span>
              {/if}
            </span>
          </button>

          {#each status?.devices ?? [] as dev (dev.index)}
            {@const isSelected = settings.selected_device_index === dev.index}
            <button
              type="button"
              role="radio"
              aria-checked={isSelected}
              class="gpu-option {isSelected ? 'is-selected' : ''}"
              onclick={() => void appState.updateSettings({ selected_device_index: dev.index })}
            >
              <span class="gpu-left">
                <Cpu size={15} strokeWidth={1.75} />
                <span class="gpu-text">
                  <span class="gpu-name">{dev.name}</span>
                  {#if dev.vulkan_version || dev.driver_version}
                    <span class="gpu-meta tabular-nums">
                      {#if dev.vulkan_version.toLowerCase().includes('metal')}
                        {dev.vulkan_version} · {dev.driver_version || '—'}
                      {:else}
                        Vulkan {dev.vulkan_version || '—'} · Driver {dev.driver_version || '—'}
                      {/if}
                    </span>
                  {/if}
                </span>
              </span>
              <span class="gpu-right">
                {#if dev.is_software_rasterizer}
                  <Badge variant="warn" size="sm">{t('settings.softwareBadge')}</Badge>
                {:else if dev.is_discrete}
                  <Badge variant="tertiary" size="sm">{t('settings.discreteBadge')}</Badge>
                {:else}
                  <Badge variant="secondary" size="sm">{t('settings.integratedBadge')}</Badge>
                {/if}
                {#if isSelected}
                  <span class="gpu-check"><Check size={13} strokeWidth={2.5} /></span>
                {/if}
              </span>
            </button>
          {/each}
        </div>
      </div>

      <!-- Prevent System Sleep -->
      <div class="toggle-row">
        <div class="toggle-left">
          <span class="toggle-icon"><Moon size={15} strokeWidth={1.75} /></span>
          <div class="toggle-copy">
            <span class="setting-label">{t('settings.preventSleep')}</span>
            <span class="setting-desc">{t('settings.preventSleepDesc')}</span>
          </div>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={settings.prevent_sleep}
          aria-label={t('settings.preventSleep')}
          class="apple-switch {settings.prevent_sleep ? 'is-on' : ''}"
          onclick={() => void appState.updateSettings({ prevent_sleep: !settings.prevent_sleep })}
        >
          <span class="switch-thumb"></span>
        </button>
      </div>

      <!-- Quiet / Thermal Mode -->
      <div class="toggle-row">
        <div class="toggle-left">
          <span class="toggle-icon"><Thermometer size={15} strokeWidth={1.75} /></span>
          <div class="toggle-copy">
            <span class="setting-label">{t('settings.quietMode')}</span>
            <span class="setting-desc">{t('settings.quietModeDesc')}</span>
          </div>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={settings.quiet_mode}
          aria-label={t('settings.quietMode')}
          class="apple-switch {settings.quiet_mode ? 'is-on' : ''}"
          onclick={() => void appState.updateSettings({ quiet_mode: !settings.quiet_mode })}
        >
          <span class="switch-thumb"></span>
        </button>
      </div>

      {#if settings.quiet_mode}
        <Slider
          id="settings-max-temp-slider"
          label={t('settings.maxTempLabel')}
          value={settings.max_temp_c ?? 80}
          min={65}
          max={90}
          step={1}
          formatValue={(v) => `${v}°C`}
          onchange={(val) => void appState.updateSettings({ max_temp_c: val })}
        />
      {/if}

      <!-- Desktop Notifications -->
      <div class="toggle-row">
        <div class="toggle-left">
          <span class="toggle-icon"><Bell size={15} strokeWidth={1.75} /></span>
          <div class="toggle-copy">
            <span class="setting-label">{t('settings.notifications')}</span>
            <span class="setting-desc">{t('settings.notificationsDesc')}</span>
          </div>
        </div>
        <button
          type="button"
          role="switch"
          aria-checked={settings.notifications_enabled !== false}
          aria-label={t('settings.notifications')}
          class="apple-switch {settings.notifications_enabled !== false ? 'is-on' : ''}"
          onclick={() =>
            void appState.updateSettings({
              notifications_enabled: settings.notifications_enabled === false
            })}
        >
          <span class="switch-thumb"></span>
        </button>
      </div>
    </div>
  </Card>

  <!-- 4. Optional Models (License-Aware Manager) -->
  <Card variant="default" padding="md">
    {#snippet header()}
      <div class="diag-header">
        <h2 class="section-title">{t('settings.sectionOptionalModels')}</h2>
      </div>
    {/snippet}

    <div class="settings-stack">
      <p class="setting-desc optional-intro">{t('settings.optionalModelsDesc')}</p>

      <div class="optional-model-list">
        {#each optionalModels as entry (entry.id)}
          {@const isDownloading = appState.downloadingModelId === entry.id}
          <div class="optional-model-row">
            <div class="optional-model-info">
              <div class="optional-model-top">
                <span class="setting-label">{entry.name}</span>
                <Badge variant="secondary" size="sm">
                  {entry.category === 'face_restoration'
                    ? t('settings.modelCategoryFace')
                    : t('settings.modelCategoryUpscale')}
                </Badge>
                <Badge variant={entry.requiresNonCommercialNotice ? 'warn' : 'tertiary'} size="sm">
                  {entry.license}
                </Badge>
                {#if entry.requiresNonCommercialNotice}
                  <Badge variant="warn" size="sm">{t('settings.modelNonCommercialBadge')}</Badge>
                {/if}
              </div>
              <span class="setting-desc">{optionalModelDescription(entry)}</span>
            </div>

            <div class="optional-model-actions">
              <span class="model-size tabular-nums">
                {t('settings.modelSizeMb', { mb: entry.approxSizeMb })}
              </span>
              {#if entry.installed}
                <Badge variant="tertiary" size="sm" dot>{t('settings.modelInstalled')}</Badge>
              {:else}
                <Button
                  variant="secondary"
                  size="sm"
                  loading={isDownloading}
                  disabled={appState.downloadingModelId !== null && !isDownloading}
                  onclick={() => handleModelDownloadClick(entry)}
                >
                  {#snippet icon()}
                    <Download size={13} strokeWidth={1.75} />
                  {/snippet}
                  {isDownloading ? t('settings.modelDownloading') : t('settings.modelDownload')}
                </Button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    </div>
  </Card>

  <!-- 5. System Diagnostics & Maintenance -->
  <Card variant="default" padding="md">
    {#snippet header()}
      <div class="diag-header">
        <h2 class="section-title">{t('settings.diagnosticsTitle')}</h2>
        <div class="diag-header-actions">
          <Button
            variant="ghost"
            size="sm"
            loading={refreshingDiag}
            onclick={() => void handleRefreshDiagnostics()}
          >
            {#snippet icon()}
              <RefreshCw size={13} strokeWidth={1.75} />
            {/snippet}
            {t('settings.refreshDiagnostics')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onclick={() => void handleOpenLogsFolder()}
          >
            {#snippet icon()}
              <FolderOpen size={13} strokeWidth={1.75} />
            {/snippet}
            {t('settings.openLogsFolder')}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            loading={copyingReport}
            onclick={() => void handleCopyReport()}
          >
            {#snippet icon()}
              <Copy size={13} strokeWidth={1.75} />
            {/snippet}
            {t('settings.copyReport')}
          </Button>
        </div>
      </div>
    {/snippet}

    <div class="settings-stack">
      <div class="diag-grid">
        <div class="diag-row">
          <span class="diag-key">
            {isMac ? t('settings.diagVideoEngine') : t('settings.diagVideo2x')}
          </span>
          <span class="diag-val">
            <Badge variant={status?.video_ready ? 'tertiary' : 'warn'} size="sm" dot>
              {status?.video_ready ? t('settings.diagReady') : t('settings.diagMissing')}
            </Badge>
            {#if status?.video2x_version}
              <span class="diag-mono">{status.video2x_version}</span>
            {/if}
          </span>
        </div>

        <div class="diag-row">
          <span class="diag-key">{t('settings.diagPhotoEngine')}</span>
          <span class="diag-val">
            <Badge variant={status?.photo_ready ? 'tertiary' : 'warn'} size="sm" dot>
              {status?.photo_ready ? t('settings.diagReady') : t('settings.diagMissing')}
            </Badge>
          </span>
        </div>

        <div class="diag-row">
          <span class="diag-key">{t('settings.diagFfmpeg')}</span>
          <span class="diag-val">
            <span class="diag-mono">
              {status?.ffmpeg_version ?? t('settings.diagMissing')}
            </span>
          </span>
        </div>

        <div class="diag-row">
          <span class="diag-key">{t('settings.diagEncoders')}</span>
          <span class="diag-val diag-badges">
            {#if (status?.available_encoders?.length ?? 0) > 0}
              {#each status?.available_encoders ?? [] as enc (enc)}
                <Badge variant="secondary" size="sm">{enc}</Badge>
              {/each}
            {:else}
              <span class="diag-mono">{t('settings.diagNone')}</span>
            {/if}
          </span>
        </div>
      </div>

      <div class="maintenance-divider"></div>

      <div class="toggle-row">
        <div class="toggle-copy">
          <span class="setting-label">{t('settings.clearCache')}</span>
          <span class="setting-desc">{t('settings.clearCacheDesc')}</span>
        </div>
        <Button
          variant="secondary"
          size="sm"
          loading={clearingCache}
          onclick={() => void handleClearCache()}
        >
          {#snippet icon()}
            <Trash2 size={14} strokeWidth={1.75} />
          {/snippet}
          {t('settings.clearCache')}
        </Button>
      </div>
      {#if throttleWarningDismissed}
        <div class="maintenance-divider"></div>

        <div class="toggle-row">
          <div class="toggle-copy">
            <span class="setting-label">{t('settings.throttleWarningHidden')}</span>
            <span class="setting-desc">{t('settings.throttleWarningHiddenDesc')}</span>
          </div>
          <Button variant="secondary" size="sm" onclick={restoreThrottleWarning}>
            {t('settings.showThrottleWarning')}
          </Button>
        </div>
      {/if}
    </div>
  </Card>
</div>

<Modal
  open={confirmLicenseModel !== null}
  title={t('settings.modelConfirmTitle')}
  description={confirmLicenseModel ? `${confirmLicenseModel.name} · ${confirmLicenseModel.license}` : undefined}
  size="sm"
  onclose={() => (confirmLicenseModel = null)}
>
  {#if confirmLicenseModel}
    <div class="license-notice-box">
      <AlertTriangle size={16} strokeWidth={1.75} />
      <p class="license-notice-text">{optionalModelNotice(confirmLicenseModel)}</p>
    </div>
  {/if}

  {#snippet footer()}
    <Button variant="secondary" size="sm" onclick={() => (confirmLicenseModel = null)}>
      {t('actions.cancel')}
    </Button>
    <Button variant="primary" size="sm" onclick={() => void confirmOptionalDownload()}>
      {#snippet icon()}
        <Download size={13} strokeWidth={1.75} />
      {/snippet}
      {t('settings.modelConfirmAction')}
    </Button>
  {/snippet}
</Modal>

<style>
  .settings-page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: var(--space-6) var(--space-8) var(--space-10);
    max-width: 860px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .settings-page > :global(.fovea-card) {
    flex-shrink: 0;
    overflow: visible;
  }

  .settings-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-shrink: 0;
  }

  .page-title {
    margin: 0;
    font-size: var(--text-xl);
    font-weight: 600;
    letter-spacing: -0.025em;
    color: var(--text-primary);
  }

  .section-title {
    margin: 0;
    font-size: var(--text-base);
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .settings-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .setting-line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .setting-column {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .setting-label {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-primary);
  }

  .setting-desc {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .folder-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: 10px 12px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
  }

  .folder-info {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    color: var(--text-secondary);
  }

  .folder-value {
    font-size: var(--text-xs);
    font-family: var(--font-mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .gpu-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .gpu-option {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    width: 100%;
    padding: 11px 13px;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-hairline);
    background-color: var(--bg-elevated);
    color: var(--text-primary);
    text-align: left;
    transition:
      border-color var(--dur-fast) var(--ease-out),
      background-color var(--dur-fast) var(--ease-out);
  }

  .gpu-option:hover {
    border-color: var(--border-strong);
  }

  .gpu-option.is-selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
  }

  .gpu-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .gpu-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .gpu-name {
    font-size: var(--text-sm);
    font-weight: 550;
    color: var(--text-primary);
  }

  .gpu-meta {
    font-size: 11px;
    color: var(--text-secondary);
  }

  .gpu-right {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
  }

  .gpu-check {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-pill);
    background-color: var(--accent);
    color: var(--accent-ink);
  }

  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .toggle-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .toggle-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-md);
    background-color: var(--bg-input);
    color: var(--text-secondary);
    flex-shrink: 0;
  }

  .toggle-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  /* Apple-refined GPU-animated switch */
  .apple-switch {
    position: relative;
    width: 44px;
    height: 26px;
    padding: 3px;
    border: none;
    border-radius: var(--radius-pill);
    background-color: var(--border-strong);
    flex-shrink: 0;
    transition: background-color var(--dur-fast) var(--ease-out);
  }

  .apple-switch.is-on {
    background-color: var(--accent-tertiary);
  }

  .switch-thumb {
    display: block;
    width: 20px;
    height: 20px;
    border-radius: var(--radius-pill);
    background-color: #ffffff;
    box-shadow: var(--shadow-thumb);
    transform: translateX(0);
    transition: transform var(--dur-fast) var(--ease-spring);
    will-change: transform;
  }

  .apple-switch.is-on .switch-thumb {
    transform: translateX(18px);
  }

  .diag-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    flex-wrap: wrap;
  }

  .diag-header-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .diag-grid {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .diag-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    flex-wrap: wrap;
  }

  .diag-key {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .diag-val {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .diag-badges {
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .diag-mono {
    font-family: var(--font-mono);
    font-size: 11.5px;
    color: var(--text-secondary);
    max-width: 420px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .optional-intro {
    margin: 0;
  }

  .optional-model-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .optional-model-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: 12px 14px;
    border-radius: var(--radius-lg);
    background-color: var(--bg-elevated);
    border: 1px solid var(--border-hairline);
    flex-wrap: wrap;
  }

  .optional-model-info {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }

  .optional-model-top {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .optional-model-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }

  .model-size {
    font-size: 11.5px;
    color: var(--text-tertiary);
  }

  .license-notice-box {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px;
    border-radius: var(--radius-lg);
    background-color: var(--warn-soft);
    color: var(--warn-text);
  }

  .license-notice-text {
    margin: 0;
    font-size: var(--text-sm);
    line-height: 1.45;
  }

  .maintenance-divider {
    height: 1px;
    background-color: var(--border-hairline);
  }
</style>
