import {
  cancelJob,
  cancelPreview,
  checkDiskSpace,
  clearThumbnailCache,
  compareModelsFrame,
  DEFAULT_APP_SETTINGS,
  deleteHistoryItem,
  downloadOptionalModel,
  enqueueJob,
  estimateInitialEtaSeconds,
  generateSingleFramePreview,
  getEngineStatus,
  getFileName,
  getHardwareTelemetry,
  getOptionalModels,
  getParentDir,
  getSettings,
  isSupportedMediaPath,
  isTauriRuntime,
  listenHardwareTelemetry,
  listenJobProgress,
  listenWindowDragDrop,
  listHistory,
  listJobs,
  listResumableJobs,
  notifyDesktop,
  pauseJob,
  pickMediaFiles,
  planUpscale,
  probeMedia,
  removeJob,
  reorderJobs,
  resumeJob,
  saveSettings,
  verifyHistoryIntegrity,
  type AppSettings,
  type CacheClearResult,
  type DiskSpaceInfo,
  type EngineStatus,
  type HardwareTelemetry,
  type IntegrityVerificationResult,
  type JobProgressEvent,
  type JobRecord,
  type MediaProbe,
  type MediaType,
  type ModelCompareItem,
  type OptionalModelEntry,
  type OutputMode,
  type PauseMode,
  type PreviewResult,
  type TargetOption,
  type TargetPreset,
  type UpscalePlan
} from '$lib/api/fovea';
import { toast } from '$lib/components';
import { formatDuration, isValidLocale, setLocale, t } from '$lib/i18n';
import {
  isValidPaletteId,
  isValidThemeMode,
  setPalette,
  setThemeMode
} from '$lib/theme';

export type AppRoute = 'home' | 'studio' | 'processing' | 'result' | 'history' | 'settings';
export type ContentType = 'real' | 'anime' | 'old';
export type DenoiseLevel = 'off' | 'light' | 'medium' | 'strong';

const SIDEBAR_STORAGE_KEY = 'fovea.sidebar.collapsed';
const MAX_TELEMETRY_SAMPLES = 60;
const TARGET_ORDER: TargetPreset[] = ['720p', '1080p', '1440p', '4k'];

function readSidebarCollapsed(): boolean {
  try {
    return typeof localStorage !== 'undefined' && localStorage.getItem(SIDEBAR_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

function writeSidebarCollapsed(collapsed: boolean): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(SIDEBAR_STORAGE_KEY, collapsed ? '1' : '0');
    }
  } catch {
    // Ignore storage errors
  }
}

export function defaultModelForContent(
  mediaType: MediaType,
  contentType: ContentType,
  engineStatus: EngineStatus | null
): string {
  const models =
    mediaType === 'video'
      ? (engineStatus?.video_models ?? [])
      : (engineStatus?.photo_models ?? []);

  const hasModel = (id: string) => models.length === 0 || models.some((m) => m.id === id);

  if (mediaType === 'video') {
    if (contentType === 'anime') {
      if (hasModel('realcugan-se')) return 'realcugan-se';
      if (hasModel('realesr-animevideov3')) return 'realesr-animevideov3';
    } else if (contentType === 'old') {
      if (hasModel('realesrgan-plus')) return 'realesrgan-plus';
    } else {
      if (hasModel('realesr-animevideov3')) return 'realesr-animevideov3';
    }
    return models[0]?.id ?? 'realesr-animevideov3';
  }

  if (contentType === 'anime') {
    if (hasModel('realesrgan-x4plus-anime')) return 'realesrgan-x4plus-anime';
  }
  if (hasModel('realesrgan-x4plus')) return 'realesrgan-x4plus';
  return models[0]?.id ?? 'realesrgan-x4plus';
}

function computeTargetOptionsFallback(probe: MediaProbe): TargetOption[] {
  const shortEdge = Math.min(probe.display_width, probe.display_height);
  const presets: Array<{ preset: TargetPreset; edge: number }> = [
    { preset: '720p', edge: 720 },
    { preset: '1080p', edge: 1080 },
    { preset: '1440p', edge: 1440 },
    { preset: '4k', edge: 2160 }
  ];
  return presets.map(({ preset, edge }) => {
    const enabled = edge > shortEdge;
    const scaleRatio = edge / Math.max(1, shortEdge);
    const roundEven = (v: number) => (Math.max(2, Math.round(v)) + 1) & ~1;
    const targetCodedW = roundEven(probe.coded_width * scaleRatio);
    const targetCodedH = roundEven(probe.coded_height * scaleRatio);
    const normRot = ((probe.rotation % 360) + 360) % 360;
    const swapped = normRot === 90 || normRot === 270;
    return {
      preset,
      label: preset,
      enabled,
      target_coded_width: targetCodedW,
      target_coded_height: targetCodedH,
      target_display_width: swapped ? targetCodedH : targetCodedW,
      target_display_height: swapped ? targetCodedW : targetCodedH,
      scale_ratio: scaleRatio,
      warning: enabled && scaleRatio > 4.0001 ? 'Scale > 4x' : null
    };
  });
}

function pickBestEnabledTarget(probe: MediaProbe, preferred: string): TargetPreset | null {
  const options = computeTargetOptionsFallback(probe);
  const prefNorm = preferred.toLowerCase() as TargetPreset;
  const prefMatch = options.find((o) => o.preset === prefNorm && o.enabled);
  if (prefMatch) return prefMatch.preset;
  const firstEnabled = options.find((o) => o.enabled);
  return firstEnabled ? firstEnabled.preset : null;
}

// ============================================================================
// Reactive Svelte 5 App State
// ============================================================================

let route = $state<AppRoute>('home');
let sidebarCollapsed = $state<boolean>(readSidebarCollapsed());
let initialized = $state<boolean>(false);
let dragOverWindow = $state<boolean>(false);

let engineStatus = $state<EngineStatus | null>(null);
let settings = $state<AppSettings>({ ...DEFAULT_APP_SETTINGS });

// Studio state
let studioProbe = $state<MediaProbe | null>(null);
let studioProbing = $state<boolean>(false);
let studioPlan = $state<UpscalePlan | null>(null);
let studioDiskInfo = $state<DiskSpaceInfo | null>(null);
let studioTargetPreset = $state<TargetPreset>('1440p');
let studioContentType = $state<ContentType>('real');
let studioModel = $state<string>('realesr-animevideov3');
let studioOutputMode = $state<OutputMode>({ mode: 'beside_source' });
let studioDenoise = $state<DenoiseLevel>('off');
let studioInterpolateFps = $state<boolean>(false);
let studioQuietMode = $state<boolean>(false);
let studioMaxTempC = $state<number>(80);
let studioCodec = $state<string>('auto');
let studioQualityCq = $state<number>(20);
let studioSegmentDuration = $state<number>(15);
let studioPreview = $state<PreviewResult | null>(null);
let studioPreviewLoading = $state<boolean>(false);
let studioPreviewTimestamp = $state<number>(0);
let studioCompareItems = $state<ModelCompareItem[]>([]);
let studioCompareOpen = $state<boolean>(false);
let studioCompareLoading = $state<boolean>(false);
let studioSubmitting = $state<boolean>(false);
let comparePosition = $state<number>(50);

// Optional models manager state
let optionalModels = $state<OptionalModelEntry[]>([]);
let downloadingModelId = $state<string | null>(null);

// Queue & Processing state
let jobs = $state<JobRecord[]>([]);
let progressByJob = $state<Record<string, JobProgressEvent>>({});
let pauseAfterSegmentPending = $state<Record<string, boolean>>({});

// Hardware telemetry ring buffer
let latestTelemetry = $state<HardwareTelemetry | null>(null);
let telemetryHistory = $state<HardwareTelemetry[]>([]);

// Result & History state
let resultJob = $state<JobRecord | null>(null);
let historyItems = $state<JobRecord[]>([]);
let integrityByJob = $state<Record<string, IntegrityVerificationResult>>({});
let verifyingIds = $state<Record<string, boolean>>({});

// Startup recovery state
let resumableJobs = $state<JobRecord[]>([]);
let recoveryModalOpen = $state<boolean>(false);

// Derived selectors
const activeJob = $derived.by<JobRecord | null>(() => {
  const running = jobs.find((j) => j.status === 'running');
  if (running) return running;
  const paused = jobs.find((j) => j.status === 'paused');
  if (paused) return paused;
  return jobs[0] ?? null;
});

const queuedJobs = $derived.by<JobRecord[]>(() => {
  const activeId = activeJob?.id;
  return jobs.filter((j) => j.id !== activeId);
});

const activeQueueCount = $derived<number>(jobs.length);

const studioTargetOptions = $derived.by<TargetOption[]>(() => {
  if (studioPlan?.target_options?.length) return studioPlan.target_options;
  if (studioProbe) return computeTargetOptionsFallback(studioProbe);
  return TARGET_ORDER.map((preset) => ({
    preset,
    label: preset,
    enabled: true,
    target_coded_width: 0,
    target_coded_height: 0,
    target_display_width: 0,
    target_display_height: 0,
    scale_ratio: 1,
    warning: null
  }));
});

const studioHasEnabledTarget = $derived<boolean>(
  studioTargetOptions.some((o) => o.enabled)
);

const studioEstimatedEtaSecs = $derived.by<number | null>(() => {
  if (!studioProbe || !studioPlan) return null;
  return estimateInitialEtaSeconds(
    studioProbe.media_type,
    studioProbe.coded_width,
    studioProbe.coded_height,
    studioProbe.nb_frames,
    studioPlan.model,
    studioPlan.engine_scale
  );
});

let planRequestSeq = 0;

async function recomputeStudioPlan(): Promise<void> {
  const probe = studioProbe;
  if (!probe) {
    studioPlan = null;
    studioDiskInfo = null;
    return;
  }

  const reqSeq = ++planRequestSeq;
  const options = computeTargetOptionsFallback(probe);
  const currentOpt = options.find((o) => o.preset === studioTargetPreset);

  if (!currentOpt?.enabled) {
    const fallback = options.find((o) => o.enabled);
    if (!fallback) {
      studioPlan = null;
      studioDiskInfo = null;
      return;
    }
    studioTargetPreset = fallback.preset;
  }

  if (!isTauriRuntime()) {
    studioPlan = null;
    studioDiskInfo = null;
    return;
  }

  try {
    const plan = await planUpscale(probe, studioTargetPreset, studioModel);
    if (reqSeq !== planRequestSeq) return;
    studioPlan = plan;

    const targetDir =
      studioOutputMode.mode === 'custom_dir' && studioOutputMode.path
        ? studioOutputMode.path
        : getParentDir(probe.path);

    try {
      const disk = await checkDiskSpace(
        targetDir,
        plan.estimated_output_bytes + plan.estimated_scratch_bytes
      );
      if (reqSeq === planRequestSeq) {
        studioDiskInfo = disk;
      }
    } catch {
      if (reqSeq === planRequestSeq) {
        studioDiskInfo = null;
      }
    }
  } catch {
    if (reqSeq === planRequestSeq) {
      studioPlan = null;
      studioDiskInfo = null;
    }
  }
}

async function refreshJobs(): Promise<void> {
  try {
    jobs = await listJobs();
  } catch {
    // Keep last state
  }
}

async function refreshHistory(): Promise<void> {
  try {
    historyItems = await listHistory();
  } catch {
    // Keep last state
  }
}

async function refreshEngineStatus(): Promise<void> {
  try {
    engineStatus = await getEngineStatus();
  } catch {
    // Ignore
  }
}

async function refreshOptionalModels(): Promise<void> {
  try {
    optionalModels = await getOptionalModels();
  } catch {
    // Ignore
  }
}

async function installOptionalModel(
  modelId: string,
  acceptedLicense: boolean
): Promise<OptionalModelEntry | null> {
  downloadingModelId = modelId;
  try {
    const installed = await downloadOptionalModel(modelId, acceptedLicense);
    await Promise.all([refreshOptionalModels(), refreshEngineStatus()]);
    toast.success(
      t('settings.modelInstalledTitle'),
      t('settings.modelInstalledBody', { name: installed.name })
    );
    return installed;
  } catch (err) {
    toast.error(
      t('settings.modelInstallErrorTitle'),
      err instanceof Error ? err.message : String(err)
    );
    return null;
  } finally {
    downloadingModelId = null;
  }
}

async function loadProbeIntoStudio(path: string): Promise<boolean> {
  if (!isSupportedMediaPath(path)) {
    toast.error(t('home.unsupportedFormatTitle'), t('home.unsupportedFormatBody'));
    return false;
  }

  studioProbing = true;
  studioPreview = null;
  studioPreviewTimestamp = 0;
  comparePosition = 50;

  try {
    const probe = await probeMedia(path);
    studioProbe = probe;
    studioContentType = 'real';
    studioOutputMode = { ...settings.output_mode };
    studioDenoise = 'off';
    studioInterpolateFps = false;
    studioQuietMode = settings.quiet_mode;
    studioMaxTempC = settings.max_temp_c ?? 80;
    studioCodec = settings.codec_preference || 'auto';
    studioQualityCq = settings.quality_cq;
    studioSegmentDuration = settings.segment_duration_secs;
    studioCompareItems = [];
    studioCompareOpen = false;

    const defaultModel =
      probe.media_type === 'video'
        ? settings.default_video_model || defaultModelForContent('video', 'real', engineStatus)
        : settings.default_photo_model || defaultModelForContent('image', 'real', engineStatus);
    studioModel = defaultModel;

    const bestTarget = pickBestEnabledTarget(probe, settings.default_target || '1440p');
    if (bestTarget) {
      studioTargetPreset = bestTarget;
    }

    route = 'studio';
    await recomputeStudioPlan();
    return true;
  } catch (err) {
    toast.error(
      t('home.probeErrorTitle'),
      err instanceof Error ? err.message : String(err)
    );
    return false;
  } finally {
    studioProbing = false;
  }
}

async function enqueueBatchPaths(paths: string[]): Promise<void> {
  const supported = paths.filter(isSupportedMediaPath);
  if (supported.length === 0) {
    toast.error(t('home.unsupportedFormatTitle'), t('home.unsupportedFormatBody'));
    return;
  }

  let added = 0;
  for (const filePath of supported) {
    try {
      const probe = await probeMedia(filePath);
      const bestTarget = pickBestEnabledTarget(probe, settings.default_target || '1440p');
      if (!bestTarget) continue;
      const model =
        probe.media_type === 'video'
          ? settings.default_video_model
          : settings.default_photo_model;
      await enqueueJob({
        input_path: filePath,
        target_preset: bestTarget,
        model,
        output_mode: settings.output_mode,
        device_index: settings.selected_device_index,
        codec: settings.codec_preference === 'auto' ? null : settings.codec_preference,
        quality_cq: settings.quality_cq
      });
      added += 1;
    } catch (err) {
      toast.error(
        getFileName(filePath),
        err instanceof Error ? err.message : String(err)
      );
    }
  }

  if (added > 0) {
    await refreshJobs();
    toast.success(
      t('home.batchQueuedTitle'),
      t('home.batchQueuedBody', { count: added })
    );
    route = 'processing';
  }
}

async function openMediaPaths(paths: string[], forceQueue = false): Promise<void> {
  const valid = paths.filter((p) => typeof p === 'string' && p.trim().length > 0);
  if (valid.length === 0) return;

  if (forceQueue || valid.length > 1) {
    await enqueueBatchPaths(valid);
  } else {
    await loadProbeIntoStudio(valid[0]);
  }
}

async function browseAndOpenMedia(multiple = true, forceQueue = false): Promise<void> {
  const picked = await pickMediaFiles(multiple);
  if (picked && picked.length > 0) {
    await openMediaPaths(picked, forceQueue);
  }
}

async function selectStudioTarget(preset: TargetPreset): Promise<void> {
  studioTargetPreset = preset;
  studioPreview = null;
  await recomputeStudioPlan();
}

async function selectStudioContentType(next: ContentType): Promise<void> {
  studioContentType = next;
  if (studioProbe) {
    studioModel = defaultModelForContent(studioProbe.media_type, next, engineStatus);
  }
  studioPreview = null;
  await recomputeStudioPlan();
}

async function selectStudioModel(modelId: string): Promise<void> {
  studioModel = modelId;
  studioPreview = null;
  await recomputeStudioPlan();
}

async function setStudioOutputMode(mode: OutputMode): Promise<void> {
  studioOutputMode = mode;
  await recomputeStudioPlan();
}

let previewCancelledByUser = false;

async function requestSingleFramePreview(timestampSecs: number): Promise<void> {
  if (!studioProbe) return;
  previewCancelledByUser = false;
  studioPreviewLoading = true;
  studioPreviewTimestamp = timestampSecs;
  try {
    const res = await generateSingleFramePreview({
      path: studioProbe.path,
      timestampSecs,
      targetPreset: studioTargetPreset,
      model: studioModel
    });
    if (previewCancelledByUser) return;
    studioPreview = res;
    comparePosition = 50;
    toast.success(t('studio.previewReadyTitle'), t('studio.previewReadyBody'));
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    if (!previewCancelledByUser && !msg.toLowerCase().includes('cancelled')) {
      toast.error(t('studio.previewErrorTitle'), msg);
    }
  } finally {
    studioPreviewLoading = false;
  }
}

function clearStudioPreview(): void {
  studioPreview = null;
}

async function requestCompareModels(timestampSecs: number): Promise<void> {
  if (!studioProbe || !studioHasEnabledTarget) return;
  previewCancelledByUser = false;
  studioCompareLoading = true;
  studioPreviewTimestamp = timestampSecs;
  try {
    const items = await compareModelsFrame({
      path: studioProbe.path,
      timestampSecs,
      targetPreset: studioTargetPreset
    });
    if (previewCancelledByUser) return;
    studioCompareItems = items;
    studioCompareOpen = true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    if (!previewCancelledByUser && !msg.toLowerCase().includes('cancelled')) {
      toast.error(t('studio.compareErrorTitle'), msg);
    }
  } finally {
    studioCompareLoading = false;
  }
}

async function cancelStudioPreview(): Promise<void> {
  previewCancelledByUser = true;
  try {
    await cancelPreview();
  } catch {
    // Ignore cancellation IPC errors
  } finally {
    studioPreviewLoading = false;
    studioCompareLoading = false;
    toast.info(t('studio.previewCancelledTitle'));
  }
}

function closeCompareModal(): void {
  studioCompareOpen = false;
}

async function applyComparedModel(ncnnModelId: string): Promise<void> {
  const isVideo = studioProbe?.media_type === 'video';
  let resolved = ncnnModelId;
  if (isVideo) {
    if (ncnnModelId === 'realesrgan-x4plus') {
      resolved = 'realesrgan-plus';
    } else if (ncnnModelId === 'realesrgan-x4plus-anime') {
      resolved = 'realesrgan-plus-anime';
    } else if (ncnnModelId.startsWith('realesr-animevideov3')) {
      resolved = 'realesr-animevideov3';
    }
  }
  studioCompareOpen = false;
  await selectStudioModel(resolved);
}

async function startStudioUpscale(): Promise<void> {
  if (!studioProbe || !studioHasEnabledTarget) return;
  studioSubmitting = true;
  try {
    if (studioSegmentDuration !== settings.segment_duration_secs) {
      await updateSettings({ segment_duration_secs: studioSegmentDuration });
    }
    const job = await enqueueJob({
      input_path: studioProbe.path,
      target_preset: studioTargetPreset,
      model: studioModel,
      output_mode: studioOutputMode,
      device_index: settings.selected_device_index,
      codec: studioCodec === 'auto' ? null : studioCodec,
      quality_cq: studioQualityCq,
      interpolate_fps: studioProbe.media_type === 'video' && studioInterpolateFps ? 2 : null,
      denoise_level: studioDenoise === 'off' ? null : studioDenoise,
      quiet_mode: studioQuietMode,
      max_temp_c: studioMaxTempC
    });
    await refreshJobs();
    toast.success(
      t('studio.enqueueSuccessTitle'),
      t('studio.enqueueSuccessBody', {
        name: getFileName(job.input_path),
        target: job.target_preset.toUpperCase()
      })
    );
    route = 'processing';
  } catch (err) {
    toast.error(
      t('studio.enqueueErrorTitle'),
      err instanceof Error ? err.message : String(err)
    );
  } finally {
    studioSubmitting = false;
  }
}

async function pauseActiveJob(jobId: string, mode: PauseMode): Promise<void> {
  try {
    if (mode === 'after_segment') {
      pauseAfterSegmentPending = { ...pauseAfterSegmentPending, [jobId]: true };
    }
    await pauseJob(jobId, mode);
    await refreshJobs();
  } catch (err) {
    if (mode === 'after_segment') {
      const next = { ...pauseAfterSegmentPending };
      delete next[jobId];
      pauseAfterSegmentPending = next;
    }
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
  }
}

async function resumeJobById(jobId: string): Promise<void> {
  try {
    const next = { ...pauseAfterSegmentPending };
    delete next[jobId];
    pauseAfterSegmentPending = next;
    await resumeJob(jobId);
    await Promise.all([refreshJobs(), refreshHistory()]);
  } catch (err) {
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
  }
}

async function cancelJobById(jobId: string): Promise<void> {
  try {
    await cancelJob(jobId);
    const nextPending = { ...pauseAfterSegmentPending };
    delete nextPending[jobId];
    pauseAfterSegmentPending = nextPending;
    await Promise.all([refreshJobs(), refreshHistory()]);
  } catch (err) {
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
  }
}

async function removeQueuedJob(jobId: string): Promise<void> {
  try {
    await removeJob(jobId);
    await refreshJobs();
  } catch (err) {
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
  }
}

async function moveQueuedJob(jobId: string, direction: -1 | 1): Promise<void> {
  const list = [...jobs];
  const idx = list.findIndex((j) => j.id === jobId);
  if (idx < 0) return;
  const targetIdx = idx + direction;
  if (targetIdx < 0 || targetIdx >= list.length) return;
  // Don't reorder above a currently running job
  if (list[targetIdx].status === 'running') return;
  const [moved] = list.splice(idx, 1);
  list.splice(targetIdx, 0, moved);
  jobs = list;
  try {
    await reorderJobs(list.map((j) => j.id));
    await refreshJobs();
  } catch {
    await refreshJobs();
  }
}

async function verifyHistoryItem(jobId: string): Promise<IntegrityVerificationResult | null> {
  verifyingIds = { ...verifyingIds, [jobId]: true };
  try {
    const res = await verifyHistoryIntegrity(jobId);
    integrityByJob = { ...integrityByJob, [jobId]: res };
    if (res.matches) {
      toast.success(t('history.verifyPassTitle'), t('history.verifyPassBody'));
    } else if (!res.file_exists) {
      toast.error(t('history.verifyFailTitle'), t('history.verifyFailMissing'));
    } else {
      toast.error(t('history.verifyFailTitle'), t('history.verifyFailMismatch'));
    }
    return res;
  } catch (err) {
    toast.error(
      t('history.verifyFailTitle'),
      err instanceof Error ? err.message : String(err)
    );
    return null;
  } finally {
    const next = { ...verifyingIds };
    delete next[jobId];
    verifyingIds = next;
  }
}

async function deleteHistoryRecord(jobId: string, deleteFile: boolean): Promise<void> {
  try {
    await deleteHistoryItem(jobId, deleteFile);
    if (resultJob?.id === jobId) {
      resultJob = null;
    }
    await refreshHistory();
    toast.info(t('history.deletedTitle'));
  } catch (err) {
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
  }
}

function openResult(job: JobRecord): void {
  resultJob = job;
  comparePosition = 50;
  route = 'result';
}

async function reprocessHistoryItem(job: JobRecord): Promise<void> {
  await loadProbeIntoStudio(job.input_path);
}

async function updateSettings(partial: Partial<AppSettings>): Promise<void> {
  const next: AppSettings = { ...settings, ...partial };
  settings = next;
  try {
    await saveSettings(next);
  } catch (err) {
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
  }
}

async function clearCacheAction(): Promise<CacheClearResult | null> {
  try {
    return await clearThumbnailCache();
  } catch (err) {
    toast.error(t('status.failed'), err instanceof Error ? err.message : String(err));
    return null;
  }
}

async function resumeAllInterrupted(): Promise<void> {
  const toResume = [...resumableJobs];
  recoveryModalOpen = false;
  resumableJobs = [];
  for (const job of toResume) {
    try {
      await resumeJob(job.id);
    } catch {
      // Continue resuming remaining jobs
    }
  }
  await refreshJobs();
  toast.success(t('recovery.resumedTitle'), t('recovery.resumedBody'));
  route = 'processing';
}

function dismissRecovery(): void {
  recoveryModalOpen = false;
}

function navigate(nextRoute: AppRoute): void {
  route = nextRoute;
  if (nextRoute === 'processing') {
    void refreshJobs();
    void refreshHistory();
  } else if (nextRoute === 'history') {
    void refreshHistory();
  } else if (nextRoute === 'settings') {
    void refreshEngineStatus();
    void refreshOptionalModels();
  }
}

function toggleSidebar(): void {
  sidebarCollapsed = !sidebarCollapsed;
  writeSidebarCollapsed(sidebarCollapsed);
}

function nudgeCompare(delta: number): void {
  comparePosition = Math.min(100, Math.max(0, comparePosition + delta));
}

function pushTelemetry(sample: HardwareTelemetry): void {
  latestTelemetry = sample;
  const next = [...telemetryHistory, sample];
  telemetryHistory =
    next.length > MAX_TELEMETRY_SAMPLES
      ? next.slice(next.length - MAX_TELEMETRY_SAMPLES)
      : next;
}

async function handleJobProgressEvent(ev: JobProgressEvent): Promise<void> {
  progressByJob = { ...progressByJob, [ev.job_id]: ev };

  if (
    ev.stage === 'completed' ||
    ev.stage === 'failed' ||
    ev.stage === 'cancelled' ||
    ev.stage === 'paused'
  ) {
    const nextPending = { ...pauseAfterSegmentPending };
    delete nextPending[ev.job_id];
    pauseAfterSegmentPending = nextPending;

    const prevJob = jobs.find((j) => j.id === ev.job_id);
    await Promise.all([refreshJobs(), refreshHistory()]);

    if (ev.stage === 'completed') {
      const completed = historyItems.find((h) => h.id === ev.job_id) ?? prevJob ?? null;
      const name = completed ? getFileName(completed.input_path) : ev.job_id;
      const dur = formatDuration(ev.elapsed_secs);
      toast.success(
        t('processing.jobCompletedTitle'),
        t('processing.jobCompletedBody', { name, duration: dur })
      );
      if (settings.notifications_enabled !== false) {
        void notifyDesktop(
          t('processing.jobCompletedTitle'),
          t('processing.jobCompletedBody', { name, duration: dur })
        );
      }
      if (completed && route === 'processing' && jobs.length === 0) {
        resultJob = completed;
      }
    } else if (ev.stage === 'failed') {
      toast.error(t('processing.jobFailedTitle'), ev.message ?? undefined);
    }
  }
}

function init(): () => void {
  const unlisteners: Array<() => void> = [];
  let disposed = false;

  void (async () => {
    try {
      const [
        status,
        loadedSettings,
        loadedJobs,
        loadedHistory,
        resumable,
        initialTelemetry,
        loadedOptionalModels
      ] = await Promise.all([
        getEngineStatus().catch(() => null),
        getSettings().catch(() => ({ ...DEFAULT_APP_SETTINGS })),
        listJobs().catch(() => [] as JobRecord[]),
        listHistory().catch(() => [] as JobRecord[]),
        listResumableJobs().catch(() => [] as JobRecord[]),
        getHardwareTelemetry().catch(() => null),
        getOptionalModels().catch(() => [] as OptionalModelEntry[])
      ]);

      if (disposed) return;

      engineStatus = status;
      settings = loadedSettings;
      jobs = loadedJobs;
      historyItems = loadedHistory;
      optionalModels = loadedOptionalModels;

      if (initialTelemetry) {
        pushTelemetry(initialTelemetry);
      }

      // Sync persisted SQLite appearance/language if set
      if (loadedSettings.theme && isValidThemeMode(loadedSettings.theme)) {
        setThemeMode(loadedSettings.theme);
      }
      if (loadedSettings.palette && isValidPaletteId(loadedSettings.palette)) {
        setPalette(loadedSettings.palette);
      }
      if (loadedSettings.language && isValidLocale(loadedSettings.language)) {
        setLocale(loadedSettings.language);
      }

      if (resumable.length > 0) {
        resumableJobs = resumable;
        recoveryModalOpen = true;
      }

      const [unlistenProgress, unlistenTelemetry, unlistenDrag] = await Promise.all([
        listenJobProgress((ev) => {
          void handleJobProgressEvent(ev);
        }),
        listenHardwareTelemetry((sample) => {
          pushTelemetry(sample);
        }),
        listenWindowDragDrop((payload) => {
          if (payload.type === 'enter' || payload.type === 'over') {
            dragOverWindow = true;
          } else if (payload.type === 'leave') {
            dragOverWindow = false;
          } else if (payload.type === 'drop') {
            dragOverWindow = false;
            if (payload.paths.length > 0) {
              const queueMode = route === 'processing';
              void openMediaPaths(payload.paths, queueMode);
            }
          }
        })
      ]);

      if (disposed) {
        unlistenProgress();
        unlistenTelemetry();
        unlistenDrag();
      } else {
        unlisteners.push(unlistenProgress, unlistenTelemetry, unlistenDrag);
      }
    } finally {
      if (!disposed) {
        initialized = true;
      }
    }
  })();

  return () => {
    disposed = true;
    for (const fn of unlisteners) {
      try {
        fn();
      } catch {
        // Ignore cleanup errors
      }
    }
  };
}

export const appState = {
  get route(): AppRoute {
    return route;
  },
  get sidebarCollapsed(): boolean {
    return sidebarCollapsed;
  },
  get initialized(): boolean {
    return initialized;
  },
  get dragOverWindow(): boolean {
    return dragOverWindow;
  },
  get engineStatus(): EngineStatus | null {
    return engineStatus;
  },
  get settings(): AppSettings {
    return settings;
  },

  // Studio getters/setters
  get studioProbe(): MediaProbe | null {
    return studioProbe;
  },
  get studioProbing(): boolean {
    return studioProbing;
  },
  get studioPlan(): UpscalePlan | null {
    return studioPlan;
  },
  get studioDiskInfo(): DiskSpaceInfo | null {
    return studioDiskInfo;
  },
  get studioTargetPreset(): TargetPreset {
    return studioTargetPreset;
  },
  get studioTargetOptions(): TargetOption[] {
    return studioTargetOptions;
  },
  get studioHasEnabledTarget(): boolean {
    return studioHasEnabledTarget;
  },
  get studioContentType(): ContentType {
    return studioContentType;
  },
  get studioModel(): string {
    return studioModel;
  },
  get studioOutputMode(): OutputMode {
    return studioOutputMode;
  },
  get studioDenoise(): DenoiseLevel {
    return studioDenoise;
  },
  set studioDenoise(val: DenoiseLevel) {
    studioDenoise = val;
  },
  get studioInterpolateFps(): boolean {
    return studioInterpolateFps;
  },
  set studioInterpolateFps(val: boolean) {
    studioInterpolateFps = val;
  },
  get studioQuietMode(): boolean {
    return studioQuietMode;
  },
  set studioQuietMode(val: boolean) {
    studioQuietMode = val;
  },
  get studioMaxTempC(): number {
    return studioMaxTempC;
  },
  set studioMaxTempC(val: number) {
    studioMaxTempC = val;
  },
  get studioCodec(): string {
    return studioCodec;
  },
  set studioCodec(val: string) {
    studioCodec = val;
  },
  get studioQualityCq(): number {
    return studioQualityCq;
  },
  set studioQualityCq(val: number) {
    studioQualityCq = val;
  },
  get studioSegmentDuration(): number {
    return studioSegmentDuration;
  },
  set studioSegmentDuration(val: number) {
    studioSegmentDuration = val;
  },
  get studioPreview(): PreviewResult | null {
    return studioPreview;
  },
  get studioPreviewLoading(): boolean {
    return studioPreviewLoading;
  },
  get studioPreviewTimestamp(): number {
    return studioPreviewTimestamp;
  },
  get studioCompareItems(): ModelCompareItem[] {
    return studioCompareItems;
  },
  get studioCompareOpen(): boolean {
    return studioCompareOpen;
  },
  get studioCompareLoading(): boolean {
    return studioCompareLoading;
  },
  get optionalModels(): OptionalModelEntry[] {
    return optionalModels;
  },
  get downloadingModelId(): string | null {
    return downloadingModelId;
  },
  get studioSubmitting(): boolean {
    return studioSubmitting;
  },
  get studioEstimatedEtaSecs(): number | null {
    return studioEstimatedEtaSecs;
  },
  get comparePosition(): number {
    return comparePosition;
  },
  set comparePosition(val: number) {
    comparePosition = Math.min(100, Math.max(0, val));
  },

  // Queue & Processing getters
  get jobs(): JobRecord[] {
    return jobs;
  },
  get activeJob(): JobRecord | null {
    return activeJob;
  },
  get queuedJobs(): JobRecord[] {
    return queuedJobs;
  },
  get activeQueueCount(): number {
    return activeQueueCount;
  },
  get progressByJob(): Record<string, JobProgressEvent> {
    return progressByJob;
  },
  get pauseAfterSegmentPending(): Record<string, boolean> {
    return pauseAfterSegmentPending;
  },

  // Telemetry getters
  get latestTelemetry(): HardwareTelemetry | null {
    return latestTelemetry;
  },
  get telemetryHistory(): HardwareTelemetry[] {
    return telemetryHistory;
  },

  // Result & History getters
  get resultJob(): JobRecord | null {
    return resultJob;
  },
  get historyItems(): JobRecord[] {
    return historyItems;
  },
  get integrityByJob(): Record<string, IntegrityVerificationResult> {
    return integrityByJob;
  },
  get verifyingIds(): Record<string, boolean> {
    return verifyingIds;
  },

  // Recovery getters
  get resumableJobs(): JobRecord[] {
    return resumableJobs;
  },
  get recoveryModalOpen(): boolean {
    return recoveryModalOpen;
  },
  set recoveryModalOpen(val: boolean) {
    recoveryModalOpen = val;
  },

  // Actions
  init,
  navigate,
  toggleSidebar,
  nudgeCompare,
  openMediaPaths,
  browseAndOpenMedia,
  loadProbeIntoStudio,
  selectStudioTarget,
  selectStudioContentType,
  selectStudioModel,
  setStudioOutputMode,
  requestSingleFramePreview,
  clearStudioPreview,
  requestCompareModels,
  cancelStudioPreview,
  closeCompareModal,
  applyComparedModel,
  startStudioUpscale,
  refreshOptionalModels,
  installOptionalModel,
  pauseActiveJob,
  resumeJobById,
  cancelJobById,
  removeQueuedJob,
  moveQueuedJob,
  refreshJobs,
  refreshHistory,
  refreshEngineStatus,
  verifyHistoryItem,
  deleteHistoryRecord,
  openResult,
  reprocessHistoryItem,
  updateSettings,
  clearCacheAction,
  resumeAllInterrupted,
  dismissRecovery
};
